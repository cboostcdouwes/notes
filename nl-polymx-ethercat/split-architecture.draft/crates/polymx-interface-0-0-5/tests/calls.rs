//! 0.0.5's gRPC interface as a client of 0.0.5 uses it, on the machine file of the switch's
//! first step and its simulated ring.

#![allow(clippy::result_large_err)]

use ethercat_devices_axis::ecomodul::SimEcomodul;
use ethercat_devices_axis::ix7nh::SimIx7nh;
use ethercat_devices_beckhoff::{SimEk1960, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_iolink::smart_sensor::{Measured, SimProfileSensor};
use ethercat_frontend::{ClientLimits, Clients};
use ethercat_grpc::ServiceOptions;
use ethercat_machine_file::Machine;
use ethercat_port::{Quantity, Value, axis_part, bus_target};
use ethercat_realtime::{CycleThread, RealtimeConfig, SimBus, SimDevice, SimHandle};
use ethercat_testkit::log_lines::ReadLog;
use ethercat_testkit::wait_until_in_control;
use polymx_interface_0_0_5::api_version;
use polymx_interface_0_0_5::proto::bus::bus_client::BusClient;
use polymx_interface_0_0_5::proto::diagnostics::diagnostics_client::DiagnosticsClient;
use polymx_interface_0_0_5::proto::distance_sensor::distance_sensor_client::DistanceSensorClient;
use polymx_interface_0_0_5::proto::faults::faults_client::FaultsClient;
use polymx_interface_0_0_5::proto::io::io_client::IoClient;
use polymx_interface_0_0_5::proto::light_lift::light_lift_client::LightLiftClient;
use polymx_interface_0_0_5::proto::safety::safety_client::SafetyClient;
use polymx_interface_0_0_5::proto::signal::signal_client::SignalClient;
use polymx_interface_0_0_5::proto::signal::value::Value as SignalLevel;
use polymx_interface_0_0_5::proto::sled::sled_client::SledClient;
use polymx_interface_0_0_5::proto::{bus, diagnostics, distance_sensor, faults, io, light_lift, safety, signal, sled};
use polymx_interface_0_0_5::{LIGHTS, SLED, at_stop, distance};
use polymx_machine::{
    MACHINE_FILE_OF_THE_FIRST_STEP, add_function_blocks, families, second_light_higher_by, services_of_0_0_5,
};
use rstest::rstest;
use std::collections::BTreeSet;
use std::future::Future;
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;
use tonic::transport::{Channel, Endpoint};
use tonic::{Code, Request, Response, Status, Streaming};
use tracing::Level;

fn file() -> Machine {
    Machine::load(MACHINE_FILE_OF_THE_FIRST_STEP.as_ref()).unwrap()
}

/// The machine running on its simulated ring, with its safety controller's run bit on, served to
/// a connection.
struct Served {
    file: Machine,
    sim: SimHandle,
    clients: Clients,
    cycle: Option<CycleThread>,
    connection: Channel,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.realtime_part_ends();
    }
}

async fn served() -> Served {
    let file = file();
    let mut config = file.config(&families());
    add_function_blocks(&file, &mut config);
    let higher_by = second_light_higher_by(&file).unwrap();
    let lift = polymx_machine::light_lift(&mut config, higher_by);
    let ring = families().simulated_ring(&file).unwrap();
    let (bus, sim) = SimBus::with_ring(ring, config.period());
    let safety = device_of(&file, "SafetyActive");
    sim.with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true));
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    let clients = ethercat_frontend::start(port, lift, ClientLimits::default()).unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let extra = services_of_0_0_5(&clients, &file, higher_by);
    let options = ServiceOptions::default();
    tokio::spawn(ethercat_grpc::serve(clients.clone(), options, extra, listener, std::future::pending()));
    let connection = Endpoint::from_shared(format!("http://{address}")).unwrap().connect().await.unwrap();
    let served = Served { file, sim, clients, cycle: Some(cycle), connection };
    until("the ring runs", || async { served.reads("SafetyActive") == Value::Boolean(true) }).await;
    served
}

/// The ring position of the device a signal is on.
fn device_of(file: &Machine, signal: &str) -> u16 {
    file.signals.iter().find(|of| of.name == signal).unwrap_or_else(|| panic!("no signal {signal}")).device
}

fn channel_of(file: &Machine, signal: &str) -> u8 {
    let of = file.signals.iter().find(|of| of.name == signal).unwrap();
    u8::try_from(of.config["channel"].as_integer().unwrap()).unwrap()
}

/// Looks every few milliseconds until `done`, for at most ten seconds.
async fn until<F: Future<Output = bool>>(what: &str, mut done: impl FnMut() -> F) {
    let start = Instant::now();
    while !done().await {
        assert!(start.elapsed() < Duration::from_secs(10), "not in time: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// The first message of a stream from now on that is as wanted.
async fn next_with<T>(followed: &mut Streaming<T>, wanted: impl Fn(&T) -> bool) -> T {
    let found = async {
        loop {
            let told = next_of(followed).await;
            if wanted(&told) {
                return told;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), found).await.expect("a message as wanted in time")
}

/// The next message of a stream that goes on.
async fn next_of<T>(followed: &mut Streaming<T>) -> T {
    let next = tokio::time::timeout(Duration::from_secs(10), followed.message()).await;
    next.expect("a message in time").unwrap().expect("the stream goes on")
}

macro_rules! client {
    ($name:ident, $client:ident) => {
        fn $name(&self) -> $client<Channel> {
            $client::new(self.connection.clone())
        }
    };
}

impl Served {
    client!(bus, BusClient);
    client!(io, IoClient);
    client!(signal, SignalClient);
    client!(sled, SledClient);
    client!(lift, LightLiftClient);
    client!(distance, DistanceSensorClient);
    client!(safety, SafetyClient);
    client!(diagnostics, DiagnosticsClient);
    client!(faults, FaultsClient);

    fn realtime_part_ends(&mut self) {
        if let Some(cycle) = self.cycle.take() {
            cycle.stop();
            cycle.join();
        }
    }

    /// What a client of the new interface reads.
    fn reads(&self, target: &str) -> Value {
        let target = self.clients.description().target(target).unwrap_or_else(|| panic!("no target {target}"));
        self.clients.readings(&[target]).1[0].unwrap().value
    }

    fn with<D: SimDevice, R>(&self, signal: &str, f: impl FnOnce(&mut D) -> R) -> R {
        self.sim.with_device(device_of(&self.file, signal), f)
    }

    /// As a receipt names an output or an axis: its device and channel.
    fn place(&self, signal: &str) -> String {
        let device = device_of(&self.file, signal);
        let is_axis = signal == SLED || LIGHTS.contains(&signal);
        format!("{device}:{}", if is_axis { 0 } else { channel_of(&self.file, signal) })
    }

    async fn sled_state(&self) -> sled::GetStateResponse {
        self.sled().get_state(sled::Empty {}).await.unwrap().into_inner()
    }

    async fn lift_state(&self) -> light_lift::GetStateResponse {
        self.lift().get_state(light_lift::Empty {}).await.unwrap().into_inner()
    }

    async fn sled_is(&self, state: sled::State) {
        until(&format!("the sled is {state:?}"), || async { self.sled_state().await.state() == state }).await;
    }

    async fn lift_is(&self, state: light_lift::State) {
        until(&format!("the lift is {state:?}"), || async { self.lift_state().await.state() == state }).await;
    }

    async fn homed_sled(&self, session: &Session) {
        self.sled().home(session.request(sled::Empty {})).await.unwrap();
        self.sled_is(sled::State::Idle).await;
    }

    async fn homed_lift(&self, session: &Session) {
        self.lift().home(session.request(light_lift::Empty {})).await.unwrap();
        self.lift_is(light_lift::State::Idle).await;
    }

    async fn switch(&self, session: &Session, output: io::Output, state: bool) -> Result<Response<io::Empty>, Status> {
        let request = io::SetOutputRequest { output: output.into(), state };
        self.io().set_output(session.request(request)).await
    }
}

/// A session a client opened.
#[derive(Clone)]
struct Session {
    id: String,
    boot_id: String,
    generation: u64,
}

/// A session with a client that sends heartbeats for as long as this is held.
struct Kept {
    session: Session,
    heartbeats: JoinHandle<()>,
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.heartbeats.abort();
    }
}

impl std::ops::Deref for Kept {
    type Target = Session;

    fn deref(&self) -> &Session {
        &self.session
    }
}

impl Session {
    /// A session whose client sends nothing by itself.
    async fn quiet(served: &Served) -> Session {
        static OPENED: AtomicU32 = AtomicU32::new(0);
        let id = format!("test-{}", OPENED.fetch_add(1, Ordering::Relaxed));
        let mut request =
            Request::new(bus::HelloRequest { api_semver: api_version().to_owned(), ..Default::default() });
        request.metadata_mut().insert("x-api-semver", api_version().parse().unwrap());
        request.metadata_mut().insert("x-session-id", id.parse().unwrap());
        let opened = served.bus().open_session(request).await.unwrap().into_inner();
        Session { id, boot_id: opened.boot_id, generation: opened.generation }
    }

    async fn kept(served: &Served) -> Kept {
        let session = Session::quiet(served).await;
        let (mut bus, of) = (served.bus(), session.clone());
        let heartbeats = tokio::spawn(async move {
            while bus.heartbeat(of.request(bus::HeartbeatRequest::default())).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        Kept { session, heartbeats }
    }

    fn request<T>(&self, message: T) -> Request<T> {
        let mut request = Request::new(message);
        for (key, value) in [
            ("x-api-semver", api_version().to_owned()),
            ("x-session-id", self.id.clone()),
            ("x-server-boot-id", self.boot_id.clone()),
            ("x-session-generation", self.generation.to_string()),
        ] {
            request.metadata_mut().insert(key, value.parse().unwrap());
        }
        request
    }
}

/// What the receipt of an answer says the session owns.
fn owned<T>(answer: &Response<T>) -> BTreeSet<String> {
    let owned = answer.metadata().get("x-owned-outputs").expect("a receipt").to_str().unwrap();
    owned.split(',').filter(|place| !place.is_empty()).map(str::to_owned).collect()
}

#[track_caller]
fn code<T: std::fmt::Debug>(answer: Result<Response<T>, Status>) -> Code {
    answer.expect_err("refused").code()
}

// -- the sessions --

#[tokio::test]
async fn the_log_names_the_session_that_gave_a_command_and_every_call_that_is_refused() {
    let log = ReadLog::start();
    let served = served().await;
    let _another = Session::quiet(&served).await;
    let session = Session::kept(&served).await;
    let before = log.lines().len();
    served.switch(&session, io::Output::FlipperUp, true).await.unwrap();
    // The sled is switched off.
    served.sled().hold(session.request(sled::Empty {})).await.unwrap_err();

    let without_a_session = io::SetOutputRequest { output: io::Output::Green.into(), state: true };
    served.io().set_output(without_a_session).await.unwrap_err();

    let lines = log.lines().split_off(before);
    let (commands, refused): (Vec<_>, Vec<_>) = lines.iter().partition(|line| line.field("target").is_some());
    let told: Vec<_> =
        commands.iter().map(|line| (line.level, line.field("target"), line.field("generation"))).collect();
    let generation = session.generation.to_string();
    let by_the_session = Some(generation.as_str());
    let switched = (Level::INFO, Some("FlipperDown; FlipperUp"), by_the_session);
    assert_eq!(told, [switched, (Level::WARN, Some(SLED), by_the_session)]);
    let refused: Vec<_> = refused.iter().map(|line| (line.level, line.field("call").unwrap())).collect();
    let calls =
        [sled::sled_server::SERVICE_NAME.to_owned() + "/Hold", io::io_server::SERVICE_NAME.to_owned() + "/SetOutput"];
    assert_eq!(refused, calls.each_ref().map(|call| (Level::WARN, call.as_str())));
    let clients: BTreeSet<_> = lines.iter().map(|line| line.field("client").expect("its client")).collect();
    assert_eq!(clients.len(), 1);
}

/// What the request carries of the client's version and session.
#[rstest]
#[case::without_a_session(|request, _: &Session| Request::new(request))]
#[case::from_a_client_of_another_version(|request, session: &Session| {
    let mut request = session.request(request);
    request.metadata_mut().insert("x-api-semver", "0.0.4".parse().unwrap());
    request
})]
#[case::in_a_session_of_another_run_of_the_server(|request, session: &Session| {
    Session { boot_id: "another run".to_owned(), ..session.clone() }.request(request)
})]
#[tokio::test(flavor = "multi_thread")]
async fn a_command_a_client_may_not_give_is_refused_and_switches_nothing(
    #[case] asked: fn(io::SetOutputRequest, &Session) -> Request<io::SetOutputRequest>,
) {
    let served = served().await;
    let session = Session::quiet(&served).await;
    let request = asked(io::SetOutputRequest { output: io::Output::Green.into(), state: true }, &session);
    assert_eq!(code(served.io().set_output(request).await), Code::FailedPrecondition);
    assert_eq!(served.reads("Green"), Value::Boolean(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_is_credited_with_the_supervised_outputs_its_command_moved_and_with_no_other() {
    let served = served().await;
    let session = Session::kept(&served).await;
    let green = served.switch(&session, io::Output::Green, true).await.unwrap();
    assert_eq!(owned(&green), BTreeSet::new());
    let up = served.switch(&session, io::Output::FlipperUp, true).await.unwrap();
    assert_eq!(owned(&up), ["FlipperUp", "FlipperDown"].map(|output| served.place(output)).into());
    let revision = |key: &str| up.metadata().get(key).unwrap().to_str().unwrap().parse::<u64>().unwrap();
    assert_eq!(revision("x-transmitted-output-revision"), revision("x-desired-output-revision"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_goes_quiet_loses_its_session_and_its_outputs_stay_as_they_are() {
    let served = served().await;
    let session = Session::quiet(&served).await;
    served.switch(&session, io::Output::SledVacuum, true).await.unwrap();
    let lease = served.bus().get_sessions(bus::Empty {}).await.unwrap().into_inner().lease_ms;
    tokio::time::sleep(Duration::from_millis(lease + 50)).await;
    let heartbeat = session.request(bus::HeartbeatRequest::default());
    assert_eq!(code(served.bus().heartbeat(heartbeat).await), Code::FailedPrecondition);
    assert_eq!(code(served.switch(&session, io::Output::SledVacuum, false).await), Code::FailedPrecondition);
    assert_eq!(served.reads("SledVacuum"), Value::Boolean(true));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_output_another_session_commands_is_no_longer_the_first_ones_and_its_heartbeat_says_so() {
    let served = served().await;
    let (first, second) = (Session::kept(&served).await, Session::kept(&served).await);
    served.switch(&first, io::Output::BarcodeLaser, true).await.unwrap();
    served.switch(&second, io::Output::BarcodeLaser, false).await.unwrap();
    let laser = bus::OwnedOutput {
        device: device_of(&served.file, "BarcodeLaser").into(),
        channel: channel_of(&served.file, "BarcodeLaser").into(),
    };
    let holding = || bus::HeartbeatRequest { holding: vec![laser] };
    let first = served.bus().heartbeat(first.request(holding())).await.unwrap().into_inner();
    assert_eq!((first.renewed, first.owns, first.not_yours), (false, vec![], vec![laser]));
    let second = served.bus().heartbeat(second.request(holding())).await.unwrap().into_inner();
    assert_eq!((second.renewed, second.owns, second.not_yours), (true, vec![laser], vec![]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_released_session_tells_what_it_owned_and_leaves_it_as_it_is() {
    let served = served().await;
    let session = Session::kept(&served).await;
    served.switch(&session, io::Output::BarcodeLaser, true).await.unwrap();
    let released = served.bus().release(session.request(bus::Empty {})).await.unwrap().into_inner().released;
    assert_eq!(released.len(), 1);
    assert_eq!(served.reads("BarcodeLaser"), Value::Boolean(true));
    assert!(served.bus().get_sessions(bus::Empty {}).await.unwrap().into_inner().sessions.is_empty());
    // As a client does that did not see the first answer.
    assert!(served.bus().close(session.request(bus::Empty {})).await.unwrap().into_inner().released.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn every_session_ends_when_control_is_lost_and_a_new_one_commands_once_it_is_back() {
    let served = served().await;
    let (owner, idle) = (Session::quiet(&served).await, Session::quiet(&served).await);
    served.switch(&owner, io::Output::SledVacuum, true).await.unwrap();
    let in_control = || served.reads(bus_target::CONTROL_LOSS) == Value::Integer(0);
    let sessions = || async { served.bus().get_sessions(bus::Empty {}).await.unwrap().into_inner().sessions.len() };
    served.sim.set_failing(true);
    until("control is lost", || async { !in_control() }).await;
    until("the sessions ended", || async { sessions().await == 0 }).await;
    for session in [&owner, &idle] {
        let heartbeat = session.request(bus::HeartbeatRequest::default());
        assert_eq!(code(served.bus().heartbeat(heartbeat).await), Code::FailedPrecondition);
    }

    let new = Session::kept(&served).await;
    assert_eq!(code(served.switch(&new, io::Output::SledVacuum, true).await), Code::FailedPrecondition);
    served.sim.set_failing(false);
    until("control is back", || async { in_control() }).await;
    assert_eq!(served.reads("SledVacuum"), Value::Boolean(false));
    let on = served.switch(&new, io::Output::SledVacuum, true).await.unwrap();
    assert!(owned(&on).contains(&served.place("SledVacuum")));
}

#[rstest]
#[case::a_position_no_ring_has(u32::from(u16::MAX) + 1, 0)]
#[case::a_channel_no_terminal_has(0, 32)]
#[tokio::test(flavor = "multi_thread")]
async fn a_heartbeat_that_names_an_output_no_device_can_have_is_refused(#[case] device: u32, #[case] channel: u32) {
    let served = served().await;
    let session = Session::kept(&served).await;
    let holding = vec![bus::OwnedOutput { device, channel }];
    let answer = served.bus().heartbeat(session.request(bus::HeartbeatRequest { holding })).await;
    assert_eq!(code(answer), Code::InvalidArgument);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_of_the_health_is_answered_with_a_receipt() {
    let served = served().await;
    let session = Session::kept(&served).await;
    let answer = served.bus().reset_health(session.request(bus::Empty {})).await.unwrap();
    assert_eq!(owned(&answer), BTreeSet::new());
}

// -- the cycle --

#[tokio::test(flavor = "multi_thread")]
async fn the_status_tells_the_period_and_an_exchange_that_fails() {
    let served = served().await;
    let status = || async { served.bus().get_status(bus::Empty {}).await.unwrap().into_inner() };
    let before = status().await;
    assert_eq!(Duration::from_micros(before.cycle_period_us.into()), served.file.period);
    assert_eq!((before.consecutive_faults, before.total_faults), (0, 0));
    served.sim.set_failing(true);
    until("an exchange failed", || async { status().await.consecutive_faults > 0 }).await;
    served.sim.set_failing(false);
    until("the exchange is back", || async { status().await.consecutive_faults == 0 }).await;
    let after = status().await;
    assert!(after.total_faults > 0 && after.cycle > before.cycle, "{after:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_watched_status_comes_at_once_and_then_no_more_often_than_once_a_tick() {
    let served = served().await;
    let mut watched = served.bus().watch_status(bus::Empty {}).await.unwrap().into_inner();
    let mut last = next_of(&mut watched).await;
    for _ in 0..5 {
        let next = next_of(&mut watched).await;
        assert!(next.cycle >= last.cycle + u64::from(next.tick_cycles), "{last:?} {next:?}");
        last = next;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_streams_end_when_the_realtime_part_does() {
    let mut served = served().await;
    let request = distance_sensor::GetDistanceRequest { sensor: 0 };
    let mut distance = served.distance().get_distance_change(request).await.unwrap().into_inner();
    let mut stops = served.safety().watch_stops(safety::Empty {}).await.unwrap().into_inner();
    next_of(&mut distance).await;
    next_of(&mut stops).await;
    served.realtime_part_ends();
    let end = async { while let Ok(Some(_)) = distance.message().await {} };
    tokio::time::timeout(Duration::from_secs(5), end).await.expect("the distances end");
    let end = tokio::time::timeout(Duration::from_secs(5), stops.message()).await.expect("the stops end");
    assert_eq!(end.unwrap_err().code(), Code::Unavailable);
}

// -- the signals --

#[tokio::test(flavor = "multi_thread")]
async fn every_number_of_the_interface_is_a_signal_of_the_machine() {
    let served = served().await;
    let session = Session::kept(&served).await;
    let mut inputs = 0;
    while io::Input::try_from(inputs).is_ok() {
        served.io().get_input(io::GetInputRequest { input: inputs }).await.unwrap();
        inputs += 1;
    }
    let mut outputs = 0;
    while let Ok(output) = io::Output::try_from(outputs) {
        served.switch(&session, output, true).await.unwrap();
        let read = served.io().get_output(io::GetOutputRequest { output: outputs }).await.unwrap().into_inner();
        assert!(read.state, "{output:?}");
        assert_eq!(served.reads(output.as_str_name()), Value::Boolean(true), "{output:?}");
        outputs += 1;
    }
    assert!(inputs > 0 && outputs > 0);
    assert_eq!(code(served.io().get_input(io::GetInputRequest { input: inputs }).await), Code::InvalidArgument);
    let beyond = session.request(io::SetOutputRequest { output: outputs, state: true });
    assert_eq!(code(served.io().set_output(beyond).await), Code::InvalidArgument);
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_an_interlocked_output_on_switches_its_partner_off_and_off_moves_no_other() {
    let served = served().await;
    let session = Session::kept(&served).await;
    let on = |output: &str| served.reads(output) == Value::Boolean(true);
    for interlock in served.file.functions.iter().filter(|block| block.block_type == "mutually_exclusive") {
        let members = interlock.keys["members"].as_array().unwrap();
        let [first, second] = [0, 1].map(|member| members[member].as_str().unwrap());
        for (switched, other) in [(first, second), (second, first)] {
            let set = signal::Value { name: switched.to_owned(), value: Some(SignalLevel::State(true)) };
            served.signal().set(session.request(set)).await.unwrap();
            assert!(on(switched) && !on(other), "{switched}");
        }
        let set = signal::Value { name: first.to_owned(), value: Some(SignalLevel::State(false)) };
        served.signal().set(session.request(set)).await.unwrap();
        assert!(on(second), "{second}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_signals_described_are_those_a_terminal_carries_with_their_kind_and_interlocks() {
    let served = served().await;
    let described = served.signal().describe(signal::Empty {}).await.unwrap().into_inner().signals;
    let names: BTreeSet<&str> = described.iter().map(|signal| signal.name.as_str()).collect();
    let wired = served.file.signals.iter().filter(|signal| signal.config.contains_key("channel"));
    assert_eq!(names, wired.map(|signal| signal.name.as_str()).collect());
    let of = |name: &str| described.iter().find(|signal| signal.name == name).unwrap();
    assert_eq!((of("Start").direction(), of("Start").kind()), (signal::Direction::Input, signal::Kind::Digital));
    let light = of("VisionLightTop");
    let kind = (light.direction(), light.kind(), light.full_scale);
    assert_eq!(kind, (signal::Direction::Output, signal::Kind::Analog, 1000));
    assert_eq!(of("SledVacuum").interlocked_with, ["SledRelease"]);
}

const ON: Option<SignalLevel> = Some(SignalLevel::State(true));

#[rstest]
#[case::a_signal_the_machine_lacks("NoSuchSignal", ON, Code::NotFound)]
#[case::an_axis_which_is_no_signal_of_0_0_5(SLED, ON, Code::NotFound)]
#[case::an_input("Start", ON, Code::InvalidArgument)]
#[case::a_level_as_a_brightness("Green", Some(SignalLevel::PerMille(500)), Code::InvalidArgument)]
#[case::no_value("Green", None, Code::InvalidArgument)]
#[case::a_brightness_as_a_level("VisionLightTop", ON, Code::InvalidArgument)]
#[tokio::test(flavor = "multi_thread")]
async fn a_signal_is_refused_by_name_where_it_is_not_there_or_does_not_accept_the_value(
    #[case] name: &str,
    #[case] value: Option<SignalLevel>,
    #[case] refused: Code,
) {
    let served = served().await;
    let session = Session::kept(&served).await;
    let set = signal::Value { name: name.to_owned(), value };
    assert_eq!(code(served.signal().set(session.request(set)).await), refused);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_output_is_not_followed_by_name() {
    let served = served().await;
    let watched = served.signal().watch(signal::Selector { name: "Green".to_owned() }).await;
    assert_eq!(watched.err().unwrap().code(), Code::Unimplemented);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_input_is_told_at_once_and_on_every_change_by_number_and_by_name() {
    let served = served().await;
    let input = io::Input::PalletAtA;
    let name = input.as_str_name().to_owned();
    let mut by_number =
        served.io().get_input_change(io::GetInputRequest { input: input.into() }).await.unwrap().into_inner();
    let mut by_name = served.signal().watch(signal::Selector { name: name.clone() }).await.unwrap().into_inner();
    for level in [false, true, false] {
        served.with::<SimTerminal, _>(&name, |terminal| terminal.set_input(channel_of(&served.file, &name), level));
        assert_eq!(next_of(&mut by_number).await.state, level);
        assert_eq!(next_of(&mut by_name).await.value, Some(SignalLevel::State(level)));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lamp_is_dimmed_in_per_mille_of_its_terminals_range_and_reads_back_what_was_set() {
    let served = served().await;
    let session = Session::kept(&served).await;
    let lamp = io::AnalogOutput::VisionLightSide;
    let set = |per_mille| session.request(io::SetAnalogOutputRequest { output: lamp.into(), per_mille });
    let read = || async {
        let request = io::GetAnalogOutputRequest { output: lamp.into() };
        served.io().get_analog_output(request).await.unwrap().into_inner().per_mille
    };
    let device = device_of(&served.file, lamp.as_str_name());
    let at = 2 * usize::from(channel_of(&served.file, lamp.as_str_name()));
    let (_, highest) = Terminals::count_range(&served.file.device(device).unwrap().model).unwrap();
    for per_mille in [1, 333, 999, 1000, 0, 375] {
        served.io().set_analog_output(set(per_mille)).await.unwrap();
        assert_eq!(read().await, per_mille);
        let image = served.sim.outputs(device);
        let counts = i16::from_le_bytes([image[at], image[at + 1]]);
        assert_eq!(f64::from(counts), (f64::from(per_mille) * f64::from(highest) / 1000.0).round());
    }
    for outside in [-1, 1001] {
        assert_eq!(code(served.io().set_analog_output(set(outside)).await), Code::InvalidArgument);
    }
    assert_eq!(read().await, 375);
}

// -- the sled --

fn sled_to(position_mm: i32, speed_mm_s: u32) -> sled::MoveRequest {
    sled::MoveRequest { position_mm, speed_mm_s, acceleration_mm_s2: 5000 }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sled_is_homed_from_off_and_moved_in_millimetres_and_its_session_is_credited_with_it() {
    let served = served().await;
    let session = Session::kept(&served).await;
    assert_eq!(served.sled_state().await.state(), sled::State::NotHomed);
    let move_ = |to: sled::MoveRequest| session.request(to);
    assert_eq!(code(served.sled().r#move(move_(sled_to(300, 500))).await), Code::FailedPrecondition);

    let homing = served.sled().home(session.request(sled::Empty {})).await.unwrap();
    assert_eq!(owned(&homing), [served.place(SLED)].into());
    assert_eq!(code(served.sled().home(session.request(sled::Empty {})).await), Code::Aborted);
    served.sled_is(sled::State::Idle).await;

    let axis = served.clients.description().target(SLED).unwrap();
    let limits = &served.clients.description().targets[usize::from(axis)];
    let highest = |quantity| limits.limits_of(quantity).unwrap().max.unwrap();
    let too_far = highest(Quantity::Position) as i32 + 1;
    let too_fast = highest(Quantity::Speed) as u32 + 1;
    for refused in [sled_to(too_far, 500), sled_to(300, too_fast), sled_to(300, 0)] {
        assert_eq!(code(served.sled().r#move(move_(refused)).await), Code::InvalidArgument, "{refused:?}");
    }
    served.sled().r#move(move_(sled_to(300, 900))).await.unwrap();
    served.sled_is(sled::State::Moving).await;
    served.sled_is(sled::State::Idle).await;
    let end = served.sled_state().await;
    assert_eq!((end.position_mm, end.speed_mm_s, end.held), (300, 0, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_move_goes_on_to_its_end_when_it_is_resumed_and_a_stopped_one_does_not() {
    let served = served().await;
    let session = Session::kept(&served).await;
    served.homed_sled(&session).await;
    let empty = || session.request(sled::Empty {});
    assert_eq!(code(served.sled().hold(empty()).await), Code::FailedPrecondition);
    assert_eq!(code(served.sled().resume(empty()).await), Code::FailedPrecondition);

    served.sled().r#move(session.request(sled_to(400, 500))).await.unwrap();
    until("under way", || async { served.sled_state().await.position_mm > 50 }).await;
    served.sled().hold(empty()).await.unwrap();
    until("held", || async { served.sled_state().await.speed_mm_s == 0 }).await;
    let held = served.sled_state().await;
    assert!(held.held && held.position_mm < 400, "{held:?}");
    served.sled().resume(empty()).await.unwrap();
    until("at its end", || async { served.sled_state().await.position_mm == 400 }).await;
    served.sled_is(sled::State::Idle).await;

    served.sled().r#move(session.request(sled_to(0, 500))).await.unwrap();
    until("on its way back", || async { served.sled_state().await.position_mm < 350 }).await;
    served.sled().stop(empty()).await.unwrap();
    served.sled_is(sled::State::Idle).await;
    assert!(served.sled_state().await.position_mm > 0);
    // A stop always succeeds.
    served.sled().stop(empty()).await.unwrap();
    assert_eq!(code(served.sled().resume(empty()).await), Code::FailedPrecondition);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_with_speed_changes_is_made_and_one_with_too_many_or_none_is_refused() {
    let served = served().await;
    let session = Session::kept(&served).await;
    served.homed_sled(&session).await;
    let most = served.sled().get_profile_capabilities(sled::Empty {}).await.unwrap().into_inner().max_transitions;
    let changes =
        |count: u32| (1..=count).map(|n| sled::SpeedTransition { position_mm: 100 * n as i32, speed_mm_s: 200 });
    let profile = |count: u32| {
        session.request(sled::MoveProfileRequest {
            position_mm: 400,
            speed_mm_s: 600,
            acceleration_mm_s2: 5000,
            transitions: changes(count).collect(),
        })
    };
    assert_eq!(code(served.sled().move_profile(profile(0)).await), Code::InvalidArgument);
    assert_eq!(code(served.sled().move_profile(profile(most + 1)).await), Code::InvalidArgument);
    served.sled().move_profile(profile(most)).await.unwrap();
    until("past the changes", || async { served.sled_state().await.position_mm > 300 }).await;
    assert!(served.sled_state().await.speed_mm_s <= 201);
    until("at its end", || async { served.sled_state().await.position_mm == 400 }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_while_a_home_waits_for_the_power_stage_drops_the_homing() {
    let served = Arc::new(served().await);
    let session = Session::kept(&served).await;
    // Without an answer of the drive the power stage doesn't come on.
    served.with::<SimIx7nh, _>(SLED, |drive| drive.set_answering(false));
    let home = tokio::spawn({
        let (served, home) = (served.clone(), session.request(sled::Empty {}));
        async move { served.sled().home(home).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!home.is_finished());
    served.sled().stop(session.request(sled::Empty {})).await.unwrap();
    assert_eq!(code(home.await.unwrap()), Code::Aborted);
    served.with::<SimIx7nh, _>(SLED, |drive| drive.set_answering(true));
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(500) {
        assert_ne!(served.sled_state().await.state(), sled::State::Homing);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_home_whose_power_stage_does_not_come_on_is_refused_before_its_client_gives_up_the_call() {
    let served = served().await;
    let session = Session::kept(&served).await;
    served.with::<SimIx7nh, _>(SLED, |drive| drive.set_answering(false));
    let mut sled = served.sled();
    let home = sled.home(session.request(sled::Empty {}));
    // How long 0.0.5's client waits for an answer.
    let answer = tokio::time::timeout(Duration::from_secs(1), home).await.expect("answered in time");
    assert_eq!(code(answer), Code::FailedPrecondition);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fault_of_the_sleds_drive_is_told_with_its_text_until_it_is_reset() {
    let served = served().await;
    let session = Session::kept(&served).await;
    let reset = || session.request(sled::Empty {});
    assert_eq!(code(served.sled().reset_fault(reset()).await), Code::FailedPrecondition);
    let part = format!("{SLED}.{}", axis_part::FAULT_CODE);
    let machine = served.clients.description();
    let part = &machine.targets[usize::from(machine.target(&part).unwrap())];
    let (alarm, text) = &part.codes[0];
    let unlisted = 0xFFEE;
    assert!(part.meaning_of(unlisted).is_none());
    for (alarm, says) in [(*alarm, text.as_str()), (unlisted, "0xFFEE")] {
        served.with::<SimIx7nh, _>(SLED, |drive| drive.inject_fault(alarm as u16));
        served.sled_is(sled::State::Error).await;
        let state = served.sled_state().await;
        assert_eq!(state.fault_code, Some(alarm));
        assert!(state.fault_text.contains(says), "{}", state.fault_text);
        assert_eq!(code(served.sled().home(session.request(sled::Empty {})).await), Code::FailedPrecondition);
        served.sled().reset_fault(reset()).await.unwrap();
        served.sled_is(sled::State::NotHomed).await;
        assert_eq!(served.sled_state().await.fault_code, None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_opened_safe_torque_off_input_is_told_to_a_client_that_follows_a_standing_sled() {
    let served = served().await;
    let session = Session::kept(&served).await;
    let mut followed = served.sled().get_state_change(sled::Empty {}).await.unwrap().into_inner();
    assert_eq!(next_of(&mut followed).await.safe_torque_off, Some(false));
    served.with::<SimIx7nh, _>(SLED, |drive| drive.set_sto_open(true));
    while next_of(&mut followed).await.safe_torque_off != Some(true) {}
    let home = served.sled().home(session.request(sled::Empty {})).await;
    assert_eq!(code(home), Code::FailedPrecondition);
}

// -- the light lift --

#[tokio::test(flavor = "multi_thread")]
async fn the_lift_is_homed_from_off_and_moved_with_the_files_offset_which_no_client_sets() {
    let served = served().await;
    let session = Session::kept(&served).await;
    let off = served.lift_state().await;
    assert_eq!(off.state(), light_lift::State::Disabled);
    let offset = second_light_higher_by(&served.file).unwrap() as i64;
    assert_eq!(i64::from(off.offset_um), offset);
    let set = session.request(light_lift::SetOffsetRequest { offset_um: 0 });
    assert_eq!(code(served.lift().set_offset(set).await), Code::FailedPrecondition);

    served.homed_lift(&session).await;
    let to = |position_um| session.request(light_lift::MoveRequest { position_um });
    assert_eq!(code(served.lift().r#move(to(-1)).await), Code::InvalidArgument);
    let moving = served.lift().r#move(to(3000)).await.unwrap();
    assert_eq!(owned(&moving), [served.place(LIGHTS[0])].into());
    served.lift_is(light_lift::State::Moving).await;
    let disable = served.lift().disable(session.request(light_lift::Empty {})).await;
    assert_eq!(code(disable), Code::Aborted);
    served.lift_is(light_lift::State::Idle).await;
    assert_eq!(served.lift_state().await.position_um, Some(3000));
    let second = format!("{}.{}", LIGHTS[1], axis_part::POSITION);
    assert_eq!(served.reads(&second), Value::Float(Some((3000 + offset) as f64)));

    served.lift().disable(session.request(light_lift::Empty {})).await.unwrap();
    served.lift_is(light_lift::State::Disabled).await;
    served.lift().enable(session.request(light_lift::Empty {})).await.unwrap();
    served.lift_is(light_lift::State::Idle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disable_while_the_lifts_home_waits_for_the_power_stages_drops_the_homing() {
    let served = Arc::new(served().await);
    let session = Session::kept(&served).await;
    served.with::<SimEcomodul, _>(LIGHTS[0], |drive| drive.set_answering(false));
    let home = tokio::spawn({
        let (served, home) = (served.clone(), session.request(light_lift::Empty {}));
        async move { served.lift().home(home).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!home.is_finished());
    served.lift().disable(session.request(light_lift::Empty {})).await.unwrap();
    assert_eq!(code(home.await.unwrap()), Code::Aborted);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fault_of_one_light_is_told_with_the_lights_number_and_reset_through_the_lift() {
    let served = served().await;
    let session = Session::kept(&served).await;
    served.with::<SimEcomodul, _>(LIGHTS[1], |drive| drive.inject_fault(2, 0xABCD));
    served.lift_is(light_lift::State::Error).await;
    let state = served.lift_state().await;
    assert_eq!(state.fault_code, Some(0xABCD));
    assert!(state.fault_text.starts_with("light 2: ") && state.fault_text.contains("0xABCD"), "{}", state.fault_text);
    served.lift().reset_fault(session.request(light_lift::Empty {})).await.unwrap();
    until("no fault", || async { served.lift_state().await.fault_code.is_none() }).await;
    let again = served.lift().reset_fault(session.request(light_lift::Empty {})).await;
    assert_eq!(code(again), Code::FailedPrecondition);
}

// -- the distance sensors --

#[tokio::test(flavor = "multi_thread")]
async fn a_distance_is_told_with_its_quality_and_age_and_again_when_either_changes() {
    let served = served().await;
    let request = distance_sensor::GetDistanceRequest { sensor: 1 };
    let sensor = |millimeters: i32, quality: u8| {
        measure(&served, Measured::Value(f64::from(millimeters) / 1000.0), quality);
    };
    sensor(120, 3);
    let mut followed = served.distance().get_distance_change(request).await.unwrap().into_inner();
    let mut next = async |distance: i32, quality: distance_sensor::Quality| {
        next_with(&mut followed, |told| (told.measurement, told.quality()) == (distance, quality)).await
    };
    let told = next(120, distance_sensor::Quality::Excellent).await;
    assert!(told.valid && told.acquired_mono_ms.is_some() && told.age_ms.is_some_and(|age| age < 1000), "{told:?}");
    sensor(120, 0);
    next(120, distance_sensor::Quality::Insufficient).await;
    sensor(80, 0);
    next(80, distance_sensor::Quality::Insufficient).await;

    // While exchanges fail the last distance stays, and its age says so.
    served.sim.set_failing(true);
    until("the distance is old", || async {
        served.distance().get_distance(request).await.unwrap().into_inner().age_ms.unwrap() >= 100
    })
    .await;
}

/// What the second distance sensor measures, and its grade of it.
fn measure(served: &Served, measured: Measured, quality: u8) {
    served.with::<SimEl6224, _>(&distance(1), |master| {
        let sensor = master.sensor::<SimProfileSensor>(1);
        sensor.channels[0].measured = measured;
        sensor.own_numbers = vec![quality.into()];
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sensor_that_measures_no_distance_has_no_valid_distance() {
    let served = served().await;
    let request = distance_sensor::GetDistanceRequest { sensor: 1 };
    let told = async || served.distance().get_distance(request).await.unwrap().into_inner();
    for without in [Measured::BelowRange, Measured::AboveRange, Measured::Nothing] {
        measure(&served, Measured::Value(0.120), 3);
        until("the distance is told", || async { told().await.measurement == 120 }).await;
        measure(&served, without, 3);
        until("no distance is told", || async { !told().await.valid }).await;
        assert_eq!(told().await, distance_sensor::GetDistanceResponse::default(), "{without:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sensor_the_machine_lacks_has_no_valid_distance() {
    let served = served().await;
    let request = distance_sensor::GetDistanceRequest { sensor: 99 };
    let told = served.distance().get_distance(request).await.unwrap().into_inner();
    assert_eq!(told, distance_sensor::GetDistanceResponse::default());
    let mut followed = served.distance().get_distance_change(request).await.unwrap().into_inner();
    assert!(!next_of(&mut followed).await.valid);
}

// -- the safety controller --

/// The subindex of a block's entries on the controller, as the machine file states it.
fn block_entry(file: &Machine, block: &str) -> u8 {
    let signal = file.signals.iter().find(|signal| signal.name == block).unwrap();
    let (_, subindex) = signal.config["state"].as_str().unwrap().split_once(':').unwrap();
    u8::from_str_radix(subindex, 16).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_blocks_are_undefined_and_undated_while_exchanges_fail_and_a_client_is_told() {
    let served = served().await;
    let door = "FB_Door";
    let run = safety::State::Run;
    let entry = block_entry(&served.file, door);
    let diagnosis = 0x0102;
    served.with::<SimEk1960, _>(door, |controller| controller.set_block(entry, run as u8, diagnosis));
    let mut followed = served.safety().watch(safety::Empty {}).await.unwrap().into_inner();
    let mut next = async |state: safety::State| {
        next_with(&mut followed, |told| told.blocks.iter().find(|block| block.name == door).unwrap().state() == state)
            .await
    };
    let current = next(run).await;
    let blocks = served.file.signals.iter().filter(|signal| signal.config.contains_key("state"));
    let names: Vec<&str> = current.blocks.iter().map(|block| block.name.as_str()).collect();
    assert_eq!(names, blocks.map(|signal| signal.name.as_str()).collect::<Vec<_>>());
    assert!(current.acquired_mono_ms.is_some() && current.age_ms.is_some());
    let block = current.blocks.iter().find(|block| block.name == door).unwrap();
    assert_eq!(block.diag, u32::from(diagnosis));

    served.sim.set_failing(true);
    let failing = next(safety::State::Undefined).await;
    assert!(failing.acquired_mono_ms.is_none() && failing.age_ms.is_none(), "{failing:?}");
    assert_eq!(served.safety().get(safety::Empty {}).await.unwrap().into_inner().acquired_mono_ms, None);
    served.sim.set_failing(false);
    next(run).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_stop_is_counted_and_recorded_with_the_blocks_and_inputs_as_they_were() {
    let served = served().await;
    let (door, closed, trigger) = ("FB_Door", "SafetyDoorClosed", "SafetyActive");
    let entry = block_entry(&served.file, door);
    let set = |running: bool, is_closed: bool, state: safety::State, diagnosis: u16| {
        served.with::<SimEk1960, _>(door, |controller| {
            controller.set_input(channel_of(&served.file, trigger), running);
            controller.set_input(channel_of(&served.file, closed), is_closed);
            controller.set_block(entry, state as u8, diagnosis);
        });
    };
    let mut followed = served.safety().watch_stops(safety::Empty {}).await.unwrap().into_inner();
    assert_eq!(next_of(&mut followed).await, safety::StopRecord::default());
    set(true, true, safety::State::Run, 0);
    until("the door is closed", || async { served.reads(closed) == Value::Boolean(true) }).await;

    for (sequence, is_closed) in [(1, false), (2, true)] {
        set(false, is_closed, safety::State::Safe, 0x0102);
        let record = next_of(&mut followed).await;
        // What happens after the stop is not in its record.
        set(true, !is_closed, safety::State::Run, 0);
        until("it runs again", || async { served.reads(trigger) == Value::Boolean(true) }).await;
        let read = served.safety().get_stop(safety::Empty {}).await.unwrap().into_inner();
        for record in [record, read] {
            assert_eq!(record.sequence, sequence);
            assert_eq!((record.signals[trigger], record.signals[closed]), (false, is_closed));
            let blocks = record.at_edge.unwrap();
            assert!(blocks.acquired_mono_ms.is_some() && blocks.age_ms.is_some());
            let block = blocks.blocks.iter().find(|block| block.name == door).unwrap();
            assert_eq!((block.state(), block.diag), (safety::State::Safe, 0x0102));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocks_states_have_the_names_0_0_5_gives_them() {
    let served = served().await;
    let machine = served.clients.description();
    for signal in ["FB_Door".to_owned(), at_stop("FB_Door")] {
        let described = &machine.targets[usize::from(machine.target(&signal).unwrap())];
        for state in 0..=u8::MAX {
            let of_0_0_5 =
                safety::State::try_from(i32::from(state)).ok().map(|state| state.as_str_name().to_lowercase());
            assert_eq!(described.meaning_of(state.into()), of_0_0_5.as_deref(), "{signal}: {state}");
        }
    }
}

// -- the diagnostics and the faults --

fn sections(of: diagnostics::Snapshot) -> Vec<(String, diagnostics::Status)> {
    of.sections.into_iter().map(|section| (section.name.clone(), section.status())).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_device_of_the_simulated_ring_is_listed_with_what_it_can_do_and_the_sections_it_has() {
    let served = served().await;
    let devices = served.diagnostics().list_devices(diagnostics::Empty {}).await.unwrap().into_inner().devices;
    assert_eq!(devices.len(), served.file.devices.len());
    let [drive, master] = [SLED, &distance(0)].map(|signal| u32::from(device_of(&served.file, signal)));
    for device in &devices {
        assert!(device.simulated, "{}", device.name);
        let can = |what: &str| device.capabilities.iter().any(|has| has == what);
        let has = |what: &str| device.sections.iter().any(|section| section.starts_with(what));
        assert_eq!(can("distance_measurement"), device.position == master, "{}", device.name);
        assert_eq!(has("cia402."), device.position == drive, "{}", device.name);
        assert!(has("ethercat.al"), "{}", device.name);
    }
    assert_eq!(devices[drive as usize].capabilities, ["axis_motion"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_answers_each_section_for_itself() {
    let served = served().await;
    let named = ["ethercat.link", "cia402.halt-option", "ethercat.al", "ix7nh.startup-configuration", "ethercat.al"];
    let request = diagnostics::ReadRequest {
        device: device_of(&served.file, SLED).into(),
        sections: named.map(str::to_owned).into(),
        timeout_ms: 0,
    };
    let read = served.diagnostics().read(request).await.unwrap().into_inner();
    let halt = read.sections.iter().find(|section| section.name == "cia402.halt-option").unwrap();
    assert_eq!((halt.values[0].register, halt.values[0].raw.len()), (0x605D, 2));
    let raw = i16::from_le_bytes(halt.values[0].raw[..].try_into().unwrap());
    assert_eq!(halt.values[0].text, raw.to_string());
    assert!(halt.sampled_at_ms > 0);
    let al = read.sections.iter().find(|section| section.name == "ethercat.al").unwrap();
    assert_eq!(al.values[1].text, "No error");
    let statuses = sections(read);
    let ok = diagnostics::Status::Ok;
    let unsupported = diagnostics::Status::Unsupported;
    let expected = [
        ("cia402.halt-option", ok),
        ("ethercat.al", ok),
        ("ethercat.link", ok),
        ("ix7nh.startup-configuration", unsupported),
    ];
    assert_eq!(statuses, expected.map(|(name, status)| (name.to_owned(), status)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_that_takes_too_long_is_given_up_and_one_during_another_is_refused() {
    let served = served().await;
    served.sim.set_mailbox_delay(Duration::from_millis(400));
    let request = |timeout_ms| diagnostics::ReadRequest {
        device: device_of(&served.file, SLED).into(),
        sections: vec!["cia402.halt-option".to_owned()],
        timeout_ms,
    };
    let (mut first, mut second) = (served.diagnostics(), served.diagnostics());
    // Whichever comes first is under way for as long as the mailbox takes.
    let answers = tokio::join!(first.read(request(1000)), second.read(request(1000)));
    let (read, refused) = match answers {
        (Ok(read), refused) | (refused, Ok(read)) => (read, refused),
        both => panic!("neither was read: {both:?}"),
    };
    assert_eq!(code(refused), Code::ResourceExhausted);
    assert_eq!(sections(read.into_inner())[0].1, diagnostics::Status::Ok);
    assert_eq!(code(served.diagnostics().read(request(50)).await), Code::DeadlineExceeded);
}

/// The most sections and milliseconds a request can ask for.
const MOST_SECTIONS: usize = 28;
const LONGEST_TIMEOUT_MS: u32 = 1000;

#[rstest]
#[case::a_device_the_ring_lacks(99, vec![], 0, Code::NotFound)]
#[case::a_longer_timeout(0, vec![], LONGEST_TIMEOUT_MS + 1, Code::InvalidArgument)]
#[case::a_section_without_a_name(0, vec![String::new()], 0, Code::InvalidArgument)]
#[case::more_sections(0, vec!["ethercat.al".to_owned(); MOST_SECTIONS + 1], 0, Code::InvalidArgument)]
#[tokio::test(flavor = "multi_thread")]
async fn a_read_of_no_device_or_beyond_the_requests_bounds_is_refused(
    #[case] device: u32,
    #[case] sections: Vec<String>,
    #[case] timeout_ms: u32,
    #[case] refused: Code,
) {
    let served = served().await;
    let read = diagnostics::ReadRequest { device, sections, timeout_ms };
    assert_eq!(code(served.diagnostics().read(read).await), refused);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_history_of_faults_is_not_served() {
    let served = served().await;
    let answer = served.faults().get_faults(faults::Empty {}).await;
    assert_eq!(answer.err().unwrap().code(), Code::Unimplemented);
}

// -- the machine file --

#[test]
fn the_file_of_the_first_step_has_no_block_a_client_of_0_0_5_cannot_satisfy() {
    // A fallback refuses the commands of clients that don't toggle its heartbeat, and the
    // protection of the sled refuses moves 0.0.5 accepts.
    let types: BTreeSet<String> = file().functions.into_iter().map(|block| block.block_type).collect();
    assert_eq!(types, ["move_profile", "mutually_exclusive"].map(str::to_owned).into());
}
