//! What the pump makes of the port's events, on a port this test feeds by hand: it can give
//! what today's cycle never sends.

mod common;

use common::{answer, in_time};
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{ClientLimits, Clients, NotQueued, StartError, start};
use ethercat_port::{
    Capacities, CycleEnd, Description, Origin, Outcome, Port, Reading, Reason, State, TargetId, TargetInfo, TargetKind,
    Value,
};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ON: Value = Value::Boolean(true);
const OFF: Value = Value::Boolean(false);
const INPUT: TargetId = 0;

fn level(name: &str, writable: bool) -> TargetInfo {
    TargetInfo { writable, origin: Origin::Wired, ..TargetInfo::new(name, TargetKind::Boolean) }
}

/// A machine of these levels, each reading off.
fn machine_of(targets: Vec<TargetInfo>) -> (Port, CycleEnd) {
    machine_first_read_at(Some(0), targets)
}

/// The same, with the period its levels were read in before the first one.
fn machine_first_read_at(fresh_at: Option<u64>, targets: Vec<TargetInfo>) -> (Port, CycleEnd) {
    machine_with(Capacities::default(), fresh_at, targets)
}

fn machine_with(capacities: Capacities, fresh_at: Option<u64>, targets: Vec<TargetInfo>) -> (Port, CycleEnd) {
    let readings = vec![Reading { value: OFF, fresh_at }; targets.len()];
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
    one_input_first_read_at(Some(0))
}

fn one_input_first_read_at(fresh_at: Option<u64>) -> (Port, CycleEnd) {
    machine_first_read_at(fresh_at, vec![level("Input", false)])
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

#[tokio::test]
async fn a_command_that_finds_no_room_is_not_queued_also_when_the_cycle_publishes_nothing() {
    let (port, _cycle) = one_input();
    let waited = waits_for_room(port).await;
    assert!(waited >= QUEUE_WAIT, "refused after {waited:?}");
}

#[tokio::test]
async fn the_time_a_command_waits_for_room_does_not_start_again_with_each_period() {
    let (port, mut cycle) = one_input();
    let (stop, stopped) = channel::<()>();
    let publishing = std::thread::spawn(move || {
        let mut period = 0;
        while stopped.recv_timeout(QUEUE_WAIT / 20) == Err(RecvTimeoutError::Timeout) {
            period += 1;
            publish(&mut cycle, period);
        }
    });
    let waited = waits_for_room(port).await;
    drop(stop);
    publishing.join().unwrap();
    assert!(waited >= QUEUE_WAIT, "refused after {waited:?}");
}

#[test]
fn an_abstraction_with_the_name_of_another_target_is_reported_at_the_start() {
    let (port, _cycle) = machine_of(vec![level("Pair", true), level("Other", true)]);
    let pair = Pair { at_work: Mutex::new(channel().0), go_on: Mutex::new(channel().1), sent_after: vec![] };
    let started = start(port, vec![Box::new(pair)], ClientLimits::default());
    assert!(matches!(started, Err(StartError::NameInUse(_))));
}

const OUTPUTS: [TargetId; 2] = [0, 1];
/// The front end's own target, after the machine's two.
const PAIR: TargetId = 2;

/// Two outputs switched as one. After a rejection of one of them it tells the test that the
/// pump is at work on the update that brought the outcomes, and holds the pump there until the
/// test lets it go on.
struct Pair {
    at_work: Mutex<Sender<()>>,
    go_on: Mutex<Receiver<()>>,
    /// What it sends then.
    sent_after: Vec<(TargetId, Value)>,
}

impl FrontTarget for Pair {
    fn info(&self, _machine: &Description) -> TargetInfo {
        level("Pair", true)
    }

    fn commands(
        &self,
        value: Value,
        _readings: &[Reading],
        _machine: &Description,
    ) -> Result<Vec<(TargetId, Value)>, Reason> {
        Ok(OUTPUTS.map(|output| (output, value)).into())
    }

    fn after_a_rejection(&self, _value: Value, _parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        self.at_work.lock().unwrap().send(()).unwrap();
        self.go_on.lock().unwrap().recv().unwrap();
        self.sent_after.clone()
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

/// A front end over two outputs and their pair, with the pump held in the middle of the update
/// of period 1: a first client's command to the pair was half rejected there. The pump goes on
/// when the sender is told to.
async fn with_the_pump_at_work(cycle_of: fn() -> (Port, CycleEnd)) -> (Clients, CycleEnd, Sender<()>) {
    let (port, mut cycle) = cycle_of();
    let (at_work, is_at_work) = channel();
    let (let_go_on, go_on) = channel();
    let pair = Pair { at_work: Mutex::new(at_work), go_on: Mutex::new(go_on), sent_after: vec![] };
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
    let (clients, mut cycle, let_go_on) = with_the_pump_at_work(two_outputs).await;

    // Meanwhile a second call is sent, and the cycle reports what came of it.
    let queued = in_time(clients.send(&[(OUTPUTS[0], ON)])).await.unwrap();
    carry_out(&mut cycle, &[Outcome::Applied], 2);
    let_go_on.send(()).unwrap();

    let answer = in_time(queued.answer()).await.expect("the realtime part runs");
    assert_eq!((answer.outcome, answer.period), (Outcome::Applied, 2));
}

#[tokio::test]
async fn of_calls_in_the_queue_together_each_is_answered_with_the_outcomes_of_its_own_commands() {
    let (port, mut cycle) = two_outputs();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let [first, second] = OUTPUTS;
    let mut queued = Vec::new();
    for call in [&[(first, ON)][..], &[(first, OFF), (second, ON)], &[(second, OFF)]] {
        queued.push(in_time(clients.send(call)).await.unwrap());
    }
    let refused = |reason| Outcome::Rejected(reason);
    let (of_the_first, of_the_third) = (refused(Reason::ReadOnly), refused(Reason::OutOfRange));
    let applied = Outcome::Applied;
    // The cycle has the outcome of a command it rejects before that of an earlier one, which
    // waits for an exchange.
    let outcomes = [of_the_first, applied, applied, of_the_third];
    assert_eq!(cycle.read_commands(), outcomes.len());
    let ids = outcomes.map(|_| cycle.pop_command().expect("a queued command").command.id);
    for (id, outcome) in ids.into_iter().zip(outcomes).rev() {
        cycle.outcome(id, outcome, 1);
    }
    publish(&mut cycle, 1);
    let mut answers = Vec::new();
    for queued in queued {
        let answer = in_time(queued.answer()).await.unwrap();
        answers.push((answer.outcome, answer.rejected_command));
    }
    assert_eq!(answers, [(of_the_first, Some(0)), (applied, None), (of_the_third, Some(0))]);
}

#[tokio::test]
async fn a_call_whose_outcome_is_not_known_when_the_realtime_part_ends_has_no_answer() {
    let (port, cycle) = two_outputs();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let queued = in_time(clients.send(&[(OUTPUTS[0], ON)])).await.unwrap();
    drop(cycle);
    assert_eq!(in_time(queued.answer()).await, None);
}

#[tokio::test]
async fn a_command_that_waits_for_room_is_refused_when_the_realtime_part_ends() {
    let one_command = Capacities { commands: 1, ..Capacities::default() };
    let (port, cycle) = machine_with(one_command, Some(0), vec![level("Output", true)]);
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
    let (port, mut cycle) = machine_with(room_for_two, Some(0), OUTPUTS.map(|_| level("Output", true)).into());
    let (at_work, is_at_work) = channel();
    let (let_go_on, go_on) = channel();
    let sent_after = vec![(OUTPUTS[0], OFF)];
    let pair = Pair { at_work: Mutex::new(at_work), go_on: Mutex::new(go_on), sent_after: sent_after.clone() };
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
    cycle.read_commands();
    let commands: Vec<_> = std::iter::from_fn(|| cycle.pop_command()).map(|queued| queued.command).collect();
    let commands: Vec<_> = commands.iter().map(|command| (command.target, command.value)).collect();
    assert_eq!(commands, [sent_after, waiting.into()].concat());
}

#[tokio::test]
async fn a_group_with_an_abstraction_among_its_targets_is_not_queued_and_tells_its_place() {
    let (port, _cycle) = two_outputs();
    let pair = Pair { at_work: Mutex::new(channel().0), go_on: Mutex::new(channel().1), sent_after: vec![] };
    let clients = start(port, vec![Box::new(pair)], ClientLimits::default()).unwrap();
    let queued = in_time(clients.send(&[(OUTPUTS[0], ON), (PAIR, ON)])).await;
    let refused = NotQueued::Rejected { reason: Reason::UnknownTarget, command: 1 };
    assert_eq!(queued.map(drop), Err(refused));
}

/// A level clients command that has nothing to do for it, and counts how often it is read.
#[derive(Default)]
struct AsItIs {
    read: Arc<AtomicU32>,
}

impl FrontTarget for AsItIs {
    fn info(&self, _: &Description) -> TargetInfo {
        level("AsItIs", true)
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Ok(Vec::new())
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        self.read.fetch_add(1, Ordering::Relaxed);
        readings[usize::from(OUTPUTS[0])]
    }
}

/// The place of [`AsItIs`] after the machine's two outputs.
const AS_IT_IS: TargetId = 2;

#[tokio::test]
async fn a_command_that_becomes_no_commands_is_applied() {
    let (port, _cycle) = two_outputs();
    let clients = start(port, vec![Box::new(AsItIs::default())], ClientLimits::default()).unwrap();
    let answer = answer(&clients, &[(AS_IT_IS, ON)]).await;
    assert_eq!((answer.outcome, answer.rejected_command), (Outcome::Applied, None));
}
