//! The shared port against a cycle the test plays itself, one period at a time.

use ethercat_frontend::{ChangeNotice, ClientLimits, NoOutcome, SharedPort};
use ethercat_port::*;
use ethercat_realtime::{Config, RealtimeConfig, SimBus, start};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

const LAMP: TargetId = 0;
const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);

/// Longer than any test takes.
const PATIENT: Duration = Duration::from_secs(60);

/// The most commands and the most events the port holds.
const COMMANDS: usize = 2;
const EVENTS: usize = 8;

struct Cycle {
    end: CycleEnd,
    period: u64,
    _mailbox: MailboxEnd,
}

fn shared(limits: ClientLimits) -> (SharedPort, Cycle) {
    let description = Description {
        machine: "test".into(),
        boot_id: 1,
        fingerprint: 2,
        period: Duration::from_millis(1),
        targets: vec![],
        devices: vec![],
        functions: vec![],
        ring_mismatches: vec![],
    };
    let state = State {
        period: 0,
        at: Instant::now(),
        bus: BusState::default(),
        readings: Box::default(),
    };
    let capacities = Capacities {
        commands: COMMANDS,
        events: EVENTS,
        mailbox: 1,
    };
    let (port, end, mailbox) = port(Arc::new(description), state, capacities);
    let cycle = Cycle {
        end,
        period: 0,
        _mailbox: mailbox,
    };
    (SharedPort::new(port, limits).unwrap(), cycle)
}

fn patient() -> ClientLimits {
    ClientLimits::default().queue_wait(PATIENT)
}

impl Cycle {
    /// One period: takes the queued commands and gives `answer` for each; the values it took.
    fn step(&mut self, answer: impl Fn(Value) -> Outcome) -> Vec<Value> {
        self.period += 1;
        self.end.take_commands();
        let mut taken = Vec::new();
        while let Some(command) = self.end.pop_command() {
            taken.push(command.value);
            self.end.outcome(command.id, answer(command.value), self.period);
        }
        self.publish();
        taken
    }

    fn publish(&mut self) {
        self.end.state_mut().period = self.period;
        self.end.publish();
    }

    /// One period, applying every command, once the port's reader has handled it.
    async fn step_and_settle(&mut self, port: &SharedPort) -> Vec<Value> {
        let taken = self.step(|_| Outcome::Applied);
        self.settle(port).await;
        taken
    }

    /// Waits until the reader has done everything for the period published last: it hands on a
    /// period's state first, so it is done with one when the next one's state is there.
    async fn settle(&mut self, port: &SharedPort) {
        self.seen(port).await;
        self.period += 1;
        self.publish();
        self.seen(port).await;
    }

    async fn seen(&self, port: &SharedPort) {
        let mut states = port.states();
        states.wait_for(|state| state.period >= self.period).await.unwrap();
    }
}

type Given<'a> = Pin<Box<dyn Future<Output = Result<Outcome, NoOutcome>> + 'a>>;

/// Gives a command without waiting for its outcome.
fn give(port: &SharedPort, value: Value) -> Given<'_> {
    let mut given: Given = Box::pin(port.command(LAMP, value));
    let polled = given.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    assert!(matches!(polled, Poll::Pending));
    given
}

fn number(value: i32) -> Value {
    Value::Number(value)
}

#[tokio::test]
async fn each_client_gets_the_outcome_of_its_own_command() {
    let (port, mut cycle) = shared(patient());
    let (on, off) = (give(&port, ON), give(&port, OFF));
    let refused = Outcome::Rejected(Reason::ReadOnly);
    cycle.step(|value| if value == ON { Outcome::Applied } else { refused });
    assert_eq!(off.await, Ok(refused));
    assert_eq!(on.await, Ok(Outcome::Applied));
}

#[tokio::test]
async fn commands_given_while_the_queue_is_full_wait_and_are_taken_in_the_order_given() {
    let (port, mut cycle) = shared(patient());
    let given: Vec<Given> = (0..5).map(|number| give(&port, Value::Number(number))).collect();
    let mut taken = Vec::new();
    for _ in 0..3 {
        taken.extend(cycle.step_and_settle(&port).await);
    }
    assert_eq!(taken, (0..5).map(number).collect::<Vec<_>>());
    for outcome in given {
        assert_eq!(outcome.await, Ok(Outcome::Applied));
    }
}

#[tokio::test]
async fn a_command_that_finds_no_room_in_time_is_dropped_and_its_client_told() {
    let (port, mut cycle) = shared(ClientLimits::default().queue_wait(Duration::ZERO));
    let _queued = (give(&port, number(0)), give(&port, number(1)));
    let late = give(&port, number(2));
    // A period that takes nothing, so the queue stays full.
    cycle.period += 1;
    cycle.publish();
    assert_eq!(late.await, Err(NoOutcome::QueueFull));
    let mut taken = cycle.step_and_settle(&port).await;
    taken.extend(cycle.step_and_settle(&port).await);
    assert_eq!(taken, [number(0), number(1)]);
}

#[tokio::test]
async fn a_client_that_stops_waiting_withdraws_a_command_only_while_it_is_not_queued() {
    let (port, mut cycle) = shared(patient());
    let queued = (give(&port, number(0)), give(&port, number(1)));
    let (withdrawn, kept) = (give(&port, number(2)), give(&port, number(3)));
    drop((queued, withdrawn));
    let mut taken = cycle.step_and_settle(&port).await;
    taken.extend(cycle.step_and_settle(&port).await);
    assert_eq!(taken, [number(0), number(1), number(3)]);
    assert_eq!(kept.await, Ok(Outcome::Applied));
}

#[tokio::test]
async fn commands_given_together_are_taken_in_one_period() {
    let (port, mut cycle) = shared(patient());
    let alone = give(&port, number(0));
    let together = [(LAMP, number(1)), (LAMP, number(2))];
    let mut together: Pin<Box<_>> = Box::pin(port.command_all(&together));
    assert!(together.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
    assert_eq!(cycle.step_and_settle(&port).await, [number(0)]);
    assert_eq!(cycle.step_and_settle(&port).await, [number(1), number(2)]);
    assert_eq!(alone.await, Ok(Outcome::Applied));
    assert_eq!(together.await, Ok(vec![Outcome::Applied; 2]));
}

#[tokio::test]
async fn more_commands_together_than_the_queue_holds_are_refused_at_once() {
    let (port, _cycle) = shared(patient());
    let too_many = [(LAMP, ON); COMMANDS + 1];
    assert_eq!(port.command_all(&too_many).await, Err(NoOutcome::TooManyTogether));
}

#[tokio::test]
async fn the_end_of_the_realtime_part_reaches_every_client() {
    let (port, cycle) = shared(patient());
    let waiting: Vec<Given> = (0..3).map(|number| give(&port, Value::Number(number))).collect();
    let mut changes = port.changes();
    let mut states = port.states();
    drop(cycle);
    for given in waiting {
        assert_eq!(given.await, Err(NoOutcome::Ended));
    }
    assert!(states.changed().await.is_err());
    assert_eq!(changes.next().await, None);
    assert_eq!(port.command(LAMP, ON).await, Err(NoOutcome::Ended));
    assert_eq!(port.changes().next().await, None);
}

#[tokio::test]
async fn a_client_with_its_outcome_reads_a_state_at_least_as_new() {
    let (port, mut cycle) = shared(patient());
    let given = give(&port, ON);
    cycle.step(|_| Outcome::Applied);
    given.await.unwrap();
    assert_eq!(port.state().period, cycle.period);
}

#[tokio::test]
async fn every_client_gets_every_change_and_a_slow_one_is_told_how_many_it_missed() {
    let (port, mut cycle) = shared(patient().unread_changes(2));
    let mut prompt = port.changes();
    let mut slow = port.changes();
    let changed = |period| ChangeNotice::Changed {
        target: LAMP,
        value: ON,
        period,
    };
    for period in 1..=5 {
        cycle.end.changed(LAMP, ON, period);
        cycle.publish();
        assert_eq!(prompt.next().await, Some(changed(period)));
    }
    assert_eq!(slow.next().await, Some(ChangeNotice::Missed(3)));
    assert_eq!(slow.next().await, Some(changed(4)));
}

#[tokio::test]
async fn changes_the_cycle_had_to_drop_are_told_as_missed() {
    let (port, mut cycle) = shared(patient());
    let mut changes = port.changes();
    let dropped = 3;
    for _ in 0..EVENTS + dropped {
        cycle.end.changed(LAMP, ON, 1);
    }
    cycle.publish();
    assert_eq!(changes.next().await, Some(ChangeNotice::Missed(dropped as u64)));
}

#[tokio::test]
async fn a_command_of_a_client_reaches_a_running_cycle_and_its_state_comes_back() {
    let mut config = Config::new("test", Duration::from_millis(1));
    config.virtual_signal("Lamp", false).client_writable();
    let (bus, _sim) = SimBus::with_ring(vec![], config.period());
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    let port = SharedPort::new(port, patient()).unwrap();
    let lamp = port.description().target("Lamp").unwrap();
    assert_eq!(port.command(lamp, ON).await, Ok(Outcome::Applied));
    assert_eq!(port.state().readings[usize::from(lamp)].value, ON);
    cycle.stop();
    cycle.join();
}
