//! Beckhoff devices behind the device interface.

#![forbid(unsafe_code)]

mod ek1960;
mod ek1960_sim;
#[cfg(feature = "iolink")]
mod el6224;
#[cfg(feature = "iolink")]
mod el6224_sim;
mod terminal;

pub use ek1960::{Ek1960Config, Ek1960Factory, Ek1960Wiring, EntryAddress};
pub use ek1960_sim::SimEk1960;
#[cfg(feature = "iolink")]
pub use el6224::{El6224Config, El6224Factory, Fitted, Port};
#[cfg(feature = "iolink")]
pub use el6224_sim::SimEl6224;
pub use terminal::{Channel, NoConfig, SimTerminal, Terminals};
