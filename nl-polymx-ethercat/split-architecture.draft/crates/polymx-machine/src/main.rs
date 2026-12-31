//! The PolyMX machine's server: how the machine is built, step by step.

use ethercat_frontend::Clients;
use ethercat_machine_file::Machine;
use ethercat_server::{Arguments, Parser, SimulatedRing, run};
use polymx_machine::{add_function_blocks, families, light_lift, second_light_higher_by, services_of_0_0_5};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    // What differs per computer.
    let arguments = Arguments::parse();

    // The machine file: the devices and signals, with their limits, scales and setups.
    let file = Machine::load(&arguments.machine)?;
    let families = families();
    let mut config = file.config(&families);

    // The machine's own function blocks are written here, with `config.on_cycle`,
    // `config.on_command` and `config.sequence`. PolyMX has none yet: its file names all it has.

    // The function blocks the file names: of the types every machine has, and the protection of the
    // sled and the flipper against each other. Last, so that the fallback has the last word over
    // every block above.
    add_function_blocks(&file, &mut config);

    // The targets the machine makes of its own for clients: the two lights as one axis.
    let second_light_higher_by = second_light_higher_by(&file)?;
    let abstractions = light_lift(&mut config, second_light_higher_by);

    // The ring, the realtime part, the front end and the gRPC interface with 0.0.5's services
    // beside it, until the process is asked to end. Where the arguments ask for simulated
    // devices in place of the ring, they are the ones the device families offer for the file.
    let simulated = SimulatedRing::of_the_file(&families);
    let services_of_0_0_5 = |clients: &Clients| services_of_0_0_5(clients, &file, second_light_higher_by);
    Ok(run(config, &file, &arguments, abstractions, services_of_0_0_5, simulated)?)
}
