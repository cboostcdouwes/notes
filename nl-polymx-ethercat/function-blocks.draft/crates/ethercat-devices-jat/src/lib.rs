//! JAT devices behind the device interface.

mod ecomodul;
mod ecomodul_faults;
mod ecomodul_sim;

pub use ecomodul::{
    AxisConfig, AxisWiring, EcomodulConfig, EcomodulFactory, EndStopCurrent, HomingConfig,
    InputSwitch, InputSwitches,
};
pub use ecomodul_faults::ERRORS;
pub use ecomodul_sim::SimEcomodul;
