//! What the front end gives a client, on the real cycle thread with a simulated ring.

mod common;

use common::{answer, in_time, next, pump_reads, rest};
use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{ClientLimits, Clients, NotGiven, Told, start};
use ethercat_port::{Outcome, Reason, TargetId, Value};
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, Signal, SimBus, SimHandle};
use ethercat_testkit::{ring, wait_until_in_control};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(5);
const ON: Value = Value::Boolean(true);
const OFF: Value = Value::Boolean(false);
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

async fn applied(clients: &Clients, lamp: TargetId, level: Value) {
    assert_eq!(answer(clients, &[(lamp, level)]).await.outcome, Outcome::Applied);
}

fn levels(told: &[Told]) -> Vec<Value> {
    told.iter().map(|told| told.reading.value).collect()
}

/// A value no lamp takes: a lamp is switched, not set to a number.
const NO_LEVEL: Value = Value::Integer(3);

fn stop(cycle: CycleThread) {
    cycle.stop();
    cycle.join();
}

#[tokio::test]
async fn each_call_is_answered_with_what_came_of_its_own_commands() {
    let (clients, cycle, _sim) = machine();
    let rejected = in_time(clients.give(&[(lamp(&clients, 0), NO_LEVEL)])).await.unwrap();
    let applied = in_time(clients.give(&[(lamp(&clients, 1), ON)])).await.unwrap();
    assert_eq!(in_time(applied.answer()).await.unwrap().outcome, Outcome::Applied);
    let rejected = in_time(rejected.answer()).await.unwrap().outcome;
    assert_eq!(rejected, Outcome::Rejected(Reason::WrongValueKind));
    stop(cycle);
}

#[tokio::test]
async fn following_starts_with_the_present_reading_and_tells_each_change_once() {
    let (clients, cycle, _sim) = machine();
    let lamp = lamp(&clients, 0);
    let mut followed = clients.follow(&[lamp], EVERY_CHANGE);
    let present = next(&mut followed).await;
    assert_eq!((present.target, present.reading.value), (lamp, OFF));
    for level in [ON, OFF, ON] {
        applied(&clients, lamp, level).await;
    }
    // At its end the cycle switches the lamps off.
    stop(cycle);
    assert_eq!(levels(&rest(&mut followed).await), [ON, OFF, ON, OFF]);
}

#[tokio::test]
async fn readings_asked_for_together_are_of_one_published_state_with_its_period() {
    let (clients, cycle, _sim) = machine();
    let lit = lamp(&clients, 1);
    let applied_in = answer(&clients, &[(lit, ON)]).await.period;
    let nobodys = clients.description().targets.len() as TargetId;
    let (period, readings) = clients.readings(&[lit, lamp(&clients, 0), nobodys]);
    let values: Vec<_> = readings.iter().map(|reading| reading.map(|reading| reading.value)).collect();
    assert_eq!(values, [Some(ON), Some(OFF), None]);
    assert!(period >= applied_in, "{period} before {applied_in}");
    stop(cycle);
}

#[tokio::test]
async fn a_client_is_told_nothing_it_did_not_ask_for() {
    let (clients, cycle, _sim) = machine();
    let mut followed = clients.follow(&[lamp(&clients, 0)], EVERY_CHANGE);
    for number in [1, 2, 0] {
        applied(&clients, lamp(&clients, number), ON).await;
    }
    // At its end the cycle switches the lamps off.
    stop(cycle);
    let told: Vec<_> = rest(&mut followed).await.iter().map(|told| (told.target, told.reading.value)).collect();
    assert_eq!(told, [OFF, ON, OFF].map(|level| (lamp(&clients, 0), level)));
}

#[tokio::test]
async fn with_a_time_between_readings_a_follower_gets_the_latest_value_when_the_time_is_over() {
    let (clients, cycle, _sim) = machine();
    let lamp = lamp(&clients, 2);
    let apart = 40;
    let mut followed = clients.follow(&[lamp], apart * PERIOD);
    // The present reading first, so that the commands below come after it.
    let first = next(&mut followed).await;
    // On, off, on, well within the time: only the last level is told, when the time is over.
    for level in [ON, OFF, ON] {
        applied(&clients, lamp, level).await;
    }
    let second = next(&mut followed).await;
    assert_eq!(levels(&[first, second]), [OFF, ON]);
    assert!(second.period - first.period >= u64::from(apart), "{first:?}, then {second:?}");
    // A value that stands is not told again.
    pump_reads(&clients, 2 * u64::from(apart));
    // At its end the cycle switches the lamps off.
    stop(cycle);
    assert_eq!(levels(&rest(&mut followed).await), [OFF]);
}

#[tokio::test]
async fn commands_given_together_reach_the_ring_in_one_exchange() {
    let (clients, cycle, sim) = machine();
    sim.record();
    let together = [(lamp(&clients, 0), ON), (lamp(&clients, 3), ON)];
    assert_eq!(answer(&clients, &together).await.outcome, Outcome::Applied);
    let images: Vec<u8> = sim.recorded().iter().map(|exchange| exchange[usize::from(OUTPUTS)][0]).collect();
    assert!(images.iter().all(|image| [0, 0b1001].contains(image)), "{images:?}");
    stop(cycle);
}

#[tokio::test]
async fn commands_given_to_a_full_queue_wait_for_room_and_keep_their_order() {
    let (clients, cycle, _sim) = started(ClientLimits::default(), 2);
    let lamp = lamp(&clients, 0);
    let began = Instant::now();
    let mut given = Vec::new();
    for round in 0..10 {
        given.push(in_time(clients.give(&[(lamp, Value::Boolean(round % 2 == 1))])).await.unwrap());
    }
    let waited = began.elapsed();
    let mut answers = Vec::new();
    for given in given {
        answers.push(in_time(given.answer()).await.unwrap());
    }
    assert!(answers.iter().all(|answer| answer.outcome == Outcome::Applied), "{answers:?}");
    assert!(answers.is_sorted_by_key(|answer| answer.period), "{answers:?}");
    // The last one given is the last one carried out.
    assert_eq!(clients.readings(&[lamp]).1[0].unwrap().value, ON);
    // Ten commands, two per period: the caller waited for about four periods of room.
    assert!(waited >= 3 * PERIOD, "giving them took {waited:?}");
    stop(cycle);
}

#[tokio::test]
async fn a_command_that_finds_no_room_in_time_is_not_given() {
    let no_waiting = ClientLimits::default().queue_wait(Duration::ZERO);
    let (clients, cycle, _sim) = started(no_waiting, 2);
    let mut given = Vec::new();
    for _ in 0..5 {
        given.push(in_time(clients.give(&[(lamp(&clients, 0), ON)])).await.map(drop));
    }
    assert!(given[..2].iter().all(Result::is_ok), "{given:?}");
    assert!(given[2..].iter().all(|given| *given == Err(NotGiven::QueueFull)), "{given:?}");
    stop(cycle);
}

#[tokio::test]
async fn more_commands_together_than_the_queue_holds_are_refused_at_once() {
    let (clients, cycle, _sim) = started(ClientLimits::default(), 2);
    let too_many = [(lamp(&clients, 0), ON), (lamp(&clients, 1), ON), (lamp(&clients, 2), ON)];
    // At once: the answer is there when the call is first asked for it, before any wait.
    let call = std::pin::pin!(clients.give(&too_many));
    let answered = call.poll(&mut Context::from_waker(Waker::noop()));
    assert!(matches!(answered, Poll::Ready(Err(NotGiven::QueueFull))), "{answered:?}");
    stop(cycle);
}

#[tokio::test]
async fn a_follow_that_is_not_read_ends_as_fallen_behind_and_no_other_is_touched() {
    let unread = 4;
    let (clients, cycle, _sim) = started(ClientLimits::default().unread(unread), 64);
    let lamp = lamp(&clients, 1);
    let mut read = clients.follow(&[lamp], EVERY_CHANGE);
    let mut unread_follow = clients.follow(&[lamp], EVERY_CHANGE);
    next(&mut read).await;
    for round in 0..20 {
        let level = Value::Boolean(round % 2 == 0);
        applied(&clients, lamp, level).await;
        assert_eq!(next(&mut read).await.reading.value, level);
    }
    // What was in its mail is still there; then its readings end.
    assert_eq!(rest(&mut unread_follow).await.len(), unread);
    assert!(unread_follow.fell_behind());
    assert!(!read.fell_behind());
    stop(cycle);
}

#[tokio::test]
async fn a_client_that_leaves_cancels_no_command_it_gave() {
    let (clients, cycle, sim) = machine();
    drop(in_time(clients.give(&[(lamp(&clients, 2), ON)])).await.unwrap());
    let lit = || sim.outputs(OUTPUTS)[0] & 0b100 != 0;
    let until = Instant::now() + Duration::from_secs(2);
    while !lit() && Instant::now() < until {
        std::thread::sleep(PERIOD);
    }
    assert!(lit());
    stop(cycle);
}

#[tokio::test]
async fn the_end_of_the_realtime_part_ends_every_follow_and_no_command_is_given_after_it() {
    let (clients, cycle, _sim) = machine();
    let mut followed = clients.follow(&[lamp(&clients, 0)], EVERY_CHANGE);
    next(&mut followed).await;
    stop(cycle);
    assert_eq!(in_time(followed.next()).await, None);
    assert!(!followed.fell_behind());
    in_time(clients.ended()).await;
    let given = in_time(clients.give(&[(lamp(&clients, 0), ON)])).await;
    assert!(matches!(given, Err(NotGiven::Ended)), "{given:?}");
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
async fn a_group_with_a_target_that_is_not_the_machines_is_not_given_and_tells_its_place() {
    let (clients, cycle, _sim) = machine();
    let nobodys = clients.description().targets.len() as TargetId;
    let given = in_time(clients.give(&[(lamp(&clients, 0), ON), (nobodys, ON)])).await;
    let refused = NotGiven::Rejected { reason: Reason::UnknownTarget, command: 1 };
    assert_eq!(given.map(drop), Err(refused));
    stop(cycle);
}
