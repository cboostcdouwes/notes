//! What every front end needs, whatever protocol it serves:
//!
//! - [`SharedPort`]: the one port of the realtime part, shared by any number of clients.
//! - [`guards`]: ready-made function blocks that refuse clients' commands, added to a machine's
//!   configuration before the start.

#![forbid(unsafe_code)]

pub mod guards;
mod shared_port;

pub use shared_port::{ChangeNotice, ChangeNotices, ClientLimits, NoOutcome, SharedPort};
