use ethercat_port::*;
use proptest::prelude::*;
use std::collections::VecDeque;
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
    let reading = Reading { value: Value::Integer(0), fresh_at: None };
    State { period: 0, at: Instant::now(), readings: vec![reading; readings].into() }
}

fn command(id: CommandId) -> Command {
    Command { id, target: 0, value: Value::Boolean(true) }
}

fn small(commands: usize, events: usize) -> (Port, CycleEnd, MailboxEnd) {
    port(description(), state(0), Capacities { commands, events, mailbox: 1 })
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
        assert!(update.state.readings.iter().all(|r| r.fresh_at == Some(period)), "torn state at {period}");
        last = period;
        seen += 1;
        std::thread::sleep(Duration::from_micros(50));
    }
    writer.join().unwrap();
    assert_eq!(last, 20_000, "the last period is always delivered");
    assert!(seen < 20_000, "a slow reader skips periods");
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
    assert_eq!(port.mailbox.sdo_read(1, 0x1018, 2).err(), Some(MailboxError::Full));
}

const COMMANDS: usize = 4;
const EVENTS: usize = 6;

#[derive(Debug, Clone)]
enum Step {
    /// The front end submits so many commands together.
    Submit(u64),
    /// The cycle reads its commands; the front end submits one more before it looks at them.
    ReadCommands,
    /// The cycle reports the outcome of the first command without one.
    Answer,
    Change,
    /// The front end takes an update, and the cycle reports a change before it reads the events.
    Read,
}

/// What the queues between a front end and a cycle hold, by the rules.
#[derive(Default)]
struct Queues {
    /// The accepted commands the cycle did not get yet, each with whether it follows in its group.
    queued: Vec<(CommandId, bool)>,
    /// The commands the cycle read without an outcome: a place among the events is kept for each.
    unanswered: VecDeque<CommandId>,
    /// The events that were reported and not read: of an outcome its command, and the period.
    unread: Vec<(Option<CommandId>, u64)>,
    /// The changes since the last update that found every free place kept.
    lost: u64,
    /// Numbers commands, changes and periods.
    next: u64,
}

impl Queues {
    fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn free_places(&self) -> usize {
        EVENTS - self.unread.len() - self.unanswered.len()
    }

    /// A submission is accepted whole or not at all.
    fn submit(&mut self, commands: &mut Commands, count: u64) -> Result<(), TestCaseError> {
        let group: Vec<Command> = (0..count).map(|_| command(self.next())).collect();
        let accepted = match group[..] {
            [alone] => commands.submit(alone),
            _ => commands.submit_all(&group),
        };
        let fits = self.queued.len() + group.len() <= COMMANDS;
        prop_assert_eq!(accepted, if fits { Ok(()) } else { Err(Full) }, "{} behind {:?}", count, self.queued);
        if fits {
            self.queued.extend(group.iter().enumerate().map(|(place, command)| (command.id, place > 0)));
        }
        Ok(())
    }

    fn change(&mut self, cycle: &mut CycleEnd) {
        let period = self.next();
        cycle.changed(0, Value::Boolean(true), period);
        match self.free_places() {
            0 => self.lost += 1,
            _ => self.unread.push((None, period)),
        }
    }

    /// The cycle reads every command that is queued, or none where an outcome would lack a place.
    fn read_commands(&mut self, commands: &mut Commands, cycle: &mut CycleEnd) -> Result<(), TestCaseError> {
        let count = if self.queued.len() <= self.free_places() { self.queued.len() } else { 0 };
        prop_assert_eq!(cycle.read_commands(), count, "read of {:?}", self.queued);
        self.submit(commands, 1)?;
        let read: Vec<_> = std::iter::from_fn(|| cycle.pop_command())
            .map(|queued| (queued.command.id, queued.follows_in_group))
            .collect();
        let expected: Vec<_> = self.queued.drain(..count).collect();
        prop_assert_eq!(&read, &expected, "the commands a cycle reads, and whether each follows in its group");
        self.unanswered.extend(expected.iter().map(|(id, _)| id));
        Ok(())
    }

    /// An update gives the state published last and every event that was reported before it.
    fn read(&mut self, updates: &mut Updates, cycle: &mut CycleEnd) -> Result<(), TestCaseError> {
        let period = self.next();
        cycle.state_mut().period = period;
        cycle.publish();
        let update = updates.wait().expect("the cycle did not end");
        prop_assert_eq!((update.state.period, update.events_lost), (period, std::mem::take(&mut self.lost)));
        let reported = self.unread.len();
        self.change(cycle);
        let read = update.events.map(|event| match event {
            Event::Outcome { id, period, .. } => (Some(id), period),
            Event::Changed { period, .. } => (None, period),
            other => panic!("{other:?}"),
        });
        let read: Vec<_> = read.collect();
        let expected: Vec<_> = self.unread.drain(..reported).collect();
        prop_assert_eq!(read, expected, "the events of an update");
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn no_accepted_command_no_outcome_and_no_change_is_lost_unnoticed_between_a_front_end_and_a_cycle(
        steps in prop::collection::vec(
            prop_oneof![
                (1..=3u64).prop_map(Step::Submit),
                Just(Step::ReadCommands),
                Just(Step::Answer),
                Just(Step::Change),
                Just(Step::Read),
            ],
            1..60,
        ),
    ) {
        let (mut port, mut cycle, _mailbox) = small(COMMANDS, EVENTS);
        let mut queues = Queues::default();
        for step in steps {
            match step {
                Step::Submit(count) => queues.submit(&mut port.commands, count)?,
                Step::ReadCommands => queues.read_commands(&mut port.commands, &mut cycle)?,
                Step::Answer => {
                    if let Some(id) = queues.unanswered.pop_front() {
                        let period = queues.next();
                        cycle.outcome(id, Outcome::Applied, period);
                        queues.unread.push((Some(id), period));
                    }
                }
                Step::Change => queues.change(&mut cycle),
                Step::Read => queues.read(&mut port.updates, &mut cycle)?,
            }
        }
    }
}
