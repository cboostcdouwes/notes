//! A one-off tool, not part of the server: it records what the realtime part asks of a ring
//! and what the ring answers, and compares two such recordings. Its only hook into the realtime
//! part is the [`Bus`](ethercat_realtime::Bus) trait: [`Recording`] wraps any bus.
//!
//! Beside that it records what the drives' drivers are called with while the machine's server
//! runs ([`DriverRecording`]), and gives such a recording to the drivers of another build
//! ([`replay`]).

#![forbid(unsafe_code)]

mod compare;
mod driver_calls;
mod driver_recording;
pub mod polymx;
mod record;
mod recording;
mod replay;

pub use compare::{Comparison, Difference, Kind, Side, compare};
pub use driver_recording::{DriverRecording, Recorded, RecordingWriter};
pub use record::{Call, ParseError, Record, Step, Trace};
pub use recording::{Recording, RecordingMailbox, TraceHandle, Until};
pub use replay::{Otherwise, Replayed, replay};
