use ethercat_port::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn description() -> Arc<Description> {
    Arc::new(Description {
        machine: "test".into(),
        boot_id: 1,
        fingerprint: 2,
        period: Duration::from_millis(1),
        targets: vec![],
        rules: vec![],
        ring_mismatches: vec![],
    })
}

fn state(readings: usize) -> State {
    let reading = Reading {
        value: Value::Analog(0),
        fresh_at: None,
        forced_by: None,
    };
    State {
        period: 0,
        at: Instant::now(),
        bus: BusState::default(),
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

#[test]
fn a_command_refused_with_full_never_reaches_the_cycle() {
    let (mut port, mut cycle, _mailbox) = small(2, 8);
    port.commands.submit(command(1)).unwrap();
    port.commands.submit(command(2)).unwrap();
    assert_eq!(port.commands.submit(command(3)), Err(Full));

    let popped: Vec<_> = std::iter::from_fn(|| cycle.pop_command())
        .map(|c| c.id)
        .collect();
    assert_eq!(popped, [1, 2]);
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
fn a_dropped_condition_is_counted() {
    let (mut port, mut cycle, _mailbox) = small(1, 2);
    for period in 0..5 {
        cycle.condition(Source::Bus, "test", true, period);
    }
    cycle.publish();
    drop(cycle);

    let mut update = port.updates.wait().unwrap();
    assert_eq!(update.events_lost, 3);
    assert_eq!(update.events.by_ref().count(), 2);
}

#[test]
fn the_outcome_of_a_popped_command_is_never_dropped() {
    let (mut port, mut cycle, _mailbox) = small(4, 2);
    for id in 0..4 {
        port.commands.submit(command(id)).unwrap();
    }
    let first = cycle.pop_command().unwrap();
    let second = cycle.pop_command().unwrap();
    assert!(
        cycle.pop_command().is_none(),
        "no slot left to reserve, so nothing more is popped"
    );

    // The reader stalls: conditions find only reserved slots and are dropped.
    for period in 0..10 {
        cycle.condition(Source::Bus, "test", true, period);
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
            Event::Condition { .. } => None,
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
