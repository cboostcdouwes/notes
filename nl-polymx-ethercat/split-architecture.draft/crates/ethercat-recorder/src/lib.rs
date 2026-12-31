//! Records a machine in two places, and plays both recordings back together: what a running server
//! tells its clients, on the same gRPC interface, and what goes over its ring, as lines beside it.
//!
//! - `recording`: the file, and the reading of every target at any period of it.
//! - `record`: the client that makes the file.
//! - `clock`: where the playback is, and the controls that change it.
//! - `play`: the interface, served from a recording.
//! - `ring`: the bus that records what goes over it, which the server puts around its own.
//! - `ring_lines`: such a recording read, and which of its lines the playback is at.

#![forbid(unsafe_code)]

mod clock;
mod play;
mod record;
mod recording;
mod ring;
mod ring_lines;

#[cfg(test)]
mod properties;

pub use clock::Control;
pub use play::{PlayError, play};
pub use record::{RecordError, record};
pub use recording::{ReadError, Recording};
pub use ring::{RecordedBus, RecordedMailbox, RingRecording};
pub use ring_lines::RingLines;
