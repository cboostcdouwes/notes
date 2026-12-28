//! A simulated ILR1040 on an IO-Link master's port: it reports the identity and sends the
//! process data length of the sensor's port settings.
//!
//! No ILR1040 manual is among the sources. Assumed, not read from one: the process data is the
//! distance as a big-endian 32-bit value, one scaling octet, sent as 0, and a status octet that
//! carries the quality in bits 2-3 and is set by the test as a whole.

use crate::ilr1040::{SETTINGS, STATUS_OCTET};
use crate::{Ilr1040, SimIoLinkSensor, SimulatedSensor, pd_octets};
use std::time::Duration;

pub struct SimIlr1040 {
    /// What the sensor measures, in its own counts.
    pub distance: i32,
    /// The status octet it sends at the end of its process data.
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
        (SETTINGS.device_id, SETTINGS.vendor_id)
    }

    fn process_data_bytes(&self) -> usize {
        pd_octets(SETTINGS.pd_in_length)
    }

    fn exchange(&mut self, _period: Duration, _outputs: &[u8], process_data: &mut [u8]) {
        process_data.fill(0);
        process_data[..4].copy_from_slice(&self.distance.to_be_bytes());
        process_data[STATUS_OCTET] = self.status;
    }
}

impl SimulatedSensor for Ilr1040 {
    fn simulated(&self) -> Box<dyn SimIoLinkSensor> {
        Box::new(SimIlr1040::new())
    }
}
