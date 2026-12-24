//! The interface served on a TCP address of this computer, on the real cycle thread with a
//! simulated ring.

use ethercat_devices_beckhoff::{NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{ClientLimits, start};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::machine_server::SERVICE_NAME;
use ethercat_grpc::proto;
use ethercat_grpc::{ServeError, ServiceOptions, serve};
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, SimBus};
use ethercat_testkit::ring;
use std::net::{SocketAddr, TcpListener};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_stream::StreamExt;
use tonic::transport::{Channel, Endpoint};
use tonic_reflection::pb::v1::server_reflection_client::ServerReflectionClient;
use tonic_reflection::pb::v1::server_reflection_request::MessageRequest;
use tonic_reflection::pb::v1::server_reflection_response::MessageResponse;
use tonic_reflection::pb::v1::ServerReflectionRequest;

const MACHINE: &str = "served";
const PERIOD: Duration = Duration::from_millis(5);

/// A machine of one coupler, served on a free port of this computer.
struct Served {
    address: SocketAddr,
    stop: oneshot::Sender<()>,
    serving: JoinHandle<Result<(), ServeError>>,
    cycle: CycleThread,
}

fn served() -> Served {
    let mut config = Config::new(MACHINE, PERIOD);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let (bus, _sim) = SimBus::with_ring(ring![SimTerminal::new("EK1100")], PERIOD);
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel();
    let until = async { drop(stopped.await) };
    let serving = tokio::spawn(serve(clients, ServiceOptions::default(), listener, until));
    Served { address, stop, serving, cycle }
}

async fn connected(served: &Served) -> Channel {
    let endpoint = Endpoint::from_shared(format!("http://{}", served.address)).unwrap();
    endpoint.connect().await.expect("the server listens")
}

fn end(cycle: CycleThread) {
    cycle.stop();
    cycle.join();
}

#[tokio::test]
async fn the_interface_answers_on_the_address_the_listener_is_bound_to() {
    let served = served();
    let mut client = MachineClient::new(connected(&served).await);
    let description = client.describe(proto::DescribeRequest {}).await.unwrap().into_inner();
    assert_eq!(description.machine, MACHINE);
    end(served.cycle);
}

#[tokio::test]
async fn a_client_without_the_proto_file_is_told_the_service_and_its_calls() {
    let served = served();
    let mut reflection = ServerReflectionClient::new(connected(&served).await);
    let asked = ServerReflectionRequest {
        host: String::new(),
        message_request: Some(MessageRequest::FileContainingSymbol(SERVICE_NAME.to_owned())),
    };
    let mut answers = reflection
        .server_reflection_info(tokio_stream::once(asked))
        .await
        .unwrap()
        .into_inner();
    let answer = answers.next().await.expect("an answer").unwrap();
    assert!(
        matches!(answer.message_response, Some(MessageResponse::FileDescriptorResponse(_))),
        "{answer:?}"
    );
    end(served.cycle);
}

#[tokio::test]
async fn serving_ends_without_an_error_when_it_is_told_to() {
    let served = served();
    connected(&served).await;
    served.stop.send(()).unwrap();
    assert!(served.serving.await.unwrap().is_ok());
    end(served.cycle);
}
