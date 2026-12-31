//! The server of a machine whose file says all there is to say of it. A machine with function
//! blocks, abstractions or gRPC services of its own has a `main` of its own, with those steps
//! added.

#![forbid(unsafe_code)]

use ethercat_devices_axis::ecomodul::EcomodulFactory;
use ethercat_devices_axis::ix7nh::Ix7nhFactory;
use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, Terminals};
use ethercat_devices_iolink::Ilr1040;
use ethercat_machine_file::{Families, FunctionBlockTypes, Machine};
use ethercat_server::{Arguments, ExtraServices, Parser, SimulatedRing, run};
use std::error::Error;

/// Every device model there is a driver for.
fn families() -> Families {
    Families::new()
        .family(Terminals)
        .family(Ek1960Factory)
        .family(El6224Factory::new().with_sensor(Ilr1040))
        .family(EcomodulFactory)
        .family(Ix7nhFactory)
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse();
    let file = Machine::load(&arguments.machine)?;
    let families = families();
    let mut config = file.config(&families);
    file.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
    for abstraction in file.abstractions_other_than(&[]) {
        config.problem(format_args!("abstraction {abstraction}: an abstraction takes a server of the machine's own"));
    }
    let simulated = SimulatedRing::of_the_file(&families);
    Ok(run(config, &file, &arguments, Vec::new(), |_| ExtraServices::default(), simulated)?)
}
