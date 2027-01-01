//! Records a machine while its server is in normal use, and plays the recording back. One file holds
//! what goes over the ring and what clients read, both by the period of the cycle.
//!
//! - `recorder`: what a server starts to be recorded.
//! - `ring`: the bus whose calls are recorded.
//! - `readings`: what clients read, as lines and back.
//! - `lines`: the lines on their way to the file.
//! - `recording`: the file read, and the reading of every target at any period of it.
//! - `ring_lines`: what went over the ring at any period of it.
//! - `clock`: where the playback is, and the controls that change it.
//! - `play`: the gRPC interface, served from a recording.

#![forbid(unsafe_code)]

mod clock;
mod lines;
mod play;
mod readings;
mod recorder;
mod recording;
mod ring;
mod ring_lines;

#[cfg(test)]
mod properties;

pub use clock::Control;
pub use play::{PlayError, play};
pub use recorder::Recorder;
pub use recording::{ReadError, Recording};
pub use ring::{RecordedBus, RecordedMailbox};
