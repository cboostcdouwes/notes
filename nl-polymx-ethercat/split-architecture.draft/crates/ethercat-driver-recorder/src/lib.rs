//! Records what the drives' drivers are called with while the PolyMX machine's server runs
//! ([`DriverRecording`]), and gives such a recording to the drivers of another build ([`replay`]).

#![forbid(unsafe_code)]

mod driver_calls;
mod driver_recording;
pub mod polymx;
mod replay;

pub use driver_recording::{DriverRecording, Recorded, RecordingWriter};
pub use replay::{Otherwise, Replayed, replay};
