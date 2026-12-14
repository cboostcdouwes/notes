//! Beckhoff devices behind the device interface.

mod ek1960;
mod ek1960_sim;
mod el6224;
mod el6224_sim;
mod terminal;

pub use ek1960::{Ek1960Factory, STOP};
pub use ek1960_sim::SimEk1960;
pub use el6224::{El6224Factory, IoLinkSensor, PortSettings, pd_bytes};
pub use el6224_sim::{SimEl6224, SimIoLinkSensor};
pub use terminal::{SimTerminal, Terminals};
