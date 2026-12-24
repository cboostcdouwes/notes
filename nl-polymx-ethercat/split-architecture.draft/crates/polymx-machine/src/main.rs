//! The PolyMX machine's server: how the machine is built, step by step.
//!
//! Its machine file is in the split's format. Until one is written by hand it comes from the
//! 0.0.5 server's three files, through `polymx-translate`.

use ethercat_machine_file::Machine;
use ethercat_server::{Arguments, Parser, run};
use polymx_machine::{families, function_block_types, simulated_ring};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    // What differs per computer.
    let arguments = Arguments::parse();

    // The machine file: the devices and signals, with their limits, scales and setups.
    let file = Machine::load(&arguments.machine)?;
    let mut config = file.config(&families());

    // The machine's own function blocks are written here, with `config.on_cycle`,
    // `config.on_command` and `config.sequence`. PolyMX has none yet: its interlocks, the
    // sled's move profile and the fallback for clients that go quiet are of types every
    // machine has, so its file names them.

    // The function blocks the file names, of these types. Last, so that the fallback has the
    // last word over every block above.
    file.function_blocks(&mut config, &function_block_types());

    // The machine's devices simulated, where the arguments ask for them in place of the ring.
    let simulated = arguments.sim.then(|| simulated_ring(&file)).transpose()?;

    // The ring, the realtime part, the front end and the gRPC interface, until the process is
    // asked to end. The machine has no abstractions yet.
    Ok(run(config, &file, &arguments, Vec::new(), simulated)?)
}
