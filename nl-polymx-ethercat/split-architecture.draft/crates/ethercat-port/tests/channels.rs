use ethercat_port::*;
use proptest::prelude::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn description() -> Arc<Description> {
    Arc::new(Description {
        machine: "test".into(),
        simulated: true,
        boot_id: 1,
        fingerprint: 2,
        period: Duration::from_millis(1),
        targets: vec![],
        devices: vec![],
        functions: vec![],
        ring_mismatches: vec![],
    })
}

fn state(readings: usize) -> State {
    let reading = Reading {
        value: Value::Number(0),
        fresh_at: None,
    };
    State {
        period: 0,
        at: Instant::now(),
        control_loss: None,
        readings: vec![reading; readings].into(),
    }
}

fn command(id: CommandId) -> Command {
    Command {
        id,
        target: 0,
        value: Value::Digital(true),
    }
}

fn small(commands: usize, events: usize) -> (Port, CycleEnd, MailboxEnd) {
    port(
        description(),
        state(0),
        Capacities {
            commands,
            events,
            mailbox: 1,
        },
    )
}

/// Every command the cycle takes now, by id.
fn taken(cycle: &mut CycleEnd) -> Vec<CommandId> {
    cycle.take_commands();
    std::iter::from_fn(|| cycle.pop_command()).map(|taken| taken.command.id).collect()
}

#[test]
fn a_command_refused_with_full_never_reaches_the_cycle() {
    let (mut port, mut cycle, _mailbox) = small(2, 8);
    port.commands.submit(command(1)).unwrap();
    port.commands.submit(command(2)).unwrap();
    assert_eq!(port.commands.submit(command(3)), Err(Full));
    assert_eq!(taken(&mut cycle), [1, 2]);
}

#[test]
fn commands_submitted_together_are_queued_all_or_none() {
    let (mut port, mut cycle, _mailbox) = small(3, 8);
    let together = [command(2), command(3), command(4)];
    port.commands.submit(command(1)).unwrap();
    assert_eq!(port.commands.submit_all(&together), Err(Full));
    assert_eq!(taken(&mut cycle), [1], "none of the three was queued");
    port.commands.submit_all(&together).unwrap();
    assert_eq!(taken(&mut cycle), [2, 3, 4]);
}

#[test]
fn a_command_follows_in_its_group_unless_it_is_the_groups_first_or_was_submitted_alone() {
    let (mut port, mut cycle, _mailbox) = small(4, 8);
    port.commands.submit(command(1)).unwrap();
    port.commands.submit_all(&[command(2), command(3)]).unwrap();
    port.commands.submit(command(4)).unwrap();
    cycle.take_commands();
    let follows: Vec<_> = std::iter::from_fn(|| cycle.pop_command())
        .map(|taken| (taken.command.id, taken.follows_in_group))
        .collect();
    assert_eq!(follows, [(1, false), (2, false), (3, true), (4, false)]);
}

#[test]
fn a_command_submitted_after_a_cycle_took_its_commands_waits_for_the_next() {
    let (mut port, mut cycle, _mailbox) = small(4, 8);
    port.commands.submit(command(1)).unwrap();
    assert_eq!(cycle.take_commands(), 1);
    port.commands.submit(command(2)).unwrap();
    assert_eq!(cycle.pop_command().map(|taken| taken.command.id), Some(1));
    assert!(cycle.pop_command().is_none());
    assert_eq!(taken(&mut cycle), [2]);
}

#[test]
fn no_command_is_taken_while_the_events_queue_lacks_room_for_every_outcome() {
    let (mut port, mut cycle, _mailbox) = small(2, 2);
    cycle.changed(0, Value::Digital(true), 1);
    port.commands.submit_all(&[command(1), command(2)]).unwrap();
    assert_eq!(taken(&mut cycle), [], "room for one outcome, and two commands");

    cycle.publish();
    assert_eq!(port.updates.wait().unwrap().events.count(), 1);
    assert_eq!(taken(&mut cycle), [1, 2]);
}

#[test]
fn a_slow_reader_skips_periods_and_never_sees_a_half_written_one() {
    let (mut port, mut cycle, _mailbox) = port(description(), state(64), Capacities::default());
    let writer = std::thread::spawn(move || {
        for period in 1..=20_000u64 {
            let state = cycle.state_mut();
            state.period = period;
            for reading in state.readings.iter_mut() {
                reading.fresh_at = Some(period);
            }
            cycle.publish();
        }
    });

    let mut seen = 0;
    let mut last = 0;
    while let Some(update) = port.updates.wait() {
        let period = update.state.period;
        assert!(period > last, "periods go forwards");
        assert!(
            update
                .state
                .readings
                .iter()
                .all(|r| r.fresh_at == Some(period)),
            "torn state at {period}"
        );
        last = period;
        seen += 1;
        std::thread::sleep(Duration::from_micros(50));
    }
    writer.join().unwrap();
    assert_eq!(last, 20_000, "the last period is always delivered");
    assert!(seen < 20_000, "a slow reader skips periods");
}

#[test]
fn a_dropped_change_is_counted() {
    let (mut port, mut cycle, _mailbox) = small(1, 2);
    for period in 0..5 {
        cycle.changed(0, Value::Digital(true), period);
    }
    cycle.publish();
    drop(cycle);

    let mut update = port.updates.wait().unwrap();
    assert_eq!(update.events_lost, 3);
    assert_eq!(update.events.by_ref().count(), 2);
}

#[test]
fn an_event_reported_while_an_updates_events_are_read_comes_with_the_next_update() {
    let (mut port, mut cycle, _mailbox) = small(1, 4);
    cycle.changed(0, Value::Digital(true), 1);
    cycle.state_mut().period = 1;
    cycle.publish();

    let update = port.updates.wait().unwrap();
    // The cycle goes on while the reader still holds the update.
    cycle.changed(0, Value::Digital(false), 2);
    cycle.state_mut().period = 2;
    cycle.publish();
    let periods = |events: Events| -> Vec<u64> {
        events
            .map(|event| match event {
                Event::Changed { period, .. } => period,
                other => panic!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(update.state.period, 1);
    assert_eq!(periods(update.events), [1]);

    let next = port.updates.wait().unwrap();
    assert_eq!(next.state.period, 2);
    assert_eq!(periods(next.events), [2]);
}

#[test]
fn the_outcome_of_a_taken_command_is_never_dropped() {
    let (mut port, mut cycle, _mailbox) = small(2, 2);
    for id in 0..2 {
        port.commands.submit(command(id)).unwrap();
    }
    assert_eq!(cycle.take_commands(), 2);
    let first = cycle.pop_command().unwrap().command;
    let second = cycle.pop_command().unwrap().command;

    // The reader stalls: changes find only reserved slots and are dropped.
    for period in 0..10 {
        cycle.changed(0, Value::Digital(true), period);
    }
    cycle.outcome(first.id, Outcome::Applied, 1);
    cycle.outcome(second.id, Outcome::Applied, 1);
    cycle.publish();
    drop(cycle);

    let update = port.updates.wait().unwrap();
    assert_eq!(update.events_lost, 10);
    let outcomes: Vec<_> = update
        .events
        .filter_map(|event| match event {
            Event::Outcome { id, .. } => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(outcomes, [0, 1]);
}

#[test]
fn wait_returns_none_once_the_cycle_has_ended() {
    let (mut port, cycle, _mailbox) = small(1, 1);
    let ender = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        drop(cycle);
    });
    assert!(port.updates.wait().is_none());
    ender.join().unwrap();
}

#[test]
fn a_full_mailbox_refuses_the_request() {
    let (port, _cycle, _mailbox_end) = small(1, 1);
    assert!(port.mailbox.sdo_read(1, 0x1018, 1).is_ok());
    assert_eq!(
        port.mailbox.sdo_read(1, 0x1018, 2).err(),
        Some(MailboxError::Full)
    );
}

#[derive(Debug, Clone)]
enum Step {
    /// The front end submits so many commands together.
    Submit(u64),
    /// The cycle takes its commands, reports their outcomes, and the front end reads them.
    Cycle,
}

proptest! {
    #[test]
    fn a_cycle_takes_every_accepted_submission_whole_and_in_the_order_submitted(
        steps in prop::collection::vec(
            prop_oneof![(1u64..=4).prop_map(Step::Submit), Just(Step::Cycle)],
            1..60,
        ),
    ) {
        let (mut port, mut cycle, _mailbox) = small(8, 8);
        let mut next = 0;
        let mut accepted: Vec<CommandId> = Vec::new();
        for step in steps {
            match step {
                Step::Submit(count) => {
                    let together: Vec<Command> = (next..next + count).map(command).collect();
                    next += count;
                    if port.commands.submit_all(&together).is_ok() {
                        accepted.extend(together.iter().map(|command| command.id));
                    }
                }
                Step::Cycle => {
                    let ids = taken(&mut cycle);
                    prop_assert_eq!(&ids, &accepted);
                    accepted.clear();
                    for id in &ids {
                        cycle.outcome(*id, Outcome::Applied, 0);
                    }
                    cycle.publish();
                    let outcomes = port.updates.wait().unwrap().events.count();
                    prop_assert_eq!(outcomes, ids.len());
                }
            }
        }
    }
}
