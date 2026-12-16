//! JAT devices behind the device interface.

mod ecomodul;
mod ecomodul_sim;

pub use ecomodul::EcomodulFactory;
pub use ecomodul_sim::SimEcomodul;
