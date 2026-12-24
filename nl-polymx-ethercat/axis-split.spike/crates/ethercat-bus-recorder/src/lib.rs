//! A one-off tool, not part of the server: it records what the realtime part asks of a ring
//! and what the ring answers, and compares two such recordings. Its only hook into the realtime
//! part is the [`Bus`](ethercat_realtime::Bus) trait: [`Recording`] wraps any bus.

#![forbid(unsafe_code)]

mod compare;
pub mod polymx;
mod record;
mod recording;

pub use compare::{Comparison, Difference, Kind, Side, compare};
pub use record::{Call, ParseError, Record, Step, Trace};
pub use recording::{Recording, RecordingMailbox, TraceHandle, Until};
