//! IO-Link devices, as the driver of an IO-Link master needs them. The master is the device on
//! the ring; what is plugged into its ports is not on the ring at all. A master's driver knows
//! its own image and settings objects and takes everything about the device on a port through
//! [`IoLinkSensor`]: this crate names no master.
//!
//! The device models live here too: those of the IO-Link Smart Sensor Profile as
//! [`smart_sensor::ProfileSensor`], the others each in a module of their own.

#![forbid(unsafe_code)]

mod ilr1040;
mod ilr1040_sim;
mod sensor;
mod sim;
pub mod smart_sensor;

pub use ilr1040::Ilr1040;
pub use ilr1040_sim::SimIlr1040;
pub use sensor::{IoLinkSensor, PortSettings, Signal, SignalKind, pd_octets};
pub use sim::SimIoLinkSensor;
