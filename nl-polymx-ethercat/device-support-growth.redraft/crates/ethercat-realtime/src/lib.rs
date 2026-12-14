//! The realtime part: everything that must happen every period. One cycle thread owns the bus,
//! the device drivers and the machine's protection rules; a front end reaches it only through the
//! [`ethercat_port::Port`] that [`start`] returns.

mod bind;
mod builtin;
mod bus;
mod cycle;
mod device;
#[cfg(feature = "ethercrab")]
mod ethercrab_bus;
mod machine;
mod rules;
mod runtime;
mod sim;

pub use builtin::{HeldGuard, MutuallyExclusive};
pub use bus::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
pub use cycle::{Cycle, MailboxServer, StartError, Started, build};
#[cfg(feature = "ethercrab")]
pub use ethercrab_bus::EthercrabBus;
pub use bind::{
    AnalogOutput, Axis, Binder, Entry, Flag, Guard, Input, Output, Parts, Target,
};
pub use device::{Device, Factory, Io, Local, Moment, Startup};
pub use machine::{DeviceEntry, LoadError, Machine, RuleEntry, Signal};
pub use rules::{Actions, Rule, RuleKind, View};
pub use runtime::{CycleThread, RealtimeConfig, start};
pub use sim::{ABORT_NO_OBJECT, ABORT_READ_ONLY, SimBus, SimDevice, SimHandle, SimMailbox};
