//! IO-Link devices, as the driver of an IO-Link master needs them. The master is the device on
//! the ring; what is plugged into its ports is not on the ring at all. A master's driver knows
//! its own image and settings objects and takes everything about the device on a port from its
//! [`SensorTable`]: this crate names no master.
//!
//! A device model is a table: what the master is told about the port, and which signal sits where
//! in the process data. One that follows the IO-Link Smart Sensor Profile states a
//! [`smart_sensor::ProfileSensor`], which makes its table; any other writes the [`SensorTable`].
//!
//! With the feature `simulated-ring` each model has its simulated device, in a file named
//! `*sim.rs`. It takes from the model only the layout and what the device reports about itself.
//! A build without the feature holds none of those files.

#![forbid(unsafe_code)]

mod ilr1040;
mod sensor;
#[cfg(feature = "simulated-ring")]
mod sim;
pub mod smart_sensor;

pub use ilr1040::ILR1040;
pub use sensor::{IoLinkSensor, PortSettings, SensorTable, Signal, SignalContent, pd_octets, put_number_at};
#[cfg(feature = "simulated-ring")]
pub use sim::{SimIoLinkSensor, SimTableSensor};
