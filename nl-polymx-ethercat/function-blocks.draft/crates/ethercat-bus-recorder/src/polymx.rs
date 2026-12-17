//! The machine the tool records: the PolyMX machine of `polymx-machine`.

use ethercat_machine_file::Machine;
use ethercat_realtime::Config;
use polymx_machine::{PERIOD_US, conversions, families, function_blocks, translate};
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
    conversions(&mut config, &translated);
    function_blocks(&mut config, &translated.interlocks);
    Ok((config, machine))
}
