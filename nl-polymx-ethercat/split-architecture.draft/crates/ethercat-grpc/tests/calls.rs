//! The interface's calls, through a tonic client over a connection in memory, on the real
//! cycle thread with a simulated ring.

use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{ClientLimits, Clients, start};
use ethercat_grpc::proto::Reason::{QueueFull, WrongValueKind};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{self, axis_command, rejection, value};
use ethercat_grpc::{ServiceOptions, VERSION_KEY, service, version};
use ethercat_machine_file::Families;
use ethercat_port::axis_part::{MOVE_END, MOVE_SPEED, POSITION};
use ethercat_port::bus_target::FAILED_EXCHANGES;
use ethercat_port::{
    AxisRefusal, Capacities, CycleEnd, Description, EEPROM_INTERFACE_REGISTERS, Limits, Quantity, Reading, Reason,
    State, TargetId, TargetInfo, TargetKind, Value,
};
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
/// Long enough for anything the server or the machine does in these tests.
const IN_TIME: Duration = Duration::from_secs(10);
const OUTPUTS: u16 = 1;
const LIGHTS: &str = include_str!("../../ethercat-devices-axis/tests/machines/lights.toml");
const LIGHTS_DRIVE: u32 = 0;

/// What comes of `awaited`. Panics when it does not come.
async fn in_time<T>(awaited: impl Future<Output = T>) -> T {
    tokio::time::timeout(IN_TIME, awaited).await.expect("it comes in time")
}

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
        let endpoint = Endpoint::from_static("http://in.memory").timeout(IN_TIME);
        let endpoint = endpoint.initial_stream_window_size(stream_window);
        MachineClient::new(endpoint.connect_with_connector(connector).await.expect("connects"))
    }
}

/// A machine of four lamps.
fn lamps_with(limits: ClientLimits) -> (Clients, CycleThread, SimHandle) {
    let mut config = Config::new("lamps", PERIOD);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let lamps = (0..4).map(|bit| Signal::new(&format!("Lamp{bit}"), Channel::new(bit))).collect();
    config.device(OUTPUTS, "EL2008", Terminals, NoConfig {}, lamps);
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008")];
    let (bus, sim) = SimBus::with_ring(ring, PERIOD);
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    (start(port, Vec::new(), limits).unwrap(), cycle, sim)
}

/// The lamps machine behind a service without object access, and a client of it.
async fn lamps() -> (Client, CycleThread, SimHandle) {
    let (clients, cycle, sim) = lamps_with(ClientLimits::default());
    let served = Served::new(clients, ServiceOptions::default());
    (served.connect(None).await, cycle, sim)
}

/// Two lights on a simulated drive, behind a service with these options.
async fn lights(options: ServiceOptions) -> (Client, CycleThread, SimHandle) {
    let (clients, cycle, sim) = lights_machine();
    let served = Served::new(clients, options);
    (served.connect(None).await, cycle, sim)
}

/// An abstraction made of the lights that takes no command now.
const PAIR: &str = "Pair";

struct Pair([TargetId; 2]);

impl FrontTarget for Pair {
    fn info(&self, _: &Description) -> TargetInfo {
        TargetInfo { writable: true, ..TargetInfo::new(PAIR, TargetKind::Axis) }
    }

    fn made_of(&self) -> Vec<TargetId> {
        self.0.into()
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::Axis(AxisRefusal::NotFaulted))
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        readings[usize::from(self.0[0])]
    }
}

/// Two lights on a simulated drive, and what is made of both.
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
    let pair = Pair(["Light1", "Light2"].map(|light| port.description.target(light).unwrap()));
    (start(port, vec![Box::new(pair)], ClientLimits::default()).unwrap(), cycle, sim)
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

/// A call of a client written for the server's own version.
fn current<T>(message: T) -> Request<T> {
    stating(Some(version::current()), message)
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
    let told = in_time(follow.message()).await.expect("no error").expect("the follow goes on");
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
async fn a_target_is_described_with_the_one_it_is_a_part_of_and_the_group_it_is_shown_in() {
    let (clients, cycle, _sim) = lights_machine();
    let grouped = clients.with_display_groups(&[("Light1".to_owned(), "Raised".to_owned())]);
    let grouped = grouped.with_device_display_groups(&[(LIGHTS_DRIVE as u16, "Drive".to_owned())]);
    let mut client = Served::new(grouped, ServiceOptions::default()).connect(None).await;
    let description = client.describe(proto::DescribeRequest {}).await.unwrap().into_inner();
    for (name, part_of, group) in [
        ("Light1", Some(PAIR), "Raised"),
        ("Light1.drive_fault", Some("Light1"), "Raised"),
        ("Light2", Some(PAIR), "Drive"),
        ("Light2.drive_fault", Some("Light2"), "Drive"),
    ] {
        let target = description.targets.iter().find(|target| target.name == name).expect(name);
        assert_eq!((target.part_of.as_deref(), target.display_group.as_deref()), (part_of, Some(group)), "{name}");
    }
    stop(cycle);
}

#[rstest]
#[case::the_servers_own(Some(version::current()), true)]
#[case::another(Some("999.0.0"), false)]
#[case::none(None, false)]
#[tokio::test]
async fn a_client_commands_only_with_a_compatible_version_and_hello_says_whether_it_may(
    #[case] version: Option<&str>,
    #[case] may_command: bool,
) {
    let (mut client, cycle, sim) = lamps().await;
    let welcome = client.hello(stating(version, proto::HelloRequest {})).await.unwrap().into_inner();
    assert_eq!((welcome.interface_version.as_str(), welcome.may_command), (version::current(), may_command));
    let commanded = client.command(stating(version, one("Lamp0", boolean(true)))).await;
    assert_eq!(
        commanded.map(drop).map_err(|status| status.code()),
        match may_command {
            true => Ok(()),
            false => Err(Code::FailedPrecondition),
        }
    );
    assert_eq!(lit_after_all_before(&mut client, &sim).await, u8::from(may_command));
    stop(cycle);
}

// -- commands --

/// What came of a call of commands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Answered {
    Applied,
    /// Rejected by a cycle, which carried out the commands before the one at this place.
    Rejected(proto::Reason, u32),
    /// Rejected before any of its commands was queued: for the one at this place, or as a whole.
    NotQueued(proto::Reason, Option<u32>),
    /// None of its commands was queued.
    Failed(Code),
}

use Answered::{Applied, Failed, NotQueued, Rejected};

fn answered(call: Result<Response<proto::Outcome>, Status>) -> Answered {
    let proto::Outcome { period, rejection } = match call {
        Ok(outcome) => outcome.into_inner(),
        Err(status) => return Failed(status.code()),
    };
    let Some(proto::Rejection { why, command, .. }) = rejection else {
        assert!(period.is_some_and(|period| period > 0), "a cycle applied it");
        return Applied;
    };
    let Some(rejection::Why::Reason(reason)) = why else { panic!("another reason: {why:?}") };
    let reason = proto::Reason::try_from(reason).unwrap();
    match period {
        Some(_) => Rejected(reason, command.expect("the place of a command")),
        None => NotQueued(reason, command),
    }
}

/// The lamps that are lit once whatever the calls before this gave has reached the ring: a later
/// command has. The one it lights, `Lamp2`, is left out.
async fn lit_after_all_before(client: &mut Client, sim: &SimHandle) -> u8 {
    assert_eq!(commanded(client, one("Lamp2", boolean(true))).await, APPLIED);
    lit(sim) & !0b0100
}

fn on(lamp: &str) -> proto::TargetValue {
    to(lamp, boolean(true))
}

fn no_value(target: &str) -> proto::TargetValue {
    proto::TargetValue { target: target.to_owned(), value: None }
}

/// Each row has the commands of a call, what it comes to, and the lamps it lights. One with more
/// than the queue holds is answered before its commands are looked at, which there would fail it.
#[rstest]
#[rustfmt::skip]
#[case::one(                       vec![on("Lamp1")],                                       Applied,                            0b0010)]
#[case::several(                   vec![on("Lamp0"), on("Lamp3")],                          Applied,                            0b1001)]
#[case::the_first_is_rejected(     vec![to("Lamp0", integer(1)), on("Lamp3")],              Rejected(WrongValueKind, 0),        0b0000)]
#[case::a_later_one_is_rejected(   vec![on("Lamp0"), to("Lamp1", integer(1)), on("Lamp3")], Rejected(WrongValueKind, 1),        0b0001)]
#[case::a_reading(                 vec![on("Lamp0"), to("Lamp1", idle())],                  NotQueued(WrongValueKind, Some(1)), 0b0000)]
#[case::more_than_the_queue_holds( vec![no_value("Lamp9"); 100_000],                        NotQueued(QueueFull, None),         0b0000)]
#[case::a_target_the_machine_lacks(vec![on("Lamp0"), on("Lamp9")],                          Failed(Code::NotFound),             0b0000)]
#[case::no_value(                  vec![on("Lamp0"), no_value("Lamp1")],                    Failed(Code::InvalidArgument),      0b0000)]
#[case::no_command(                vec![],                                                  Failed(Code::InvalidArgument),      0b0000)]
#[tokio::test]
async fn a_call_has_one_answer_for_all_its_commands(
    #[case] commands: Vec<proto::TargetValue>,
    #[case] expected: Answered,
    #[case] lights: u8,
) {
    let (mut client, cycle, sim) = lamps().await;
    assert_eq!(answered(client.command(current(proto::Commands { commands })).await), expected);
    assert_eq!(lit_after_all_before(&mut client, &sim).await, lights);
    stop(cycle);
}

/// Before anything is waited for: a call that ends with its caller has then sent them already.
#[tokio::test]
async fn a_call_sends_its_commands_at_once_and_a_caller_that_leaves_cancels_none() {
    let (clients, cycle, sim) = lamps_with(ClientLimits::default());
    // Without a connection, which would take time of its own.
    let mut client = MachineClient::new(service(clients, ServiceOptions::default()));
    let _ = tokio::time::timeout(Duration::ZERO, client.command(current(one("Lamp3", boolean(true))))).await;
    let lights = async {
        while lit(&sim) != 0b1000 {
            tokio::time::sleep(PERIOD).await;
        }
    };
    in_time(lights).await;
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
async fn a_read_or_a_follow_of_a_target_the_machine_lacks_fails_and_so_does_a_follow_of_none() {
    let (mut client, cycle, _sim) = lamps().await;
    let targets = names(&["Lamp0", "Lamp9"]);
    let asked = proto::TargetNames { targets: targets.clone() };
    assert_eq!(client.read(asked).await.unwrap_err().code(), Code::NotFound);
    for (targets, code) in [(targets, Code::NotFound), (vec![], Code::InvalidArgument)] {
        let asked = proto::FollowRequest { targets, at_most_every_ms: 0 };
        assert_eq!(client.follow(asked).await.unwrap_err().code(), code);
    }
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
    let answer = outcome(&mut client, one("Switch", boolean(true))).await;
    let full = rejection::Why::Reason(proto::Reason::QueueFull.into());
    assert_eq!(answer.rejection.and_then(|rejection| rejection.why), Some(full));
    assert_eq!(answer.period, None);
}

#[tokio::test]
async fn a_follow_tells_readings_no_more_often_than_asked_until_the_realtime_part_ends() {
    let (mut client, cycle, _sim) = lamps().await;
    let apart = 40;
    let mut follow = following(&mut client, &["Lamp0"], (apart * PERIOD).as_millis() as u32).await;
    let (target, present, first) = told(&mut follow).await;
    assert_eq!((target.as_str(), present), ("Lamp0", Some(value::Is::Boolean(false))));
    assert_eq!(commanded(&mut client, one("Lamp0", boolean(true))).await, APPLIED);
    let (target, changed, second) = told(&mut follow).await;
    assert_eq!((target.as_str(), changed), ("Lamp0", Some(value::Is::Boolean(true))));
    assert!(second - first >= apart as u64, "{first} then {second}");
    stop(cycle);
    assert_eq!(in_time(follow.message()).await.unwrap_err().code(), Code::Aborted);
}

#[tokio::test]
async fn a_follow_whose_caller_does_not_read_is_ended_by_the_server() {
    let limits = ClientLimits::default().unread(2);
    let (clients, cycle, _sim) = lamps_with(limits);
    let served = Served::new(clients, ServiceOptions::default());
    // The follower's connection lets the server send little that is not read.
    let (mut follower, mut other) = (served.connect(Some(64)).await, served.connect(None).await);
    let mut follow = following(&mut follower, &["Lamp0"], 0).await;
    let mut changes = 0;
    while changes < 60 {
        // A command is refused while a busy PC keeps the cycle from its period.
        if commanded(&mut other, one("Lamp0", boolean(changes % 2 == 0))).await == APPLIED {
            changes += 1;
        }
    }
    let mut read = 0;
    let ended = loop {
        match in_time(follow.message()).await {
            Ok(Some(_)) => read += 1,
            Ok(None) => panic!("the follow ended without saying why"),
            Err(status) => break status,
        }
    };
    assert_eq!(ended.code(), Code::Aborted);
    assert!(read < changes, "every change was kept for a caller that did not read");
    stop(cycle);
}

// -- an axis --

fn axis(command: axis_command::Is) -> proto::Value {
    proto::Value { is: Some(value::Is::AxisCommand(proto::AxisCommand { is: Some(command) })) }
}

/// Reads the follow until the axis shows this state.
async fn shows(follow: &mut Streaming<proto::Told>, state: proto::AxisState) {
    let wanted = Some(value::Is::Axis(state.into()));
    in_time(async { while told(follow).await.1 != wanted {} }).await;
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

/// Also an axis an abstraction is made of.
#[tokio::test]
async fn an_axis_is_enabled_homed_and_moved_to_a_position_through_the_interface() {
    const MOVED: &str = "Light1";
    let (mut client, cycle, _sim) = lights(ServiceOptions::default()).await;
    let mut follow = following(&mut client, &[MOVED], 0).await;
    shows(&mut follow, proto::AxisState::Disabled).await;
    let nothing = proto::Nothing {};
    assert_eq!(commanded(&mut client, one(MOVED, axis(axis_command::Is::Enable(nothing)))).await, APPLIED);
    shows(&mut follow, proto::AxisState::NotHomed).await;
    assert_eq!(commanded(&mut client, one(MOVED, axis(axis_command::Is::Home(nothing)))).await, APPLIED);
    shows(&mut follow, proto::AxisState::Homing).await;
    shows(&mut follow, proto::AxisState::Idle).await;
    let there = 2_000.0;
    let speed = to(&format!("{MOVED}.{MOVE_SPEED}"), float(10_000.0));
    let to_there = to(MOVED, axis(axis_command::Is::MoveTo(proto::MoveTo { position: there, direction: None })));
    assert_eq!(commanded(&mut client, group(&[speed, to_there])).await, APPLIED);
    shows(&mut follow, proto::AxisState::Moving).await;
    assert_eq!(measured(&mut client, MOVED, MOVE_END).await, Some(there));
    shows(&mut follow, proto::AxisState::Idle).await;
    assert_eq!(measured(&mut client, MOVED, POSITION).await, Some(there));
    stop(cycle);
}

#[tokio::test]
async fn a_command_an_abstraction_refuses_is_answered_with_its_reason_and_place() {
    let (mut client, cycle, _sim) = lights(ServiceOptions::default()).await;
    let answer = outcome(&mut client, one(PAIR, axis(axis_command::Is::ResetFault(proto::Nothing {})))).await;
    assert_eq!(answer.period, None);
    let rejected = answer.rejection.expect("rejected");
    assert_eq!(rejected.why, Some(rejection::Why::Axis(proto::AxisRefusal::NotFaulted.into())));
    assert_eq!((rejected.explanation, rejected.command), (AxisRefusal::NotFaulted.to_string(), Some(0)));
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
    assert_eq!(read.is, Some(Is::Data(wanted.clone())));
    // A length is not cut to 16 bits: such a read is of more, or none at all.
    let longer = beside_the_eeprom(register.bytes + (1 << 16));
    let read = client.read_register(longer).await.unwrap().into_inner();
    assert_ne!(read.is, Some(Is::Data(wanted)));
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

/// What a row's calls are about: an object and a register of one device.
#[derive(Clone, Copy)]
struct Asked {
    device: u32,
    index: u32,
    subindex: u32,
    address: u32,
}

/// An object and a register the lights' drive keeps as they are written.
const THERE: Asked = Asked {
    device: LIGHTS_DRIVE,
    index: KEPT.index,
    subindex: KEPT.subindex,
    address: *EEPROM_INTERFACE_REGISTERS.end() as u32 + 1,
};

const ELSEWHERE: Asked = Asked { device: 7, ..THERE };

/// The device numbers, indexes and register addresses there are have 16 bits, the subindexes 8.
/// Cut to them, each of these would be [`THERE`].
const NO_DEVICE_NUMBER: Asked = Asked { device: THERE.device + (1 << 16), ..THERE };
const NO_INDEX: Asked = Asked { index: THERE.index + (1 << 16), ..NO_ADDRESS };
const NO_SUBINDEX: Asked = Asked { subindex: THERE.subindex + (1 << 8), ..NO_ADDRESS };
const NO_ADDRESS: Asked = Asked { address: THERE.address + (1 << 16), ..THERE };

const DONE: CameTo = CameTo::Done;
const FAILED: CameTo = CameTo::Failed;
const NOT_PERMITTED: CameTo = CameTo::Refused(Code::PermissionDenied);
const NOT_COMPATIBLE: CameTo = CameTo::Refused(Code::FailedPrecondition);
const NONE_SUCH: CameTo = CameTo::Refused(Code::InvalidArgument);

/// An object and a register are read and written under the same rules. A call that is not to
/// write leaves both as they were.
#[rstest]
#[rustfmt::skip]
//                                       a debugging server, the client's version,     asked for,        a read comes to, and a write
#[case::not_started_for_debugging(       false,              Some(version::current()), THERE,            NOT_PERMITTED,   NOT_PERMITTED)]
#[case::no_version(                      true,               None,                     THERE,            DONE,            NOT_COMPATIBLE)]
#[case::another_version(                 true,               Some("999.0.0"),          THERE,            DONE,            NOT_COMPATIBLE)]
#[case::a_device_not_there(              true,               Some(version::current()), ELSEWHERE,        FAILED,          FAILED)]
#[case::no_device_number(                true,               Some(version::current()), NO_DEVICE_NUMBER, NONE_SUCH,       NONE_SUCH)]
#[case::no_index_and_no_register_address(true,               Some(version::current()), NO_INDEX,         NONE_SUCH,       NONE_SUCH)]
#[case::no_subindex(                     true,               Some(version::current()), NO_SUBINDEX,      NONE_SUCH,       NONE_SUCH)]
#[tokio::test]
async fn a_device_is_read_and_written_only_by_whom_the_server_lets(
    #[case] debugging: bool,
    #[case] version: Option<&str>,
    #[case] asked_for: Asked,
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

    let Asked { device, index, subindex, address } = asked_for;
    let object = proto::ObjectRequest { device, index, subindex };
    let register = proto::RegisterRequest { device, address, bytes: 2 };
    assert_eq!(came_to(client.read_object(stating(version, object)).await), read, "an object");
    assert_eq!(came_to(client.read_register(stating(version, register)).await), read, "a register");
    let object = write(&object, vec![1; 4]);
    assert_eq!(came_to(client.write_object(stating(version, object)).await), written, "an object");
    let register = written_to(&register, vec![1; 2]);
    assert_eq!(came_to(client.write_register(stating(version, register)).await), written, "a register");

    assert_eq!(held().await, before);
    stop(cycle);
}
