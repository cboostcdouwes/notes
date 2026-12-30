//! The realtime part: everything that must happen every period. One cycle thread owns the bus,
//! the device drivers and the machine's function blocks; a front end reaches it only through the
//! [`ethercat_port::Port`] that [`start()`] returns.
//!
//! The modules, by when their code runs:
//!
//! - `cycle`: in every period, on the cycle thread. One period, what a function block is called
//!   with, the conversions.
//! - `start`: before the first period. The configuration, binding, and the way from a
//!   configuration to a cycle. Of it the set-up of the ring runs again, on the mailbox thread,
//!   when a device returned that lost its supply.
//! - `runtime`: the threads. The cycle thread's pacing, the mailbox thread, the queues between
//!   the two, thread priorities.
//! - `bus`: the ring as the cycle sees it, and below it the real ring and the simulated one.
//! - `device`: what a device's driver implements and is given, at the start and in a period.
//! - `device_sim`: what a device family offers its simulated devices through. Like the
//!   simulated ring it is behind the feature `simulated-ring`: a build without it holds
//!   nothing of simulation.
//! - `functions`: sequences and ready-made function blocks, written against what this crate
//!   exports. The one public module: a caller names `functions::utility`, and so sees that such
//!   a block is no part of the core.

#![forbid(unsafe_code)]

mod bus;
mod conversion;
mod cycle;
mod device;
#[cfg(feature = "simulated-ring")]
mod device_sim;
pub mod functions;
mod runtime;
mod start;

#[cfg(feature = "ethercrab")]
pub use bus::ethercrab::EthercrabBus;
#[cfg(feature = "simulated-ring")]
pub use bus::sim::{
    ABORT_NO_OBJECT, ABORT_READ_ONLY, SetUpStep, SimBus, SimDevice, SimHandle, SimMailbox,
};
#[cfg(feature = "simulated-ring")]
pub use device_sim::SimulatedFamily;
pub use bus::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError, OUTPUTS_LET_GO_AFTER};
pub use cycle::{Cycle, WakeUp};
pub use conversion::{AxisMode, Conversion, Convertible, Inverted, Points, Scale};
pub use cycle::io::{
    Axis, Input, Io, Limited, Output, Read, Set, SignalValue, StatedLimits,
};
pub use functions::sequence::{NextCycle, SequenceIo};
pub use cycle::virtual_signal::NewVirtual;
pub use device::{
    AxisReading, Capabilities, CloneDevice, Device, DeviceIo, DriveCommand, Factory, Homing, HomingMethod,
    Local, Moment, MoveRates, Side, Startup, SwitchReference, TargetSetup, drive_command,
};
pub use runtime::device_mail::{SDO_BYTES, SdoError, SdoRefused};
pub use runtime::mailbox::MailboxServer;
pub use runtime::{CycleThread, RealtimeConfig, start};
pub use start::bind::{Binder, Entry, Signal};
pub use start::config::{AxisSetup, Config, DisableWhileMoving, Refusal};
#[cfg(feature = "simulated-ring")]
pub use start::drivers_alone::{DriversAlone, drivers_alone};
pub use start::{StartError, Started, build, check, described};
