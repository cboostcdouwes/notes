//! SDO access outside the cycle. Neither end runs on the cycle thread, so a plain std channel
//! serves as the bounded request queue. A request carries what its reply is handed to: a
//! channel of the requester's, or whatever lets it wait without a thread.

use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, Thread};

pub type SdoReply = Result<Vec<u8>, MailboxError>;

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
}

/// What a transfer's reply is handed to, on the mailbox thread. It must not block.
pub type Answered = Box<dyn FnOnce(SdoReply) + Send>;

/// One SDO transfer with a device: a read of an object, or a write of `write` to it.
pub struct MailboxRequest {
    pub device: u16,
    pub index: u16,
    pub sub: u8,
    /// The bytes to write to the object; `None` reads it.
    pub write: Option<Vec<u8>>,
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
    wake: MailboxWake,
}

impl Drop for Mailbox {
    /// The mailbox thread then sees whether any requester is left.
    fn drop(&mut self) {
        self.wake.wake();
    }
}

impl Mailbox {
    /// Queues a read of an object without blocking. Each accepted request gets exactly one
    /// reply on the returned receiver; a receiver that disconnects without one means the thread
    /// ended.
    pub fn sdo_read(
        &self,
        device: u16,
        index: u16,
        sub: u8,
    ) -> Result<Receiver<SdoReply>, MailboxError> {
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
        self.transfer(device, index, sub, write, Box::new(answered))?;
        Ok(receiver)
    }

    /// Queues a read of an object, or a write of `write` to it, without blocking, and hands the
    /// reply to `answered` on the mailbox thread: for a requester that waits without a thread of
    /// its own. Each accepted request is answered exactly once, or `answered` is dropped
    /// uncalled because the thread ended.
    pub fn transfer(
        &self,
        device: u16,
        index: u16,
        sub: u8,
        write: Option<Vec<u8>>,
        answered: Answered,
    ) -> Result<(), MailboxError> {
        match self.requests.try_send(MailboxRequest { device, index, sub, write, answered }) {
            Ok(()) => {
                self.wake.wake();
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
    let mailbox = Mailbox {
        requests,
        wake: wake.clone(),
    };
    let end = MailboxEnd {
        requests: receiver,
        wake,
    };
    (mailbox, end)
}
