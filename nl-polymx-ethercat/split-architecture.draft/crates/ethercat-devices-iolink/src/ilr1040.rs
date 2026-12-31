//! The Micro-Epsilon ILR1040 laser distance sensor.

use crate::smart_sensor::{Input, MeasurementUnit, Output, ProfileSensor};
use ethercat_realtime::coe::Place;

/// The model `ILR1040`. It follows the IO-Link Smart Sensor Profile; pages are the manual's.
pub const ILR1040: ProfileSensor = ProfileSensor {
    model: "ILR1040",
    // The identity the fitted sensors report. The manual states another: vendor 1, device 1121043.
    vendor_id: 1062,
    device_id: 8_019_003,
    version: 0x11,
    min_cycle_time: 40,
    input: Input::Pdi48Msdc48_1,
    // Two bits that are no structure of the profile.
    output: Some(Output::Undescribed { length: 0x02 }),
    uncertainty: false,
    // Its own unit is the meter (page 5), and it counts millimeters.
    units: &[MeasurementUnit { name: "mm", power_from_device_unit: 3 }],
    sent_scale: -3,
    // Its own grade of its distance, beside the two switching signals (page 5): 0 insufficient,
    // 1 acceptable, 2 good, 3 excellent.
    own_numbers: &[("quality", Place { bit_offset: 2, bits: 2 })],
};
