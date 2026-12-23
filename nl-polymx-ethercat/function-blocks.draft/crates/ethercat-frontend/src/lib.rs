//! What every front end needs, whatever protocol it serves: [`SharedPort`], the one port of the
//! realtime part, shared by any number of clients.

#![forbid(unsafe_code)]

mod shared_port;

pub use shared_port::{ChangeNotice, ChangeNotices, ClientLimits, NoOutcome, SharedPort};
