//! The ILR1040 laser distance sensor, as an IO-Link master needs it: its port settings, and what
//! its bytes mean. Ported from 0.0.5's `drivers/ilr1040.rs` and the sensor's half of
//! `drivers/el6224.rs`.

use crate::{IoLinkSensor, PortSettings, Signal, SignalKind};
use ethercat_port::{Measurement, Quality, Value};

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

/// The model `ILR1040`.
pub struct Ilr1040;

impl IoLinkSensor for Ilr1040 {
    fn model(&self) -> &'static str {
        "ILR1040"
    }

    fn settings(&self) -> PortSettings {
        SETTINGS
    }

    /// The distance. The 0.0.5 driver states no unit for it.
    fn signals(&self) -> Vec<Signal> {
        vec![Signal {
            name: "distance",
            kind: SignalKind::Measurement,
            unit: None,
        }]
    }

    /// The 32-bit measurement, big-endian, at the start of the process data.
    fn decode(&self, process_data: &[u8], values: &mut [Value]) {
        values[0] = Value::Measurement(Some(Measurement {
            value: f64::from(i32::from_be_bytes([
                process_data[0],
                process_data[1],
                process_data[2],
                process_data[3],
            ])),
            quality: decode_quality(process_data[STATUS_OCTET]),
        }));
    }
}

/// Measurement quality, from bits 2-3 of the sensor's status octet.
///
/// The mask is binary `0b11`. Spelled as decimal `11` it is `0b1011`, which after the shift
/// also covers bit 5, so any status octet with bit 5 set decodes to 8-11 and every quality
/// reads as `Unknown`.
pub(crate) fn decode_quality(status: u8) -> Quality {
    match (status & (0b11 << 2)) >> 2 {
        0 => Quality::Insufficient,
        1 => Quality::Acceptable,
        2 => Quality::Good,
        3 => Quality::Excellent,
        // Two bits cannot exceed 3. The arm is here because the compiler cannot see that.
        _ => Quality::Unknown,
    }
}
