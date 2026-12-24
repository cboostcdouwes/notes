//! The device on a simulated master's port.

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
