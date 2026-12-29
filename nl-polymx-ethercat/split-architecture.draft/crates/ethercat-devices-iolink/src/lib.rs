//! IO-Link devices, as the driver of an IO-Link master needs them. The master is the device on
//! the ring; what is plugged into its ports is not on the ring at all. A master's driver knows
//! its own image and settings objects and takes everything about the device on a port through
//! [`IoLinkSensor`]: this crate names no master.
//!
//! The device models live here too: those of the IO-Link Smart Sensor Profile as
//! [`smart_sensor::ProfileSensor`], the others each in a module of their own.
//!
//! With the feature `simulated-ring` each model has its simulated device, in a file named
//! `*sim.rs`. A build without the feature holds none of those files.

#![forbid(unsafe_code)]

mod ilr1040;
mod ilr1040_profile;
#[cfg(feature = "simulated-ring")]
mod ilr1040_profile_sim;
#[cfg(feature = "simulated-ring")]
mod ilr1040_sim;
mod sensor;
#[cfg_attr(not(feature = "simulated-ring"), path = "no_sim.rs")]
mod sim;
pub mod smart_sensor;

pub use ilr1040::Ilr1040;
pub use ilr1040_profile::Ilr1040ByProfile;
#[cfg(feature = "simulated-ring")]
pub use ilr1040_sim::SimIlr1040;
pub use sensor::{IoLinkSensor, PortSettings, Signal, SignalKind, pd_octets};
pub use sim::Fittable;
#[cfg(feature = "simulated-ring")]
pub use sim::{SimIoLinkSensor, SimulatedSensor};
