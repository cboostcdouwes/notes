//! Delivery rules of the spike: a full command queue, a client that stops reading, readings at
//! an interval, the end of a follow.

use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_port::{Outcome, Value};
use ethercat_realtime::{Config, RealtimeConfig, Signal, SimBus, start};
use ethercat_testkit::ring;
use frontend_spike::Message;
use frontend_spike::delivery::{Client, ClientLimits, Clients, NotGiven, pump};
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(10);
/// The most commands one period takes in these tests.
const PER_PERIOD: usize = 2;

fn started(limits: ClientLimits) -> (Clients, ethercat_realtime::CycleThread) {
    let mut config = Config::new("spike", PERIOD);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let lamps = (0..4).map(|bit| Signal::new(&format!("Lamp{bit}"), Channel::new(bit))).collect();
    config.device(1, "EL2008", Terminals, NoConfig {}, lamps);
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008")];
    let (bus, _sim) = SimBus::with_ring(ring, PERIOD);
    let realtime = RealtimeConfig { max_commands_per_period: PER_PERIOD, ..RealtimeConfig::default() };
    let (port, cycle) = start(config, bus, realtime).unwrap();
    (pump(port, vec![], limits), cycle)
}

fn outcomes(client: &Client, count: usize) -> Vec<(u64, Outcome)> {
    let mut seen = Vec::new();
    while seen.len() < count {
        if let Message::Outcome { id, outcome, .. } = client.messages.recv().unwrap() {
            seen.push((id, outcome));
        }
    }
    seen
}

#[test]
fn commands_given_to_a_full_queue_wait_and_are_carried_out_in_the_order_given() {
    let limits = ClientLimits { unread: 1024, queue_wait: Duration::from_secs(1) };
    let (clients, cycle) = started(limits);
    let client = clients.client();
    let began = Instant::now();
    let given: Vec<u64> = (0..10)
        .map(|round| client.command("Lamp0", Value::Digital(round % 2 == 0)).unwrap())
        .collect();
    let waited = began.elapsed();
    let carried_out: Vec<u64> = outcomes(&client, 10).into_iter().map(|(id, _)| id).collect();
    assert_eq!(carried_out, given);
    // Ten commands, two per period: the caller waited for about four periods of room.
    assert!(waited >= 3 * PERIOD, "giving them took {waited:?}");
    println!("ten commands into a queue of {PER_PERIOD}: the caller waited {waited:?}");
    cycle.stop();
    cycle.join();
}

#[test]
fn a_command_that_finds_no_room_in_time_is_not_given() {
    let limits = ClientLimits { unread: 1024, queue_wait: Duration::ZERO };
    let (clients, cycle) = started(limits);
    let client = clients.client();
    let given: Vec<_> = (0..5).map(|_| client.command("Lamp0", Value::Digital(true))).collect();
    assert_eq!(given.iter().filter(|given| given.is_ok()).count(), PER_PERIOD);
    assert!(given[PER_PERIOD..].iter().all(|given| *given == Err(NotGiven::QueueFull)));
    assert_eq!(outcomes(&client, PER_PERIOD).len(), PER_PERIOD);
    cycle.stop();
    cycle.join();
}

#[test]
fn a_client_that_stops_reading_is_disconnected_and_another_is_not_touched() {
    let limits = ClientLimits { unread: 4, queue_wait: Duration::from_secs(1) };
    let (clients, cycle) = started(limits);
    let (reads, stops_reading) = (clients.client(), clients.client());
    reads.follow("Lamp1");
    stops_reading.follow("Lamp1");
    let mut told = 0;
    for round in 0..20 {
        let id = reads.command("Lamp1", Value::Digital(round % 2 == 0)).unwrap();
        loop {
            match reads.messages.recv().unwrap() {
                Message::Outcome { id: of, .. } if of == id => break,
                Message::Value { .. } => told += 1,
                _ => {}
            }
        }
    }
    assert!(told >= 20, "the client that reads was told {told} values");
    // What was in its mail is still there; then the mail ends.
    let left = stops_reading.messages.iter().count();
    assert_eq!(left, 4);
    cycle.stop();
    cycle.join();
}

#[test]
fn readings_at_an_interval_come_every_so_many_periods_and_a_follow_can_be_ended() {
    let limits = ClientLimits { unread: 1024, queue_wait: Duration::from_secs(1) };
    let (clients, cycle) = started(limits);
    let client = clients.client();
    client.every("Lamp2", 5);
    let periods: Vec<u64> = (0..4)
        .map(|_| match client.messages.recv().unwrap() {
            Message::Value { period, .. } => period,
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(periods.windows(2).all(|pair| pair[1] - pair[0] == 5), "{periods:?}");

    let follower = clients.client();
    follower.follow("Lamp3");
    assert!(matches!(follower.messages.recv().unwrap(), Message::Value { .. }));
    follower.unfollow("Lamp3");
    let id = follower.command("Lamp3", Value::Digital(true)).unwrap();
    // The outcome still comes; the change of the lamp does not.
    let after: Vec<Message> = follower.messages.recv_timeout(Duration::from_secs(1)).into_iter().collect();
    assert!(matches!(&after[..], [Message::Outcome { id: of, .. }] if *of == id), "{after:?}");
    assert!(follower.messages.recv_timeout(5 * PERIOD).is_err());
    cycle.stop();
    cycle.join();
}
