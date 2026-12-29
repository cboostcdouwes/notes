//! What the pump makes of the port's events, on a port this test feeds by hand: it can give
//! what today's cycle never sends.

use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{Client, ClientLimits, Clients, Message, NotGiven, StartError, start};
use ethercat_port::{
    BusState, Capacities, CycleEnd, Description, Origin, Outcome, Port, Reading, Reason, State, TargetId,
    TargetInfo, TargetKind, Value,
};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);
const INPUT: TargetId = 0;

fn level(name: &str, kind: TargetKind) -> TargetInfo {
    TargetInfo {
        name: name.into(),
        kind,
        origin: Origin::Wired,
        device: None,
        features: vec![],
        limits: vec![],
        unit: None,
        fault_codes: &[],
        part_of: None,
    }
}

/// A machine of these levels, each reading off.
fn machine_of(targets: Vec<TargetInfo>) -> (Port, CycleEnd) {
    machine_first_read_at(Some(0), targets)
}

/// The same, with the period its levels were read in before the first one.
fn machine_first_read_at(fresh_at: Option<u64>, targets: Vec<TargetInfo>) -> (Port, CycleEnd) {
    let readings = vec![Reading { value: OFF, fresh_at }; targets.len()];
    let description = Description {
        machine: "fed by hand".into(),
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
        bus: BusState::default(),
        readings: readings.into(),
    };
    let (port, cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
    (port, cycle)
}

/// A machine of one digital input that reads off.
fn one_input() -> (Port, CycleEnd) {
    one_input_first_read_at(Some(0))
}

fn one_input_first_read_at(fresh_at: Option<u64>) -> (Port, CycleEnd) {
    machine_first_read_at(fresh_at, vec![level("Input", TargetKind::DigitalIn)])
}

fn publish(cycle: &mut CycleEnd, period: u64) {
    cycle.state_mut().period = period;
    cycle.publish();
}

#[tokio::test]
async fn several_changes_of_one_target_in_one_period_are_each_told_in_order() {
    let (port, mut cycle) = one_input();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let mut client = clients.client();
    client.follow(INPUT, Duration::ZERO);
    publish(&mut cycle, 1);
    client.next().await.expect("the present reading");

    // A pulse that starts and ends within period 2: the state shows the input off, as before.
    cycle.changed(INPUT, ON, 2);
    cycle.changed(INPUT, OFF, 2);
    publish(&mut cycle, 2);

    let mut told = Vec::new();
    for _ in 0..2 {
        match client.next().await.expect("the client is connected") {
            Message::Reading { target: INPUT, reading, period } => told.push((reading.value, period)),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(told, [(ON, 2), (OFF, 2)]);
}

/// Follows the input and takes the present reading, which comes with period 1.
async fn following_the_input(port: Port, cycle: &mut CycleEnd) -> Client {
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let mut client = clients.client();
    client.follow(INPUT, Duration::ZERO);
    publish(cycle, 1);
    client.next().await.expect("the present reading");
    client
}

#[tokio::test]
async fn a_follower_is_told_when_a_value_becomes_known_though_the_value_stays_the_same() {
    let (port, mut cycle) = one_input_first_read_at(None);
    let client = following_the_input(port, &mut cycle).await;
    cycle.state_mut().readings[0] = Reading { value: OFF, fresh_at: Some(2) };
    publish(&mut cycle, 2);
    match next(client, 1)[..] {
        [Message::Reading { reading, .. }] => assert_eq!((reading.value, reading.fresh_at), (OFF, Some(2))),
        ref other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_change_that_is_told_late_is_as_fresh_as_the_period_it_came_in() {
    let (port, mut cycle) = one_input();
    let client = following_the_input(port, &mut cycle).await;
    cycle.changed(INPUT, ON, 2);
    cycle.changed(INPUT, OFF, 5);
    cycle.state_mut().readings[0] = Reading { value: OFF, fresh_at: Some(5) };
    publish(&mut cycle, 5);
    let fresh: Vec<Option<u64>> = next(client, 2)
        .into_iter()
        .map(|message| match message {
            Message::Reading { reading, .. } => reading.fresh_at,
            other => panic!("{other:?}"),
        })
        .collect();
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
    let second = clients.client();
    second.follow(OUTPUTS[0], Duration::ZERO);
    let_go_on.send(()).unwrap();
    let told: Vec<(Value, u64)> = next(second, 3)
        .into_iter()
        .map(|message| match message {
            Message::Reading { reading, period, .. } => (reading.value, period),
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(told.windows(2).all(|pair| pair[0].1 < pair[1].1), "{told:?}");
}

#[tokio::test]
async fn a_command_that_finds_no_room_is_not_given_also_when_the_cycle_publishes_nothing() {
    let wait = Duration::from_millis(100);
    let (port, _cycle) = one_input();
    let clients = start(port, Vec::new(), ClientLimits::default().queue_wait(wait)).unwrap();
    let (tell, told) = channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let client = clients.client();
        loop {
            if let Err(why) = runtime.block_on(client.command(INPUT, ON)) {
                let _ = tell.send(why);
                return;
            }
        }
    });
    assert_eq!(told.recv_timeout(50 * wait), Ok(NotGiven::QueueFull));
}

#[test]
fn an_abstraction_with_the_name_of_another_target_is_reported_at_the_start() {
    let (port, _cycle) = machine_of(vec![level("Pair", TargetKind::DigitalOut), level("Other", TargetKind::DigitalOut)]);
    let pair = Pair { at_work: Mutex::new(channel().0), go_on: Mutex::new(channel().1) };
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
}

impl FrontTarget for Pair {
    fn info(&self, _machine: &Description) -> TargetInfo {
        level("Pair", TargetKind::DigitalOut)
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
        Vec::new()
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
    let pair = Pair { at_work: Mutex::new(at_work), go_on: Mutex::new(go_on) };
    let clients = start(port, vec![Box::new(pair)], ClientLimits::default()).unwrap();
    clients.client().command(PAIR, ON).await.unwrap();
    take(&mut cycle, &[Outcome::Applied, Outcome::Rejected(Reason::ReadOnly)], 1);
    is_at_work.recv_timeout(Duration::from_secs(5)).expect("the pump reads the outcomes");
    (clients, cycle, let_go_on)
}

fn two_outputs() -> (Port, CycleEnd) {
    machine_of(OUTPUTS.map(|_| level("Output", TargetKind::DigitalOut)).into())
}

/// The client's next messages, as many as asked for, or a panic when one does not come.
fn next(mut client: Client, messages: usize) -> Vec<Message> {
    let (tell, told) = channel();
    std::thread::spawn(move || {
        for _ in 0..messages {
            let _ = tell.send(client.next_blocking());
        }
    });
    let one = || told.recv_timeout(Duration::from_secs(5)).expect("a message comes").expect("connected");
    (0..messages).map(|_| one()).collect()
}

#[tokio::test]
async fn an_outcome_reaches_a_client_that_connected_while_the_pump_was_at_work_on_an_update() {
    let (clients, mut cycle, let_go_on) = with_the_pump_at_work(two_outputs).await;

    // Meanwhile a second client connects and commands, and the cycle answers it.
    let second = clients.client();
    let given = second.command(OUTPUTS[0], ON).await.unwrap();
    take(&mut cycle, &[Outcome::Applied], 2);
    let_go_on.send(()).unwrap();

    match next(second, 1)[..] {
        [Message::Outcome { id, outcome, .. }] => assert_eq!((id, outcome), (given, Outcome::Applied)),
        ref other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_follower_of_every_change_is_told_a_pulse_that_came_after_it_asked_while_the_pump_was_at_work() {
    let (clients, mut cycle, let_go_on) = with_the_pump_at_work(two_outputs).await;

    // Meanwhile a second client asks for every change, and the target pulses within period 2.
    let second = clients.client();
    second.follow(OUTPUTS[0], Duration::ZERO);
    cycle.changed(OUTPUTS[0], ON, 2);
    cycle.changed(OUTPUTS[0], OFF, 2);
    publish(&mut cycle, 2);
    let_go_on.send(()).unwrap();

    let told: Vec<Value> = next(second, 3)
        .into_iter()
        .map(|message| match message {
            Message::Reading { reading, .. } => reading.value,
            other => panic!("{other:?}"),
        })
        .collect();
    // The present reading, then the pulse.
    assert_eq!(told, [OFF, ON, OFF]);
}
