//! The machine the tool records: the PolyMX machine of `polymx-machine`.

use crate::{DriverRecording, Recorded};
use ethercat_devices_axis::ecomodul::EcomodulFactory;
use ethercat_devices_axis::ix7nh::Ix7nhFactory;
use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, Terminals};
use ethercat_devices_iolink::{Ilr1040, Ilr1040ByProfile};
use ethercat_machine_file::{Families, Machine};
use ethercat_realtime::Config;
use polymx_machine::{PERIOD_US, families, function_block_types, translate};
use std::path::Path;

/// The machine's configuration with its function blocks, and its machine file, from the 0.0.5
/// server's `machine.toml`, `axis.toml` and `light-lift.toml`.
pub fn load(machine: &Path, axis: &Path, light_lift: &Path) -> Result<(Config, Machine), String> {
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let translated = translate(&read(machine)?, &read(axis)?, &read(light_lift)?, PERIOD_US)?;
    let machine = Machine::parse(&translated.machine).map_err(|error| error.to_string())?;
    let mut config = machine.config(&families());
    machine.function_blocks(&mut config, &function_block_types());
    Ok((config, machine))
}

/// The device models of `polymx_machine::families`, with the calls of the drives' drivers
/// recorded. The server refuses a machine file with a model that is missing here.
pub fn families_recorded(recording: &DriverRecording) -> Families {
    Families::new()
        .family(Terminals)
        .family(Ek1960Factory)
        .family(El6224Factory::new().with_sensor(Ilr1040).with_sensor(Ilr1040ByProfile))
        .family(Recorded::new(EcomodulFactory, recording))
        .family(Recorded::new(Ix7nhFactory, recording))
}
