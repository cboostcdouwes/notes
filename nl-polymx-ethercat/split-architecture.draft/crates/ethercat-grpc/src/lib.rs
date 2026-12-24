//! The generic gRPC transport: one service, the same for every machine, over the front end's
//! client handle. What a machine has is in its description, not in the interface.
//!
//! - `proto`: the messages and the service, generated from `proto/machine.proto`.
//! - `version`: the interface's version and which client versions may command.
//! - `convert`: the port's types as messages, and a command's message as a port value.
//! - `service`: the calls, each on a client of the pump of its own.
//! - `serve`: the service on a TCP address.
//!
//! A machine's `main` binds an address and calls [`serve`]. One that wants another transport, or
//! other services beside this one, adds [`service`] to a tonic server of its own.

#![forbid(unsafe_code)]

/// Generated from `proto/machine.proto`, which says what each message means.
#[allow(missing_docs, clippy::all)]
pub mod proto {
    tonic::include_proto!("ethercat.v1");
}

mod convert;
mod serve;
mod service;
pub mod version;

pub use serve::{ServeError, serve};
pub use service::{MachineService, ServiceOptions, VERSION_KEY, service};
