//! What the pump gives a client, on the real cycle thread with a simulated ring.

mod common;

use common::pump_reads;
use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{Client, ClientLimits, Clients, Message, NotGiven, start};
use ethercat_port::{CommandId, Outcome, Reason, TargetId, Value};
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, Signal, SimBus, SimHandle};
use ethercat_testkit::{ring, wait_until_in_control};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(5);
const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);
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

/// The outcome of this command; the readings that come before it are returned too.
async fn outcome(client: &mut Client, of: CommandId) -> (Outcome, Vec<(TargetId, Value)>) {
    let mut readings = Vec::new();
    loop {
        match client.next().await.expect("the client is connected") {
            Message::Outcome { id, outcome, .. } if id == of => return (outcome, readings),
            Message::Reading { target, reading, .. } => readings.push((target, reading.value)),
            other => panic!("{other:?}"),
        }
    }
}

/// What came of a call: its outcome and, of a rejection, the place of the command it is for.
async fn came_of(client: &mut Client, of: CommandId) -> (Outcome, Option<usize>) {
    loop {
        if let Message::Outcome { id, outcome, rejected_command, .. } = client.next().await.expect("connected")
            && id == of
        {
            return (outcome, rejected_command);
        }
    }
}

/// A value no lamp takes: a lamp is switched, not set to a number.
const NO_LEVEL: Value = Value::Number(3);

fn stop(cycle: CycleThread) {
    cycle.stop();
    cycle.join();
}

#[tokio::test]
async fn each_client_gets_the_outcome_of_its_own_command_and_of_no_other() {
    let (clients, cycle, _sim) = machine();
    let (mut one, mut other) = (clients.client(), clients.client());
    let of_one = one.command(lamp(&clients, 0), ON).await.unwrap();
    let of_other = other.command(lamp(&clients, 1), ON).await.unwrap();
    assert_eq!(outcome(&mut one, of_one).await.0, Outcome::Applied);
    assert_eq!(outcome(&mut other, of_other).await.0, Outcome::Applied);
    stop(cycle);
    // Nothing else was in either's mail.
    assert_eq!((one.next().await, other.next().await), (None, None));
}

#[tokio::test]
async fn following_starts_with_the_present_reading_and_tells_each_change_once() {
    let (clients, cycle, _sim) = machine();
    let mut client = clients.client();
    let followed = lamp(&clients, 0);
    client.follow(followed, EVERY_CHANGE);
    let present = client.next().await.unwrap();
    assert!(matches!(present, Message::Reading { target, reading, .. }
        if target == followed && reading.value == OFF));
    let mut told = Vec::new();
    for level in [ON, OFF, ON] {
        let id = client.command(followed, level).await.unwrap();
        told.extend(outcome(&mut client, id).await.1);
    }
    assert_eq!(told, [(followed, ON), (followed, OFF), (followed, ON)]);
    stop(cycle);
}

#[tokio::test]
async fn readings_asked_for_together_are_of_one_published_state_with_its_period() {
    let (clients, cycle, _sim) = machine();
    let mut client = clients.client();
    let lit = lamp(&clients, 1);
    let id = client.command(lit, ON).await.unwrap();
    let applied_in = loop {
        if let Some(Message::Outcome { id: of, period, .. }) = client.next().await
            && of == id
        {
            break period;
        }
    };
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
    let (mut watches, mut acts) = (clients.client(), clients.client());
    watches.follow(lamp(&clients, 0), EVERY_CHANGE);
    for number in [1, 2, 0] {
        let id = acts.command(lamp(&clients, number), ON).await.unwrap();
        outcome(&mut acts, id).await;
    }
    // At its end the cycle switches the lamps off.
    stop(cycle);
    let mut told = Vec::new();
    while let Some(Message::Reading { target, reading, .. }) = watches.next().await {
        told.push((target, reading.value));
    }
    assert_eq!(told, [OFF, ON, OFF].map(|level| (lamp(&clients, 0), level)));
}

#[tokio::test]
async fn after_the_end_of_a_follow_the_outcome_still_comes_and_the_change_does_not() {
    let (clients, cycle, _sim) = machine();
    let mut client = clients.client();
    let followed = lamp(&clients, 3);
    client.follow(followed, EVERY_CHANGE);
    client.next().await.unwrap();
    client.unfollow(followed);
    let id = client.command(followed, ON).await.unwrap();
    assert_eq!(outcome(&mut client, id).await, (Outcome::Applied, vec![]));
    stop(cycle);
    assert_eq!(client.next().await, None);
}

#[tokio::test]
async fn with_a_time_between_readings_a_follower_gets_the_latest_value_when_the_time_is_over() {
    let (clients, cycle, _sim) = machine();
    let (mut watches, mut acts) = (clients.client(), clients.client());
    let followed = lamp(&clients, 2);
    let apart = 40;
    watches.follow(followed, apart * PERIOD);
    // The present reading first, so that the commands below come after it.
    let mut told = Vec::new();
    while told.len() < 1 {
        if let Some(Message::Reading { reading, period, .. }) = watches.next().await {
            told.push((reading.value, period));
        }
    }
    // On, off, on, well within the time: only the last level is told, when the time is over.
    for level in [ON, OFF, ON] {
        let id = acts.command(followed, level).await.unwrap();
        outcome(&mut acts, id).await;
    }
    while told.len() < 2 {
        if let Some(Message::Reading { reading, period, .. }) = watches.next().await {
            told.push((reading.value, period));
        }
    }
    assert_eq!((told[0].0, told[1].0), (OFF, ON));
    assert!(told[1].1 - told[0].1 >= apart as u64, "{told:?}");
    // A value that stands is not told again.
    pump_reads(&clients, 2 * u64::from(apart));
    // At its end the cycle switches the lamps off.
    stop(cycle);
    let last = watches.next().await;
    assert!(matches!(last, Some(Message::Reading { reading, .. }) if reading.value == OFF), "{last:?}");
    assert_eq!(watches.next().await, None);
}

#[tokio::test]
async fn commands_given_together_reach_the_ring_in_one_exchange() {
    let (clients, cycle, sim) = machine();
    let mut client = clients.client();
    sim.record();
    let together = [(lamp(&clients, 0), ON), (lamp(&clients, 3), ON)];
    let id = client.command_all(&together).await.unwrap();
    assert_eq!(outcome(&mut client, id).await.0, Outcome::Applied);
    let images: Vec<u8> = sim.recorded().iter().map(|exchange| exchange[usize::from(OUTPUTS)][0]).collect();
    assert!(images.iter().all(|image| [0, 0b1001].contains(image)), "{images:?}");
    stop(cycle);
}

#[tokio::test]
async fn commands_given_to_a_full_queue_wait_for_room_and_keep_their_order() {
    let (clients, cycle, _sim) = started(ClientLimits::default(), 2);
    let mut client = clients.client();
    let began = Instant::now();
    let mut given = Vec::new();
    for round in 0..10 {
        given.push(client.command(lamp(&clients, 0), Value::Digital(round % 2 == 0)).await.unwrap());
    }
    let waited = began.elapsed();
    let mut carried_out = Vec::new();
    while carried_out.len() < given.len() {
        if let Some(Message::Outcome { id, outcome, .. }) = client.next().await {
            assert_eq!(outcome, Outcome::Applied);
            carried_out.push(id);
        }
    }
    assert_eq!(carried_out, given);
    // Ten commands, two per period: the caller waited for about four periods of room.
    assert!(waited >= 3 * PERIOD, "giving them took {waited:?}");
    stop(cycle);
}

#[tokio::test]
async fn a_command_that_finds_no_room_in_time_is_not_given() {
    let no_waiting = ClientLimits::default().queue_wait(Duration::ZERO);
    let (clients, cycle, _sim) = started(no_waiting, 2);
    let client = clients.client();
    let mut given = Vec::new();
    for _ in 0..5 {
        given.push(client.command(lamp(&clients, 0), ON).await);
    }
    assert!(given[..2].iter().all(Result::is_ok), "{given:?}");
    assert!(given[2..].iter().all(|given| *given == Err(NotGiven::QueueFull)), "{given:?}");
    stop(cycle);
}

#[tokio::test]
async fn more_commands_together_than_the_queue_holds_are_refused_at_once() {
    let (clients, cycle, _sim) = started(ClientLimits::default(), 2);
    let client = clients.client();
    let too_many = [(lamp(&clients, 0), ON), (lamp(&clients, 1), ON), (lamp(&clients, 2), ON)];
    // At once: the answer is there when the call is first asked for it, before any wait.
    let call = std::pin::pin!(client.command_all(&too_many));
    let answered = call.poll(&mut Context::from_waker(Waker::noop()));
    assert_eq!(answered, Poll::Ready(Err(NotGiven::QueueFull)));
    stop(cycle);
}

#[tokio::test]
async fn a_client_that_stops_reading_is_disconnected_and_no_other_is_touched() {
    let unread = 4;
    let (clients, cycle, _sim) = started(ClientLimits::default().unread(unread), 64);
    let (mut reads, mut stops_reading) = (clients.client(), clients.client());
    let followed = lamp(&clients, 1);
    reads.follow(followed, EVERY_CHANGE);
    stops_reading.follow(followed, EVERY_CHANGE);
    let mut told = 0;
    for round in 0..20 {
        let id = reads.command(followed, Value::Digital(round % 2 == 0)).await.unwrap();
        told += outcome(&mut reads, id).await.1.len();
    }
    assert!(told >= 20, "the client that reads was told {told} readings");
    // What was in its mail is still there; then its messages end, and it can give no command.
    let mut left = 0;
    while stops_reading.next().await.is_some() {
        left += 1;
    }
    assert_eq!(left, unread);
    assert_eq!(stops_reading.command(followed, ON).await, Err(NotGiven::Disconnected));
    stop(cycle);
}

#[tokio::test]
async fn a_client_that_leaves_cancels_no_command_it_gave() {
    let (clients, cycle, sim) = machine();
    let client = clients.client();
    client.command(lamp(&clients, 2), ON).await.unwrap();
    drop(client);
    let lit = || sim.outputs(OUTPUTS)[0] & 0b100 != 0;
    let until = Instant::now() + Duration::from_secs(2);
    while !lit() && Instant::now() < until {
        std::thread::sleep(PERIOD);
    }
    assert!(lit());
    stop(cycle);
}

#[tokio::test]
async fn the_end_of_the_realtime_part_ends_every_clients_messages_and_commands() {
    let (clients, cycle, _sim) = machine();
    let mut client = clients.client();
    client.follow(lamp(&clients, 0), EVERY_CHANGE);
    client.next().await.unwrap();
    stop(cycle);
    assert_eq!(client.next().await, None);
    assert_eq!(client.command(lamp(&clients, 0), ON).await, Err(NotGiven::Ended));
}

#[tokio::test]
async fn a_rejected_group_tells_the_place_of_the_command_that_was_rejected() {
    let (clients, cycle, _sim) = machine();
    let mut client = clients.client();
    let group = [(lamp(&clients, 0), ON), (lamp(&clients, 1), NO_LEVEL), (lamp(&clients, 2), ON)];
    let id = client.command_all(&group).await.unwrap();
    assert_eq!(came_of(&mut client, id).await, (Outcome::Rejected(Reason::WrongValueKind), Some(1)));
    stop(cycle);
}

#[tokio::test]
async fn a_command_rejected_alone_is_at_place_0_and_what_was_applied_names_no_command() {
    let (clients, cycle, _sim) = machine();
    let mut client = clients.client();
    let rejected = client.command(lamp(&clients, 3), NO_LEVEL).await.unwrap();
    assert_eq!(came_of(&mut client, rejected).await, (Outcome::Rejected(Reason::WrongValueKind), Some(0)));
    let applied = client.command_all(&[(lamp(&clients, 0), ON), (lamp(&clients, 1), ON)]).await.unwrap();
    assert_eq!(came_of(&mut client, applied).await, (Outcome::Applied, None));
    stop(cycle);
}

#[tokio::test]
async fn a_group_with_a_target_that_is_not_the_machines_is_not_given_and_tells_its_place() {
    let (clients, cycle, _sim) = machine();
    let client = clients.client();
    let nobodys = clients.description().targets.len() as TargetId;
    let given = client.command_all(&[(lamp(&clients, 0), ON), (nobodys, ON)]).await;
    assert_eq!(given, Err(NotGiven::Rejected { reason: Reason::UnknownTarget, command: 1 }));
    stop(cycle);
}
