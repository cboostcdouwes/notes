//! The ILR1040 laser distance sensor, as an IO-Link master needs it: its port settings, and what
//! its bytes mean. Ported from 0.0.5's `drivers/ilr1040.rs` and the sensor's half of
//! `drivers/el6224.rs`.

use crate::ilr1040_sim::SimIlr1040;
use ethercat_devices_beckhoff::{IoLinkSensor, PortSettings, SimIoLinkSensor};
use ethercat_port::{Measurement, Quality};
use serde::Deserialize;
use std::sync::OnceLock;

/// The sensor's profile, read from the 0.0.5 server's source so it is stated once.
const PROFILE: &str =
    include_str!("/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/ilr1040.toml");

#[derive(Deserialize)]
pub(crate) struct Profile {
    pub identity: ProfileIdentity,
    pub iolink: ProfileIoLink,
}

#[derive(Deserialize)]
pub(crate) struct ProfileIdentity {
    pub device_id: u32,
    pub vendor_id: u32,
}

#[derive(Deserialize)]
pub(crate) struct ProfileIoLink {
    pub version: u8,
    pub min_cycle_time: u8,
    pub pd_in_length: u8,
    pub pd_out_length: u8,
    pub start: u16,
}

pub(crate) fn profile() -> &'static Profile {
    static PARSED: OnceLock<Profile> = OnceLock::new();
    PARSED.get_or_init(|| toml::from_str(PROFILE).expect("the ILR1040 profile parses"))
}

/// The model `ILR1040`.
pub struct Ilr1040;

impl IoLinkSensor for Ilr1040 {
    fn model(&self) -> &'static str {
        "ILR1040"
    }

    fn settings(&self) -> PortSettings {
        let Profile { identity, iolink } = profile();
        PortSettings {
            device_id: identity.device_id,
            vendor_id: identity.vendor_id,
            version: iolink.version,
            min_cycle_time: iolink.min_cycle_time,
            pd_in_length: iolink.pd_in_length,
            pd_out_length: iolink.pd_out_length,
            start: iolink.start,
        }
    }

    /// Neither the profile nor the 0.0.5 driver states the distance's unit.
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

    fn simulated(&self) -> Box<dyn SimIoLinkSensor> {
        Box::new(SimIlr1040::new())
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
