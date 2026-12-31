//! What a machine brings to the generic server: which device models it composes
//! ([`families`]), which function block types its file may name ([`function_block_types`]),
//! 0.0.5's gRPC services for the clients that were written for them ([`services_of_0_0_5`]), and
//! its machine file ([`MACHINE_FILE`]). The file states the ring, the signals, the axes' units,
//! scales, limits and setup, the function blocks and the light lift, with the reasons; nothing of
//! them is in this code.
//!
//! The machine's `main` is `src/main.rs`.

#![forbid(unsafe_code)]

pub use polymx_interface_0_0_5::{
    LIGHT_LIFT, LIGHTS, SLED, SLED_PROFILE, at_stop, distance, distance_quality, services_of_0_0_5,
};

use ethercat_devices_axis::ecomodul::EcomodulFactory;
use ethercat_devices_axis::ix7nh::Ix7nhFactory;
use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, Terminals};
use ethercat_devices_iolink::Ilr1040;
use ethercat_machine_file::{Families, FunctionBlockTypes};

/// The machine file.
pub const MACHINE_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/machine.toml");

/// The machine file of the switch's first step, in which 0.0.5's clients command the new back end:
/// without the function blocks 0.0.5 has nothing like.
pub const MACHINE_FILE_OF_THE_FIRST_STEP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/first-step/machine.toml");

/// Every device model the machine's file may name.
pub fn families() -> Families {
    Families::new()
        .family(Terminals)
        .family(Ek1960Factory)
        .family(El6224Factory::new().with_sensor(Ilr1040))
        .family(EcomodulFactory)
        .family(Ix7nhFactory)
}

/// Every function block type the machine's file may name. The machine has no type of its own.
pub fn function_block_types() -> FunctionBlockTypes {
    FunctionBlockTypes::every_machines()
}
