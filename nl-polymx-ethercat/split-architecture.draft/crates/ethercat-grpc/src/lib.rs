//! The generic gRPC transport: one service, the same for every machine, over the front end's
//! client handle. What a machine has is in its description, not in the interface.
//!
//! - `proto`: the messages and the service, generated from `proto/machine.proto`.
//! - `version`: the interface's version and which client versions may command.
//! - `convert`: the port's types as messages, and a command's message as a port value.
//! - `service`: the calls.
//! - `call_log`: the lines in the log about calls that send the machine no commands.
//! - `extra_services`: the services a machine has beside this one.
//! - `serve`: the services on a TCP address.
//!
//! A machine's `main` binds an address and calls [`serve`], with the [`ExtraServices`] it has. One
//! that wants another transport adds [`service`] to a tonic server of its own.

#![forbid(unsafe_code)]

/// Generated from `proto/machine.proto`, which says what each message means.
#[allow(missing_docs, clippy::all)]
pub mod proto {
    tonic::include_proto!("ethercat.v1");
}

mod call_log;
mod convert;
mod extra_services;
mod serve;
mod service;
pub mod version;

pub use convert::{described, reading};
pub use extra_services::ExtraServices;
pub use serve::{DESCRIPTOR_SET, ServeError, serve};
pub use service::{MachineService, ServiceOptions, VERSION_KEY, service};
