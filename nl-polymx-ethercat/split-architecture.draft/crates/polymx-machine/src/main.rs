//! The PolyMX machine's server: how the machine is built, step by step.
//!
//! Its machine file is in the split's format. Until one is written by hand it comes from the
//! 0.0.5 server's three files, through `polymx-translate`.

use ethercat_frontend::Clients;
use ethercat_machine_file::Machine;
use ethercat_server::{Arguments, Parser, SimulatedRing, run};
use polymx_machine::{families, function_block_types, light_lift, services_of_0_0_5};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    // What differs per computer.
    let arguments = Arguments::parse();

    // The machine file: the devices and signals, with their limits, scales and setups.
    let file = Machine::load(&arguments.machine)?;
    let families = families();
    let mut config = file.config(&families);

    // The machine's own function blocks are written here, with `config.on_cycle`,
    // `config.on_command` and `config.sequence`. PolyMX has none yet: its interlocks, the
    // sled's move profile, the protection of the sled and the flipper against each other and
    // the fallback for clients that go quiet are of types every machine has, so its file names
    // them.

    // The function blocks the file names, of these types. Last, so that the fallback has the
    // last word over every block above.
    file.function_blocks(&mut config, &function_block_types());

    // The machine's abstractions: the light lift, the two lights as one axis for clients.
    let abstractions = light_lift(&mut config, &file);

    // The ring, the realtime part, the front end and the gRPC interface with 0.0.5's services
    // beside it, until the process is asked to end. Where the arguments ask for simulated
    // devices in place of the ring, they are the ones the device families offer for the file.
    let simulated = SimulatedRing::of_the_file(&families);
    let services_of_0_0_5 = |clients: &Clients| services_of_0_0_5(clients, &file);
    Ok(run(config, &file, &arguments, abstractions, services_of_0_0_5, simulated)?)
}
