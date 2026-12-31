//! The interface's calls, through a tonic client over a connection in memory, on the real
//! cycle thread with a simulated ring.

use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{ClientLimits, Clients, start};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{self, axis_command, rejection, value};
use ethercat_grpc::{ServiceOptions, VERSION_KEY, service, version};
use ethercat_machine_file::Families;
use ethercat_port::axis_part::{MOVE_END, MOVE_SPEED, POSITION};
use ethercat_port::bus_target::FAILED_EXCHANGES;
use ethercat_port::{
    AxisRefusal, Capacities, CycleEnd, Description, EEPROM_INTERFACE_REGISTERS, Limits, Quantity, Reading, State,
    TargetInfo, TargetKind, Value,
};
use ethercat_realtime::functions::utility;
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisSetup, Config, CycleThread, Homing, HomingMethod, RealtimeConfig, Side, Signal, SimBus,
    SimHandle,
};
use ethercat_testkit::log_lines::{LogLine, ReadLog};
use ethercat_testkit::{ring, wait_until_in_control};
use hyper_util::rt::TokioIo;
use rstest::rstest;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::DuplexStream;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::transport::{Endpoint, Server};
use tonic::{Code, Request, Response, Status, Streaming};
use tracing::Level;

type Client = MachineClient<tonic::transport::Channel>;

const PERIOD: Duration = Duration::from_millis(5);
const OUTPUTS: u16 = 1;
const LIGHTS: &str = include_str!("../../ethercat-devices-axis/tests/machines/lights.toml");
const LIGHTS_DRIVE: u32 = 0;

/// A service that takes connections in memory.
struct Served {
    connections: mpsc::Sender<std::io::Result<DuplexStream>>,
}

impl Served {
    fn new(clients: Clients, options: ServiceOptions) -> Served {
        let (connections, incoming) = mpsc::channel(4);
        let server = Server::builder().add_service(service(clients, options));
        tokio::spawn(server.serve_with_incoming(ReceiverStream::new(incoming)));
        Served { connections }
    }

    /// A client on a connection of its own. `stream_window` is how many bytes of one call's
    /// answers the server may send before the client has read them; `None` is the usual size.
    async fn connect(&self, stream_window: Option<u32>) -> Client {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        self.connections.send(Ok(theirs)).await.expect("the server runs");
        let mut ours = Some(ours);
        let connector = tower::service_fn(move |_: tonic::transport::Uri| {
            let io = ours.take().ok_or_else(|| std::io::Error::other("connected already"));
            async move { io.map(TokioIo::new) }
        });
        let endpoint = Endpoint::from_static("http://in.memory").initial_stream_window_size(stream_window);
        MachineClient::new(endpoint.connect_with_connector(connector).await.expect("connects"))
    }
}

/// A machine of four lamps with a cycle of `period`.
fn lamps_every(period: Duration, limits: ClientLimits) -> (Clients, CycleThread, SimHandle) {
    lamps_with(period, limits, |_| {})
}

/// The function blocks of the lamps machine that has some, in the order they run: the second
/// lets only one of `ONE_AT_A_TIME` be lit, the first one of the two other lamps.
const BLOCKS: [&str; 2] = ["OuterLamps", "OneAtATime"];
const ONE_AT_A_TIME: [&str; 2] = ["Lamp1", "Lamp2"];

fn with_blocks(config: &mut Config) {
    utility::mutually_exclusive(config, BLOCKS[0], &["Lamp0", "Lamp3"]);
    utility::mutually_exclusive(config, BLOCKS[1], &ONE_AT_A_TIME);
}

/// A machine of four lamps with a cycle of `period`, and what `more` adds to its configuration.
fn lamps_with(
    period: Duration,
    limits: ClientLimits,
    more: impl FnOnce(&mut Config),
) -> (Clients, CycleThread, SimHandle) {
    let mut config = Config::new("lamps", period);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let lamps = (0..4).map(|bit| Signal::new(&format!("Lamp{bit}"), Channel::new(bit))).collect();
    config.device(OUTPUTS, "EL2008", Terminals, NoConfig {}, lamps);
    more(&mut config);
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008")];
    let (bus, sim) = SimBus::with_ring(ring, period);
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    (start(port, Vec::new(), limits).unwrap(), cycle, sim)
}

/// The lamps machine behind a service without object access, and a client of it.
async fn lamps() -> (Client, CycleThread, SimHandle) {
    let (clients, cycle, sim) = lamps_every(PERIOD, ClientLimits::default());
    let served = Served::new(clients, ServiceOptions::default());
    (served.connect(None).await, cycle, sim)
}

/// Two lights on a simulated drive, behind a service with these options.
async fn lights(options: ServiceOptions) -> (Client, CycleThread, SimHandle) {
    let (clients, cycle, sim) = lights_machine();
    let served = Served::new(clients, options);
    (served.connect(None).await, cycle, sim)
}

/// Two lights on a simulated drive.
fn lights_machine() -> (Clients, CycleThread, SimHandle) {
    let families = Families::new().family(EcomodulFactory);
    let mut config = ethercat_machine_file::config(LIGHTS, &families).unwrap();
    let at_the_limit_switch = HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false };
    let homing = Homing::new(at_the_limit_switch, 40_000.0).zero_speed(800.0).acceleration(400_000.0);
    for light in ["Light1", "Light2"] {
        let axis = config.axis(light);
        config.configure(axis, AxisSetup::default().homing(homing));
        config.limit(axis, Quantity::Position, Limits::between(0, 600_000));
        config.limit(axis, Quantity::Speed, Limits { min: None, max: Some(40_000.0) });
        config.limit(axis, Quantity::Acceleration, Limits { min: None, max: Some(400_000.0) });
    }
    let (bus, sim) = SimBus::with_ring(ring![SimEcomodul::new()], config.period());
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    (start(port, Vec::new(), ClientLimits::default()).unwrap(), cycle, sim)
}

fn stop(cycle: CycleThread) {
    cycle.stop();
    cycle.join();
}

/// A call of a client that states this version of the interface, or none.
fn stating<T>(version: Option<&str>, message: T) -> Request<T> {
    let mut request = Request::new(message);
    if let Some(version) = version {
        request.metadata_mut().insert(VERSION_KEY, version.parse().unwrap());
    }
    request
}

/// A call of a client written for this version of the interface.
fn of_version<T>(version: &str, message: T) -> Request<T> {
    stating(Some(version), message)
}

/// A call of a client written for the server's own version.
fn current<T>(message: T) -> Request<T> {
    of_version(version::current(), message)
}

fn boolean(level: bool) -> proto::Value {
    proto::Value { is: Some(value::Is::Boolean(level)) }
}

fn integer(number: i64) -> proto::Value {
    proto::Value { is: Some(value::Is::Integer(number)) }
}

fn float(number: f64) -> proto::Value {
    proto::Value { is: Some(value::Is::Float(proto::Float { value: Some(number) })) }
}

fn to(target: &str, value: proto::Value) -> proto::TargetValue {
    proto::TargetValue { target: target.to_owned(), value: Some(value) }
}

fn one(target: &str, value: proto::Value) -> proto::Commands {
    proto::Commands { commands: vec![to(target, value)] }
}

/// What came of commands a client of the server's version sent.
async fn outcome(client: &mut Client, commands: proto::Commands) -> proto::Outcome {
    client.command(current(commands)).await.expect("the call is answered").into_inner()
}

/// Why commands a client of the server's version sent were rejected, or [`APPLIED`].
async fn commanded(client: &mut Client, commands: proto::Commands) -> Option<rejection::Why> {
    outcome(client, commands).await.rejection.map(|rejection| rejection.why.expect("a reason"))
}

const APPLIED: Option<rejection::Why> = None;

fn names(targets: &[&str]) -> Vec<String> {
    targets.iter().map(|name| (*name).to_owned()).collect()
}

async fn following(client: &mut Client, targets: &[&str], at_most_every_ms: u32) -> Streaming<proto::Told> {
    let request = proto::FollowRequest { targets: names(targets), at_most_every_ms };
    client.follow(request).await.expect("the follow starts").into_inner()
}

/// The next reading of a follow, with its value and period.
async fn told(follow: &mut Streaming<proto::Told>) -> (String, Option<value::Is>, u64) {
    let next = tokio::time::timeout(Duration::from_secs(10), follow.message()).await.expect("a reading in time");
    let told = next.expect("no error").expect("the follow goes on");
    (told.target, told.reading.and_then(|reading| reading.value).and_then(|value| value.is), told.period)
}

fn lit(sim: &SimHandle) -> u8 {
    sim.outputs(OUTPUTS)[0]
}

// -- description and version --

#[tokio::test]
async fn the_description_names_every_target_with_its_kind_and_the_interfaces_version() {
    let (mut client, cycle, _sim) = lamps().await;
    let description = client.describe(proto::DescribeRequest {}).await.unwrap().into_inner();
    assert_eq!(description.machine, "lamps");
    assert_eq!(description.period_us, PERIOD.as_micros() as u64);
    assert_eq!(description.interface_version, version::current());
    assert!(!description.object_access);
    for lamp in ["Lamp0", "Lamp1", "Lamp2", "Lamp3"] {
        let target = description.targets.iter().find(|target| target.name == lamp).expect(lamp);
        assert_eq!((target.kind(), target.writable), (proto::Kind::Boolean, true));
        assert_eq!((target.r#virtual, target.device), (false, Some(OUTPUTS.into())));
    }
    assert_eq!(description.devices.len(), 2);
    stop(cycle);
}

#[tokio::test]
async fn a_part_is_described_with_the_name_of_the_target_it_belongs_to() {
    let (mut client, cycle, _sim) = lights(ServiceOptions::default()).await;
    let description = client.describe(proto::DescribeRequest {}).await.unwrap().into_inner();
    let of = |name: &str| description.targets.iter().find(|target| target.name == name).expect("described");
    assert_eq!(of("Light1").part_of, None);
    assert_eq!(of("Light1").kind(), proto::Kind::Axis);
    assert_eq!(of("Light1.drive_fault").part_of.as_deref(), Some("Light1"));
    assert_eq!(of("Light2.drive_fault").part_of.as_deref(), Some("Light2"));
    stop(cycle);
}

#[tokio::test]
async fn a_target_is_described_with_the_group_it_is_shown_in_and_a_part_with_that_of_its_whole() {
    let (clients, cycle, _sim) = lights_machine();
    let grouped = clients.with_display_groups(&[("Light1".to_owned(), "Lift".to_owned())]);
    let mut client = Served::new(grouped, ServiceOptions::default()).connect(None).await;
    let description = client.describe(proto::DescribeRequest {}).await.unwrap().into_inner();
    let group_of = |name: &str| {
        let target = description.targets.iter().find(|target| target.name == name).expect(name);
        target.display_group.clone()
    };
    assert_eq!(group_of("Light1").as_deref(), Some("Lift"));
    assert_eq!(group_of(&format!("Light1.{POSITION}")).as_deref(), Some("Lift"));
    assert_eq!(group_of("Light2"), None);
    stop(cycle);
}

#[tokio::test]
async fn hello_says_whether_the_version_in_the_call_may_command() {
    let (mut client, cycle, _sim) = lamps().await;
    let own = client.hello(current(proto::HelloRequest {})).await.unwrap().into_inner();
    assert_eq!((own.interface_version.as_str(), own.may_command), (version::current(), true));
    let other = client.hello(of_version("999.0.0", proto::HelloRequest {})).await.unwrap().into_inner();
    assert!(!other.may_command);
    let none = client.hello(proto::HelloRequest {}).await.unwrap().into_inner();
    assert!(!none.may_command);
    stop(cycle);
}

// -- commands --

#[tokio::test]
async fn a_command_is_answered_as_applied_when_the_ring_has_it() {
    let (mut client, cycle, sim) = lamps().await;
    let answer = outcome(&mut client, one("Lamp2", boolean(true))).await;
    assert_eq!(answer.rejection, None);
    assert!(answer.period.is_some_and(|period| period > 0), "{answer:?}");
    assert_eq!(lit(&sim), 0b0100);
    stop(cycle);
}

#[tokio::test]
async fn a_command_the_cycle_rejects_is_answered_with_its_reason() {
    let (mut client, cycle, sim) = lamps().await;
    let answer = outcome(&mut client, one("Lamp0", integer(1))).await;
    let wrong_kind = rejection::Why::Reason(proto::Reason::WrongValueKind.into());
    assert_eq!(answer.rejection.and_then(|rejection| rejection.why), Some(wrong_kind));
    assert!(answer.period.is_some_and(|period| period > 0), "a cycle rejected it");
    assert_eq!(lit(&sim), 0);
    stop(cycle);
}

#[tokio::test]
async fn commands_of_one_call_are_sent_together_and_answered_once() {
    let (mut client, cycle, sim) = lamps().await;
    let both = proto::Commands { commands: vec![to("Lamp0", boolean(true)), to("Lamp3", boolean(true))] };
    assert_eq!(commanded(&mut client, both).await, APPLIED);
    assert_eq!(lit(&sim), 0b1001);
    stop(cycle);
}

#[tokio::test]
async fn a_call_stops_at_its_first_rejected_command_and_is_answered_with_that_rejection() {
    let (mut client, cycle, sim) = lamps().await;
    let group = proto::Commands { commands: vec![to("Lamp0", integer(1)), to("Lamp3", boolean(true))] };
    let wrong_kind = rejection::Why::Reason(proto::Reason::WrongValueKind.into());
    assert_eq!(commanded(&mut client, group).await, Some(wrong_kind));
    assert_eq!(lit(&sim), 0, "the lamp after the rejected command was not switched on");
    stop(cycle);
}

#[tokio::test]
async fn a_rejected_call_tells_the_place_of_the_command_it_is_for_and_an_applied_one_none() {
    let (mut client, cycle, sim) = lamps().await;
    let group = vec![to("Lamp0", boolean(true)), to("Lamp1", integer(1)), to("Lamp3", boolean(true))];
    let rejected = outcome(&mut client, proto::Commands { commands: group }).await.rejection.expect("rejected");
    assert_eq!(rejected.command, Some(1));
    assert_eq!(lit(&sim), 0b0001, "the command before the rejected one stays applied");
    assert_eq!(outcome(&mut client, one("Lamp3", boolean(true))).await.rejection, None);
    stop(cycle);
}

#[tokio::test]
async fn a_command_a_function_block_refuses_is_answered_with_the_blocks_name() {
    let (clients, cycle, sim) = lamps_with(PERIOD, ClientLimits::default(), with_blocks);
    let mut client = Served::new(clients, ServiceOptions::default()).connect(None).await;
    let described = client.describe(proto::DescribeRequest {}).await.unwrap().into_inner();
    assert_eq!(described.function_blocks, BLOCKS);
    let [first, second] = ONE_AT_A_TIME;
    assert_eq!(commanded(&mut client, one(first, boolean(true))).await, APPLIED);
    let rejected = outcome(&mut client, one(second, boolean(true))).await.rejection.expect("rejected");
    let Some(rejection::Why::Refused(refusal)) = rejected.why else { panic!("not refused by a block: {rejected:?}") };
    assert_eq!(refusal.function_block, BLOCKS[1]);
    assert!(rejected.explanation.contains(BLOCKS[1]), "{}", rejected.explanation);
    assert!(rejected.explanation.contains(&refusal.why), "{}", rejected.explanation);
    assert_eq!(lit(&sim), 0b0010);
    stop(cycle);
}

#[tokio::test]
async fn the_count_of_failed_exchanges_reaches_a_client_as_a_reading() {
    let (mut client, cycle, sim) = lamps().await;
    sim.set_failing(true);
    let asked = proto::TargetNames { targets: vec![FAILED_EXCHANGES.to_owned()] };
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let readings = client.read(asked.clone()).await.unwrap().into_inner().readings;
        let value = readings[0].reading.clone().and_then(|reading| reading.value).and_then(|value| value.is);
        match value {
            Some(value::Is::Integer(failed)) if failed > 0 => break,
            Some(value::Is::Integer(_)) if Instant::now() < until => tokio::time::sleep(PERIOD).await,
            other => panic!("{FAILED_EXCHANGES} reads {other:?}"),
        }
    }
    stop(cycle);
}

#[tokio::test]
async fn a_client_gives_and_reads_an_integer_as_it_is_up_to_both_ends_of_64_bits() {
    const COUNT: &str = "Count";
    let (clients, cycle, _sim) = lamps_with(PERIOD, ClientLimits::default(), |config| {
        config.virtual_signal(COUNT, 0).client_writable();
    });
    let served = Served::new(clients, ServiceOptions::default());
    let mut client = served.connect(None).await;
    for number in [i64::MIN, -1, (1 << 53) + 1, i64::MAX] {
        assert_eq!(commanded(&mut client, one(COUNT, integer(number))).await, APPLIED, "{number}");
        let asked = proto::TargetNames { targets: names(&[COUNT]) };
        let readings = client.read(asked).await.unwrap().into_inner().readings;
        assert_eq!(readings[0].reading.as_ref().and_then(|reading| reading.value), Some(integer(number)));
    }
    stop(cycle);
}

#[tokio::test]
async fn a_value_of_another_kind_than_the_targets_is_answered_as_the_wrong_kind_also_a_number_without_decimals() {
    let (clients, cycle, _sim) = lamps_with(PERIOD, ClientLimits::default(), |config| {
        config.virtual_signal("Count", 0).client_writable();
        config.virtual_signal("Level", 0.0).client_writable();
    });
    let mut client = Served::new(clients, ServiceOptions::default()).connect(None).await;
    let wrong_kind = Some(rejection::Why::Reason(proto::Reason::WrongValueKind.into()));
    for (target, value) in [
        ("Count", float(40.0)),
        ("Count", boolean(true)),
        ("Level", integer(40)),
        ("Level", boolean(true)),
        ("Lamp0", integer(1)),
        ("Lamp0", float(1.0)),
    ] {
        assert_eq!(commanded(&mut client, one(target, value)).await, wrong_kind, "{value:?} for {target}");
    }
    assert_eq!(commanded(&mut client, one("Count", integer(40))).await, APPLIED);
    assert_eq!(commanded(&mut client, one("Level", float(40.0))).await, APPLIED);
    stop(cycle);
}

#[tokio::test]
async fn a_value_that_is_a_reading_is_not_queued_and_answered_as_the_wrong_kind() {
    let (mut client, cycle, sim) = lamps().await;
    let measured = proto::Value { is: Some(value::Is::Axis(proto::AxisState::Idle.into())) };
    let wrong_kind = rejection::Why::Reason(proto::Reason::WrongValueKind.into());
    let alone = outcome(&mut client, one("Lamp0", measured.clone())).await;
    assert_eq!(alone.rejection.and_then(|rejection| rejection.why), Some(wrong_kind));
    assert_eq!(alone.period, None);
    // In a group, the answer says which command it is, and the one before it is not queued.
    let group = proto::Commands { commands: vec![to("Lamp0", boolean(true)), to("Lamp1", measured)] };
    let answer = outcome(&mut client, group).await;
    assert_eq!((answer.period, answer.rejection.and_then(|rejection| rejection.command)), (None, Some(1)));
    assert_eq!(lit(&sim), 0);
    stop(cycle);
}

#[tokio::test]
async fn a_call_naming_a_target_the_machine_lacks_fails_as_not_found_and_gives_none_of_its_commands() {
    let (mut client, cycle, sim) = lamps().await;
    let with_a_stranger = proto::Commands { commands: vec![to("Lamp0", boolean(true)), to("Lamp9", boolean(true))] };
    let refused = client.command(current(with_a_stranger)).await.unwrap_err();
    assert_eq!(refused.code(), Code::NotFound);
    // A later command has reached the ring, and the refused call's lamp is still off.
    assert_eq!(commanded(&mut client, one("Lamp1", boolean(true))).await, APPLIED);
    assert_eq!(lit(&sim), 0b0010);
    stop(cycle);
}

#[tokio::test]
async fn a_command_without_a_version_or_of_an_incompatible_one_fails_and_gives_nothing() {
    let (mut client, cycle, sim) = lamps().await;
    let without = client.command(one("Lamp0", boolean(true))).await.unwrap_err();
    assert_eq!(without.code(), Code::FailedPrecondition);
    let incompatible = client.command(of_version("999.0.0", one("Lamp0", boolean(true)))).await.unwrap_err();
    assert_eq!(incompatible.code(), Code::FailedPrecondition);
    assert_eq!(commanded(&mut client, one("Lamp1", boolean(true))).await, APPLIED);
    assert_eq!(lit(&sim), 0b0010);
    stop(cycle);
}

#[tokio::test]
async fn a_call_without_a_command_or_without_a_value_is_an_invalid_argument() {
    let (mut client, cycle, _sim) = lamps().await;
    let empty = client.command(current(proto::Commands { commands: vec![] })).await.unwrap_err();
    assert_eq!(empty.code(), Code::InvalidArgument);
    let valueless = proto::TargetValue { target: "Lamp0".into(), value: None };
    let valueless = client.command(current(proto::Commands { commands: vec![valueless] })).await.unwrap_err();
    assert_eq!(valueless.code(), Code::InvalidArgument);
    stop(cycle);
}

#[tokio::test]
async fn a_caller_that_leaves_before_the_outcome_cancels_nothing() {
    // A long period: the outcome cannot be there before the caller has left.
    let period = Duration::from_millis(30);
    let (clients, cycle, sim) = lamps_every(period, ClientLimits::default());
    let mut client = Served::new(clients, ServiceOptions::default()).connect(None).await;
    let call = client.command(current(one("Lamp3", boolean(true))));
    let left = tokio::time::timeout(period / 3, call).await;
    assert!(left.is_err(), "the outcome came before the caller left");
    let until = Instant::now() + Duration::from_secs(2);
    while lit(&sim) != 0b1000 && Instant::now() < until {
        tokio::time::sleep(period).await;
    }
    assert_eq!(lit(&sim), 0b1000);
    stop(cycle);
}

// -- the log --

/// A reading, which no target accepts as a command.
fn idle() -> proto::Value {
    proto::Value { is: Some(value::Is::Axis(proto::AxisState::Idle.into())) }
}

fn group(commands: &[proto::TargetValue]) -> proto::Commands {
    proto::Commands { commands: commands.to_vec() }
}

/// The one line that a call leaves in the log.
async fn line_of(log: &ReadLog, client: &mut Client, call: Request<proto::Commands>) -> LogLine {
    let before = log.lines().len();
    // What it is answered with is another test's.
    let _ = client.command(call).await;
    match &log.lines()[before..] {
        [line] => line.clone(),
        other => panic!("not one line: {other:?}"),
    }
}

#[tokio::test]
async fn a_call_has_one_line_in_the_log_wherever_it_is_refused() {
    let log = ReadLog::start();
    let (mut client, cycle, _sim) = lamps().await;
    let applied = line_of(&log, &mut client, current(one("Lamp0", boolean(true)))).await;
    assert_eq!((applied.level, applied.field("reason")), (Level::INFO, None));
    let on = to("Lamp0", boolean(true));
    for refused in [
        // By the cycle.
        current(one(FAILED_EXCHANGES, boolean(true))),
        // Before its commands are queued.
        Request::new(one("Lamp0", boolean(true))),
        current(one("Lamp9", boolean(true))),
        current(one("Lamp0", idle())),
        current(one("Lamp0", proto::Value { is: None })),
        current(group(&[])),
        current(group(&vec![on; 100_000])),
    ] {
        let line = line_of(&log, &mut client, refused).await;
        assert!(line.level == Level::WARN && line.field("reason").is_some(), "{line:?}");
    }
    stop(cycle);

    // By the front end.
    let (clients, _cycle) = with_a_full_queue().await;
    let mut client = Served::new(clients, ServiceOptions::default()).connect(None).await;
    let line = line_of(&log, &mut client, current(one("Switch", boolean(true)))).await;
    assert!(line.level == Level::WARN && line.field("reason").is_some(), "{line:?}");
}

#[tokio::test]
async fn the_line_of_a_call_refused_before_its_commands_are_queued_tells_which_command_and_what_the_client_is_told() {
    let log = ReadLog::start();
    let (mut client, cycle, _sim) = lamps().await;
    let call = group(&[to("Lamp0", boolean(true)), to("Lamp1", idle())]);
    let line = line_of(&log, &mut client, current(call.clone())).await;
    let told = outcome(&mut client, call).await.rejection.expect("rejected").explanation;
    assert_eq!(line.field("target"), Some("Lamp0; Lamp1"));
    assert_eq!(line.field("rejected_target"), Some("Lamp1"));
    assert_eq!(line.field("reason"), Some(told.as_str()));
    stop(cycle);
}

#[tokio::test]
async fn a_refused_call_that_is_repeated_does_not_fill_the_log_and_hides_no_other() {
    const REPEATED: usize = 200;
    let log = ReadLog::start();
    let (mut client, cycle, _sim) = lamps().await;
    for _ in 0..REPEATED {
        client.command(one("Lamp0", boolean(true))).await.unwrap_err();
    }
    assert!(log.lines().len() < REPEATED / 10, "{} lines", log.lines().len());
    client.command(one("Lamp1", boolean(true))).await.unwrap_err();
    assert_eq!(log.lines_of("Lamp1").len(), 1);
    stop(cycle);
}

/// Waits until the log has `count` lines with this field, and gives them.
async fn lines_with(log: &ReadLog, field: &str, count: usize) -> Vec<LogLine> {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let lines: Vec<_> = log.lines().into_iter().filter(|line| line.field(field).is_some()).collect();
        if lines.len() >= count {
            return lines;
        }
        assert!(Instant::now() < until, "{lines:?}");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

#[tokio::test]
async fn the_log_tells_who_follows_readings_and_why_they_end() {
    let log = ReadLog::start();
    let (mut client, cycle, _sim) = lamps().await;
    client.follow(proto::FollowRequest { targets: names(&["Lamp9"]), at_most_every_ms: 0 }).await.unwrap_err();
    assert_eq!(log.lines().last().map(|line| line.level), Some(Level::WARN));

    let left = following(&mut client, &["Lamp0", "Lamp1"], 0).await;
    assert_eq!(log.lines().last().and_then(|line| line.field("targets").map(str::to_owned)), Some("2".to_owned()));
    drop(left);
    lines_with(&log, "because", 1).await;
    let _cut_off = following(&mut client, &["Lamp0"], 0).await;
    stop(cycle);
    let ends = lines_with(&log, "because", 2).await;
    assert_ne!(ends[0].field("because"), ends[1].field("because"));
}

#[rstest]
#[case::written(KEPT, Level::INFO, None)]
#[case::refused_by_the_device(proto::ObjectRequest { index: 0x5FFF, ..KEPT }, Level::WARN, Some(()))]
#[tokio::test]
async fn a_write_to_a_device_is_logged_with_its_data_and_a_read_for_whoever_debugs(
    #[case] object: proto::ObjectRequest,
    #[case] level: Level,
    #[case] problem: Option<()>,
) {
    let log = ReadLog::start();
    let (mut client, cycle, _sim) = lights(for_debugging()).await;
    client.write_object(current(write(&object, vec![0x40, 0x0A, 0, 0]))).await.unwrap();
    client.read_object(object).await.unwrap();
    let [written, read] = &lines_with(&log, "of", 2).await[..] else { panic!("{:?}", log.lines()) };
    assert_eq!((written.level, written.field("written")), (level, Some("40 0a 00 00")));
    assert_eq!(read.level, Level::DEBUG);
    for line in [written, read] {
        assert_eq!(line.field("problem").map(drop), problem);
        assert_eq!(line.field("position"), Some(object.device.to_string().as_str()));
    }
    stop(cycle);
}

// -- readings --

#[tokio::test]
async fn a_read_gives_the_readings_asked_for_in_the_order_asked() {
    let (mut client, cycle, _sim) = lamps().await;
    let lit = outcome(&mut client, one("Lamp1", boolean(true))).await;
    let asked = proto::TargetNames { targets: names(&["Lamp1", "Lamp0"]) };
    let readings = client.read(asked).await.unwrap().into_inner().readings;
    let level = |told: &proto::Told| told.reading.clone().and_then(|reading| reading.value).and_then(|value| value.is);
    assert_eq!(readings.iter().map(|told| told.target.as_str()).collect::<Vec<_>>(), ["Lamp1", "Lamp0"]);
    assert_eq!(level(&readings[0]), Some(value::Is::Boolean(true)));
    assert_eq!(level(&readings[1]), Some(value::Is::Boolean(false)));
    // Both are of one cycle, which is not before the one that lit the lamp.
    assert_eq!(readings[0].period, readings[1].period);
    assert!(readings[0].period >= lit.period.expect("a cycle lit it"));
    assert!(readings[0].reading.as_ref().unwrap().fresh_at.is_some());
    stop(cycle);
}

#[tokio::test]
async fn a_read_or_a_follow_of_a_target_the_machine_lacks_fails_as_not_found() {
    let (mut client, cycle, _sim) = lamps().await;
    let asked = proto::TargetNames { targets: names(&["Lamp0", "Lamp9"]) };
    assert_eq!(client.read(asked).await.unwrap_err().code(), Code::NotFound);
    let request = proto::FollowRequest { targets: names(&["Lamp9"]), at_most_every_ms: 0 };
    assert_eq!(client.follow(request).await.unwrap_err().code(), Code::NotFound);
    stop(cycle);
}

#[tokio::test]
async fn a_call_with_more_commands_than_the_queue_holds_is_answered_before_its_commands_are_looked_at() {
    let (mut client, cycle, _sim) = lamps().await;
    // A target the machine lacks fails the call where it is looked at.
    let nowhere = proto::TargetValue { target: "Nowhere".to_owned(), value: None };
    let answer = outcome(&mut client, proto::Commands { commands: vec![nowhere; 100_000] }).await;
    let rejection = answer.rejection.expect("rejected");
    assert_eq!(rejection.why, Some(rejection::Why::Reason(proto::Reason::QueueFull.into())));
    // It is for the whole call, and none of it reached a cycle.
    assert_eq!((rejection.command, answer.period), (None, None));
    stop(cycle);
}

/// A machine of one switch, whose command queue is full and never read, and the cycle's end of it.
async fn with_a_full_queue() -> (Clients, CycleEnd) {
    let switch = TargetInfo { writable: true, ..TargetInfo::new("Switch", TargetKind::Boolean) };
    let description = Description {
        machine: String::new(),
        simulated: true,
        boot_id: 0,
        fingerprint: 0,
        period: PERIOD,
        targets: vec![switch],
        devices: vec![],
        functions: vec![],
        ring_mismatches: vec![],
    };
    let readings = [Reading { value: Value::Boolean(false), fresh_at: Some(0) }];
    let initial = State { period: 0, at: Instant::now(), readings: readings.into() };
    let (port, cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
    let clients = start(port, Vec::new(), ClientLimits::default().queue_wait(Duration::ZERO)).unwrap();
    clients.send(&vec![(0, Value::Boolean(true)); clients.most_commands_together()]).await.unwrap();
    (clients, cycle)
}

#[tokio::test]
async fn a_command_that_finds_no_room_in_the_queue_in_time_is_not_queued_and_answered_with_the_full_queue() {
    let (clients, _cycle) = with_a_full_queue().await;
    let mut client = Served::new(clients, ServiceOptions::default()).connect(None).await;
    let answered = tokio::time::timeout(Duration::from_secs(10), outcome(&mut client, one("Switch", boolean(true))));
    let answer = answered.await.expect("answered without room in the queue");
    let full = rejection::Why::Reason(proto::Reason::QueueFull.into());
    assert_eq!(answer.rejection.and_then(|rejection| rejection.why), Some(full));
    assert_eq!(answer.period, None);
}

#[tokio::test]
async fn a_follow_of_no_target_is_an_invalid_argument() {
    let (mut client, cycle, _sim) = lamps().await;
    let request = proto::FollowRequest { targets: vec![], at_most_every_ms: 0 };
    assert_eq!(client.follow(request).await.unwrap_err().code(), Code::InvalidArgument);
    stop(cycle);
}

#[tokio::test]
async fn a_follow_gives_the_present_reading_and_then_every_change_of_what_it_follows() {
    let (mut client, cycle, _sim) = lamps().await;
    let mut follow = following(&mut client, &["Lamp0"], 0).await;
    let (target, present, _) = told(&mut follow).await;
    assert_eq!((target.as_str(), present), ("Lamp0", Some(value::Is::Boolean(false))));
    // A lamp nobody follows changes in between.
    for (lamp, level) in [("Lamp0", true), ("Lamp1", true), ("Lamp0", false)] {
        assert_eq!(commanded(&mut client, one(lamp, boolean(level))).await, APPLIED);
    }
    for level in [true, false] {
        let (target, value, _) = told(&mut follow).await;
        assert_eq!((target.as_str(), value), ("Lamp0", Some(value::Is::Boolean(level))));
    }
    stop(cycle);
    // The realtime part ended: the server ends the follow.
    assert_eq!(follow.message().await.unwrap_err().code(), Code::Aborted);
}

#[tokio::test]
async fn a_follow_with_a_least_time_gives_the_latest_value_when_the_time_is_over() {
    let (mut client, cycle, _sim) = lamps().await;
    let apart = 40;
    let mut follow = following(&mut client, &["Lamp2"], (apart * PERIOD).as_millis() as u32).await;
    let (_, present, first) = told(&mut follow).await;
    assert_eq!(present, Some(value::Is::Boolean(false)));
    // On, off, on, well within the time.
    for level in [true, false, true] {
        assert_eq!(commanded(&mut client, one("Lamp2", boolean(level))).await, APPLIED);
    }
    let (_, latest, second) = told(&mut follow).await;
    assert_eq!(latest, Some(value::Is::Boolean(true)));
    assert!(second - first >= apart as u64, "{first} then {second}");
    stop(cycle);
}

#[tokio::test]
async fn a_follow_whose_caller_does_not_read_is_ended_by_the_server() {
    let limits = ClientLimits::default().unread(2);
    let (clients, cycle, _sim) = lamps_every(PERIOD, limits);
    let served = Served::new(clients, ServiceOptions::default());
    // The follower's connection lets the server send little that is not read.
    let (mut follower, mut other) = (served.connect(Some(64)).await, served.connect(None).await);
    let mut follow = following(&mut follower, &["Lamp0"], 0).await;
    let changes = 60;
    for change in 0..changes {
        assert_eq!(commanded(&mut other, one("Lamp0", boolean(change % 2 == 0))).await, APPLIED);
    }
    let mut read = 0;
    let ended = loop {
        match follow.message().await {
            Ok(Some(_)) => read += 1,
            Ok(None) => panic!("the follow ended without saying why"),
            Err(status) => break status,
        }
    };
    assert_eq!(ended.code(), Code::Aborted);
    assert!(read < changes, "every change was kept for a caller that did not read");
    // No other caller is touched.
    assert_eq!(commanded(&mut other, one("Lamp1", boolean(true))).await, APPLIED);
    stop(cycle);
}

// -- an axis --

fn axis(command: axis_command::Is) -> proto::Value {
    proto::Value { is: Some(value::Is::AxisCommand(proto::AxisCommand { is: Some(command) })) }
}

/// Reads the follow until the axis shows this state.
async fn shows(follow: &mut Streaming<proto::Told>, state: proto::AxisState) {
    loop {
        if let (_, Some(value::Is::Axis(shown)), _) = told(follow).await
            && shown == i32::from(state)
        {
            return;
        }
    }
}

/// What one measured part of an axis reads now.
async fn measured(client: &mut Client, axis: &str, part: &str) -> Option<f64> {
    let asked = proto::TargetNames { targets: vec![format!("{axis}.{part}")] };
    let readings = client.read(asked).await.unwrap().into_inner().readings;
    let value = readings[0].reading.clone().and_then(|reading| reading.value).and_then(|value| value.is);
    match value {
        Some(value::Is::Float(measured)) => measured.value,
        other => panic!("{axis}.{part} reads {other:?}"),
    }
}

#[tokio::test]
async fn an_axis_is_enabled_homed_and_moved_to_a_position_through_the_interface() {
    let (mut client, cycle, _sim) = lights(ServiceOptions::default()).await;
    let mut follow = following(&mut client, &["Light1"], 0).await;
    shows(&mut follow, proto::AxisState::Disabled).await;
    let nothing = proto::Nothing {};
    assert_eq!(commanded(&mut client, one("Light1", axis(axis_command::Is::Enable(nothing)))).await, APPLIED);
    shows(&mut follow, proto::AxisState::NotHomed).await;
    assert_eq!(commanded(&mut client, one("Light1", axis(axis_command::Is::Home(nothing)))).await, APPLIED);
    shows(&mut follow, proto::AxisState::Homing).await;
    shows(&mut follow, proto::AxisState::Idle).await;
    // A move at the client's own speed: the write to the axis's setting and the move, together.
    let there = 2_000.0;
    let speed = float(10_000.0);
    let moved = axis(axis_command::Is::MoveTo(proto::MoveTo { position: there, direction: None }));
    let at_its_speed =
        proto::Commands { commands: vec![to(&format!("Light1.{MOVE_SPEED}"), speed), to("Light1", moved)] };
    assert_eq!(commanded(&mut client, at_its_speed).await, APPLIED);
    shows(&mut follow, proto::AxisState::Moving).await;
    assert_eq!(measured(&mut client, "Light1", MOVE_END).await, Some(there));
    shows(&mut follow, proto::AxisState::Idle).await;
    assert_eq!(measured(&mut client, "Light1", POSITION).await, Some(there));
    stop(cycle);
}

#[tokio::test]
async fn an_axis_command_the_axis_refuses_now_is_answered_with_the_axis_refusal() {
    let (mut client, cycle, _sim) = lights(ServiceOptions::default()).await;
    let home = axis(axis_command::Is::Home(proto::Nothing {}));
    let rejected = outcome(&mut client, one("Light1", home)).await.rejection.expect("rejected");
    assert_eq!(rejected.why, Some(rejection::Why::Axis(proto::AxisRefusal::NotEnabled.into())));
    assert_eq!(rejected.explanation, AxisRefusal::NotEnabled.to_string());
    stop(cycle);
}

// -- objects --

/// The highest position of the first axis, which the drive keeps as it is written.
const KEPT: proto::ObjectRequest = proto::ObjectRequest { device: LIGHTS_DRIVE, index: 0x607D, subindex: 2 };

fn write(to: &proto::ObjectRequest, data: Vec<u8>) -> proto::ObjectWrite {
    proto::ObjectWrite { device: to.device, index: to.index, subindex: to.subindex, data }
}

fn for_debugging() -> ServiceOptions {
    ServiceOptions::default().object_access(true)
}

#[tokio::test]
async fn a_server_started_for_debugging_says_so_and_reads_what_a_caller_wrote_to_an_object() {
    use proto::device_reply::Is;
    let (mut client, cycle, _sim) = lights(for_debugging()).await;
    assert!(client.describe(proto::DescribeRequest {}).await.unwrap().into_inner().object_access);
    let wanted = 123_456i32.to_le_bytes().to_vec();
    let written = client.write_object(current(write(&KEPT, wanted.clone()))).await.unwrap().into_inner();
    assert_eq!(written.is, Some(Is::Data(vec![])));
    let read = client.read_object(KEPT).await.unwrap().into_inner();
    assert_eq!(read.is, Some(Is::Data(wanted)));
    stop(cycle);
}

#[test]
fn an_object_read_under_way_holds_no_thread_of_the_runtime() {
    // One thread for everything that blocks: a read that held it would keep the job below
    // waiting until the device has answered.
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().max_blocking_threads(1).build().unwrap();
    runtime.block_on(async {
        let device_answers_after = Duration::from_secs(1);
        let (mut client, cycle, sim) = lights(for_debugging()).await;
        sim.set_mailbox_delay(device_answers_after);
        let read = tokio::spawn(async move { client.read_object(KEPT).await });
        // Long enough for the call to reach the mailbox thread, short against the device's answer.
        tokio::time::sleep(device_answers_after / 10).await;
        let begun = Instant::now();
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        assert!(begun.elapsed() < device_answers_after / 2, "{:?}", begun.elapsed());
        let read = read.await.unwrap().unwrap().into_inner();
        assert!(matches!(read.is, Some(proto::device_reply::Is::Data(_))), "{read:?}");
        stop(cycle);
    });
}

#[tokio::test]
async fn an_object_the_device_lacks_is_answered_with_the_devices_abort_code() {
    use proto::device_reply::Is;
    let (mut client, cycle, _sim) = lights(for_debugging()).await;
    let missing = proto::ObjectRequest { device: LIGHTS_DRIVE, index: 0x1234, subindex: 0 };
    let read = client.read_object(missing).await.unwrap().into_inner();
    assert_eq!(read.is, Some(Is::Abort(ABORT_NO_OBJECT)));
    let written = client.write_object(current(write(&missing, vec![1]))).await.unwrap().into_inner();
    assert_eq!(written.is, Some(Is::Abort(ABORT_NO_OBJECT)));
    stop(cycle);
}

// -- registers --

/// A register beside the EEPROM interface, on the lights' drive.
fn beside_the_eeprom(bytes: u32) -> proto::RegisterRequest {
    let address = u32::from(*EEPROM_INTERFACE_REGISTERS.end()) + 1;
    proto::RegisterRequest { device: LIGHTS_DRIVE, address, bytes }
}

fn written_to(register: &proto::RegisterRequest, data: Vec<u8>) -> proto::RegisterWrite {
    proto::RegisterWrite { device: register.device, address: register.address, data }
}

#[tokio::test]
async fn a_server_started_for_debugging_reads_what_a_caller_wrote_to_a_register() {
    use proto::device_reply::Is;
    let (mut client, cycle, _sim) = lights(for_debugging()).await;
    let (register, wanted) = (beside_the_eeprom(2), vec![0x34, 0x12]);
    let written = client.write_register(current(written_to(&register, wanted.clone()))).await.unwrap().into_inner();
    assert_eq!(written.is, Some(Is::Data(vec![])));
    let read = client.read_register(register).await.unwrap().into_inner();
    assert_eq!(read.is, Some(Is::Data(wanted)));
    stop(cycle);
}

#[tokio::test]
async fn a_register_write_that_reaches_the_eeprom_interface_is_answered_as_a_failure_and_writes_nothing() {
    use proto::device_reply::Is;
    let (mut client, cycle, _sim) = lights(for_debugging()).await;
    let eeprom =
        proto::RegisterRequest { address: (*EEPROM_INTERFACE_REGISTERS.start()).into(), ..beside_the_eeprom(2) };
    let written = client.write_register(current(written_to(&eeprom, vec![0xFF; 2]))).await.unwrap().into_inner();
    assert!(matches!(written.is, Some(Is::Failure(_))), "{written:?}");
    let read = client.read_register(eeprom).await.unwrap().into_inner();
    assert_eq!(read.is, Some(Is::Data(vec![0; 2])));
    stop(cycle);
}

// -- who may read and write a device outside the cycle --

/// What a call that reads or writes a device came to.
#[derive(Debug, Clone, Copy, PartialEq)]
enum CameTo {
    Done,
    Aborted,
    Failed,
    Refused(Code),
}

fn came_to(answered: Result<Response<proto::DeviceReply>, Status>) -> CameTo {
    use proto::device_reply::Is;
    match answered.map(|reply| reply.into_inner().is.expect("a reply")) {
        Ok(Is::Data(_)) => CameTo::Done,
        Ok(Is::Abort(_)) => CameTo::Aborted,
        Ok(Is::Failure(_)) => CameTo::Failed,
        Err(status) => CameTo::Refused(status.code()),
    }
}

/// A device that is not in the ring of the lights.
const NO_DEVICE: u32 = 7;

/// An object and a register are read and written under the same rules. A call that is not to
/// write leaves both as they were. A ring position has 16 bits: `1 << 16` is not taken for 0.
#[rstest]
#[rustfmt::skip]
//                                a debugging server, the client's version,      the device,   a read comes to,                         and a write
#[case::not_started_for_debugging(false,              Some(version::current()),  LIGHTS_DRIVE, CameTo::Refused(Code::PermissionDenied), CameTo::Refused(Code::PermissionDenied))]
#[case::no_version(               true,               None,                      LIGHTS_DRIVE, CameTo::Done,                            CameTo::Refused(Code::FailedPrecondition))]
#[case::another_version(          true,               Some("999.0.0"),           LIGHTS_DRIVE, CameTo::Done,                            CameTo::Refused(Code::FailedPrecondition))]
#[case::device_not_there(         true,               Some(version::current()),  NO_DEVICE,    CameTo::Failed,                          CameTo::Failed)]
#[case::no_device_number(         true,               Some(version::current()),  1 << 16,      CameTo::Refused(Code::InvalidArgument),  CameTo::Refused(Code::InvalidArgument))]
#[tokio::test]
async fn a_device_is_read_and_written_only_by_whom_the_server_lets(
    #[case] debugging: bool,
    #[case] version: Option<&str>,
    #[case] device: u32,
    #[case] read: CameTo,
    #[case] written: CameTo,
) {
    let (clients, cycle, _sim) = lights_machine();
    let asked = Served::new(clients.clone(), ServiceOptions::default().object_access(debugging));
    let mut client = asked.connect(None).await;
    // The same machine, behind a server that shows what its device holds.
    let mut looking = Served::new(clients, for_debugging()).connect(None).await;
    let mut held = async || {
        let object = looking.read_object(KEPT).await.unwrap().into_inner();
        (object, looking.read_register(beside_the_eeprom(2)).await.unwrap().into_inner())
    };
    let before = held().await;

    let object = proto::ObjectRequest { device, ..KEPT };
    let register = proto::RegisterRequest { device, ..beside_the_eeprom(2) };
    assert_eq!(came_to(client.read_object(stating(version, object)).await), read, "an object");
    assert_eq!(came_to(client.read_register(stating(version, register)).await), read, "a register");
    let object = write(&object, vec![1; 4]);
    assert_eq!(came_to(client.write_object(stating(version, object)).await), written, "an object");
    let register = written_to(&register, vec![1; 2]);
    assert_eq!(came_to(client.write_register(stating(version, register)).await), written, "a register");

    assert_eq!(held().await, before);
    stop(cycle);
}
