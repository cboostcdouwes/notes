//! Servo drives behind the device interface, one module per drive, and what their drivers share.
//!
//! With the feature `simulated-ring` each drive has its simulated device, in its module's
//! `sim.rs`. A build without the feature holds none of those files.

#![forbid(unsafe_code)]

mod axis;
mod cia402;
#[cfg(feature = "simulated-ring")]
mod cia402_sim;
mod drive;
pub mod ecomodul;
#[cfg(feature = "simulated-ring")]
mod homing_sim;
pub mod ix7nh;
mod limits;
mod objects;
mod process_data;
