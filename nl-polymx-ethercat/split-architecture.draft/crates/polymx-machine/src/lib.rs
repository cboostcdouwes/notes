//! What a machine brings to the generic server: which device models it composes
//! ([`families`]), its own function block type, which protects the sled and the flipper against each
//! other ([`add_function_blocks`]), its light lift ([`light_lift`]), 0.0.5's gRPC services for the clients that were written for them ([`services_of_0_0_5`]), and
//! its machine file ([`MACHINE_FILE`]). The file states the ring, the signals, the axes' units,
//! scales, limits and setup, the function blocks and how the two lights stand, with the reasons; no
//! number of them is in this code.
//!
//! The machine's `main` is `src/main.rs`.

#![forbid(unsafe_code)]

mod collision_protection;
pub mod light_lift;

pub use collision_protection::{PROTECTION_BYPASSED, add_function_blocks};
pub use light_lift::{light_lift, second_light_higher_by};
pub use polymx_interface_0_0_5::{
    LIGHT_LIFT, LIGHTS, SLED, SLED_PROFILE, at_stop, distance, distance_quality, services_of_0_0_5,
};

use ethercat_devices_axis::ecomodul::EcomodulFactory;
use ethercat_devices_axis::ix7nh::Ix7nhFactory;
use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, Terminals};
use ethercat_devices_iolink::ILR1040;
use ethercat_machine_file::Families;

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
        .family(El6224Factory::new().with_sensor(ILR1040))
        .family(EcomodulFactory)
        .family(Ix7nhFactory)
}
