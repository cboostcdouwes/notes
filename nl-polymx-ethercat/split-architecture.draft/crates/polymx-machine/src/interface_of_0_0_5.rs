//! 0.0.5's gRPC interface over the front end's client handle, for the clients that were written
//! for it. They are served beside the new interface, on the same address.
//!
//! `interface-0.0.5/` holds the interface. Of its calls only `Bus.Hello` is served so far; the
//! others are answered UNIMPLEMENTED.

use crate::QUIET_MS;
use bus::bus_server::{Bus, BusServer};
use ethercat_frontend::Clients;
use ethercat_grpc::{ExtraServices, version};
use tonic::{Request, Response, Status};

/// Generated from `interface-0.0.5/bus.proto`.
#[allow(missing_docs, clippy::all)]
pub mod bus {
    tonic::include_proto!("bus");
}

const DESCRIPTOR_SET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/interface_0_0_5_descriptor.bin"));

/// The version of 0.0.5's interface.
pub fn api_version() -> &'static str {
    include_str!("../interface-0.0.5/API_VERSION").trim_end()
}

/// 0.0.5's services on the machine behind `clients`.
pub fn services_of_0_0_5(clients: &Clients) -> ExtraServices {
    let bus = BusOf005 { clients: clients.clone() };
    ExtraServices::default().with(BusServer::new(bus), DESCRIPTOR_SET)
}

struct BusOf005 {
    clients: Clients,
}

/// How much of a client's stated version an answer repeats.
const SHOWN_OF_A_VERSION: usize = 128;

fn not_served_yet() -> Status {
    Status::unimplemented("this server does not serve this call of 0.0.5's interface yet")
}

#[tonic::async_trait]
impl Bus for BusOf005 {
    async fn hello(&self, request: Request<bus::HelloRequest>) -> Result<Response<bus::HelloResponse>, Status> {
        let requested = request.into_inner().api_semver;
        let compatible = version::compatible(&requested, api_version());
        let detail = match compatible {
            true => format!("API {}", api_version()),
            false => {
                let shown: String = requested.chars().take(SHOWN_OF_A_VERSION).collect();
                format!("incompatible API: server {}, client {shown:?}", api_version())
            }
        };
        let description = self.clients.description();
        Ok(Response::new(bus::HelloResponse {
            compatible,
            detail,
            api_semver: api_version().to_owned(),
            boot_id: description.boot_id.to_string(),
            lease_ms: QUIET_MS.into(),
            server_version: env!("CARGO_PKG_VERSION").to_owned(),
            machine: description.machine.clone(),
        }))
    }

    async fn get_status(&self, _: Request<bus::Empty>) -> Result<Response<bus::Status>, Status> {
        Err(not_served_yet())
    }

    type WatchStatusStream = tokio_stream::Empty<Result<bus::Status, Status>>;

    async fn watch_status(&self, _: Request<bus::Empty>) -> Result<Response<Self::WatchStatusStream>, Status> {
        Err(not_served_yet())
    }

    async fn get_sessions(&self, _: Request<bus::Empty>) -> Result<Response<bus::Sessions>, Status> {
        Err(not_served_yet())
    }

    async fn heartbeat(
        &self,
        _: Request<bus::HeartbeatRequest>,
    ) -> Result<Response<bus::HeartbeatResponse>, Status> {
        Err(not_served_yet())
    }

    async fn release(&self, _: Request<bus::Empty>) -> Result<Response<bus::ReleaseResponse>, Status> {
        Err(not_served_yet())
    }

    async fn open_session(
        &self,
        _: Request<bus::HelloRequest>,
    ) -> Result<Response<bus::OpenSessionResponse>, Status> {
        Err(not_served_yet())
    }

    async fn close(&self, _: Request<bus::Empty>) -> Result<Response<bus::ReleaseResponse>, Status> {
        Err(not_served_yet())
    }

    async fn reset_health(&self, _: Request<bus::Empty>) -> Result<Response<bus::Empty>, Status> {
        Err(not_served_yet())
    }
}
