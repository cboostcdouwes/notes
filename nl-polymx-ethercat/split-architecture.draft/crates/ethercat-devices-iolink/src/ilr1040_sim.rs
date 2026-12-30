//! A simulated ILR1040 on an IO-Link master's port. It sends the six octets the sensor's manual
//! describes on page 5: a signed 32-bit count, highest octet first; a scale octet; an octet of
//! flags with the two switching signals in bits 0 and 1 and the quality in bits 2 and 3.
//!
//! The identity is the one the fitted sensors report, not the manual's. Nothing here is read from
//! the driver, so that a mistake there shows.

use crate::{Ilr1040, SimIoLinkSensor, SimulatedSensor};
use std::time::Duration;

const VENDOR_ID: u32 = 1062;
const DEVICE_ID: u32 = 8_019_003;

/// The sensor's unit is the meter, so its count is in millimeters.
const SCALE: i8 = -3;

/// What a simulated ILR1040 measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimDistance {
    Millimeters(i32),
    /// Something nearer than the sensor can measure.
    TooNear,
    /// Something farther away than it can measure.
    TooFar,
    NoMeasurement,
}

impl SimDistance {
    fn count(self) -> i32 {
        match self {
            SimDistance::Millimeters(count) => count,
            SimDistance::TooNear => -2_147_483_640,
            SimDistance::TooFar => 2_147_483_640,
            SimDistance::NoMeasurement => 2_147_483_644,
        }
    }
}

/// A simulated ILR1040, set by a test.
pub struct SimIlr1040 {
    pub distance: SimDistance,
    pub switching: [bool; 2],
    /// 0 insufficient to 3 excellent.
    pub quality: u8,
}

impl Default for SimIlr1040 {
    fn default() -> SimIlr1040 {
        SimIlr1040::new()
    }
}

impl SimIlr1040 {
    pub fn new() -> SimIlr1040 {
        SimIlr1040 {
            distance: SimDistance::Millimeters(0),
            switching: [false; 2],
            quality: 0,
        }
    }
}

impl SimIoLinkSensor for SimIlr1040 {
    fn identity(&self) -> (u32, u32) {
        (DEVICE_ID, VENDOR_ID)
    }

    fn process_data_bytes(&self) -> usize {
        6
    }

    fn exchange(&mut self, _period: Duration, _outputs: &[u8], process_data: &mut [u8]) {
        let [first, second] = self.switching.map(u8::from);
        process_data[..4].copy_from_slice(&self.distance.count().to_be_bytes());
        process_data[4] = SCALE as u8;
        process_data[5] = first | second << 1 | (self.quality & 0b11) << 2;
    }
}

impl SimulatedSensor for Ilr1040 {
    fn simulated(&self) -> Box<dyn SimIoLinkSensor> {
        Box::new(SimIlr1040::new())
    }
}
