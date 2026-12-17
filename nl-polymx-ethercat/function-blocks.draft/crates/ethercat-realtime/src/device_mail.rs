//! SDO transfers a device asks for while the cycle runs. The device asks in a period, without
//! waiting; the mailbox thread carries the transfer out; the answer reaches the device in a
//! later period. Both directions are queues of plain, fixed-size data, so neither the asking
//! nor the answer allocates or blocks on the cycle thread.

use ethercat_port::{MailboxError, MailboxWake};

/// The most bytes one such transfer carries, either way.
pub const SDO_BYTES: usize = 32;

/// Why a transfer a device asked for was not carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdoError {
    /// The device refused, with its SDO abort code.
    Abort(u32),
    /// The object holds more than [`SDO_BYTES`] bytes.
    TooLong,
    /// Any error of the bus. The mailbox thread logs it.
    Bus,
}

/// Why [`DeviceIo`](crate::DeviceIo) did not take a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdoRefused {
    /// The device's earlier transfer has no answer yet. A device has one transfer under way.
    Pending,
    /// More than [`SDO_BYTES`] bytes to write.
    TooLong,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Transfer {
    /// The device's place among the configured devices.
    pub slot: u16,
    /// Its ring position.
    pub position: u16,
    pub index: u16,
    pub sub: u8,
    pub write: bool,
    pub len: u8,
    pub data: [u8; SDO_BYTES],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Answer {
    pub slot: u16,
    pub index: u16,
    pub sub: u8,
    /// The bytes of `data` a read returned; 0 for a write.
    pub result: Result<u8, SdoError>,
    pub data: [u8; SDO_BYTES],
}

/// The cycle's end.
pub(crate) struct DeviceMail {
    transfers: rtrb::Producer<Transfer>,
    answers: rtrb::Consumer<Answer>,
    wake: MailboxWake,
}

/// The mailbox thread's end.
pub(crate) struct DeviceMailEnd {
    transfers: rtrb::Consumer<Transfer>,
    answers: rtrb::Producer<Answer>,
    /// The mailbox thread makes itself the thread the cycle's end wakes.
    pub wake: MailboxWake,
}

/// Queues for `devices` devices, each with at most one transfer under way.
pub(crate) fn device_mail(devices: usize) -> (DeviceMail, DeviceMailEnd) {
    let (transfers_in, transfers_out) = rtrb::RingBuffer::new(devices.max(1));
    let (answers_in, answers_out) = rtrb::RingBuffer::new(devices.max(1));
    let wake = MailboxWake::default();
    (
        DeviceMail {
            transfers: transfers_in,
            answers: answers_out,
            wake: wake.clone(),
        },
        DeviceMailEnd {
            transfers: transfers_out,
            answers: answers_in,
            wake,
        },
    )
}

impl DeviceMail {
    pub fn ask(&mut self, transfer: Transfer) {
        self.transfers
            .push(transfer)
            .expect("a device has one transfer under way, and the queue holds one per device");
        self.wake.wake();
    }

    pub fn answer(&mut self) -> Option<Answer> {
        self.answers.pop().ok()
    }
}

impl Drop for DeviceMail {
    /// The mailbox thread then sees that the cycle is gone.
    fn drop(&mut self) {
        self.wake.wake();
    }
}

impl DeviceMailEnd {
    pub fn transfer(&mut self) -> Option<Transfer> {
        self.transfers.pop().ok()
    }

    /// Whether the cycle is gone.
    pub fn abandoned(&self) -> bool {
        self.transfers.is_abandoned()
    }

    pub fn answer(&mut self, transfer: &Transfer, read: Result<Vec<u8>, MailboxError>) {
        let mut data = [0; SDO_BYTES];
        let result = match read {
            Ok(bytes) if bytes.len() > SDO_BYTES => Err(SdoError::TooLong),
            Ok(bytes) => {
                data[..bytes.len()].copy_from_slice(&bytes);
                Ok(bytes.len() as u8)
            }
            Err(MailboxError::Abort(code)) => Err(SdoError::Abort(code)),
            Err(error) => {
                log::warn!(
                    "position {}: SDO {:#06X}:{:02X} for its driver: {error}",
                    transfer.position,
                    transfer.index,
                    transfer.sub
                );
                Err(SdoError::Bus)
            }
        };
        // The cycle is gone when its end is: nobody waits for the answer then.
        let _ = self.answers.push(Answer {
            slot: transfer.slot,
            index: transfer.index,
            sub: transfer.sub,
            result,
            data,
        });
    }
}
