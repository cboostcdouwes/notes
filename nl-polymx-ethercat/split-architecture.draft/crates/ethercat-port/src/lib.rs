//! The port: the whole contract between the realtime part and a front end.
//!
//! One fixed [`Description`], commands in, the latest [`State`] and a sequence of [`Event`]s out,
//! plus a mailbox for SDO access outside the cycle. Only owned, plain data crosses. The cycle
//! thread's end ([`CycleEnd`]) is wait-free and allocation-free; that property is the reason for
//! the port's shape.
//!
//! The enums that are `#[non_exhaustive]` can get new values: a `match` on
//! one says what a value it does not know means. What a driver has to handle, such as
//! [`AxisCommand`], is not marked.

#![forbid(unsafe_code)]

mod channels;
mod mailbox;
mod types;

pub use channels::{Capacities, Commands, CycleEnd, Events, Full, Taken, Update, Updates, Waited, port};
pub use mailbox::{
    Answered, EEPROM_INTERFACE_REGISTERS, Mailbox, MailboxEnd, MailboxError, MailboxRequest, MailboxWake,
    SdoReply, Transfer, WakesWhenDropped, mailbox,
};
pub use types::*;

/// The front end's end of the port. Exactly one exists; it is not `Clone`.
pub struct Port {
    pub description: std::sync::Arc<Description>,
    pub commands: Commands,
    pub updates: Updates,
    pub mailbox: Mailbox,
}
