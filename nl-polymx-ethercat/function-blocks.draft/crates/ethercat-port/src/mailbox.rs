//! SDO access outside the cycle. Neither end runs on the cycle thread, so plain std channels
//! serve: a bounded request queue, and a reply channel per request.

use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, Thread};

pub type SdoReply = Result<Vec<u8>, MailboxError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailboxError {
    /// The request queue is full; the request was not sent.
    Full,
    /// The mailbox thread has ended.
    Closed,
    NoSuchDevice,
    /// The device refused, with its SDO abort code.
    Abort(u32),
    Bus(String),
}

impl std::fmt::Display for MailboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MailboxError::Full => f.write_str("the mailbox queue is full"),
            MailboxError::Closed => f.write_str("the mailbox thread has ended"),
            MailboxError::NoSuchDevice => f.write_str("no device at that ring position"),
            MailboxError::Abort(code) => write!(f, "SDO abort {code:#010x}"),
            MailboxError::Bus(error) => write!(f, "bus: {error}"),
        }
    }
}

impl std::error::Error for MailboxError {}

/// A read-only SDO request. Clients get no write path.
pub struct MailboxRequest {
    pub device: u16,
    pub index: u16,
    pub sub: u8,
    pub reply: SyncSender<SdoReply>,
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
    /// Queues an SDO upload without blocking. Each accepted request gets exactly one reply on
    /// the returned receiver; a receiver that disconnects without one means the thread ended.
    pub fn sdo_read(
        &self,
        device: u16,
        index: u16,
        sub: u8,
    ) -> Result<Receiver<SdoReply>, MailboxError> {
        let (reply, receiver) = mpsc::sync_channel(1);
        match self.requests.try_send(MailboxRequest {
            device,
            index,
            sub,
            reply,
        }) {
            Ok(()) => {
                self.wake.wake();
                Ok(receiver)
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
