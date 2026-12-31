//! Serving the interface on a TCP address: what is gRPC's about a machine's start.

use crate::ExtraServices;
use crate::call_log::logged;
use crate::service::{ServiceOptions, ending_service};
use ethercat_frontend::Clients;
use futures_util::Stream;
use futures_util::future::{self, Either};
use futures_util::stream;
use std::future::Future;
use std::io;
use std::net::TcpListener;
use std::pin::pin;
use std::time::Duration;
use tokio::net::TcpStream;
use tonic::transport::Server;

/// The interface as the build read it from `proto/machine.proto`: an encoded descriptor set, for a
/// program that works with whatever messages it has.
pub const DESCRIPTOR_SET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/machine_descriptor.bin"));

/// How often a connection is probed, and how long a probe may stay unanswered before the
/// connection is closed. A client that went away without closing is found this way, and its
/// `Follow` calls end with its connection.
const PROBE_EVERY: Duration = Duration::from_secs(5);
const PROBE_ANSWERED_WITHIN: Duration = Duration::from_secs(20);

/// How many calls that were given up before the server came to them a connection may have before
/// it is closed. A client whose link stalled gives up its calls in a burst once the link is
/// back; the usual limit of 20 would then end its `Follow` calls too.
const CALLS_GIVEN_UP_AT_ONCE: usize = 1_000;

/// How long the calls under way get to end once the server was told to end. A command's
/// answer comes within it on a machine that runs; a client that has stopped answering is not
/// waited for any longer.
const CALLS_END_WITHIN: Duration = Duration::from_secs(2);

/// How long no connection is taken after one could not be. What stands in the way, such as a
/// process with no more files to open, is seldom gone at once.
const TAKES_NEXT_AFTER: Duration = Duration::from_millis(100);

/// The connections clients make to `listener`, without end: one that cannot be taken is
/// logged, once for as long as they fail, and the next is waited for.
fn connections(listener: tokio::net::TcpListener) -> impl Stream<Item = io::Result<TcpStream>> {
    stream::unfold((listener, false), |(listener, mut failing)| async move {
        loop {
            // Without delay: a command is a small message that must not wait for more to send.
            let accepted = listener.accept().await;
            match accepted.and_then(|(connection, _)| connection.set_nodelay(true).map(|()| connection)) {
                Ok(connection) => return Some((Ok(connection), (listener, false))),
                Err(error) => {
                    if !std::mem::replace(&mut failing, true) {
                        tracing::warn!("a client's connection could not be taken: {error}");
                    }
                    tokio::time::sleep(TAKES_NEXT_AFTER).await;
                }
            }
        }
    })
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ServeError {
    #[error("the listening socket cannot be used: {0}")]
    Listener(#[from] io::Error),
    #[error("what the services' descriptor sets say cannot be told to clients: {0}")]
    Descriptors(#[from] tonic_reflection::server::Error),
    #[error("the server failed: {0}")]
    Transport(#[from] tonic::transport::Error),
}

/// Serves a machine's interface on `listener` until `until` completes. A machine's `main`
/// binds the listener, so an address that is taken stops the start before the machine runs.
///
/// When `until` completes no new call is taken, every `Follow` call ends as UNAVAILABLE, and
/// the other calls under way get [`CALLS_END_WITHIN`] to end; then this returns. A command
/// that was given is not cancelled by any of it. A connection that cannot be taken ends
/// nothing: the clients that are connected go on, and the next is taken once it can be.
///
/// Beside the interface it serves `extra_services`, and gRPC reflection: a client without the
/// proto files, such as grpcurl, can ask what the server offers. A streaming call of an extra
/// service is not told that the server is ending; it is cut off after [`CALLS_END_WITHIN`].
///
/// # Panics
///
/// If an extra service has the name of the interface's or of the reflection's.
pub async fn serve(
    clients: Clients,
    options: ServiceOptions,
    extra_services: ExtraServices,
    listener: TcpListener,
    until: impl Future<Output = ()>,
) -> Result<(), ServeError> {
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let ExtraServices { routes, descriptor_sets } = extra_services;
    let reflection = descriptor_sets
        .into_iter()
        .fold(tonic_reflection::server::Builder::configure(), |reflection, descriptor_set| {
            reflection.register_encoded_file_descriptor_set(descriptor_set)
        })
        .register_encoded_file_descriptor_set(DESCRIPTOR_SET)
        .build_v1()?;
    let (service, ending) = ending_service(clients, options);
    let mut told_to_end = ending.subscribe();
    let until = async move {
        until.await;
        ending.send_replace(true);
    };
    let served = Server::builder()
        .http2_keepalive_interval(Some(PROBE_EVERY))
        .http2_keepalive_timeout(Some(PROBE_ANSWERED_WITHIN))
        .http2_max_pending_accept_reset_streams(Some(CALLS_GIVEN_UP_AT_ONCE))
        .add_routes(logged(routes).add_service(reflection).add_service(service))
        .serve_with_incoming_shutdown(connections(listener), until);
    let out_of_time = async move {
        // An error says nothing can tell any more: the server has ended by itself.
        let told = told_to_end.wait_for(|ending| *ending).await.is_ok();
        match told {
            true => tokio::time::sleep(CALLS_END_WITHIN).await,
            false => std::future::pending().await,
        }
    };
    match future::select(pin!(served), pin!(out_of_time)).await {
        Either::Left((served, _)) => Ok(served?),
        Either::Right(((), _)) => Ok(()),
    }
}
