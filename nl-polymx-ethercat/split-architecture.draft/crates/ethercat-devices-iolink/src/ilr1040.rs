//! The ILR1040 laser distance sensor, as an IO-Link master needs it: its port settings, and what
//! its bytes mean. Ported from 0.0.5's `drivers/ilr1040.rs` and the sensor's half of
//! `drivers/el6224.rs`.

use crate::smart_sensor::measured_count;
use crate::{IoLinkSensor, PortSettings, Signal, SignalKind};
use ethercat_port::Value;

/// What a master is told about a port this sensor is fitted to.
pub(crate) const SETTINGS: PortSettings = PortSettings {
    device_id: 8_019_003,
    vendor_id: 1062,
    version: 0x11,
    min_cycle_time: 40,
    pd_in_length: 0x85,
    pd_out_length: 0x02,
};

/// The octet of the process data that carries the quality: the last of the six.
pub(crate) const STATUS_OCTET: usize = 5;

/// The quality within the status octet: two bits.
const QUALITY_SHIFT: u32 = 2;
const QUALITY_BITS: u8 = 0b11;

/// The model `ILR1040`.
pub struct Ilr1040;

impl IoLinkSensor for Ilr1040 {
    fn model(&self) -> &'static str {
        "ILR1040"
    }

    fn settings(&self) -> PortSettings {
        SETTINGS
    }

    /// The distance, for which the 0.0.5 driver states no unit, and the sensor's own grade of
    /// it: 0 insufficient, 1 acceptable, 2 good, 3 excellent.
    fn signals(&self) -> Vec<Signal> {
        vec![
            Signal {
                name: "distance",
                kind: SignalKind::Measurement,
                unit: None,
            },
            Signal {
                name: "quality",
                kind: SignalKind::Number,
                unit: None,
            },
        ]
    }

    /// The 32-bit measurement, big-endian, at the start of the process data, and the quality
    /// from bits 2-3 of the status octet.
    ///
    /// The distance is none where the sensor sends one of the Smart Sensor Profile's substitute
    /// values, which its manual lists on page 5: below its range, above it, no measurement
    /// data. Which of them it is, this model does not tell, as a
    /// [`ProfileSensor`](crate::smart_sensor::ProfileSensor) does.
    fn decode(&self, process_data: &[u8], values: &mut [Value]) {
        let distance = measured_count(i32::from_be_bytes([
            process_data[0],
            process_data[1],
            process_data[2],
            process_data[3],
        ]));
        values[0] = Value::Measurement(distance.map(f64::from));
        let quality = (process_data[STATUS_OCTET] >> QUALITY_SHIFT) & QUALITY_BITS;
        values[1] = Value::Number(quality.into());
    }
}
