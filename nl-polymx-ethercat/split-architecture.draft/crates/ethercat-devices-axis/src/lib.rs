//! Servo drives behind the device interface, one module per drive, and what their drivers share.
//!
//! With the feature `simulated-ring` each drive has its simulated device, in its module's
//! `sim.rs`. A build without the feature holds none of those files.

#![forbid(unsafe_code)]

mod cia402;
// Provisional name.
mod commanded;
mod given_up;
// Provisional name.
mod interface;
// Provisional name.
mod limits;
// Provisional name.
mod power;
pub mod ecomodul;
pub mod ix7nh;
