//! JAT devices behind the device interface.

mod ecomodul;
mod ecomodul_sim;

pub use ecomodul::{
    AxisConfig, AxisWiring, EcomodulConfig, EcomodulFactory, EndStopCurrent, HomingConfig,
    InputSwitch, InputSwitches,
};
pub use ecomodul_sim::SimEcomodul;
