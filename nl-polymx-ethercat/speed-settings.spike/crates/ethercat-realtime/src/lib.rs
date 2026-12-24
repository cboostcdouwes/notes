//! The realtime part: everything that must happen every period. One cycle thread owns the bus,
//! the device drivers and the machine's function blocks; a front end reaches it only through the
//! [`ethercat_port::Port`] that [`start()`] returns.
//!
//! The modules, by when their code runs:
//!
//! - `cycle`: in every period, on the cycle thread. One period, what a function block is called
//!   with, the conversions.
//! - `start`: once, before the first period. The configuration, binding, and the way from a
//!   configuration to a cycle.
//! - `runtime`: the threads. The cycle thread's pacing, the mailbox thread, the queue between
//!   the two, thread priorities.
//! - `bus`: the ring as the cycle sees it, and below it the real ring and the simulated one.
//! - `device`: what a device's driver implements and is given, at the start and in a period.
//! - `functions`: sequences and ready-made function blocks, written against what this crate
//!   exports. The one public module: a caller names `functions::utility`, and so sees that such
//!   a block is no part of the core.

#![forbid(unsafe_code)]

mod bus;
mod cycle;
mod device;
pub mod functions;
mod runtime;
mod start;

#[cfg(feature = "ethercrab")]
pub use bus::ethercrab::EthercrabBus;
pub use bus::sim::{ABORT_NO_OBJECT, ABORT_READ_ONLY, SimBus, SimDevice, SimHandle, SimMailbox};
pub use bus::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
pub use cycle::Cycle;
pub use cycle::convert::{
    AxisConversion, AxisMode, Convertible, DigitalConversion, Inverted, Linear,
};
pub use cycle::io::{
    Axis, Input, Io, Limited, Measured, NumberInput, NumberOutput, Output, Read, Set,
};
pub use functions::sequence::{NextCycle, SequenceIo};
pub use cycle::virtual_signal::{NewVirtual, Virtual, VirtualNumber, VirtualValue};
pub use device::{
    Capabilities, Device, DeviceIo, Factory, Homing, HomingMethod, Local, Moment, Side, Startup,
    SwitchReference, TargetSetup,
};
pub use runtime::device_mail::{SDO_BYTES, SdoError, SdoRefused};
pub use runtime::mailbox::MailboxServer;
pub use runtime::{CycleThread, RealtimeConfig, start};
pub use start::bind::{Binder, Entry, Signal};
pub use start::config::{AxisSetup, Config, MOVE_ACCELERATION, MOVE_SPEED, Refusal};
pub use start::{StartError, Started, build};
