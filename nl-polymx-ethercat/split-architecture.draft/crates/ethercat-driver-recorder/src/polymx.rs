//! The machine whose drives are recorded: the PolyMX machine of `polymx-machine`.

use crate::{DriverRecording, Recorded};
use ethercat_devices_axis::ecomodul::EcomodulFactory;
use ethercat_devices_axis::ix7nh::Ix7nhFactory;
use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, Terminals};
use ethercat_devices_iolink::Ilr1040;
use ethercat_machine_file::Families;

/// The device models of `polymx_machine::families`, with the calls of the drives' drivers
/// recorded. The server refuses a machine file with a model that is missing here.
pub fn families_recorded(recording: &DriverRecording) -> Families {
    Families::new()
        .family(Terminals)
        .family(Ek1960Factory)
        .family(El6224Factory::new().with_sensor(Ilr1040))
        .family(Recorded::new(EcomodulFactory, recording))
        .family(Recorded::new(Ix7nhFactory, recording))
}
