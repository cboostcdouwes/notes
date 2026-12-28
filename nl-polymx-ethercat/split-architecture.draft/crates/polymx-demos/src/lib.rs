//! Demonstrations of function blocks, laid out as a machine's own server crate: the device
//! families its machine file may name, and one binary per demonstration. A binary's main file
//! holds its function block, and its `main` loads the machine file, adds the function block and
//! starts.
//!
//! The machine file is `config/machine.toml`. It declares a few plain terminals of the
//! PolyMX-QC ring and lets every other device stay in PRE-OP. `config/bench.toml` is the one for
//! the bench on a development PC.
//!
//! The `client_latency` binary serves its machine with the front end and gRPC. The others use
//! [`console`] in place of a front end: it holds the port, sends what is typed as commands and
//! prints the events.

pub mod console;

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_machine_file::{Families, Machine};
use ethercat_realtime::SimDevice;

/// Every device model the demonstrations' machine file may name.
pub fn families() -> Families {
    Families::new().family(Terminals)
}

/// The ring position and channel a signal of the machine file is wired to.
pub fn wiring(machine: &Machine, signal: &str) -> Option<(u16, u8)> {
    let signal = machine.signals.iter().find(|entry| entry.name == signal)?;
    let channel = signal.config.get("channel")?.as_integer()?;
    Some((signal.device, u8::try_from(channel).ok()?))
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
