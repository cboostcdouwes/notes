//! Demonstrations of function blocks, laid out as a machine's own server crate: the device
//! families its machine file may name, and one binary per demonstration. A binary's main file
//! holds its function block, and its `main` serves the machine with it. A client, such as the debug
//! panel, gives the commands and shows the signals.
//!
//! The machine file is `config/machine.toml`. It declares a few plain terminals of the
//! PolyMX-QC ring and lets every other device stay in PRE-OP. `config/bench.toml` is the one for
//! the bench on a development PC.

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_machine_file::{Families, FunctionBlockTypes, Machine};
use ethercat_realtime::{Config, SimDevice};
use ethercat_server::{Arguments, ExtraServices, SimulatedRing, run};
use std::error::Error;

/// Every device model the demonstrations' machine file may name.
pub fn families() -> Families {
    Families::new().family(Terminals)
}

/// Runs the server of the arguments' machine file with the function blocks `add` gives it.
pub fn serve(arguments: &Arguments, add: impl FnOnce(&mut Config)) -> Result<(), Box<dyn Error>> {
    let file = Machine::load(&arguments.machine)?;
    let mut config = file.config(&families());
    add(&mut config);
    file.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
    let simulated = SimulatedRing::of_the_machine(simulated_ring(&file));
    Ok(run(config, &file, arguments, Vec::new(), |_| ExtraServices::default(), simulated)?)
}

/// The client-writable signal of [`repeater`].
pub const SENT: &str = "Sent";
/// The signal that repeats [`SENT`]. Only the function block sets it.
pub const RETURNED: &str = "Returned";

/// Repeats [`SENT`] in [`RETURNED`].
pub fn repeater(config: &mut Config) {
    let sent = config.virtual_signal(SENT, false).client_writable();
    let returned = config.virtual_signal(RETURNED, false).read_only();
    config.on_cycle("Repeater", move |io| {
        let level = io.read(sent);
        io.set(returned, level);
    });
}

/// The machine's ring, simulated up to its last declared device: a terminal at every position
/// the file declares, and a coupler at every position it leaves out.
pub fn simulated_ring(machine: &Machine) -> Vec<Box<dyn SimDevice>> {
    let length = machine.devices.last().map_or(0, |last| last.position + 1);
    (0..length)
        .map(|position| {
            let model = machine.device(position).map_or("EK1100", |device| &device.model);
            Box::new(SimTerminal::new(model)) as Box<dyn SimDevice>
        })
        .collect()
}
