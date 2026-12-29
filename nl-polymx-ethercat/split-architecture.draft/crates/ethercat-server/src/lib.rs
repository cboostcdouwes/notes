//! What is the same in every machine's `main`: the command line, and the start of everything
//! once the machine's configuration is built.
//!
//! A machine's `main` shows how the machine is built: it parses the [`Arguments`], reads its
//! machine file, makes the configuration of the file's devices and signals, adds the function
//! blocks it writes itself and those the file names, and calls [`run`]. `run` is given values
//! only; it calls nothing of the machine's back.

#![forbid(unsafe_code)]

mod arguments;
#[cfg(feature = "describe")]
mod describe;
mod missed_deadlines;
mod running;
#[cfg_attr(not(feature = "simulated-ring"), path = "no_simulated.rs")]
mod simulated;

pub use arguments::Arguments;
/// What gives [`Arguments`] its `parse`.
pub use clap::Parser;
pub use running::{RunError, run};
pub use simulated::SimulatedRing;
