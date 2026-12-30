//! The Micro-Epsilon ILR1040 laser distance sensor, as an IO-Link master needs it. It follows the
//! IO-Link Smart Sensor Profile, which [`ProfileSensor`] decodes; here is what this sensor states
//! about itself, and the quality, which is the maker's own.

use crate::smart_sensor::{Input, MeasurementUnit, ProfileSensor};
use crate::{IoLinkSensor, PortSettings, Signal, SignalKind};
use ethercat_port::Value;

/// The sensor as the profile describes one. Its own unit is the meter (the manual, page 5).
///
/// The identity is the one the fitted sensors report. The manual states another: vendor 1, device
/// 1121043.
const PROFILE_PART: ProfileSensor = ProfileSensor {
    model: "ILR1040",
    vendor_id: 1062,
    device_id: 8_019_003,
    version: 0x11,
    min_cycle_time: 40,
    input: Input::Pdi48Msdc48_1,
    output: None,
    uncertainty: false,
    units: &[MeasurementUnit {
        name: "mm",
        power_from_device_unit: 3,
    }],
};

/// The two bits of output process data the sensor declares, which are no structure of the
/// profile. No signal sets them.
const PD_OUT_LENGTH: u8 = 0x02;

/// Where the manual (page 5) has the quality: bits 2 and 3 of the last octet, beside the two
/// switching signals.
const QUALITY_OCTET: usize = 5;
const QUALITY_SHIFT: u32 = 2;
const QUALITY_BITS: u8 = 0b11;

/// The sensor's own grade of its distance: 0 insufficient, 1 acceptable, 2 good, 3 excellent.
const QUALITY: Signal = Signal {
    name: "quality",
    kind: SignalKind::Number,
    unit: None,
};

/// The model `ILR1040`: the profile's signals, the distance first, then the quality.
pub struct Ilr1040;

impl IoLinkSensor for Ilr1040 {
    fn model(&self) -> &'static str {
        PROFILE_PART.model
    }

    fn settings(&self) -> PortSettings {
        PortSettings {
            pd_out_length: PD_OUT_LENGTH,
            ..PROFILE_PART.settings()
        }
    }

    fn signals(&self) -> Vec<Signal> {
        let mut signals = PROFILE_PART.signals();
        signals.push(QUALITY);
        signals
    }

    fn decode(&self, process_data: &[u8], values: &mut [Value]) {
        let Some((quality, of_the_profile)) = values.split_last_mut() else {
            return;
        };
        PROFILE_PART.decode(process_data, of_the_profile);
        let grade = process_data[QUALITY_OCTET] >> QUALITY_SHIFT & QUALITY_BITS;
        *quality = Value::Number(grade.into());
    }
}
