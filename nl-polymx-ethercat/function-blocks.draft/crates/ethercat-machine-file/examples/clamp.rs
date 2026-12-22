//! What a machine's `main` looks like: it names the device families its file may use, loads the
//! file, adds its function blocks in code, opens its bus and starts. What `start` returns are
//! local values of `main`; nothing calls `main`'s code back.
//!
//! This one runs on a simulated ring, so it needs no hardware. A machine on its ring opens
//! `EthercrabBus::open(interface, priority)` where this opens the `SimBus`, and hands the port
//! to its front end where this prints a reading.
//!
//! `cargo run --offline -p ethercat-machine-file --example clamp [machine file]`

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_frontend::guards;
use ethercat_machine_file::{Families, Machine};
use ethercat_port::{Command, Value};
use ethercat_realtime::{
    RealtimeConfig, Refusal, SimBus, SimDevice, start,
};
use std::error::Error;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args().nth(1).map_or_else(
        || PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/machines/clamp.toml")),
        PathBuf::from,
    );

    // The devices and signals: from the machine file. `ethercat_machine_file::load` does both
    // steps at once; the simulated ring below needs the file's device list too.
    let families = Families::new().family(Terminals);
    let machine = Machine::load(&path)?;
    let mut config = machine.config(&families);

    // The function blocks: in code.
    let (closed, lamp) = (config.input("Closed"), config.output("Lamp"));
    config.on_cycle("LampShowsClosed", move |io| {
        io.set(lamp, io.read(closed) == Some(true));
    });
    guards::mutually_exclusive(&mut config, "ClampValves", &["Close", "Open"]);
    let service = config.virtual_signal("Service", false).client_writable();
    let open = config.target("Open");
    config.on_command("NoOpeningInService", move |io, command| {
        if command.target == open && io.read(service) {
            return Err(Refusal("the machine is in service"));
        }
        Ok(())
    });

    // The bus.
    let ring = machine
        .devices
        .iter()
        .map(|device| Box::new(SimTerminal::new(&device.model)) as Box<dyn SimDevice>)
        .collect();
    let (bus, sim) = SimBus::with_ring(ring, config.period());

    let (mut port, cycle) = start(config, bus, RealtimeConfig::default())?;

    // The front end's place. Here: close the end switch, ask for the valve, show what came of it.
    let target = |name: &str| port.description.target(name).ok_or(format!("no target {name}"));
    let (lamp, close) = (target("Lamp")?, target("Close")?);
    let switch = machine.signals.iter().find(|signal| signal.name == "Closed");
    let switch = switch.ok_or("no signal Closed")?;
    let channel = switch.config.get("channel").and_then(|channel| channel.as_integer());
    let channel = u8::try_from(channel.ok_or("Closed has no channel")?)?;
    sim.with_device::<SimTerminal, _>(switch.device, |terminal| {
        terminal.set_input(channel, true)
    });
    port.commands.submit(Command {
        id: 1,
        target: close,
        value: Value::Digital(true),
    })?;
    let mut shown = 0;
    while shown < 5 {
        let Some(update) = port.updates.wait() else {
            break;
        };
        let lamp = update.state.readings[usize::from(lamp)].value;
        println!("period {}: Lamp = {lamp:?}", update.state.period);
        for event in update.events {
            println!("  {event:?}");
        }
        shown += 1;
    }

    cycle.stop();
    cycle.join();
    Ok(())
}
