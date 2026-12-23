//! Periods from the state that first shows an input's change to the outcome of the command that
//! reacts to it, on the real cycle thread with a simulated ring, by where the reacting code runs.
//! An outcome is published by the cycle whose exchange carried the command to the device.

use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_port::{Command, Event, Port, Value};
use ethercat_realtime::{Config, RealtimeConfig, Signal, SimBus, start};
use ethercat_testkit::ring;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

const INPUTS: u16 = 1;

#[derive(Clone, Copy, Debug)]
enum Place {
    /// The thread that reads the port reacts and submits.
    Reader,
    /// A thread of its own, woken through a channel, submits behind a lock.
    Resident,
    /// As `Resident`, but its command goes through the reader, which takes it only when the
    /// next published state wakes it: a layer with the port's shape, with the port as it is.
    ThroughALayer,
}

/// How many periods each of `reactions` reactions took: the count per number of periods.
fn run(period: Duration, place: Place, reactions: usize) -> BTreeMap<u64, usize> {
    let mut config = Config::new("spike", period);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let at_down = vec![Signal::new("AtDown", Channel::new(0))];
    config.device(INPUTS, "EL1008", Terminals, NoConfig {}, at_down);
    let vacuum = vec![Signal::new("Vacuum", Channel::new(0))];
    config.device(2, "EL2008", Terminals, NoConfig {}, vacuum);
    let ring = ring![
        SimTerminal::new("EK1100"),
        SimTerminal::new("EL1008"),
        SimTerminal::new("EL2008"),
    ];
    let (bus, sim) = SimBus::with_ring(ring, period);
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    let Port { description, commands, mut updates, .. } = port;
    let at_down = usize::from(description.target("AtDown").unwrap());
    let vacuum = description.target("Vacuum").unwrap();
    let commands = Arc::new(Mutex::new(commands));

    let (to_resident, given) = mpsc::channel::<Command>();
    let (through_the_reader, forwarded) = mpsc::channel::<Command>();
    let residents_commands = commands.clone();
    let resident = thread::spawn(move || {
        for command in given {
            match place {
                Place::ThroughALayer => through_the_reader.send(command).unwrap(),
                _ => residents_commands.lock().unwrap().submit(command).unwrap(),
            }
        }
    });

    let set_input = |level: bool| {
        sim.with_device::<SimTerminal, _>(INPUTS, |terminal| terminal.set_input(0, level))
    };
    let mut want = true;
    set_input(want);
    let mut waiting: Option<(u64, u64)> = None;
    let mut took = BTreeMap::new();
    let mut done = 0;
    while done < reactions {
        let update = updates.wait().unwrap();
        for command in forwarded.try_iter() {
            commands.lock().unwrap().submit(command).unwrap();
        }
        for event in update.events {
            if let (Event::Outcome { id, period, .. }, Some((sent, seen))) = (event, waiting)
                && id == sent
            {
                *took.entry(period - seen).or_default() += 1;
                done += 1;
                waiting = None;
                want = !want;
                set_input(want);
            }
        }
        let shows = update.state.readings[at_down].value == Value::Digital(want);
        if waiting.is_none() && shows {
            let id = done as u64;
            waiting = Some((id, update.state.period));
            let command = Command { id, target: vacuum, value: Value::Digital(want) };
            match place {
                Place::Reader => commands.lock().unwrap().submit(command).unwrap(),
                _ => to_resident.send(command).unwrap(),
            }
        }
    }
    drop(to_resident);
    resident.join().unwrap();
    cycle.stop();
    cycle.join();
    took
}

#[test]
fn reaction_periods_on_real_threads() {
    let busy = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let cores = thread::available_parallelism().map_or(4, |cores| cores.get());
    let spinners: Vec<_> = (0..cores)
        .map(|_| {
            let (busy, stop) = (busy.clone(), stop.clone());
            thread::spawn(move || {
                loop {
                    match busy.load(Ordering::Relaxed) {
                        true => std::hint::spin_loop(),
                        false => thread::park_timeout(Duration::from_millis(20)),
                    }
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                }
            })
        })
        .collect();
    let cases = [
        (Duration::from_millis(10), false, 100),
        (Duration::from_millis(1), false, 500),
        (Duration::from_millis(1), true, 500),
    ];
    for (period, loaded, reactions) in cases {
        busy.store(loaded, Ordering::Relaxed);
        for place in [Place::Reader, Place::Resident, Place::ThroughALayer] {
            let took = run(period, place, reactions);
            let load = if loaded { format!("every one of {cores} cores busy") } else { "idle".into() };
            println!("period {period:?}, {load}, {place:?}: periods -> reactions {took:?}");
        }
    }
    busy.store(false, Ordering::Relaxed);
    stop.store(true, Ordering::Relaxed);
    for spinner in spinners {
        spinner.join().unwrap();
    }
}
