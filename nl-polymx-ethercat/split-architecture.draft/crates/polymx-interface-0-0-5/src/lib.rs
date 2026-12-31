//! 0.0.5's gRPC interface over the front end's client handle, for the clients that were written
//! for it. It is served beside the new interface, on the same address, and goes when those
//! clients use the new one.
//!
//! `interface-0.0.5/` holds the interface. Each service has a file here. What they share:
//! - `machine`: the machine's targets under the names 0.0.5's clients use.
//! - `sessions` and `session_metadata`: 0.0.5's sessions, which outputs and axes each is
//!   credited with, and how a call and its answer carry that.
//! - `supervision_stub`: which outputs a session is credited with.
//! - `commands`: sending commands, and the status a refusal is answered with.
//! - `homing`: a homing that waits for the axis's power stage.
//! - `on_change`: the streams that send a message on every change.
//!
//! What it does not do as 0.0.5 did:
//! - A client that goes quiet loses its session and nothing else: its outputs and axes stay as
//!   they are.
//! - `LightLift.SetOffset` is refused, since the offset is the machine file's, and
//!   `Faults.GetFaults` is not served. `Bus.ResetHealth` has nothing to reset.
//! - A move sent during a move replaces it, and a speed or an acceleration above the highest
//!   is refused.

// Every call answers with tonic's `Status`, which is that large.
#![allow(clippy::result_large_err)]
#![forbid(unsafe_code)]

mod al_status_texts;
mod bus;
mod commands;
mod diagnostics;
mod distance_sensor;
mod faults;
mod homing;
mod io;
mod light_lift;
mod machine;
mod on_change;
#[cfg(test)]
mod played_cycle;
mod safety;
mod session_metadata;
mod sessions;
mod signal;
mod sled;
mod supervision_stub;

use ethercat_frontend::Clients;
use ethercat_grpc::ExtraServices;
use ethercat_machine_file::Machine;
use machine::MachineOf005;
use std::sync::Arc;

/// The machine file's names for what 0.0.5 reaches through a service of its own.
pub const SLED: &str = "Sled";
pub const LIGHTS: [&str; 2] = ["Light1", "Light2"];
pub const LIGHT_LIFT: &str = "LightLift";
/// The function block that makes the sled's moves with speed changes: what 0.0.5's
/// `Sled.MoveProfile` is served with. Its signals are named after it.
pub const SLED_PROFILE: &str = "SledProfile";
/// The distance sensor on `port`.
pub fn distance(port: usize) -> String {
    format!("Distance{port}")
}
/// That sensor's own grade of its distance.
pub fn distance_quality(port: usize) -> String {
    format!("{}.quality", distance(port))
}
/// A safety block's reading as of the last stop.
pub fn at_stop(block: &str) -> String {
    format!("{block}.at_stop")
}

/// How long a client's heartbeat may stay away, in milliseconds: 0.0.5's default lease, which
/// it keeps in code (`server/lib/src/sessions.rs`, `DEFAULT_LEASE`).
pub const QUIET_MS: u32 = 200;

/// Generated from `interface-0.0.5/`, a module per service.
#[allow(missing_docs, clippy::all)]
pub mod proto {
    pub mod bus {
        tonic::include_proto!("bus");
    }
    pub mod diagnostics {
        tonic::include_proto!("diagnostics");
    }
    pub mod distance_sensor {
        tonic::include_proto!("distance_sensor");
    }
    pub mod faults {
        tonic::include_proto!("faults");
    }
    pub mod io {
        tonic::include_proto!("io");
    }
    pub mod light_lift {
        tonic::include_proto!("light_lift");
    }
    pub mod safety {
        tonic::include_proto!("safety");
    }
    pub mod signal {
        tonic::include_proto!("signal");
    }
    pub mod sled {
        tonic::include_proto!("sled");
    }
}

const DESCRIPTOR_SET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/interface_0_0_5_descriptor.bin"));

/// The version of 0.0.5's interface.
pub fn api_version() -> &'static str {
    include_str!("../interface-0.0.5/API_VERSION").trim_end()
}

/// 0.0.5's services on the machine behind `clients`, whose machine file is `file` and whose light
/// lift holds the second light `second_light_higher_by` above the first, in micrometres.
pub fn services_of_0_0_5(clients: &Clients, file: &Machine, second_light_higher_by: f64) -> ExtraServices {
    let machine = Arc::new(MachineOf005::new(clients.clone(), file, second_light_higher_by));
    ExtraServices::default()
        .with(proto::bus::bus_server::BusServer::from_arc(machine.clone()), DESCRIPTOR_SET)
        .with(proto::diagnostics::diagnostics_server::DiagnosticsServer::from_arc(machine.clone()), DESCRIPTOR_SET)
        .with(
            proto::distance_sensor::distance_sensor_server::DistanceSensorServer::from_arc(machine.clone()),
            DESCRIPTOR_SET,
        )
        .with(proto::faults::faults_server::FaultsServer::from_arc(machine.clone()), DESCRIPTOR_SET)
        .with(proto::io::io_server::IoServer::from_arc(machine.clone()), DESCRIPTOR_SET)
        .with(proto::light_lift::light_lift_server::LightLiftServer::from_arc(machine.clone()), DESCRIPTOR_SET)
        .with(proto::safety::safety_server::SafetyServer::from_arc(machine.clone()), DESCRIPTOR_SET)
        .with(proto::signal::signal_server::SignalServer::from_arc(machine.clone()), DESCRIPTOR_SET)
        .with(proto::sled::sled_server::SledServer::from_arc(machine), DESCRIPTOR_SET)
}
