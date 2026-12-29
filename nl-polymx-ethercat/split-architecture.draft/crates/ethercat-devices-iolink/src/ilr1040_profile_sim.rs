//! A simulated ILR1040 that sends what the Smart Sensor Profile's structure holds, for a port
//! fitted with [`Ilr1040ByProfile`]: the profile's simulated device with the ILR1040's identity.

use crate::ilr1040_profile::AS_THE_PROFILE_HAS_IT;
use crate::smart_sensor::SimProfileSensor;
use crate::{Ilr1040ByProfile, SimIoLinkSensor, SimulatedSensor};

impl SimulatedSensor for Ilr1040ByProfile {
    fn simulated(&self) -> Box<dyn SimIoLinkSensor> {
        Box::new(SimProfileSensor::new(&AS_THE_PROFILE_HAS_IT))
    }
}
