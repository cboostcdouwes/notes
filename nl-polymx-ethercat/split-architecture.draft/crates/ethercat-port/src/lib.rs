//! The port: the whole contract between the realtime part and a front end.
//!
//! One fixed [`Description`], commands in, the latest [`State`] and a sequence of [`Event`]s out,
//! plus a mailbox for SDO access outside the cycle. Only owned, plain data crosses. The cycle
//! thread's end ([`CycleEnd`]) is wait-free and allocation-free; that property is the reason for
//! the port's shape.
//!
//! A new value of an enum is a breaking release of this crate: the compiler then names every
//! `match` that lacks it, in a driver, a front end and a machine's own code. Only [`Event`] is
//! `#[non_exhaustive]`, for a new event and for a new field of one.

#![forbid(unsafe_code)]

mod channels;
mod mailbox;
mod types;

pub use channels::{Capacities, Commands, CycleEnd, Events, Full, QueuedCommand, Update, Updates, port};
pub use mailbox::{
    Answered, EEPROM_INTERFACE_REGISTERS, Mailbox, MailboxEnd, MailboxError, MailboxRequest, MailboxWake, SdoReply,
    Transfer, WakesWhenDropped, mailbox,
};
pub use types::*;

/// The front end's end of the port. Exactly one exists; it is not `Clone`.
pub struct Port {
    pub description: std::sync::Arc<Description>,
    pub commands: Commands,
    pub updates: Updates,
    pub mailbox: Mailbox,
}
