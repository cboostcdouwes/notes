//! What the pump makes of the port's events, on a port this test feeds by hand: it can give
//! what today's cycle never sends.

mod common;

use common::{answer, in_time, next, next_ones, pump_is_at};
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{ClientLimits, Clients, FollowedReadings, NotGiven, StartError, start};
use ethercat_port::{
    Capacities, CycleEnd, Description, Origin, Outcome, Port, Reading, Reason, State, TargetId,
    TargetInfo, TargetKind, Value,
};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);
const INPUT: TargetId = 0;

fn level(name: &str, writable: bool) -> TargetInfo {
    TargetInfo { writable, origin: Origin::Wired, ..TargetInfo::new(name, TargetKind::Digital) }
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
    let initial = State {
        period: 0,
        at: Instant::now(),
        control_loss: None,
        readings: readings.into(),
    };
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

#[tokio::test]
async fn several_changes_of_one_target_in_one_period_are_each_told_in_order() {
    let (port, mut cycle) = one_input();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let mut followed = clients.follow(&[INPUT], Duration::ZERO);
    publish(&mut cycle, 1);
    next(&mut followed).await;

    // A pulse that starts and ends within period 2: the state shows the input off, as before.
    cycle.changed(INPUT, ON, 2);
    cycle.changed(INPUT, OFF, 2);
    publish(&mut cycle, 2);

    let told = next_ones(&mut followed, 2).await;
    let told: Vec<_> = told.iter().map(|told| (told.target, told.reading.value, told.period)).collect();
    assert_eq!(told, [(INPUT, ON, 2), (INPUT, OFF, 2)]);
}

/// Follows the input and takes the present reading, which comes with period 1.
async fn following_the_input(port: Port, cycle: &mut CycleEnd) -> FollowedReadings {
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let mut followed = clients.follow(&[INPUT], Duration::ZERO);
    publish(cycle, 1);
    next(&mut followed).await;
    followed
}

#[tokio::test]
async fn a_follower_is_told_when_a_value_becomes_known_though_the_value_stays_the_same() {
    let (port, mut cycle) = one_input_first_read_at(None);
    let mut followed = following_the_input(port, &mut cycle).await;
    cycle.state_mut().readings[0] = Reading { value: OFF, fresh_at: Some(2) };
    publish(&mut cycle, 2);
    assert_eq!(next(&mut followed).await.reading, Reading { value: OFF, fresh_at: Some(2) });
}

#[tokio::test]
async fn a_change_that_is_told_late_is_as_fresh_as_the_period_it_came_in() {
    let (port, mut cycle) = one_input();
    let mut followed = following_the_input(port, &mut cycle).await;
    cycle.changed(INPUT, ON, 2);
    cycle.changed(INPUT, OFF, 5);
    cycle.state_mut().readings[0] = Reading { value: OFF, fresh_at: Some(5) };
    publish(&mut cycle, 5);
    let fresh: Vec<_> = next_ones(&mut followed, 2).await.iter().map(|told| told.reading.fresh_at).collect();
    assert_eq!(fresh, [Some(2), Some(5)]);
}

#[tokio::test]
async fn a_new_follower_is_told_no_value_older_than_the_present_one() {
    let (clients, mut cycle, let_go_on) = with_the_pump_at_work(two_outputs).await;
    // The target goes on and off again before the client asks for it, in periods the pump has
    // not looked at yet.
    cycle.changed(OUTPUTS[0], ON, 2);
    cycle.changed(OUTPUTS[0], OFF, 3);
    publish(&mut cycle, 3);
    let mut second = clients.follow(&[OUTPUTS[0]], Duration::ZERO);
    let_go_on.send(()).unwrap();
    let told = next_ones(&mut second, 3).await;
    assert!(told.windows(2).all(|pair| pair[0].period < pair[1].period), "{told:?}");
}

#[tokio::test]
async fn a_follow_from_the_first_published_state_is_told_no_change_that_led_to_it() {
    let (port, mut cycle) = one_input();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let mut followed = clients.follow(&[INPUT], Duration::ZERO);
    cycle.changed(INPUT, ON, 1);
    cycle.changed(INPUT, OFF, 2);
    publish(&mut cycle, 2);
    let first = next(&mut followed).await;
    cycle.changed(INPUT, ON, 3);
    cycle.state_mut().readings[0].value = ON;
    publish(&mut cycle, 3);
    let told = [first, next(&mut followed).await].map(|told| (told.reading.value, told.period));
    assert_eq!(told, [(OFF, 2), (ON, 3)]);
}

/// How long a command waits for room in the tests of that wait.
const QUEUE_WAIT: Duration = Duration::from_millis(100);

/// Fills the queue, which nothing empties, and gives how long the first command that finds no
/// room is waited with before it is refused as such.
async fn waits_for_room(port: Port) -> Duration {
    let clients = start(port, Vec::new(), ClientLimits::default().queue_wait(QUEUE_WAIT)).unwrap();
    loop {
        let began = Instant::now();
        let given = tokio::time::timeout(50 * QUEUE_WAIT, clients.give(&[(INPUT, ON)])).await;
        match given.expect("it is refused in time") {
            Ok(_) => {}
            Err(NotGiven::QueueFull) => return began.elapsed(),
            Err(other) => panic!("{other}"),
        }
    }
}

#[tokio::test]
async fn a_command_that_finds_no_room_is_not_given_also_when_the_cycle_publishes_nothing() {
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
    assert!(matches!(started, Err(StartError::NameTaken(_))));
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

/// The cycle's part by hand: takes every queued command and reports these outcomes for them, in
/// the order they were queued, with the state of `period`.
fn take(cycle: &mut CycleEnd, outcomes: &[Outcome], period: u64) {
    assert_eq!(cycle.take_commands(), outcomes.len());
    for outcome in outcomes {
        let taken = cycle.pop_command().expect("a taken command");
        cycle.outcome(taken.command.id, *outcome, period);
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
    in_time(clients.give(&[(PAIR, ON)])).await.unwrap();
    take(&mut cycle, &[Outcome::Applied, Outcome::Rejected(Reason::ReadOnly)], 1);
    is_at_work.recv_timeout(Duration::from_secs(5)).expect("the pump reads the outcomes");
    (clients, cycle, let_go_on)
}

fn two_outputs() -> (Port, CycleEnd) {
    machine_of(OUTPUTS.map(|_| level("Output", true)).into())
}

#[tokio::test]
async fn a_call_given_while_the_pump_was_at_work_on_an_update_is_answered() {
    let (clients, mut cycle, let_go_on) = with_the_pump_at_work(two_outputs).await;

    // Meanwhile a second call is given, and the cycle reports what came of it.
    let given = in_time(clients.give(&[(OUTPUTS[0], ON)])).await.unwrap();
    take(&mut cycle, &[Outcome::Applied], 2);
    let_go_on.send(()).unwrap();

    let answer = in_time(given.answer()).await.expect("the realtime part runs");
    assert_eq!((answer.outcome, answer.period), (Outcome::Applied, 2));
}

#[tokio::test]
async fn a_follower_of_every_change_is_told_a_pulse_that_came_after_it_asked_while_the_pump_was_at_work() {
    let (clients, mut cycle, let_go_on) = with_the_pump_at_work(two_outputs).await;

    // Meanwhile a second client asks for every change, and the target pulses within period 2.
    let mut second = clients.follow(&[OUTPUTS[0]], Duration::ZERO);
    cycle.changed(OUTPUTS[0], ON, 2);
    cycle.changed(OUTPUTS[0], OFF, 2);
    publish(&mut cycle, 2);
    let_go_on.send(()).unwrap();

    let told: Vec<_> = next_ones(&mut second, 3).await.iter().map(|told| told.reading.value).collect();
    // The present reading, then the pulse.
    assert_eq!(told, [OFF, ON, OFF]);
}

#[tokio::test]
async fn of_calls_in_the_queue_together_each_is_answered_with_the_outcomes_of_its_own_commands() {
    let (port, mut cycle) = two_outputs();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let [first, second] = OUTPUTS;
    let mut given = Vec::new();
    for call in [&[(first, ON)][..], &[(first, OFF), (second, ON)], &[(second, OFF)]] {
        given.push(in_time(clients.give(call)).await.unwrap());
    }
    let refused = |reason| Outcome::Rejected(reason);
    let (of_the_first, of_the_third) = (refused(Reason::ReadOnly), refused(Reason::OutOfRange));
    let applied = Outcome::Applied;
    // The cycle has the outcome of a command it rejects before that of an earlier one, which
    // waits for an exchange.
    let outcomes = [of_the_first, applied, applied, of_the_third];
    assert_eq!(cycle.take_commands(), outcomes.len());
    let ids = outcomes.map(|_| cycle.pop_command().expect("a taken command").command.id);
    for (id, outcome) in ids.into_iter().zip(outcomes).rev() {
        cycle.outcome(id, outcome, 1);
    }
    publish(&mut cycle, 1);
    let mut answers = Vec::new();
    for given in given {
        let answer = in_time(given.answer()).await.unwrap();
        answers.push((answer.outcome, answer.rejected_command));
    }
    assert_eq!(answers, [(of_the_first, Some(0)), (applied, None), (of_the_third, Some(0))]);
}

#[tokio::test]
async fn a_call_whose_outcome_is_not_known_when_the_realtime_part_ends_has_no_answer() {
    let (port, cycle) = two_outputs();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let given = in_time(clients.give(&[(OUTPUTS[0], ON)])).await.unwrap();
    drop(cycle);
    assert_eq!(in_time(given.answer()).await, None);
}

#[tokio::test]
async fn a_command_that_waits_for_room_is_refused_when_the_realtime_part_ends() {
    let one_command = Capacities { commands: 1, ..Capacities::default() };
    let (port, cycle) = machine_with(one_command, Some(0), vec![level("Output", true)]);
    let clients = start(port, Vec::new(), ClientLimits::default().queue_wait(Duration::MAX / 4)).unwrap();
    in_time(clients.give(&[(OUTPUTS[0], ON)])).await.unwrap();
    let waiting = tokio::spawn(async move { clients.give(&[(OUTPUTS[0], ON)]).await });
    tokio::task::yield_now().await;
    drop(cycle);
    let given = in_time(waiting).await.unwrap();
    assert!(matches!(given, Err(NotGiven::Ended)), "{given:?}");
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
    in_time(clients.give(&[(PAIR, ON)])).await.unwrap();
    let waiting = [(OUTPUTS[1], ON)];
    let given = tokio::spawn({
        let clients = clients.clone();
        async move { clients.give(&waiting).await }
    });
    tokio::task::yield_now().await;

    take(&mut cycle, &[Outcome::Applied, Outcome::Rejected(Reason::ReadOnly)], 1);
    is_at_work.recv_timeout(Duration::from_secs(5)).expect("the pump reads the outcomes");
    // The queue has room now; the waiting command has every chance to take it.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let_go_on.send(()).unwrap();
    in_time(given).await.unwrap().unwrap();
    cycle.take_commands();
    let taken: Vec<_> = std::iter::from_fn(|| cycle.pop_command()).map(|taken| taken.command).collect();
    let taken: Vec<_> = taken.iter().map(|command| (command.target, command.value)).collect();
    assert_eq!(taken, [sent_after, waiting.into()].concat());
}

#[tokio::test]
async fn a_group_with_an_abstraction_among_its_targets_is_not_given_and_tells_its_place() {
    let (port, _cycle) = two_outputs();
    let pair = Pair { at_work: Mutex::new(channel().0), go_on: Mutex::new(channel().1), sent_after: vec![] };
    let clients = start(port, vec![Box::new(pair)], ClientLimits::default()).unwrap();
    let given = in_time(clients.give(&[(OUTPUTS[0], ON), (PAIR, ON)])).await;
    let refused = NotGiven::Rejected { reason: Reason::UnknownTarget, command: 1 };
    assert_eq!(given.map(drop), Err(refused));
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

#[tokio::test]
async fn a_follow_that_is_dropped_ends() {
    let (port, mut cycle) = two_outputs();
    let followed_level = AsItIs::default();
    let read = followed_level.read.clone();
    let clients = start(port, vec![Box::new(followed_level)], ClientLimits::default()).unwrap();
    let mut followed = clients.follow(&[AS_IT_IS], Duration::ZERO);
    publish(&mut cycle, 1);
    next(&mut followed).await;
    drop(followed);
    let read_before = read.load(Ordering::Relaxed);
    // The pump is done with period 2 when it comes to period 3.
    for period in [2, 3] {
        publish(&mut cycle, period);
        pump_is_at(&clients, period);
    }
    assert_eq!(read.load(Ordering::Relaxed), read_before);
}

#[tokio::test]
async fn targets_followed_together_are_each_told_once_in_the_descriptions_order_also_one_named_twice() {
    let (port, mut cycle) = two_outputs();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let [first, second] = OUTPUTS;
    let mut followed = clients.follow(&[second, first, second], Duration::ZERO);
    publish(&mut cycle, 1);
    // The present reading of each as it was asked for.
    let present: Vec<_> = next_ones(&mut followed, 3).await.iter().map(|told| told.target).collect();
    assert_eq!(present, [second, first, second]);
    for (period, value) in [(2, ON), (3, OFF)] {
        cycle.state_mut().readings.fill(Reading { value, fresh_at: Some(period) });
        publish(&mut cycle, period);
        pump_is_at(&clients, period);
    }
    let told: Vec<_> = next_ones(&mut followed, 4).await.iter().map(|told| (told.target, told.period)).collect();
    assert_eq!(told, [(first, 2), (second, 2), (first, 3), (second, 3)]);
}
