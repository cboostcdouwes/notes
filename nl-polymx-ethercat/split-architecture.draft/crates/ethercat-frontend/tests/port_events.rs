//! What the pump makes of the port's events, on a port this test feeds by hand: it can give
//! what today's cycle never sends.

mod common;

use common::in_time;
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{ClientLimits, Clients, NotQueued, start};
use ethercat_port::{
    Capacities, CycleEnd, Description, Origin, Outcome, Port, Reading, Reason, State, TargetId, TargetInfo, TargetKind,
    Value,
};
use rstest::rstest;
use std::pin::{Pin, pin};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

const ON: Value = Value::Boolean(true);
const OFF: Value = Value::Boolean(false);
const INPUT: TargetId = 0;

fn level(name: &str, writable: bool) -> TargetInfo {
    TargetInfo { writable, origin: Origin::Wired, ..TargetInfo::new(name, TargetKind::Boolean) }
}

/// A machine of these levels, each reading off.
fn machine_of(targets: Vec<TargetInfo>) -> (Port, CycleEnd) {
    machine_with(Capacities::default(), targets)
}

fn machine_with(capacities: Capacities, targets: Vec<TargetInfo>) -> (Port, CycleEnd) {
    let readings = vec![Reading { value: OFF, fresh_at: Some(0) }; targets.len()];
    let description = Description {
        machine: "fed by hand".into(),
        simulated: true,
        boot_id: 1,
        fingerprint: 0,
        period: Duration::from_millis(1),
        targets,
        devices: vec![],
        functions: vec![],
        ring_mismatches: vec![],
    };
    let initial = State { period: 0, at: Instant::now(), readings: readings.into() };
    let (port, cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, capacities);
    (port, cycle)
}

/// A machine of one digital input that reads off.
fn one_input() -> (Port, CycleEnd) {
    machine_of(vec![level("Input", false)])
}

fn publish(cycle: &mut CycleEnd, period: u64) {
    cycle.state_mut().period = period;
    cycle.publish();
}

/// How long a command waits for room in the tests of that wait.
const QUEUE_WAIT: Duration = Duration::from_millis(100);

/// Fills the queue, which nothing empties, and gives how long the first command that finds no
/// room is waited with before it is refused as such.
async fn waits_for_room(port: Port) -> Duration {
    let clients = start(port, Vec::new(), ClientLimits::default().queue_wait(QUEUE_WAIT)).unwrap();
    loop {
        let began = Instant::now();
        let queued = tokio::time::timeout(50 * QUEUE_WAIT, clients.send(&[(INPUT, ON)])).await;
        match queued.expect("it is refused in time") {
            Ok(_) => {}
            Err(NotQueued::QueueFull) => return began.elapsed(),
            Err(other) => panic!("{other}"),
        }
    }
}

/// The wait does not start again with each period, and ends also where the cycle publishes none.
#[rstest]
#[tokio::test]
async fn a_command_that_finds_no_room_in_time_is_not_queued(#[values(false, true)] periods_pass: bool) {
    let (port, mut cycle) = one_input();
    let (stop, stopped) = channel::<()>();
    let publishing = std::thread::spawn(move || {
        let mut period = 0;
        while stopped.recv_timeout(QUEUE_WAIT / 20) == Err(RecvTimeoutError::Timeout) {
            if periods_pass {
                period += 1;
                publish(&mut cycle, period);
            }
        }
    });
    let waited = waits_for_room(port).await;
    drop(stop);
    publishing.join().unwrap();
    assert!(waited >= QUEUE_WAIT, "refused after {waited:?}");
}

const OUTPUTS: [TargetId; 2] = [0, 1];
/// The front end's own target, after the machine's two.
const PAIR: TargetId = 2;
/// A target nobody has.
const NOBODYS: TargetId = 3;

/// Two outputs switched as one. It refuses the level it reads already; a command that is no level
/// becomes no commands. After a rejection it switches off the output that took the command.
#[derive(Default)]
struct Pair {
    held: Option<Held>,
}

/// After a rejection the pair tells the test that the pump is at work on the update that brought
/// the outcomes, and holds the pump there until the test lets it go on.
struct Held {
    at_work: Mutex<Sender<()>>,
    go_on: Mutex<Receiver<()>>,
}

impl Pair {
    /// With the pump's word that it is at work, and the means to let it go on.
    fn that_holds_the_pump() -> (Pair, Receiver<()>, Sender<()>) {
        let (at_work, is_at_work) = channel();
        let (let_go_on, go_on) = channel();
        (Pair { held: Some(Held { at_work: Mutex::new(at_work), go_on: Mutex::new(go_on) }) }, is_at_work, let_go_on)
    }
}

const READS_THAT_ALREADY: Reason = Reason::OutOfRange;

impl FrontTarget for Pair {
    fn info(&self, _: &Description) -> TargetInfo {
        level("Pair", true)
    }

    fn commands(&self, value: Value, readings: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        match value {
            Value::Boolean(_) if value == self.reading(readings).value => Err(READS_THAT_ALREADY),
            Value::Boolean(_) => Ok(OUTPUTS.map(|output| (output, value)).into()),
            _ => Ok(Vec::new()),
        }
    }

    fn after_a_rejection(&self, _: Value, parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        if let Some(Held { at_work, go_on }) = &self.held {
            at_work.lock().unwrap().send(()).unwrap();
            go_on.lock().unwrap().recv().unwrap();
        }
        let took_it = parts.iter().filter(|(_, outcome)| *outcome == Outcome::Applied);
        took_it.map(|(output, _)| (*output, OFF)).collect()
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        readings[usize::from(OUTPUTS[0])]
    }
}

/// The cycle's part by hand: reads every queued command and reports these outcomes for them, in
/// the order they were queued, with the state of `period`.
fn carry_out(cycle: &mut CycleEnd, outcomes: &[Outcome], period: u64) {
    assert_eq!(cycle.read_commands(), outcomes.len());
    for outcome in outcomes {
        let queued = cycle.pop_command().expect("a queued command");
        cycle.outcome(queued.command.id, *outcome, period);
    }
    publish(cycle, period);
}

/// What the cycle finds in the queue.
fn queued_commands(cycle: &mut CycleEnd) -> Vec<(TargetId, Value)> {
    cycle.read_commands();
    std::iter::from_fn(|| cycle.pop_command()).map(|queued| (queued.command.target, queued.command.value)).collect()
}

/// A front end over two outputs and their pair, with the pump held in the middle of the update
/// of period 1: a first client's command to the pair was half rejected there. The pump goes on
/// when the sender is told to.
async fn with_the_pump_at_work() -> (Clients, CycleEnd, Sender<()>) {
    let (port, mut cycle) = two_outputs();
    let (pair, is_at_work, let_go_on) = Pair::that_holds_the_pump();
    let clients = start(port, vec![Box::new(pair)], ClientLimits::default()).unwrap();
    in_time(clients.send(&[(PAIR, ON)])).await.unwrap();
    carry_out(&mut cycle, &[Outcome::Applied, Outcome::Rejected(Reason::ReadOnly)], 1);
    is_at_work.recv_timeout(Duration::from_secs(5)).expect("the pump reads the outcomes");
    (clients, cycle, let_go_on)
}

fn two_outputs() -> (Port, CycleEnd) {
    machine_of(OUTPUTS.map(|_| level("Output", true)).into())
}

#[tokio::test]
async fn a_call_sent_while_the_pump_was_at_work_on_an_update_is_answered() {
    let (clients, mut cycle, let_go_on) = with_the_pump_at_work().await;

    // Meanwhile a second call is sent, and the cycle reports what came of it.
    let queued = in_time(clients.send(&[(OUTPUTS[0], ON)])).await.unwrap();
    carry_out(&mut cycle, &[Outcome::Applied], 2);
    let_go_on.send(()).unwrap();

    let answer = in_time(queued.answer()).await.expect("the realtime part runs");
    assert_eq!((answer.outcome, answer.period), (Outcome::Applied, 2));
}

#[tokio::test]
async fn of_calls_in_the_queue_together_each_is_answered_with_what_came_of_its_own_commands() {
    let (port, mut cycle) = two_outputs();
    let clients = start(port, vec![Box::new(Pair::default())], ClientLimits::default()).unwrap();
    let applied = Outcome::Applied;
    let [refused, refused_too] = [Reason::ReadOnly, Reason::OutOfRange].map(Outcome::Rejected);
    let [first, second] = OUTPUTS;
    // The commands of each call, the outcomes of the machine's commands it becomes, and its answer:
    // the first rejection, if there is one, and the place in the call of the command that is for.
    let calls: [(&[(TargetId, Value)], &[Outcome], (Outcome, Option<usize>)); 6] = [
        (&[(first, ON)], &[refused], (refused, Some(0))),
        (&[(first, ON), (second, ON)], &[applied, applied], (applied, None)),
        (&[(first, ON), (second, ON), (first, OFF)], &[applied, refused, refused_too], (refused, Some(1))),
        (&[(PAIR, ON)], &[applied, applied], (applied, None)),
        (&[(PAIR, ON)], &[applied, refused_too], (refused_too, Some(0))),
        (&[(PAIR, Value::Integer(0))], &[], (applied, None)),
    ];
    let mut queued = Vec::new();
    for (commands, ..) in calls {
        queued.push(in_time(clients.send(commands)).await.unwrap());
    }
    // The cycle has the outcome of a command it rejects before that of an earlier one, which
    // waits for an exchange.
    let outcomes: Vec<Outcome> = calls.iter().flat_map(|(_, outcomes, _)| *outcomes).copied().collect();
    assert_eq!(cycle.read_commands(), outcomes.len());
    let ids: Vec<_> = outcomes.iter().map(|_| cycle.pop_command().expect("a queued command").command.id).collect();
    for (id, outcome) in ids.into_iter().zip(outcomes).rev() {
        cycle.outcome(id, outcome, 1);
    }
    publish(&mut cycle, 1);
    for (queued, (commands, _, expected)) in queued.into_iter().zip(calls) {
        let answer = in_time(queued.answer()).await.expect("the realtime part runs");
        assert_eq!((answer.outcome, answer.rejected_command), expected, "{commands:?}");
    }
}

#[tokio::test]
async fn an_abstraction_judges_a_command_by_the_latest_readings_and_what_it_refuses_is_not_queued() {
    let (port, mut cycle) = two_outputs();
    let clients = start(port, vec![Box::new(Pair::default())], ClientLimits::default()).unwrap();
    let mut followed = clients.follow(&[PAIR], Duration::ZERO);
    for (period, reads, other) in [(1, ON, OFF), (2, OFF, ON)] {
        cycle.state_mut().readings.fill(Reading { value: reads, fresh_at: Some(period) });
        publish(&mut cycle, period);
        while in_time(followed.next()).await.expect("the follow goes on").reading.value != reads {}
        let queued = in_time(clients.send(&[(PAIR, reads)])).await;
        assert_eq!(queued.map(drop), Err(NotQueued::Rejected { reason: READS_THAT_ALREADY, command: 0 }));
        in_time(clients.send(&[(PAIR, other)])).await.unwrap();
        assert_eq!(queued_commands(&mut cycle), OUTPUTS.map(|output| (output, other)));
    }
}

#[tokio::test]
async fn a_group_with_a_target_that_is_not_the_machines_is_not_queued_and_tells_its_place() {
    let (port, _cycle) = two_outputs();
    let clients = start(port, vec![Box::new(Pair::default())], ClientLimits::default()).unwrap();
    for not_the_machines in [PAIR, NOBODYS] {
        let queued = in_time(clients.send(&[(OUTPUTS[0], ON), (not_the_machines, ON)])).await;
        let refused = NotQueued::Rejected { reason: Reason::UnknownTarget, command: 1 };
        assert_eq!(queued.map(drop), Err(refused), "{not_the_machines}");
    }
}

/// What the call says when it is first asked, before any wait.
fn at_once<T>(call: Pin<&mut impl Future<Output = T>>) -> Poll<T> {
    call.poll(&mut Context::from_waker(Waker::noop()))
}

#[tokio::test]
async fn a_calls_commands_are_queued_together_at_once_or_when_there_is_room_and_never_where_the_queue_is_too_short() {
    let room_for_two = Capacities { commands: 2, ..Capacities::default() };
    let (port, mut cycle) = machine_with(room_for_two, OUTPUTS.map(|_| level("Output", true)).into());
    let clients = start(port, Vec::new(), ClientLimits::default().queue_wait(Duration::MAX / 4)).unwrap();
    let three = [(OUTPUTS[0], ON), (OUTPUTS[1], ON), (OUTPUTS[0], OFF)];
    let (one, two) = (&three[..1], &three[1..]);
    assert!(matches!(at_once(pin!(clients.send(one))), Poll::Ready(Ok(_))));
    let mut waits = pin!(clients.send(two));
    assert!(at_once(waits.as_mut()).is_pending());
    assert_eq!(queued_commands(&mut cycle), one);
    publish(&mut cycle, 1);
    in_time(waits).await.unwrap();
    assert_eq!(queued_commands(&mut cycle), two);
    assert!(matches!(at_once(pin!(clients.send(&three))), Poll::Ready(Err(NotQueued::QueueFull))));
}

#[tokio::test]
async fn a_command_that_waits_for_room_is_refused_when_the_realtime_part_ends() {
    let one_command = Capacities { commands: 1, ..Capacities::default() };
    let (port, cycle) = machine_with(one_command, vec![level("Output", true)]);
    let clients = start(port, Vec::new(), ClientLimits::default().queue_wait(Duration::MAX / 4)).unwrap();
    in_time(clients.send(&[(OUTPUTS[0], ON)])).await.unwrap();
    let waiting = tokio::spawn(async move { clients.send(&[(OUTPUTS[0], ON)]).await });
    tokio::task::yield_now().await;
    drop(cycle);
    let queued = in_time(waiting).await.unwrap();
    assert!(matches!(queued, Err(NotQueued::Ended)), "{queued:?}");
}

#[tokio::test]
async fn what_an_abstraction_sends_after_a_rejection_goes_before_a_command_that_waits_for_room() {
    let room_for_two = Capacities { commands: 2, ..Capacities::default() };
    let (port, mut cycle) = machine_with(room_for_two, OUTPUTS.map(|_| level("Output", true)).into());
    let (pair, is_at_work, let_go_on) = Pair::that_holds_the_pump();
    let clients = start(port, vec![Box::new(pair)], ClientLimits::default()).unwrap();
    in_time(clients.send(&[(PAIR, ON)])).await.unwrap();
    let waiting = [(OUTPUTS[1], ON)];
    let queued = tokio::spawn({
        let clients = clients.clone();
        async move { clients.send(&waiting).await }
    });
    tokio::task::yield_now().await;

    carry_out(&mut cycle, &[Outcome::Applied, Outcome::Rejected(Reason::ReadOnly)], 1);
    is_at_work.recv_timeout(Duration::from_secs(5)).expect("the pump reads the outcomes");
    // The queue has room now; the waiting command has every chance to get in.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let_go_on.send(()).unwrap();
    in_time(queued).await.unwrap().unwrap();
    let commands = queued_commands(&mut cycle);
    // The pair's own: to the output that took its command, and not to the one that refused it.
    assert_eq!(commands, [(OUTPUTS[0], OFF), waiting[0]]);

    // And once: nothing more by the time the pump is a period further.
    for period in [2, 3] {
        publish(&mut cycle, period);
        in_time(async {
            while clients.readings(&[]).0 < period {
                tokio::task::yield_now().await;
            }
        })
        .await;
    }
    assert_eq!(queued_commands(&mut cycle), []);
}

/// An abstraction whose code has a mistake that ends the thread that reads it.
struct Broken;

impl FrontTarget for Broken {
    fn info(&self, _: &Description) -> TargetInfo {
        level("Broken", false)
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, _: &[Reading]) -> Reading {
        panic!("a mistake in an abstraction");
    }
}

#[tokio::test]
async fn once_the_pump_ended_on_a_mistake_every_follow_ends_and_no_command_is_queued() {
    let (port, mut cycle) = two_outputs();
    let clients = start(port, vec![Box::new(Broken)], ClientLimits::default()).unwrap();
    let mut followed = clients.follow(&[clients.description().target("Broken").unwrap()], Duration::ZERO);
    publish(&mut cycle, 1);
    assert_eq!(in_time(followed.next()).await, None);
    let queued = in_time(clients.send(&[(OUTPUTS[0], ON)])).await;
    assert!(matches!(queued, Err(NotQueued::Ended)), "{queued:?}");
}
