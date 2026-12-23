//! `grpc-latency server <tcp address> <socket path>` serves on both at once.
//! `grpc-latency client <label> <http://host:port | unix:/path>` prints one table row.

use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use tokio::net::{TcpListener, UnixListener, UnixStream};
use tokio_stream::{wrappers::UnixListenerStream, Stream, StreamExt};
use tonic::transport::{server::TcpIncoming, Channel, Endpoint, Server};
use tonic::{Request, Response, Status};

mod pb {
    tonic::include_proto!("latency");
}
use pb::latency_client::LatencyClient;
use pb::latency_server::{Latency, LatencyServer};

type Error = Box<dyn std::error::Error + Send + Sync>;

const WARM_UP: usize = 1_000;
const CALLS: usize = 20_000;
const PAYLOAD_BYTES: usize = 64;
const TICKS: u32 = 20_000;
const TICKS_PER_SECOND: u32 = 1_000;

fn monotonic_ns() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `t` is a valid, writable timespec.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    assert_eq!(result, 0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

struct Echo;

#[tonic::async_trait]
impl Latency for Echo {
    async fn ping(&self, request: Request<pb::Payload>) -> Result<Response<pb::Payload>, Status> {
        Ok(Response::new(request.into_inner()))
    }

    type TicksStream = std::pin::Pin<Box<dyn Stream<Item = Result<pb::Tick, Status>> + Send>>;

    async fn ticks(
        &self,
        request: Request<pb::TickRequest>,
    ) -> Result<Response<Self::TicksStream>, Status> {
        let pb::TickRequest { rate, count } = request.into_inner();
        if rate == 0 {
            return Err(Status::invalid_argument("rate must be above 0"));
        }
        let interval = tokio::time::interval(Duration::from_secs(1) / rate);
        let ticks = tokio_stream::wrappers::IntervalStream::new(interval)
            .take(count as usize)
            .map(|_| Ok(pb::Tick { sent_ns: monotonic_ns() }));
        Ok(Response::new(Box::pin(ticks)))
    }
}

async fn serve(address: &str, socket: &str) -> Result<(), Error> {
    let tcp = TcpIncoming::from_listener(TcpListener::bind(address).await?, true, None)?;
    let unix = UnixListener::bind(socket)?;
    // The Python image runs as another user than this server.
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o777))?;
    tokio::try_join!(
        Server::builder()
            .add_service(LatencyServer::new(Echo))
            .serve_with_incoming(tcp),
        Server::builder()
            .add_service(LatencyServer::new(Echo))
            .serve_with_incoming(UnixListenerStream::new(unix)),
    )?;
    Ok(())
}

async fn connect(target: &str) -> Result<Channel, Error> {
    let Some(path) = target.strip_prefix("unix:") else {
        let endpoint = Endpoint::from_shared(target.to_owned())?.tcp_nodelay(true);
        return Ok(endpoint.connect().await?);
    };
    let path = path.to_owned();
    // The URI is required by the API and not used by the connector.
    let channel = Endpoint::from_static("http://unix")
        .connect_with_connector(tower::service_fn(move |_| {
            let path = path.clone();
            async move { UnixStream::connect(path).await.map(hyper_util::rt::TokioIo::new) }
        }))
        .await?;
    Ok(channel)
}

/// Median, p99, p99.9 (nearest rank) and maximum, in microseconds, as table cells.
fn cells(mut ns: Vec<u64>) -> String {
    ns.sort_unstable();
    let rank = |per_mille: usize| ns[(ns.len() * per_mille).div_ceil(1000) - 1] as f64 / 1000.0;
    format!("{:.0} | {:.0} | {:.0} | {:.0}", rank(500), rank(990), rank(999), rank(1000))
}

async fn measure(label: &str, target: &str) -> Result<(), Error> {
    let mut client = LatencyClient::new(connect(target).await?);
    let payload = pb::Payload { data: vec![0x5a; PAYLOAD_BYTES] };

    for _ in 0..WARM_UP {
        client.ping(payload.clone()).await?;
    }
    let mut round_trips = Vec::with_capacity(CALLS);
    let start = Instant::now();
    for _ in 0..CALLS {
        let sent = monotonic_ns();
        let reply = client.ping(payload.clone()).await?;
        round_trips.push(monotonic_ns() - sent);
        assert_eq!(reply.get_ref().data.len(), PAYLOAD_BYTES);
    }
    let calls_per_second = CALLS as f64 / start.elapsed().as_secs_f64();

    let request = pb::TickRequest { rate: TICKS_PER_SECOND, count: TICKS };
    let mut ticks = client.ticks(request).await?.into_inner();
    let mut delays = Vec::with_capacity(TICKS as usize);
    while let Some(tick) = ticks.message().await? {
        delays.push(monotonic_ns() - tick.sent_ns);
    }
    assert_eq!(delays.len(), TICKS as usize);

    println!("| {label} | {} | {calls_per_second:.0} | {} |", cells(round_trips), cells(delays));
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["server", address, socket] => serve(address, socket).await,
        ["client", label, target] => measure(label, target).await,
        _ => Err("usage: server <address> <socket> | client <label> <target>".into()),
    }
}
