//! A device family's simulated devices, beside its drivers.

use crate::bus::sim::SimDevice;
use crate::device::Factory;

/// What a device family offers a ring without hardware: the simulated device of each of its
/// models. A family implements it beside its [`Factory`], in the file of the simulated device.
pub trait SimulatedFamily: Factory {
    /// The simulated device of `model`, set up from the table its driver is configured from,
    /// so that it is the device that table describes. An error says why there is none.
    fn simulated(&self, model: &str, config: &Self::Config) -> Result<Box<dyn SimDevice>, String>;
}
