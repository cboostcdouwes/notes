//! The server of the plate inspection cell.

#![forbid(unsafe_code)]

use ethercat_machine_file::Machine;
use ethercat_server::{Arguments, ExtraServices, Parser, SimulatedRing, run};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse();
    let file = Machine::load(&arguments.machine)?;
    let families = plate_cell_server::families();
    let (config, abstractions) = plate_cell_server::machine(&file, &families)?;
    #[cfg(feature = "simulated-ring")]
    let simulated = SimulatedRing::of_the_machine(plate_cell_server::ring_with_a_flipper(&file, &families)?);
    #[cfg(not(feature = "simulated-ring"))]
    let simulated = SimulatedRing::of_the_file(&families);
    Ok(run(config, &file, &arguments, abstractions, |_| ExtraServices::default(), simulated)?)
}
