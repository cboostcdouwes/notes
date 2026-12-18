//! The realtime part: everything that must happen every period. One cycle thread owns the bus,
//! the device drivers and the machine's function blocks; a front end reaches it only through the
//! [`ethercat_port::Port`] that [`start`] returns.

mod bind;
mod bus;
mod config;
mod convert;
mod cycle;
mod device;
mod device_mail;
#[cfg(feature = "ethercrab")]
mod ethercrab_bus;
mod functions;
mod io;
mod runtime;
mod sim;

pub use bind::{Binder, Entry, Signal};
pub use bus::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
pub use config::{AxisCapabilities, Config, NewVirtual, Refusal};
pub use convert::{
    AxisConversion, AxisMode, Convertible, Direction, DigitalConversion, Inverted, Linear,
};
pub use cycle::{Cycle, MailboxServer, StartError, Started, build};
pub use device::{Device, DeviceIo, Factory, Local, Moment, Startup, Stated, Taken};
pub use device_mail::{SDO_BYTES, SdoError, SdoRefused};
#[cfg(feature = "ethercrab")]
pub use ethercrab_bus::EthercrabBus;
pub use functions::{held_guard, mutually_exclusive};
pub use io::{
    AnalogInput, AnalogOutput, Axis, Input, Io, Limited, Measured, NextCycle, NumberInput, Output,
    Read, SequenceIo, Set, Virtual, VirtualNumber, VirtualValue,
};
pub use runtime::{CycleThread, RealtimeConfig, start};
pub use sim::{ABORT_NO_OBJECT, ABORT_READ_ONLY, SimBus, SimDevice, SimHandle, SimMailbox};
