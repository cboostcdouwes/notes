//! The interface served on a TCP address of this computer, on the real cycle thread with a
//! simulated ring.

use ethercat_devices_beckhoff::{Channel as TerminalChannel, NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{ClientLimits, start};
use ethercat_grpc::proto;
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::machine_server::SERVICE_NAME;
use ethercat_grpc::proto::value;
use ethercat_grpc::{ExtraServices, ServeError, ServiceOptions, VERSION_KEY, serve, version};
use ethercat_port::bus_target::EXCHANGE_FAILED;
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, Signal, SimBus};
use ethercat_testkit::log_lines::ReadLog;
use ethercat_testkit::{ring, wait_until_in_control};
use std::net::{SocketAddr, TcpListener};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_stream::StreamExt;
use tonic::server::NamedService;
use tonic::transport::{Channel, Endpoint};
use tonic::{Code, Request};
use tonic_reflection::pb::v1::ServerReflectionRequest;
use tonic_reflection::pb::v1::server_reflection_client::ServerReflectionClient;
use tonic_reflection::pb::v1::server_reflection_request::MessageRequest;
use tonic_reflection::pb::v1::server_reflection_response::MessageResponse;
use tonic_reflection::pb::v1alpha;
use tonic_reflection::pb::v1alpha::server_reflection_client::ServerReflectionClient as ServerReflectionV1AlphaClient;
use tonic_reflection::pb::v1alpha::server_reflection_server::ServerReflectionServer;

const MACHINE: &str = "served";
const PERIOD: Duration = Duration::from_millis(5);

const LAMP: &str = "Lamp";

/// A machine of a coupler and one lamp, served on a free port of this computer.
struct Served {
    address: SocketAddr,
    stop: oneshot::Sender<()>,
    serving: JoinHandle<Result<(), ServeError>>,
    cycle: CycleThread,
}

fn served() -> Served {
    served_every(PERIOD)
}

/// The machine with a cycle of `period`.
fn served_every(period: Duration) -> Served {
    served_with(period, ExtraServices::default())
}

fn served_with(period: Duration, extra_services: ExtraServices) -> Served {
    let mut config = Config::new(MACHINE, period);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    config.device(1, "EL2008", Terminals, NoConfig {}, vec![Signal::new(LAMP, TerminalChannel::new(0))]);
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008")];
    let (bus, sim) = SimBus::with_ring(ring, period);
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel();
    let until = async { drop(stopped.await) };
    let serving = tokio::spawn(serve(clients, ServiceOptions::default(), extra_services, listener, until));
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
async fn a_client_s_hello_and_its_commands_are_logged_with_its_address() {
    let log = ReadLog::start();
    let served = served();
    let mut client = MachineClient::new(connected(&served).await);
    client.hello(proto::HelloRequest {}).await.unwrap();
    let on = proto::Value { is: Some(value::Is::Boolean(true)) };
    let lit = proto::TargetValue { target: LAMP.to_owned(), value: Some(on) };
    let commands = proto::Commands { commands: vec![lit] };
    let mut sent = Request::new(commands.clone());
    sent.metadata_mut().insert(VERSION_KEY, version::current().parse().unwrap());
    client.command(sent).await.unwrap();
    // It states no version, so it is refused.
    client.command(commands).await.unwrap_err();

    let clients: Vec<SocketAddr> = log.lines().iter().filter_map(|line| line.field("client")?.parse().ok()).collect();
    let [hello, sent, refused] = clients[..] else { panic!("not three lines of a client: {:?}", log.lines()) };
    assert_eq!((hello.ip(), hello, hello), (served.address.ip(), sent, refused));
    assert_eq!(log.lines_of(LAMP).len(), 2);
    end(served.cycle);
}

#[tokio::test]
async fn a_client_without_the_proto_file_is_told_the_service_and_its_calls() {
    let served = served();
    assert_told_of(SERVICE_NAME, &served).await;
    end(served.cycle);
}

/// Asserts that the server's reflection has the file that defines `service`.
async fn assert_told_of(service: &str, served: &Served) {
    let mut reflection = ServerReflectionClient::new(connected(served).await);
    let asked = ServerReflectionRequest {
        host: String::new(),
        message_request: Some(MessageRequest::FileContainingSymbol(service.to_owned())),
    };
    let mut answers = reflection.server_reflection_info(tokio_stream::once(asked)).await.unwrap().into_inner();
    let answer = answers.next().await.expect("an answer").unwrap();
    assert!(matches!(answer.message_response, Some(MessageResponse::FileDescriptorResponse(_))), "{answer:?}");
}

/// The older version of the reflection service, which `serve` does not serve by itself.
fn an_extra_service() -> ExtraServices {
    let service = tonic_reflection::server::Builder::configure().build_v1alpha().unwrap();
    ExtraServices::default().with(service, v1alpha::FILE_DESCRIPTOR_SET)
}

#[tokio::test]
async fn an_extra_service_and_the_interface_answer_on_one_connection() {
    let served = served_with(PERIOD, an_extra_service());
    let connection = connected(&served).await;
    let mut extra = ServerReflectionV1AlphaClient::new(connection.clone());
    let asked = v1alpha::ServerReflectionRequest {
        host: String::new(),
        message_request: Some(v1alpha::server_reflection_request::MessageRequest::ListServices(String::new())),
    };
    let answers = extra.server_reflection_info(tokio_stream::once(asked)).await.unwrap();
    answers.into_inner().next().await.expect("an answer").unwrap();
    let description = MachineClient::new(connection).describe(proto::DescribeRequest {}).await.unwrap();
    assert_eq!(description.into_inner().machine, MACHINE);
    end(served.cycle);
}

#[tokio::test]
async fn a_call_the_server_does_not_have_is_logged_with_its_client_and_does_not_fill_the_log() {
    const CALLS: usize = 100;
    let log = ReadLog::start();
    let served = served();
    // Without `an_extra_service` nobody serves these.
    let mut missing = ServerReflectionV1AlphaClient::new(connected(&served).await);
    for _ in 0..CALLS {
        let nothing = tokio_stream::empty::<v1alpha::ServerReflectionRequest>();
        assert_eq!(missing.server_reflection_info(nothing).await.unwrap_err().code(), Code::Unimplemented);
    }
    let lines: Vec<_> = log.lines().into_iter().filter(|line| line.field("call").is_some()).collect();
    assert!(!lines.is_empty() && lines.len() < CALLS / 2, "{} lines", lines.len());
    assert!(lines.iter().all(|line| line.field("client").is_some()));
    end(served.cycle);
}

#[tokio::test]
async fn a_client_without_the_proto_files_is_told_of_the_interface_and_of_an_extra_service() {
    let served = served_with(PERIOD, an_extra_service());
    assert_told_of(SERVICE_NAME, &served).await;
    assert_told_of(<ServerReflectionServer<()> as NamedService>::NAME, &served).await;
    end(served.cycle);
}

#[tokio::test]
async fn an_extra_service_whose_descriptor_set_cannot_be_read_ends_serving_with_an_error() {
    let service = tonic_reflection::server::Builder::configure().build_v1alpha().unwrap();
    let served = served_with(PERIOD, ExtraServices::default().with(service, b"no descriptor set"));
    assert!(matches!(served.serving.await.unwrap(), Err(ServeError::Descriptors(_))));
    end(served.cycle);
}

/// Well above the time `serve` gives the calls under way, and far below a hang.
const ENDS_WITHIN: Duration = Duration::from_secs(10);

/// A follow of one of the cycle's own targets, with its first reading taken.
async fn following(served: &Served) -> tonic::Streaming<proto::Told> {
    let mut client = MachineClient::new(connected(served).await);
    let asked = proto::FollowRequest { targets: vec![EXCHANGE_FAILED.to_owned()], at_most_every_ms: 0 };
    let mut follow = client.follow(asked).await.unwrap().into_inner();
    follow.next().await.expect("the present reading").unwrap();
    follow
}

#[tokio::test]
async fn serving_ends_within_a_bound_while_a_client_follows() {
    let served = served();
    let _follow = following(&served).await;
    served.stop.send(()).unwrap();
    let ended = tokio::time::timeout(ENDS_WITHIN, served.serving).await;
    assert!(ended.expect("serving ended").unwrap().is_ok());
    end(served.cycle);
}

#[tokio::test]
async fn a_follow_ends_as_unavailable_when_serving_is_told_to_end() {
    let served = served();
    let mut follow = following(&served).await;
    served.stop.send(()).unwrap();
    let last = tokio::time::timeout(ENDS_WITHIN, follow.next()).await.expect("the follow ended");
    assert_eq!(last.expect("a status").unwrap_err().code(), Code::Unavailable);
    end(served.cycle);
}

#[tokio::test]
async fn a_command_under_way_when_serving_is_told_to_end_is_still_answered() {
    // Slow enough that the call is with the server, unanswered, when serving is told to end.
    const SLOW: Duration = Duration::from_millis(30);
    let served = served_every(SLOW);
    let mut client = MachineClient::new(connected(&served).await);
    let on = proto::Value { is: Some(value::Is::Boolean(true)) };
    let lit = proto::TargetValue { target: LAMP.to_owned(), value: Some(on) };
    let mut sent = Request::new(proto::Commands { commands: vec![lit] });
    sent.metadata_mut().insert(VERSION_KEY, version::current().parse().unwrap());
    let answer = tokio::spawn(async move { client.command(sent).await });
    tokio::time::sleep(SLOW / 3).await;
    assert!(!answer.is_finished(), "the command was answered before serving was told to end");
    served.stop.send(()).unwrap();

    let answered = answer.await.unwrap().expect("the call is answered").into_inner();
    assert_eq!(answered.rejection, None);
    assert!(answered.period.is_some(), "a cycle applied it");
    let ended = tokio::time::timeout(ENDS_WITHIN, served.serving).await;
    assert!(ended.expect("serving ended").unwrap().is_ok());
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
