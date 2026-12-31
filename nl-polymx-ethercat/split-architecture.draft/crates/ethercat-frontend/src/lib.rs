//! The generic front end: what stands between the port and the clients, whatever protocol they
//! speak.
//!
//! - `pump`: the one thread that reads the port. It answers each call with what came of its own
//!   commands, tells each follow the readings of its own targets, and nothing else.
//! - `client`: the handle a transport, a machine's own services and a test each hold, and what
//!   its calls give.
//! - `targets`: abstractions, targets the machine's crate makes of the machine's own targets.
//!   A machine that has none passes none.
//! - `combined_axis`: the abstraction every machine can have, several axes as one.
//! - `explanation`: why a command was rejected, in a sentence for a person.
//! - `command_log`: the line in the log for the commands of each call.
//! - `log_allowance`: how many lines in the log one thing gets, for whoever logs above the port.
//! - `fault_code`: the code an axis reports, from the number its part reads.
//!
//! A command is submitted by its caller; values and outcomes come through the pump thread.
//! Nothing here may protect the machine: that is a function block's work, below the port.

#![forbid(unsafe_code)]

mod client;
pub mod combined_axis;
mod command_log;
mod explanation;
mod fault_code;
mod log_allowance;
mod pump;
pub mod targets;

pub use client::{
    Answer, CYCLE_DISPLAY_GROUP, ClientLimits, Clients, DescribedMachine, FollowedReadings, NotQueued, QueuedCommands,
    Told,
};
pub use explanation::{block_name, explanation};
pub use fault_code::fault_code;
pub use log_allowance::{HeldBack, LogAllowance, LogAllowances};
pub use pump::{StartError, described, start};
