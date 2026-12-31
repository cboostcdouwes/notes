//! What the front end gives a client, on the real cycle thread with a simulated ring.

mod common;

use common::{answer, in_time, next};
use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{ClientLimits, Clients, NotQueued, start};
use ethercat_port::{Outcome, Reason, TargetId, Value};
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, Signal, SimBus, SimHandle};
use ethercat_testkit::{ring, wait_until_in_control};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(5);
const ON: Value = Value::Boolean(true);
const OUTPUTS: u16 = 1;
const EVERY_CHANGE: Duration = Duration::ZERO;

/// A machine of four lamps, with a command queue of `per_period`.
fn started(limits: ClientLimits, per_period: usize) -> (Clients, CycleThread, SimHandle) {
    let mut config = Config::new("lamps", PERIOD);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let lamps = (0..4).map(|bit| Signal::new(&format!("Lamp{bit}"), Channel::new(bit))).collect();
    config.device(OUTPUTS, "EL2008", Terminals, NoConfig {}, lamps);
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008")];
    let (bus, sim) = SimBus::with_ring(ring, PERIOD);
    let realtime = RealtimeConfig { max_commands_per_period: per_period, ..RealtimeConfig::default() };
    let (port, cycle) = ethercat_realtime::start(config, bus, realtime).unwrap();
    wait_until_in_control(&sim);
    (start(port, Vec::new(), limits).unwrap(), cycle, sim)
}

fn machine() -> (Clients, CycleThread, SimHandle) {
    started(ClientLimits::default(), 64)
}

fn lamp(clients: &Clients, number: usize) -> TargetId {
    clients.description().target(&format!("Lamp{number}")).unwrap()
}

/// A value no lamp accepts: a lamp is switched, not set to a number.
const NO_LEVEL: Value = Value::Integer(3);

fn stop(cycle: CycleThread) {
    cycle.stop();
    cycle.join();
}

#[tokio::test]
async fn each_call_is_answered_with_what_came_of_its_own_commands() {
    let (clients, cycle, _sim) = machine();
    let rejected = in_time(clients.send(&[(lamp(&clients, 0), NO_LEVEL)])).await.unwrap();
    let applied = in_time(clients.send(&[(lamp(&clients, 1), ON)])).await.unwrap();
    assert_eq!(in_time(applied.answer()).await.unwrap().outcome, Outcome::Applied);
    let rejected = in_time(rejected.answer()).await.unwrap().outcome;
    assert_eq!(rejected, Outcome::Rejected(Reason::WrongValueKind));
    stop(cycle);
}

#[tokio::test]
async fn commands_sent_together_reach_the_ring_in_one_exchange() {
    let (clients, cycle, sim) = machine();
    sim.record();
    let together = [(lamp(&clients, 0), ON), (lamp(&clients, 3), ON)];
    assert_eq!(answer(&clients, &together).await.outcome, Outcome::Applied);
    let images: Vec<u8> = sim.recorded().iter().map(|exchange| exchange[usize::from(OUTPUTS)][0]).collect();
    assert!(images.iter().all(|image| [0, 0b1001].contains(image)), "{images:?}");
    stop(cycle);
}

#[tokio::test]
async fn commands_sent_to_a_full_queue_wait_for_room_and_keep_their_order() {
    let (clients, cycle, _sim) = started(ClientLimits::default(), 2);
    let lamp = lamp(&clients, 0);
    let began = Instant::now();
    let mut queued = Vec::new();
    for round in 0..10 {
        queued.push(in_time(clients.send(&[(lamp, Value::Boolean(round % 2 == 1))])).await.unwrap());
    }
    let waited = began.elapsed();
    let mut answers = Vec::new();
    for queued in queued {
        answers.push(in_time(queued.answer()).await.unwrap());
    }
    assert!(answers.iter().all(|answer| answer.outcome == Outcome::Applied), "{answers:?}");
    assert!(answers.is_sorted_by_key(|answer| answer.period), "{answers:?}");
    // The last one sent is the last one carried out.
    assert_eq!(clients.readings(&[lamp]).1[0].unwrap().value, ON);
    // Ten commands, two per period: the caller waited for about four periods of room.
    assert!(waited >= 3 * PERIOD, "sending them took {waited:?}");
    stop(cycle);
}

#[tokio::test]
async fn a_command_that_finds_no_room_in_time_is_not_queued() {
    let no_waiting = ClientLimits::default().queue_wait(Duration::ZERO);
    let (clients, cycle, _sim) = started(no_waiting, 2);
    let mut queued = Vec::new();
    for _ in 0..5 {
        queued.push(in_time(clients.send(&[(lamp(&clients, 0), ON)])).await.map(drop));
    }
    assert!(queued[..2].iter().all(Result::is_ok), "{queued:?}");
    assert!(queued[2..].iter().all(|call| *call == Err(NotQueued::QueueFull)), "{queued:?}");
    stop(cycle);
}

#[tokio::test]
async fn more_commands_together_than_the_queue_holds_are_refused_at_once() {
    let (clients, cycle, _sim) = started(ClientLimits::default(), 2);
    let too_many = [(lamp(&clients, 0), ON), (lamp(&clients, 1), ON), (lamp(&clients, 2), ON)];
    // At once: the answer is there when the call is first asked for it, before any wait.
    let call = std::pin::pin!(clients.send(&too_many));
    let answered = call.poll(&mut Context::from_waker(Waker::noop()));
    assert!(matches!(answered, Poll::Ready(Err(NotQueued::QueueFull))), "{answered:?}");
    stop(cycle);
}

#[tokio::test]
async fn a_client_that_leaves_cancels_no_command_it_gave() {
    let (clients, cycle, sim) = machine();
    drop(in_time(clients.send(&[(lamp(&clients, 2), ON)])).await.unwrap());
    let lit = || sim.outputs(OUTPUTS)[0] & 0b100 != 0;
    let until = Instant::now() + Duration::from_secs(2);
    while !lit() && Instant::now() < until {
        std::thread::sleep(PERIOD);
    }
    assert!(lit());
    stop(cycle);
}

#[tokio::test]
async fn the_end_of_the_realtime_part_ends_every_follow_and_no_command_is_queued_after_it() {
    let (clients, cycle, _sim) = machine();
    let mut followed = clients.follow(&[lamp(&clients, 0)], EVERY_CHANGE);
    next(&mut followed).await;
    stop(cycle);
    assert_eq!(in_time(followed.next()).await, None);
    assert!(!followed.fell_behind());
    in_time(clients.ended()).await;
    let queued = in_time(clients.send(&[(lamp(&clients, 0), ON)])).await;
    assert!(matches!(queued, Err(NotQueued::Ended)), "{queued:?}");
}

#[tokio::test]
async fn a_rejected_group_tells_the_place_of_the_command_that_was_rejected() {
    let (clients, cycle, _sim) = machine();
    let group = [(lamp(&clients, 0), ON), (lamp(&clients, 1), NO_LEVEL), (lamp(&clients, 2), ON)];
    let answer = answer(&clients, &group).await;
    assert_eq!(answer.outcome, Outcome::Rejected(Reason::WrongValueKind));
    assert_eq!(answer.rejected_command, Some(1));
    stop(cycle);
}

#[tokio::test]
async fn a_command_rejected_alone_is_at_place_0_and_what_was_applied_names_no_command() {
    let (clients, cycle, _sim) = machine();
    let rejected = answer(&clients, &[(lamp(&clients, 3), NO_LEVEL)]).await;
    assert_eq!(rejected.outcome, Outcome::Rejected(Reason::WrongValueKind));
    assert_eq!(rejected.rejected_command, Some(0));
    let applied = answer(&clients, &[(lamp(&clients, 0), ON), (lamp(&clients, 1), ON)]).await;
    assert_eq!((applied.outcome, applied.rejected_command), (Outcome::Applied, None));
    stop(cycle);
}

#[tokio::test]
async fn a_group_with_a_target_that_is_not_the_machines_is_not_queued_and_tells_its_place() {
    let (clients, cycle, _sim) = machine();
    let nobodys = clients.description().targets.len() as TargetId;
    let queued = in_time(clients.send(&[(lamp(&clients, 0), ON), (nobodys, ON)])).await;
    let refused = NotQueued::Rejected { reason: Reason::UnknownTarget, command: 1 };
    assert_eq!(queued.map(drop), Err(refused));
    stop(cycle);
}
