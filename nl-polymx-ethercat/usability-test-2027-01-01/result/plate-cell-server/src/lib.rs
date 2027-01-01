//! What the plate inspection cell has beyond its machine file.

#![forbid(unsafe_code)]

mod flipper_over_sled;
#[cfg(feature = "simulated-ring")]
mod flipper_sim;
mod light_lift;

#[cfg(feature = "simulated-ring")]
pub use flipper_sim::ring_with_a_flipper;

use ethercat_devices_axis::{ecomodul::EcomodulFactory, ix7nh::Ix7nhFactory};
use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, Terminals};
use ethercat_devices_iolink::ILR1040;
use ethercat_frontend::targets::FrontTarget;
use ethercat_machine_file::{Families, FunctionBlockTypes, LoadError, Machine};
use ethercat_realtime::Config;
use flipper_over_sled::{FlipperOverSledKeys, flipper_over_sled};
use light_lift::LightLiftKeys;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Abstractions {
    #[serde(rename = "LightLift")]
    light_lift: LightLiftKeys,
}

pub fn families() -> Families {
    Families::new()
        .family(Terminals)
        .family(Ek1960Factory)
        .family(El6224Factory::new().with_sensor(ILR1040))
        .family(EcomodulFactory)
        .family(Ix7nhFactory)
}

/// The configuration of the whole machine, and its abstractions.
pub fn machine(file: &Machine, families: &Families) -> Result<(Config, Vec<Box<dyn FrontTarget>>), LoadError> {
    let Abstractions { light_lift } = file.abstractions()?;
    let mut config = file.config(families);
    // Before the file's blocks, of which Supervision has the last word.
    light_lift::stops_together(&mut config, &light_lift);
    let types = FunctionBlockTypes::every_machines()
        .block_type("flipper_over_sled", |config, name, keys: FlipperOverSledKeys| {
            flipper_over_sled(config, name, &keys)
        });
    file.function_blocks(&mut config, &types);
    let lift = light_lift::targets(&mut config, &light_lift);
    Ok((config, lift))
}
