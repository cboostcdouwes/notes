//! Serving the interface on a TCP address: what is gRPC's about a machine's start.

use crate::service::{ServiceOptions, service};
use ethercat_frontend::Clients;
use std::future::Future;
use std::net::TcpListener;
use std::time::Duration;
use tonic::transport::Server;
use tonic::transport::server::TcpIncoming;

/// The interface as the build read it from `proto/machine.proto`.
const DESCRIPTOR_SET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/machine_descriptor.bin"));

/// How often a connection is probed, and how long a probe may stay unanswered before the
/// connection is closed. A client that went away without closing is found this way, and its
/// `Follow` calls end with its connection.
const PROBE_EVERY: Duration = Duration::from_secs(5);
const PROBE_ANSWERED_WITHIN: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ServeError {
    #[error("the listening socket cannot be used: {0}")]
    Listener(#[from] std::io::Error),
    #[error("the server failed: {0}")]
    Transport(#[from] tonic::transport::Error),
}

/// Serves a machine's interface on `listener` until `until` completes, then lets the calls
/// under way end and returns. A machine's `main` binds the listener, so an address that is
/// taken stops the start before the machine runs.
///
/// Beside the interface it serves gRPC reflection: a client without the proto file, such as
/// grpcurl, can ask what the server offers.
pub async fn serve(
    clients: Clients,
    options: ServiceOptions,
    listener: TcpListener,
    until: impl Future<Output = ()>,
) -> Result<(), ServeError> {
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    // Without delay: a command is a small message that must not wait for more to send.
    let connections = TcpIncoming::from_listener(listener, true, None)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(DESCRIPTOR_SET)
        .build_v1()
        .expect("the descriptor set is the build's own");
    Server::builder()
        .http2_keepalive_interval(Some(PROBE_EVERY))
        .http2_keepalive_timeout(Some(PROBE_ANSWERED_WITHIN))
        .add_service(reflection)
        .add_service(service(clients, options))
        .serve_with_incoming_shutdown(connections, until)
        .await?;
    Ok(())
}
