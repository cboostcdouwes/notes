//! Access to a device outside the cycle: the objects of its dictionary (SDO) and the registers of
//! its EtherCAT controller. Neither end runs on the cycle thread, so a plain std channel serves
//! as the bounded request queue. A request carries what its reply is handed to: a channel of
//! the requester's, or whatever lets it wait without a thread.

use std::ops::RangeInclusive;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, Thread};

pub type SdoReply = Result<Vec<u8>, MailboxError>;

/// The registers of an EtherCAT controller through which its EEPROM is read and written
/// (ETG.1000.4, the register description: EEPROM interface, 0x0500 to 0x050F). The EEPROM holds
/// what the device is to the ring; a write through these registers can change that for good.
pub const EEPROM_INTERFACE_REGISTERS: RangeInclusive<u16> = 0x0500..=0x050F;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MailboxError {
    /// The request was not sent.
    #[error("the mailbox queue is full")]
    Full,
    #[error("the mailbox thread has ended")]
    Closed,
    #[error("no device at that ring position")]
    NoSuchDevice,
    /// The device refused, with its SDO abort code.
    #[error("SDO abort {0:#010x}")]
    Abort(u32),
    #[error("bus: {0}")]
    Bus(String),
    /// The write would reach [`EEPROM_INTERFACE_REGISTERS`]. It was not sent.
    #[error("a write to the registers of the EEPROM interface is refused")]
    EepromInterface,
}

/// What a transfer's reply is handed to, on the mailbox thread. It must not block.
pub type Answered = Box<dyn FnOnce(SdoReply) + Send>;

/// What a transfer does with a device. The reply of a read is what was read; of a write that
/// was carried out it is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transfer {
    ReadObject {
        index: u16,
        sub: u8,
    },
    WriteObject {
        index: u16,
        sub: u8,
        data: Vec<u8>,
    },
    /// So many bytes of the registers of the device's EtherCAT controller, from `address` on.
    ReadRegisters {
        address: u16,
        bytes: usize,
    },
    /// `data` to the registers of the device's EtherCAT controller, from `address` on.
    WriteRegisters {
        address: u16,
        data: Vec<u8>,
    },
}

impl Transfer {
    /// Whether the transfer writes a register of the EEPROM interface.
    fn writes_the_eeprom_interface(&self) -> bool {
        let Transfer::WriteRegisters { address, data } = self else { return false };
        let last = usize::from(*address) + data.len().saturating_sub(1);
        !data.is_empty()
            && *address <= *EEPROM_INTERFACE_REGISTERS.end()
            && last >= usize::from(*EEPROM_INTERFACE_REGISTERS.start())
    }
}

/// One transfer with a device.
pub struct MailboxRequest {
    pub device: u16,
    pub transfer: Transfer,
    /// Called with the reply. Dropped uncalled when the mailbox thread ends first.
    pub answered: Answered,
}

/// Wakes the mailbox thread, which sleeps while nothing asks it for a transfer. Whoever queues
/// work for that thread, or stops being a source of it, calls [`wake`](Self::wake) afterwards.
#[derive(Clone, Default)]
pub struct MailboxWake(Arc<OnceLock<Thread>>);

impl MailboxWake {
    /// Makes the calling thread the one that is woken. The first call counts.
    pub fn serve_here(&self) {
        let _ = self.0.set(thread::current());
    }

    /// Never blocks.
    pub fn wake(&self) {
        if let Some(server) = self.0.get() {
            server.unpark();
        }
    }
}

/// The front end's end. Cloning it is harmless: the queue has many producers.
#[derive(Clone)]
pub struct Mailbox {
    requests: SyncSender<MailboxRequest>,
    /// Last field, so it is dropped after `requests`: the woken mailbox thread then sees
    /// whether any requester is left.
    wake: WakesWhenDropped,
}

/// Wakes the mailbox thread when it is dropped: the last field of a source of work for that
/// thread, so that the thread then sees that the source is gone.
#[derive(Clone)]
pub struct WakesWhenDropped(pub MailboxWake);

impl Drop for WakesWhenDropped {
    fn drop(&mut self) {
        self.0.wake();
    }
}

impl Mailbox {
    /// Queues a read of an object without blocking. Each accepted request gets exactly one
    /// reply on the returned receiver; a receiver that disconnects without one means the thread
    /// ended.
    pub fn sdo_read(&self, device: u16, index: u16, sub: u8) -> Result<Receiver<SdoReply>, MailboxError> {
        self.waited_for(device, index, sub, None)
    }

    /// Queues a write of `data` to an object without blocking, answered as a read is; the reply
    /// of a write that was carried out is empty.
    pub fn sdo_write(
        &self,
        device: u16,
        index: u16,
        sub: u8,
        data: Vec<u8>,
    ) -> Result<Receiver<SdoReply>, MailboxError> {
        self.waited_for(device, index, sub, Some(data))
    }

    /// A transfer whose reply the requester waits for on a channel of its own.
    fn waited_for(
        &self,
        device: u16,
        index: u16,
        sub: u8,
        write: Option<Vec<u8>>,
    ) -> Result<Receiver<SdoReply>, MailboxError> {
        let (reply, receiver) = mpsc::sync_channel(1);
        // The requester may have given up waiting; its reply then has no reader.
        let answered = move |answer| drop(reply.send(answer));
        let transfer = match write {
            Some(data) => Transfer::WriteObject { index, sub, data },
            None => Transfer::ReadObject { index, sub },
        };
        self.transfer(device, transfer, Box::new(answered))?;
        Ok(receiver)
    }

    /// Queues a transfer without blocking, and hands the reply to `answered` on the mailbox
    /// thread: for a requester that waits without a thread of its own. Each accepted request
    /// is answered exactly once, or `answered` is dropped uncalled because the thread ended.
    ///
    /// A write that would reach [`EEPROM_INTERFACE_REGISTERS`] is refused here, for every
    /// requester alike, and not queued.
    pub fn transfer(&self, device: u16, transfer: Transfer, answered: Answered) -> Result<(), MailboxError> {
        if transfer.writes_the_eeprom_interface() {
            return Err(MailboxError::EepromInterface);
        }
        match self.requests.try_send(MailboxRequest { device, transfer, answered }) {
            Ok(()) => {
                self.wake.0.wake();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err(MailboxError::Full),
            Err(TrySendError::Disconnected(_)) => Err(MailboxError::Closed),
        }
    }
}

/// The mailbox thread's end.
pub struct MailboxEnd {
    pub requests: Receiver<MailboxRequest>,
    pub wake: MailboxWake,
}

pub fn mailbox(capacity: usize) -> (Mailbox, MailboxEnd) {
    let (requests, receiver) = mpsc::sync_channel(capacity);
    let wake = MailboxWake::default();
    let mailbox = Mailbox { requests, wake: WakesWhenDropped(wake.clone()) };
    let end = MailboxEnd { requests: receiver, wake };
    (mailbox, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_of(address: u16, bytes: usize) -> Transfer {
        Transfer::WriteRegisters { address, data: vec![0; bytes] }
    }

    #[test]
    fn a_write_that_reaches_a_register_of_the_eeprom_interface_is_refused_and_not_queued() {
        let (mailbox, end) = mailbox(4);
        let (first, last) = (*EEPROM_INTERFACE_REGISTERS.start(), *EEPROM_INTERFACE_REGISTERS.end());
        // Within it, at both ends, and from before it into it.
        for reaching in [write_of(first, 1), write_of(last, 1), write_of(first + 2, 2), write_of(first - 1, 2)] {
            let refused = mailbox.transfer(0, reaching.clone(), Box::new(drop));
            assert_eq!(refused, Err(MailboxError::EepromInterface), "{reaching:?}");
        }
        assert!(end.requests.try_recv().is_err());
    }

    #[test]
    fn a_mailbox_thread_that_sleeps_is_woken_to_the_end_of_its_last_requester() {
        // Whether the thread looks between the two steps of a drop is a matter of moments, so it
        // is tried many times.
        for round in 0..5_000 {
            let (mailbox, end) = mailbox(1);
            let (sleeps, slept) = mpsc::channel();
            let (ended, end_told) = mpsc::channel();
            thread::spawn(move || {
                end.wake.serve_here();
                while let Err(mpsc::TryRecvError::Empty) = end.requests.try_recv() {
                    let _ = sleeps.send(());
                    thread::park();
                }
                let _ = ended.send(());
            });
            slept.recv().unwrap();
            drop(mailbox);
            let told = end_told.recv_timeout(std::time::Duration::from_secs(2));
            assert!(told.is_ok(), "round {round}: the thread sleeps on");
        }
    }

    #[test]
    fn a_write_beside_the_eeprom_interface_and_any_read_are_queued() {
        let (mailbox, end) = mailbox(4);
        let (first, last) = (*EEPROM_INTERFACE_REGISTERS.start(), *EEPROM_INTERFACE_REGISTERS.end());
        let beside = [
            write_of(first - 2, 2),
            write_of(last + 1, 4),
            Transfer::ReadRegisters { address: first, bytes: 4 },
            Transfer::WriteObject { index: first, sub: 0, data: vec![0; 2] },
        ];
        for transfer in beside {
            assert_eq!(mailbox.transfer(0, transfer.clone(), Box::new(drop)), Ok(()), "{transfer:?}");
            assert_eq!(end.requests.try_recv().map(|queued| queued.transfer), Ok(transfer));
        }
    }
}
