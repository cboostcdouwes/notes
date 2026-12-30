//! Everything the realtime part uses from the ring. Devices and the cycle see only this, never an
//! EtherCrab type, so a simulated ring can stand in for the real one below the real device code.
//! The two rings are the modules below this one, each behind a feature; they use nothing of
//! the crate but this file.

#[cfg(feature = "ethercrab")]
pub(crate) mod ethercrab;
#[cfg(feature = "simulated-ring")]
pub(crate) mod sim;

pub use ethercat_port::MailboxError;
use std::time::Duration;

/// Bytes of process data the two rings below carry. The real ring's is fixed at build time; the
/// simulated ring carries as much, and as many devices as the real one does by default, unless
/// a test says otherwise, so that a ring too large for the real one fails in a test.
#[cfg(any(feature = "ethercrab", feature = "simulated-ring"))]
pub(crate) const PDI_LEN: usize = 1024;
/// The devices a ring carries where its machine does not say. The real ring reserves a record per
/// possible device, part of it on the stack of the thread that starts the ring, so a machine with
/// a longer ring states its own number: `EthercrabBus::<64>::with_max_devices(..)`.
#[cfg(any(feature = "ethercrab", feature = "simulated-ring"))]
pub(crate) const DEFAULT_MAX_DEVICES: usize = 16;

/// How long an exchange waits for its frame to come back.
pub(crate) const FRAME_WAITED_FOR: Duration = Duration::from_millis(30);

/// How long after the last frame an output terminal switches its outputs off by itself: the
/// process data watchdog as a Beckhoff output terminal is delivered with it (EL20xx manual;
/// seen on an EL2008, `polymx-demos/RESULTS.md`, 2026-12-28). With the next frame it takes that
/// frame's outputs again.
// Provisional name.
pub const OUTPUTS_LET_GO_AFTER: Duration = Duration::from_millis(100);

pub use ethercat_port::Identity;

/// The working counter one process data exchange comes back with when every device took part,
/// from the process data bytes `(inputs, outputs)` of each device the exchange reaches.
///
/// The exchange is one logical read-write datagram over the whole image. It leaves the ring
/// with a counter of 0, and each device raises it by what the datagram did there: by 1 where it
/// took the device's inputs, by 2 where it brought the device's outputs, so by 3 where both and
/// by nothing at a device without process data. A device that is off the ring, or that does not
/// process the datagram, adds nothing, and the counter comes back short. Seen on real rings: 2
/// for one output terminal alone, and 21 for the PolyMX machine's ring.
#[cfg(any(feature = "ethercrab", feature = "simulated-ring"))]
pub(crate) fn expected_working_counter(
    image_sizes: impl IntoIterator<Item = (usize, usize)>,
) -> u16 {
    let of_a_device = |(inputs, outputs): (usize, usize)| {
        u16::from(inputs > 0) + 2 * u16::from(outputs > 0)
    };
    image_sizes.into_iter().map(of_a_device).sum()
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct BusError(pub String);

/// Why an exchange failed. Plain data, so a failed exchange doesn't allocate on the cycle thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExchangeError {
    /// No frame came back in time.
    NoResponse,
    /// The frame came back, but not every device processed it.
    Incomplete,
    /// Any other bus error.
    Bus,
}

/// The ring is brought up in steps, so each device can configure itself at the step it needs:
/// [`discover`](Bus::discover) leaves it in PRE-OP with mailbox access,
/// [`map_process_data`](Bus::map_process_data) lays out the process image from what the devices
/// then declare, [`go_safe_op`](Bus::go_safe_op) and [`go_op`](Bus::go_op) follow. The steps can
/// be gone through again from `discover` on, from whatever step the ring is at.
pub trait Bus: Send + 'static {
    type Mailbox: BusMailbox;

    /// Whether it simulates its devices. Clients are told.
    fn simulated(&self) -> bool;

    /// What is on the ring, in ring order. Resets every device on it, gives each its address
    /// and leaves the ring in PRE-OP. Only the devices at the `declared` positions take part in
    /// anything after it. Every other device stays in PRE-OP and every later call that names its
    /// position finds no device there.
    fn discover(&mut self, declared: &[u16]) -> Result<Vec<Identity>, BusError>;

    /// Startup only, blocking.
    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError>;

    /// Startup only, blocking.
    fn sdo_write(
        &mut self,
        position: u16,
        index: u16,
        sub: u8,
        data: &[u8],
    ) -> Result<(), MailboxError>;

    /// Startup only, blocking.
    fn register_write(&mut self, position: u16, address: u16, data: &[u8])
    -> Result<(), BusError>;

    /// Lays out the process image from the mappings the devices declare now. Still PRE-OP.
    fn map_process_data(&mut self) -> Result<(), BusError>;

    /// A device can refuse, and the error names it.
    fn go_safe_op(&mut self) -> Result<(), BusError>;

    fn go_op(&mut self) -> Result<(), BusError>;

    /// Process data bytes `(inputs, outputs)` the device at `position` exchanges. Valid after
    /// [`map_process_data`](Bus::map_process_data).
    fn image_sizes(&self, position: u16) -> (usize, usize);

    /// Bytes of process data one exchange carries at most: the inputs and outputs of every
    /// declared device together. The start refuses a ring that needs more.
    fn pdi_len(&self) -> usize;

    /// Devices the bus carries at most, declared or not. The start refuses a longer ring.
    fn max_devices(&self) -> usize;

    /// One process data exchange with the whole ring. An exchange that not every device took
    /// part in is an error: [`ExchangeError::Incomplete`]. Must not allocate.
    fn exchange(&mut self) -> Result<(), ExchangeError>;

    /// Copies the inputs of the last exchange.
    fn read_inputs(&mut self, position: u16, into: &mut [u8]);

    /// Sets the outputs for the next exchange.
    fn write_outputs(&mut self, position: u16, from: &[u8]);

    /// SDO access for the mailbox thread, usable while the cycle runs and until the ring is
    /// set up again.
    fn mailbox(&self) -> Self::Mailbox;
}

/// Access to a device outside the cycle: its objects (SDO) and the registers of its EtherCAT
/// controller. Blocking.
pub trait BusMailbox: Send + 'static {
    /// How many devices are on the ring now, also those that have no address. Nothing on the
    /// ring changes by it. An error where no frame came back.
    fn count_devices(&mut self) -> Result<usize, MailboxError>;

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError>;

    fn sdo_write(
        &mut self,
        position: u16,
        index: u16,
        sub: u8,
        data: &[u8],
    ) -> Result<(), MailboxError>;

    /// So many bytes of the registers of the device's EtherCAT controller, from `address` on.
    /// A bus that gives no access to registers answers with why.
    fn register_read(&mut self, _position: u16, _address: u16, _bytes: usize) -> Result<Vec<u8>, MailboxError> {
        Err(MailboxError::Bus("this bus gives no access to registers".into()))
    }

    /// Writes `data` to the registers of the device's EtherCAT controller, from `address` on.
    fn register_write(&mut self, _position: u16, _address: u16, _data: &[u8]) -> Result<(), MailboxError> {
        Err(MailboxError::Bus("this bus gives no access to registers".into()))
    }
}

#[cfg(all(test, any(feature = "ethercrab", feature = "simulated-ring")))]
mod tests {
    use super::expected_working_counter;

    /// Process data bytes `(inputs, outputs)` of four sorts of device.
    const OUTPUTS_ONLY: (usize, usize) = (0, 1);
    const INPUTS_ONLY: (usize, usize) = (2, 0);
    const BOTH: (usize, usize) = (6, 4);
    const NEITHER: (usize, usize) = (0, 0);

    #[test]
    fn a_device_with_outputs_only_raises_the_counter_by_two() {
        // Measured on a bench ring of a coupler and one EL2008 (`polymx-demos/RESULTS.md`).
        assert_eq!(expected_working_counter([NEITHER, OUTPUTS_ONLY]), 2);
    }

    #[test]
    fn a_device_with_inputs_only_raises_the_counter_by_one() {
        assert_eq!(expected_working_counter([INPUTS_ONLY]), 1);
    }

    #[test]
    fn a_device_with_inputs_and_outputs_raises_the_counter_by_three() {
        assert_eq!(expected_working_counter([BOTH]), 3);
    }

    #[test]
    fn a_device_without_process_data_leaves_the_counter() {
        assert_eq!(expected_working_counter([NEITHER]), 0);
        assert_eq!(expected_working_counter([]), 0);
    }

    #[test]
    fn the_counter_of_a_ring_is_what_its_devices_add_together() {
        let ring = [NEITHER, INPUTS_ONLY, OUTPUTS_ONLY, BOTH, OUTPUTS_ONLY];
        assert_eq!(expected_working_counter(ring), 1 + 2 + 3 + 2);
    }

    #[test]
    fn how_many_bytes_a_device_exchanges_does_not_change_what_it_adds() {
        assert_eq!(expected_working_counter([(1, 1)]), expected_working_counter([(64, 200)]));
    }
}
