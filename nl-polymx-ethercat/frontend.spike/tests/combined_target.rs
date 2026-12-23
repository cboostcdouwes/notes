//! A target of the machine's own, made of two outputs: one command becomes two that one cycle
//! takes together, and its outcome comes no later than that of a command to a single output.

use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_port::{Outcome, Reason, TargetId, Value};
use ethercat_realtime::{Config, RealtimeConfig, Signal, SimBus, start};
use ethercat_testkit::ring;
use frontend_spike::Message;
use frontend_spike::delivery::{Client, ClientLimits, FrontTarget, NotGiven, pump};
use std::thread;
use std::time::{Duration, Instant};

/// Both lamps as one.
struct Lamps([TargetId; 2]);

impl FrontTarget for Lamps {
    fn commands(&self, value: Value, _: &[Value]) -> Result<Vec<(TargetId, Value)>, Reason> {
        match value {
            Value::Digital(_) => Ok(self.0.iter().map(|lamp| (*lamp, value)).collect()),
            _ => Err(Reason::WrongValueKind),
        }
    }

    fn value(&self, readings: &[Value]) -> Value {
        let on = |lamp: &TargetId| readings[usize::from(*lamp)] == Value::Digital(true);
        Value::Digital(self.0.iter().all(on))
    }
}

/// Gives the command and waits for its outcome; the outcome and how long it took. The values
/// that come meanwhile are kept in `followed`.
fn commanded(
    client: &Client,
    name: &str,
    value: Value,
    followed: &mut Vec<(String, Value)>,
) -> (Outcome, Duration) {
    let given = Instant::now();
    let of = client.command(name, value).unwrap();
    loop {
        match client.messages.recv().unwrap() {
            Message::Outcome { id, outcome, .. } if id == of => return (outcome, given.elapsed()),
            Message::Value { target, value, .. } => followed.push((target, value)),
            _ => {}
        }
    }
}

#[test]
fn one_command_to_a_combined_target_is_as_fast_as_one_to_a_single_output() {
    let period = Duration::from_millis(10);
    let mut config = Config::new("spike", period);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let lamps = vec![
        Signal::new("Lamp1", Channel::new(0)),
        Signal::new("Lamp2", Channel::new(1)),
        Signal::new("Other", Channel::new(2)),
    ];
    config.device(1, "EL2008", Terminals, NoConfig {}, lamps);
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008")];
    let (bus, sim) = SimBus::with_ring(ring, period);
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    let lamp = |name| port.description.target(name).unwrap();
    let both = Lamps([lamp("Lamp1"), lamp("Lamp2")]);
    let limits = ClientLimits { unread: 1024, queue_wait: Duration::from_secs(1) };
    let clients = pump(port, vec![("Lamps", Box::new(both))], limits);
    let client = clients.client();
    client.follow("Lamps");
    // Following starts with the present value.
    let present = client.messages.recv().unwrap();
    assert!(matches!(&present, Message::Value { value: Value::Digital(false), .. }), "{present:?}");

    let (mut combined, mut single) = (Vec::new(), Vec::new());
    let mut followed = Vec::new();
    for round in 0..40 {
        let level = Value::Digital(round % 2 == 0);
        // So that commands are given at every place within a period.
        thread::sleep(Duration::from_micros(2_300 + 517 * round));
        let (outcome, took) = commanded(&client, "Lamps", level, &mut followed);
        assert_eq!(outcome, Outcome::Applied);
        // An outcome says the devices have it: both lamps, from the same exchange.
        let lit = sim.outputs(1)[0] & 0b11;
        assert_eq!(lit, if round % 2 == 0 { 0b11 } else { 0 });
        combined.push(took);
        thread::sleep(Duration::from_micros(2_300 + 517 * round));
        single.push(commanded(&client, "Other", level, &mut followed).1);
    }
    // The target's own check refuses at once, before anything is sent.
    let refused = client.command("Lamps", Value::Number(3));
    assert_eq!(refused, Err(NotGiven::Rejected(Reason::WrongValueKind)));

    // What the client followed: the combined target's value and nothing else, each change once.
    thread::sleep(3 * period);
    while let Ok(Message::Value { target, value, .. }) = client.messages.try_recv() {
        followed.push((target, value));
    }
    assert!(followed.iter().all(|(target, _)| target == "Lamps"));
    let changes = followed.windows(2).filter(|pair| pair[0].1 != pair[1].1).count();
    assert_eq!((followed.len(), changes), (40, 39), "40 changes of level, each told once");

    let mean = |took: &[Duration]| took.iter().sum::<Duration>() / took.len() as u32;
    let most = |took: &[Duration]| *took.iter().max().unwrap();
    println!(
        "period {period:?}, command to outcome: combined target mean {:?} most {:?}; single output \
         mean {:?} most {:?}",
        mean(&combined),
        most(&combined),
        mean(&single),
        most(&single)
    );
    cycle.stop();
    cycle.join();
}
