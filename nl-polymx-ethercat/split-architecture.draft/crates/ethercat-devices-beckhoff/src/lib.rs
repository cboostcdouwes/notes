//! Beckhoff devices behind the device interface.
//!
//! With the feature `simulated-ring` each device has its simulated device, in a file named
//! `*_sim.rs`. A build without the feature holds none of those files.

#![forbid(unsafe_code)]

mod ek1960;
#[cfg(feature = "simulated-ring")]
mod ek1960_sim;
#[cfg(feature = "iolink")]
mod el6224;
#[cfg(all(feature = "iolink", feature = "simulated-ring"))]
mod el6224_sim;
mod terminal;

pub use ek1960::{BLOCK_DIAGNOSIS, Ek1960Config, Ek1960Factory, Ek1960Wiring, EntryAddress};
#[cfg(feature = "simulated-ring")]
pub use ek1960_sim::SimEk1960;
#[cfg(feature = "iolink")]
pub use el6224::{El6224Config, El6224Factory, Fitted, Port};
#[cfg(all(feature = "iolink", feature = "simulated-ring"))]
pub use el6224_sim::SimEl6224;
#[cfg(feature = "simulated-ring")]
pub use terminal::SimTerminal;
pub use terminal::{Channel, NoConfig, Terminals};
