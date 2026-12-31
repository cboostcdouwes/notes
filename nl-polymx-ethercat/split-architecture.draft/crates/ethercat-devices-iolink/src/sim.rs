//! The device on a simulated master's port.

use crate::{SensorTable, pd_octets};
use std::any::Any;
use std::time::Duration;

/// A device plugged into a simulated master's port. Written from the device's documented
/// behaviour.
pub trait SimIoLinkSensor: Send + Any {
    /// `(device_id, vendor_id)` the device reports to the master.
    fn identity(&self) -> (u32, u32);

    /// Octets of input process data the device sends.
    fn process_data_bytes(&self) -> usize;

    /// One exchange while its port is in operation: fills the input process data. `outputs` is
    /// the output process data the master carries for the port, empty where it carries none.
    /// Must not allocate.
    fn exchange(&mut self, period: Duration, outputs: &[u8], process_data: &mut [u8]);
}

/// A simulated device that does nothing but send its input process data.
pub struct SimTableSensor {
    identity: (u32, u32),
    /// The input process data as the device sends it, set by a test.
    pub process_data: Vec<u8>,
}

impl SimTableSensor {
    pub fn new(sensor: &SensorTable) -> SimTableSensor {
        let settings = sensor.settings;
        SimTableSensor {
            identity: (settings.device_id, settings.vendor_id),
            process_data: vec![0; pd_octets(settings.pd_in_length)],
        }
    }
}

impl SimIoLinkSensor for SimTableSensor {
    fn identity(&self) -> (u32, u32) {
        self.identity
    }

    fn process_data_bytes(&self) -> usize {
        self.process_data.len()
    }

    fn exchange(&mut self, _period: Duration, _outputs: &[u8], process_data: &mut [u8]) {
        process_data.copy_from_slice(&self.process_data);
    }
}
