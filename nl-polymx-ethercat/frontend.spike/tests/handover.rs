//! A hand-over of four steps, each "command an output, wait for its input", on the real cycle
//! thread with a simulated ring whose inputs follow its outputs at once. Run as a behaviour on
//! the pump thread, started by a client through one target, and run by a client step by step.

use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_port::Value;
use ethercat_realtime::{Config, RealtimeConfig, Signal, SimBus, start};
use ethercat_testkit::ring;
use frontend_spike::{Behaviour, Client, Io, Message, pump};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

const STEPS: [(&str, &str); 4] =
    [("Down", "AtDown"), ("Vacuum", "VacuumPresent"), ("Release", "Released"), ("Up", "AtUp")];
const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);

/// The hand-over as the machine's crate writes it. Periods from the first command's outcome to
/// the last input are shown as the target `TakePlate.periods`.
fn take_plate(io: Io) -> std::pin::Pin<Box<dyn Future<Output = ()>>> {
    Box::pin(async move {
        loop {
            io.until_front("TakePlate", ON).await;
            let mut began = None;
            for (output, input) in STEPS {
                io.set(io.target(output), ON).await;
                began.get_or_insert(io.period());
                io.until(io.target(input), ON).await;
            }
            let took = io.period() - began.unwrap();
            for (output, input) in STEPS {
                io.set(io.target(output), OFF).await;
                io.until(io.target(input), OFF).await;
            }
            io.set_front("TakePlate.periods", Value::Number(took as i32));
            io.set_front("TakePlate", OFF);
        }
    })
}

fn outcome_period(client: &Client, of: u64) -> u64 {
    loop {
        if let Message::Outcome { id, period, .. } = client.messages.recv().unwrap()
            && id == of
        {
            return period;
        }
    }
}

fn value_period(client: &Client, of: &str, wanted: Value) -> u64 {
    loop {
        if let Message::Value { target, value, period } = client.messages.recv().unwrap()
            && target == of
            && value == wanted
        {
            return period;
        }
    }
}

/// The same hand-over, every step given by a client. The same count of periods.
fn take_plate_from_a_client(client: &Client) -> u64 {
    let mut began = None;
    let mut ended = 0;
    for (output, input) in STEPS {
        let outcome = outcome_period(client, client.command(output, ON));
        began.get_or_insert(outcome);
        ended = value_period(client, input, ON);
    }
    for (output, input) in STEPS {
        outcome_period(client, client.command(output, OFF));
        value_period(client, input, OFF);
    }
    ended - began.unwrap()
}

/// Starts a hand-over through its target and waits for its end; the periods it reports.
fn started_through(client: &Client, name: &str) -> u64 {
    let reported = format!("{name}.periods");
    client.command(name, ON);
    value_period(client, name, ON);
    let (mut took, mut ended) = (0, false);
    while took == 0 || !ended {
        match client.messages.recv().unwrap() {
            Message::Value { target, value: Value::Number(periods), .. } if target == reported => {
                took = periods as u64
            }
            Message::Value { target, value, .. } if target == name && value == OFF => ended = true,
            _ => {}
        }
    }
    took
}

fn run(period: Duration, hand_overs: usize) -> [Vec<u64>; 3] {
    let mut config = Config::new("spike", period);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let signals = |pick: fn(&(&'static str, &'static str)) -> &'static str| -> Vec<Signal<Channel>> {
        let named = STEPS.iter().enumerate();
        named.map(|(bit, step)| Signal::new(pick(step), Channel::new(bit as u8))).collect()
    };
    config.device(1, "EL1008", Terminals, NoConfig {}, signals(|step| step.1));
    config.device(2, "EL2008", Terminals, NoConfig {}, signals(|step| step.0));
    // The same hand-over as a function block: a sequence in the cycle, started by a client
    // through a virtual signal. Counted from the period whose exchange carries its first output.
    let pairs = STEPS.map(|(output, input)| (config.output(output), config.input(input)));
    let begin = config.virtual_signal("TakePlateInCycle", false).client_writable();
    let periods = config.virtual_signal("TakePlateInCycle.periods", 0i32).read_only();
    config.sequence("TakePlateInCycle", async move |io| {
        loop {
            io.until(|io| io.read(begin)).await;
            // So that the count at the end is a change, also when it is the same as last time.
            io.set(periods, 0);
            let mut began = None;
            for (output, input) in pairs {
                io.set(output, true);
                began.get_or_insert(io.period() + 1);
                io.until(|io| io.read(input) == Some(true)).await;
            }
            let took = io.period() - began.unwrap();
            for (output, input) in pairs {
                io.set(output, false);
                io.until(|io| io.read(input) == Some(false)).await;
            }
            io.set(periods, took as i32);
            io.set(begin, false);
        }
    });
    let ring = ring![
        SimTerminal::new("EK1100"),
        SimTerminal::new("EL1008"),
        SimTerminal::new("EL2008"),
    ];
    let (bus, sim) = SimBus::with_ring(ring, period);
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();

    // The machine: every input follows its output at once.
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let machine = thread::spawn(move || {
        while !stopped.load(Ordering::Relaxed) {
            let outputs = sim.outputs(2)[0];
            sim.with_device::<SimTerminal, _>(1, |terminal| {
                for bit in 0..STEPS.len() as u8 {
                    terminal.set_input(bit, outputs & (1 << bit) != 0);
                }
            });
            thread::sleep(Duration::from_micros(100));
        }
    });

    let front = vec![("TakePlate", OFF), ("TakePlate.periods", Value::Number(0))];
    let behaviours: Vec<Behaviour> = vec![Box::new(take_plate)];
    let clients = pump(port, front, behaviours);
    let client = clients.client();
    for (_, input) in STEPS {
        client.follow(input);
    }
    client.follow("TakePlate");
    client.follow("TakePlate.periods");

    client.follow("TakePlateInCycle");
    client.follow("TakePlateInCycle.periods");
    let mut took: [Vec<u64>; 3] = Default::default();
    for _ in 0..hand_overs {
        took[0].push(started_through(&client, "TakePlateInCycle"));
        took[1].push(started_through(&client, "TakePlate"));
        took[2].push(take_plate_from_a_client(&client));
    }
    stop.store(true, Ordering::Relaxed);
    machine.join().unwrap();
    cycle.stop();
    cycle.join();
    took
}

#[test]
fn a_hand_over_as_a_behaviour_and_from_a_client() {
    for (period, hand_overs) in [(Duration::from_millis(10), 10), (Duration::from_millis(1), 200)] {
        let [in_cycle, behaviour, client] = run(period, hand_overs);
        let spread = |took: &[u64]| (*took.iter().min().unwrap(), *took.iter().max().unwrap());
        println!(
            "period {period:?}, {hand_overs} hand-overs of 4 steps, periods (least, most): as a function \
             block {:?}, on the pump thread {:?}, from a client in the process {:?}",
            spread(&in_cycle),
            spread(&behaviour),
            spread(&client)
        );
    }
}
