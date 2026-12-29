//! The ILR1040 read as a device of the IO-Link Smart Sensor Profile: a second model of the same
//! sensor, to find out on a machine whether the profile describes it.
//!
//! Its port settings are the ILR1040's own, so a port takes either model with the same sensor
//! plugged in. Its six octets are read as the profile's structure of one sensor channel with a
//! 32-bit measurement (annex C.6.2): the measurement, a scale octet, and an octet of flags
//! whose two lowest bits are the channel's switching signals.
//!
//! That the sensor follows the profile is not known: its description file was not found. What
//! speaks for this structure is that [`Ilr1040`](crate::Ilr1040), ported from 0.0.5, finds a
//! 32-bit value in the first four octets and takes two bits beside the switching signals from
//! the last. What a person at the machine compares to judge it, with a sensor at a known
//! distance:
//!
//! - the measurement against that distance: the profile gives it as the count of the first
//!   four octets times ten to the power of the scale octet, where [`Ilr1040`](crate::Ilr1040)
//!   on the same port gives the count alone, so the two differ by a power of ten that is the
//!   scale octet;
//! - the two switching signals against the sensor's own switching outputs;
//! - `below_range` and `above_range` with nothing, or something too near, in front of the
//!   sensor: [`Ilr1040`](crate::Ilr1040) reads no distance there, without telling why.
//!
//! The profile's unit of the measurement is in the sensor's description, which is not at hand,
//! so the model states none. The two bits of output process data the ILR1040's settings
//! declare are sent as 0, as [`Ilr1040`](crate::Ilr1040) sends them.

use crate::ilr1040::SETTINGS;
use crate::smart_sensor::{Input, ProfileSensor};
use crate::{IoLinkSensor, PortSettings, Signal};
use ethercat_port::Value;

/// The name a machine file writes for this model.
const MODEL: &str = "ILR1040-smart-sensor-profile";

/// The ILR1040 as the profile describes a sensor of one channel with a 32-bit measurement and
/// two switching signals. It is asked for the signals and their decoding alone.
pub(crate) const AS_THE_PROFILE_HAS_IT: ProfileSensor = ProfileSensor {
    model: MODEL,
    vendor_id: SETTINGS.vendor_id,
    device_id: SETTINGS.device_id,
    version: SETTINGS.version,
    min_cycle_time: SETTINGS.min_cycle_time,
    input: Input::Pdi48Msdc48_1,
    output: None,
    uncertainty: false,
    units: &[],
};

/// The model `ILR1040-smart-sensor-profile`.
pub struct Ilr1040ByProfile;

impl IoLinkSensor for Ilr1040ByProfile {
    fn model(&self) -> &'static str {
        MODEL
    }

    fn settings(&self) -> PortSettings {
        SETTINGS
    }

    fn signals(&self) -> Vec<Signal> {
        AS_THE_PROFILE_HAS_IT.signals()
    }

    fn decode(&self, process_data: &[u8], values: &mut [Value]) {
        AS_THE_PROFILE_HAS_IT.decode(process_data, values);
    }
}
