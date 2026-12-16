//! A simulated ILR1040 on an IO-Link master's port: it reports the identity of its profile and
//! sends its process data length from that profile.
//!
//! No ILR1040 manual is among the sources. Assumed, not read from one: the process data is the
//! distance as a big-endian 32-bit value followed by one scaling byte, sent as 0; the status byte
//! after it carries the quality in bits 2-3 and is set by the test as a whole byte.

use crate::ilr1040::profile;
use ethercat_devices_beckhoff::{SimIoLinkSensor, pd_bytes};
use std::time::Duration;

pub struct SimIlr1040 {
    /// What the sensor measures, in its own counts.
    pub distance: i32,
    /// The status byte it sends after its process data.
    pub status: u8,
}

impl Default for SimIlr1040 {
    fn default() -> SimIlr1040 {
        SimIlr1040::new()
    }
}

impl SimIlr1040 {
    pub fn new() -> SimIlr1040 {
        SimIlr1040 {
            distance: 0,
            status: 0,
        }
    }
}

impl SimIoLinkSensor for SimIlr1040 {
    fn identity(&self) -> (u32, u32) {
        let identity = &profile().identity;
        (identity.device_id, identity.vendor_id)
    }

    fn process_data_bytes(&self) -> usize {
        pd_bytes(profile().iolink.pd_in_length).expect("the ILR1040 profile declares bytes")
    }

    fn exchange(&mut self, _period: Duration, process_data: &mut [u8]) -> u8 {
        process_data[..4].copy_from_slice(&self.distance.to_be_bytes());
        process_data[4..].fill(0);
        self.status
    }
}
