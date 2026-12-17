//! The ILR1040 laser distance sensor, as an IO-Link master needs it: its port settings, and what
//! its bytes mean. Ported from 0.0.5's `drivers/ilr1040.rs` and the sensor's half of
//! `drivers/el6224.rs`.

use ethercat_devices_beckhoff::{IoLinkSensor, PortSettings};
use ethercat_port::{Measurement, Quality};

/// What a master writes into a port's settings block for this sensor.
pub(crate) const SETTINGS: PortSettings = PortSettings {
    device_id: 8_019_003,
    vendor_id: 1062,
    version: 0x11,
    min_cycle_time: 40,
    pd_in_length: 0x85,
    pd_out_length: 0x02,
    start: 3,
};

/// The model `ILR1040`.
pub struct Ilr1040;

impl IoLinkSensor for Ilr1040 {
    fn model(&self) -> &'static str {
        "ILR1040"
    }

    fn settings(&self) -> PortSettings {
        SETTINGS
    }

    /// The 0.0.5 driver states no unit for the distance.
    fn unit(&self) -> Option<&'static str> {
        None
    }

    /// The 32-bit measurement, big-endian, at the start of the process data.
    fn decode(&self, process_data: &[u8], status: u8) -> Measurement {
        Measurement {
            value: i32::from_be_bytes([
                process_data[0],
                process_data[1],
                process_data[2],
                process_data[3],
            ]),
            quality: decode_quality(status),
        }
    }
}

/// Measurement quality, from bits 2-3 of the IO-Link status byte.
///
/// The mask is binary `0b11`. Spelled as decimal `11` it is `0b1011`, which after the shift
/// also covers bit 5, so any status byte with bit 5 set decodes to 8-11 and every quality
/// reads as `Unknown`.
///
/// This is the sensor's semantics rather than the master's: which bits carry quality, and what
/// each value means, is true of an ILR1040 wherever it is plugged in. The byte's *position* is
/// the master's, and lives with the master's layout.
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
