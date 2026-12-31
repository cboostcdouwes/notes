//! What is the same in every machine's `main`: the command line, and the start of everything
//! once the machine's configuration is built.
//!
//! A machine's `main` shows how the machine is built: it parses the [`Arguments`], reads its
//! machine file, makes the configuration of the file's devices and signals, adds the function
//! blocks it writes itself and those the file names, and calls [`run`], which does the rest of what
//! the file states, its combined axes among it. `run` calls one thing of
//! the machine's back: the function that makes its extra gRPC services, once the front end they
//! work on has started.

#![forbid(unsafe_code)]

mod arguments;
mod combined_axes;
mod control_losses;
#[cfg(feature = "describe")]
mod describe;
mod falling_behind;
mod machine_changes;
mod running;
#[cfg_attr(not(feature = "simulated-ring"), path = "no_simulated.rs")]
mod simulated;
mod written_log;

pub use arguments::Arguments;
/// What gives [`Arguments`] its `parse`.
pub use clap::Parser;
pub use combined_axes::add_combined_axes;
/// What the function that makes a machine's extra services returns.
pub use ethercat_grpc::ExtraServices;
pub use running::{RunError, run};
pub use simulated::SimulatedRing;
