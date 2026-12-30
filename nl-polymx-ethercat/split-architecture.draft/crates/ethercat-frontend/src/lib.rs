//! The generic front end: what stands between the port and the clients, whatever protocol they
//! speak.
//!
//! - `pump`: the one thread that reads the port. It gives each client the outcomes of its own
//!   commands and the values it asked for, and nothing else.
//! - `client`: a client's connection to the pump. A transport holds one per connection; a
//!   machine's own services and a test hold one too.
//! - `targets`: abstractions, targets the machine's crate makes of the machine's own targets.
//!   A machine that has none passes none.
//! - `log_allowance`: how many lines in the log one thing gets, for whoever logs above the port.
//!
//! A command is submitted by its caller; values and outcomes come through the pump thread.
//! Nothing here may protect the machine: that is a function block's work, below the port.

#![forbid(unsafe_code)]

mod client;
mod log_allowance;
mod pump;
pub mod targets;

pub use client::{CYCLE_DISPLAY_GROUP, Client, ClientLimits, Clients, DescribedMachine, Message, NotGiven};
pub use log_allowance::LogAllowance;
pub use pump::{StartError, described, start};
