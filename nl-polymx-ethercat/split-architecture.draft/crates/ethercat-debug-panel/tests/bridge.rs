//! The panel's JSON interface, asked without a socket, against a simulated machine whose gRPC
//! interface is served on a free port of this computer.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use ethercat_debug_panel::{Machine, PanelOptions, Schematic, panel, view};
use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{ClientLimits, start};
use ethercat_grpc::proto::value;
use ethercat_grpc::{ExtraServices, ServeError, ServiceOptions, serve};
use ethercat_machine_file::Families;
use ethercat_port::{Limits, Quantity};
use ethercat_realtime::{
    AxisSetup, Config, CycleThread, Homing, HomingMethod, RealtimeConfig, Side, Signal, SimBus, SimDevice, functions,
};
use ethercat_testkit::{ring, wait_until_in_control};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_stream::StreamExt;
use tower::ServiceExt;

const PERIOD: Duration = Duration::from_millis(5);
const LAMPS_MACHINE: &str = "lamps";
const COUPLER: &str = "EK1100";
const OUTPUT_TERMINAL: &str = "EL2008";
const OUTPUTS: u16 = 1;
/// Two lamps of which one may be on, and one lamp by itself.
const LEFT: &str = "Left";
const RIGHT: &str = "Right";
const LONE: &str = "Lone";
const ONE_OF_TWO: &str = "OneOfTwo";

const LIGHTS: &str = include_str!("../../ethercat-devices-axis/tests/machines/lights.toml");
const LIGHTS_DRIVE: u32 = 0;
const LIGHT: &str = "Light1";
/// An object the simulated drive keeps as it is written: the first axis's highest position.
const KEPT_OBJECT: (u32, u32) = (0x607D, 2);

/// Long enough for anything the panel or the machine does in these tests.
const IN_TIME: Duration = Duration::from_secs(5);

/// A simulated machine behind its gRPC interface, and its panel.
struct Bench {
    panel: Router,
    machine: Machine,
    /// Where the machine's gRPC interface is served.
    server: SocketAddr,
    stop: oneshot::Sender<()>,
    serving: JoinHandle<Result<(), ServeError>>,
    cycle: CycleThread,
}

impl Bench {
    fn new(config: Config, ring: Vec<Box<dyn SimDevice>>, service: ServiceOptions, options: PanelOptions) -> Bench {
        let (bus, sim) = SimBus::with_ring(ring, config.period());
        let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
        wait_until_in_control(&sim);
        let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = listener.local_addr().unwrap();
        let machine = Machine::at(&server.to_string()).unwrap();
        let (stop, stopped) = oneshot::channel();
        let serving =
            tokio::spawn(serve(clients, service, ExtraServices::default(), listener, async { drop(stopped.await) }));
        Bench { panel: panel(machine.clone(), options), machine, server, stop, serving, cycle }
    }

    /// A coupler and three lamps, two of them under an interlock.
    fn lamps(options: PanelOptions) -> Bench {
        let mut config = Config::new(LAMPS_MACHINE, PERIOD);
        config.device(0, COUPLER, Terminals, NoConfig {}, vec![]);
        let lamps = [LEFT, RIGHT, LONE].iter().zip(0..).map(|(name, bit)| Signal::new(name, Channel::new(bit)));
        config.device(OUTPUTS, OUTPUT_TERMINAL, Terminals, NoConfig {}, lamps.collect());
        functions::utility::mutually_exclusive(&mut config, ONE_OF_TWO, &[LEFT, RIGHT]);
        let ring = ring![SimTerminal::new(COUPLER), SimTerminal::new(OUTPUT_TERMINAL)];
        Bench::new(config, ring, ServiceOptions::default(), options)
    }

    /// Two axes on a simulated drive, behind a server with these options.
    fn lights(service: ServiceOptions) -> Bench {
        let families = Families::new().family(EcomodulFactory);
        let mut config = ethercat_machine_file::config(LIGHTS, &families).unwrap();
        // What the machine file leaves to the machine's program, without which it does not start.
        let at_the_limit_switch = HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false };
        let homing = Homing::new(at_the_limit_switch, 40_000.0).zero_speed(800.0).acceleration(400_000.0);
        for light in [LIGHT, "Light2"] {
            let axis = config.axis(light);
            config.configure(axis, AxisSetup::default().homing(homing));
            config.limit(axis, Quantity::Position, Limits::between(0, 600_000));
            config.limit(axis, Quantity::Speed, Limits { min: None, max: Some(40_000.0) });
            config.limit(axis, Quantity::Acceleration, Limits { min: None, max: Some(400_000.0) });
        }
        Bench::new(config, ring![SimEcomodul::new()], service, PanelOptions::default())
    }

    async fn asked(&self, request: Request<Body>) -> (StatusCode, Vec<u8>) {
        let response = self.panel.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (status, response.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        let (status, body) = self.asked(Request::get(path).body(Body::empty()).unwrap()).await;
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::post(path).header(header::CONTENT_TYPE, "application/json");
        let (status, body) = self.asked(request.body(Body::from(body.to_string())).unwrap()).await;
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn description(&self) -> Value {
        self.get("/api/description").await.1
    }

    /// What came of one command sent through the panel.
    async fn outcome_of(&self, target: &str, value: Value) -> Value {
        self.post("/api/commands", json!({ "commands": [{ "target": target, "value": value }] })).await.1
    }

    /// A page's stream of readings, opened.
    async fn events(&self) -> Events {
        self.events_at("/api/readings").await
    }

    async fn events_at(&self, path: &str) -> Events {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let response = self.panel.clone().oneshot(request).await.unwrap();
        Events { body: response.into_body(), unread: String::new() }
    }

    async fn end(self) {
        let _ = self.stop.send(());
        self.serving.await.unwrap().unwrap();
        self.cycle.stop();
        self.cycle.join();
    }
}

/// A page's stream of server-sent events.
struct Events {
    body: Body,
    unread: String,
}

impl Events {
    /// The next event: its name and its data.
    async fn next(&mut self) -> (String, Value) {
        loop {
            if let Some(end) = self.unread.find("\n\n") {
                let event: String = self.unread.drain(..end + 2).collect();
                let field = |name: &str| event.lines().find_map(|line| line.strip_prefix(name)).map(str::trim);
                // A comment keeps the connection open and says nothing.
                if let (Some(name), Some(data)) = (field("event:"), field("data:")) {
                    return (name.to_owned(), serde_json::from_str(data).unwrap());
                }
                continue;
            }
            let frame = timeout(IN_TIME, self.body.frame()).await.expect("an event in time");
            let frame = frame.expect("the stream goes on").unwrap();
            if let Ok(data) = frame.into_data() {
                self.unread.push_str(std::str::from_utf8(&data).unwrap());
            }
        }
    }

    /// The data of the next event of this name.
    async fn next_named(&mut self, name: &str) -> Value {
        loop {
            let (named, data) = self.next().await;
            if named == name {
                return data;
            }
        }
    }

    /// Reads on until an event of this name tells `target` with a value for which `wanted` holds.
    async fn until(&mut self, name: &str, target: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let told = self.next_named(name).await;
            let found = told.as_array().unwrap().iter().find(|one| one["target"] == target && wanted(&one["value"]));
            if let Some(found) = found {
                return found.clone();
            }
        }
    }
}

fn target<'a>(description: &'a Value, name: &str) -> &'a Value {
    description["targets"].as_array().unwrap().iter().find(|target| target["name"] == name).expect("described")
}

#[tokio::test]
async fn the_description_names_the_machine_and_says_this_program_may_command() {
    let bench = Bench::lamps(PanelOptions::default());
    let description = bench.description().await;
    assert_eq!(description["machine"], LAMPS_MACHINE);
    assert_eq!(description["simulated"], true);
    assert_eq!(description["may_command"], true);
    assert_eq!(description["period_us"], PERIOD.as_micros() as u64);
    let lone = target(&description, LONE);
    assert_eq!((&lone["kind"], &lone["writable"]), (&json!("boolean"), &json!(true)));
    assert_eq!(description["function_blocks"], json!([ONE_OF_TWO]));
    bench.end().await;
}

#[tokio::test]
async fn each_device_is_described_at_its_place_in_the_ring_with_the_targets_it_carries() {
    let bench = Bench::lamps(PanelOptions::default());
    let description = bench.description().await;
    let devices = description["devices"].as_array().unwrap();
    assert_eq!(devices[0]["name"], COUPLER);
    assert_eq!(devices[usize::from(OUTPUTS)]["name"], OUTPUT_TERMINAL);
    assert_eq!(devices[usize::from(OUTPUTS)]["position"], OUTPUTS);
    for lamp in [LEFT, RIGHT, LONE] {
        assert_eq!(target(&description, lamp)["device"], OUTPUTS, "{lamp}");
    }
    let named_after_the_coupler = |target: &&Value| target["name"].as_str().unwrap().starts_with(COUPLER);
    for target in description["targets"].as_array().unwrap() {
        assert_eq!(target["device"] == 0, named_after_the_coupler(&target), "{target}");
    }
    bench.end().await;
}

#[tokio::test]
async fn a_command_the_machine_applies_is_answered_applied_in_a_period() {
    let bench = Bench::lamps(PanelOptions::default());
    let outcome = bench.outcome_of(LONE, json!({ "boolean": true })).await;
    assert_eq!(outcome["outcome"], "applied");
    assert!(outcome["period"].is_u64(), "{outcome}");
    bench.end().await;
}

#[tokio::test]
async fn a_command_a_function_block_refuses_is_answered_rejected_with_the_blocks_name() {
    let bench = Bench::lamps(PanelOptions::default());
    // The block is named from the description the panel last gave.
    bench.description().await;
    assert_eq!(bench.outcome_of(LEFT, json!({ "boolean": true })).await["outcome"], "applied");
    let outcome = bench.outcome_of(RIGHT, json!({ "boolean": true })).await;
    assert_eq!(outcome["outcome"], "rejected");
    assert_eq!(outcome["by"], "function_block");
    assert_eq!(outcome["function_block"], ONE_OF_TWO);
    assert!(outcome["why"].as_str().unwrap().contains(ONE_OF_TWO), "{outcome}");
    bench.end().await;
}

#[tokio::test]
async fn a_command_an_axis_refuses_is_answered_with_the_interfaces_name_for_why() {
    let bench = Bench::lights(ServiceOptions::default());
    let outcome = bench.outcome_of(LIGHT, json!({ "axis_command": { "move_to": { "position": 1000 } } })).await;
    assert_eq!(outcome["outcome"], "rejected");
    assert_eq!(outcome["by"], "axis");
    assert_eq!(outcome["reason"], "not_enabled");
    bench.end().await;
}

#[tokio::test]
async fn a_command_to_a_target_the_machine_lacks_is_answered_as_failed_with_the_calls_code() {
    let bench = Bench::lamps(PanelOptions::default());
    let outcome = bench.outcome_of("Nowhere", json!({ "boolean": true })).await;
    assert_eq!(outcome["outcome"], "failed");
    assert_eq!(outcome["code"], "not_found");
    bench.end().await;
}

#[tokio::test]
async fn a_request_that_is_no_command_is_refused_and_changes_nothing() {
    let bench = Bench::lamps(PanelOptions::default());
    let no_command = json!({ "commands": [{ "target": LONE, "value": { "axis": "idle" } }] });
    let (status, _) = bench.post("/api/commands", no_command).await;
    assert!(status.is_client_error(), "{status}");
    let read = bench.machine.read(vec![LONE.to_owned()]).await.unwrap();
    let level = read.readings[0].reading.as_ref().and_then(|reading| reading.value.as_ref());
    assert_eq!(level.and_then(|value| value.is.clone()), Some(value::Is::Boolean(false)));
    bench.end().await;
}

#[tokio::test]
async fn a_pages_stream_opens_with_the_machines_boot_id_and_tells_a_change() {
    let bench = Bench::lamps(PanelOptions::default());
    let description = bench.description().await;
    let mut events = bench.events().await;
    let (first, page) = events.next().await;
    assert_eq!(first, "page");
    assert_eq!(page["boot_id"], description["boot_id"]);
    events.until("readings", LONE, |value| value["boolean"] == false).await;
    assert_eq!(bench.outcome_of(LONE, json!({ "boolean": true })).await["outcome"], "applied");
    events.until("readings", LONE, |value| value["boolean"] == true).await;
    bench.end().await;
}

#[tokio::test]
async fn every_reading_is_told_with_its_freshness_at_the_stated_interval() {
    let options = PanelOptions { freshness_every: Duration::from_millis(50), ..PanelOptions::default() };
    let bench = Bench::lamps(options);
    let mut events = bench.events().await;
    let first = events.until("fresh", LONE, |_| true).await;
    let later = events.until("fresh", LONE, |_| true).await;
    assert!(first["fresh_at"].is_u64(), "{first}");
    // An output that is exchanged stays fresh: its freshness moves on with the periods.
    assert!(later["fresh_at"].as_u64() > first["fresh_at"].as_u64(), "{first} then {later}");
    assert!(later["period"].as_u64() >= later["fresh_at"].as_u64());
    bench.end().await;
}

#[tokio::test]
async fn a_level_set_to_toggle_changes_by_itself_until_its_page_leaves() {
    let bench = Bench::lamps(PanelOptions::default());
    let mut events = bench.events().await;
    let page = events.next_named("page").await["page"].clone();
    let toggle = json!({ "page": page, "target": LONE, "every_ms": 20 });
    assert_eq!(bench.post("/api/stand_in", toggle.clone()).await.0, StatusCode::OK);
    // Both levels are read, and the page is told that the toggling's commands are applied.
    let (mut levels, mut applied) = (Vec::new(), false);
    let toggled = async {
        while !(levels.contains(&true) && levels.contains(&false) && applied) {
            match events.next().await {
                (name, told) if name == "readings" => {
                    let of_lamp = told.as_array().unwrap().iter().filter(|one| one["target"] == LONE);
                    levels.extend(of_lamp.filter_map(|one| one["value"]["boolean"].as_bool()));
                }
                (name, told) if name == "standing_in" => applied = told["applied"] == true,
                _ => {}
            }
        }
    };
    timeout(IN_TIME, toggled).await.expect("the level toggles and the page is told");

    drop(events);
    let gone = async {
        while bench.post("/api/stand_in", toggle.clone()).await.0 != StatusCode::NOT_FOUND {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(IN_TIME, gone).await.expect("the page's stream is closed once the page left");
    // Told once as it is; any telling after that would be a change.
    let mut changes = bench.machine.follow(vec![LONE.to_owned()], Duration::ZERO).await.unwrap();
    changes.next().await.unwrap().unwrap();
    let another = timeout(Duration::from_millis(300), changes.next()).await;
    assert!(another.is_err(), "the level still changes: {another:?}");
    bench.end().await;
}

const FRESHNESS_EVERY: Duration = Duration::from_millis(100);

/// Has the lone lamp toggle for a page, on a panel that sends its freshness often.
async fn toggling() -> (Bench, Events, Value) {
    let options = PanelOptions { freshness_every: FRESHNESS_EVERY, ..PanelOptions::default() };
    let bench = Bench::lamps(options);
    let mut events = bench.events().await;
    let page = events.next_named("page").await["page"].clone();
    let toggle = json!({ "page": page, "target": LONE, "every_ms": 20 });
    assert_eq!(bench.post("/api/stand_in", toggle).await.0, StatusCode::OK);
    (bench, events, page)
}

#[tokio::test]
async fn a_level_stops_toggling_once_its_page_no_longer_says_that_it_is_there() {
    let (bench, mut events, _) = toggling().await;
    let ended = async {
        loop {
            let told = events.next_named("standing_in").await;
            if told["ended"] == true {
                return told["silent_ms"].as_u64().expect("how long it was silent");
            }
            assert_eq!(told["silent_ms"], Value::Null);
        }
    };
    let silent_ms = timeout(IN_TIME, ended).await.expect("the toggling ends");
    assert!(silent_ms > FRESHNESS_EVERY.as_millis() as u64, "{silent_ms} ms");
    bench.end().await;
}

#[tokio::test]
async fn a_level_goes_on_toggling_while_its_page_says_that_it_is_there() {
    let (bench, mut events, page) = toggling().await;
    // Longer than a page may be silent.
    for _ in 0..15 {
        events.next_named("fresh").await;
        assert_eq!(bench.post("/api/here", json!({ "page": page })).await.0, StatusCode::OK);
    }
    events.until("readings", LONE, |value| value["boolean"] == true).await;
    events.until("readings", LONE, |value| value["boolean"] == false).await;
    bench.end().await;
}

#[tokio::test]
async fn a_browser_with_many_pages_open_gets_no_stream_for_another_until_one_closes() {
    let bench = Bench::lamps(PanelOptions::default());
    let mut open = Vec::new();
    let refused = loop {
        // Fewer than the six connections a browser opens to one address.
        assert!(open.len() < 5, "{} streams for one browser", open.len());
        let mut events = bench.events_at("/api/readings?browser=1").await;
        match events.next().await {
            (name, _) if name == "page" => open.push(events),
            (name, said) => break (name, said),
        }
    };
    assert_eq!((refused.0.as_str(), &refused.1["outcome"]), ("ended", &json!("failed")));
    let mut of_another = bench.events_at("/api/readings?browser=2").await;
    assert_eq!(of_another.next().await.0, "page");

    open.pop();
    let taken = async {
        while bench.events_at("/api/readings?browser=1").await.next().await.0 != "page" {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(IN_TIME, taken).await.expect("a closed page makes room");
    bench.end().await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_program_ends_when_it_is_asked_to_while_a_page_is_open() {
    let bench = Bench::lamps(PanelOptions::default());
    let mut program = Command::new(env!("CARGO_BIN_EXE_ethercat-debug-panel"))
        .args(["--server", &bench.server.to_string(), "--listen", "127.0.0.1:0"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let ended = tokio::task::spawn_blocking(move || {
        let mut said = String::new();
        BufReader::new(program.stdout.take().unwrap()).read_line(&mut said).unwrap();
        let address = said.split("http://").nth(1).and_then(|said| said.split(' ').next()).unwrap();
        let mut page = TcpStream::connect(address).unwrap();
        page.write_all(b"GET /api/readings HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        page.read_exact(&mut [0; 1]).unwrap();
        let asked = Command::new("kill").args(["-INT", &program.id().to_string()]).status().unwrap();
        assert!(asked.success());
        let until = std::time::Instant::now() + IN_TIME;
        while std::time::Instant::now() < until {
            if let Some(status) = program.try_wait().unwrap() {
                return status.success();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        program.kill().unwrap();
        program.wait().unwrap();
        false
    });
    assert!(ended.await.unwrap());
    bench.end().await;
}

#[tokio::test]
async fn a_request_that_names_another_host_than_the_panels_is_refused() {
    let named = PanelOptions { host_names: vec!["bench".into()], ..PanelOptions::default() };
    let bench = Bench::lamps(named);
    let answered = async |host: &str| {
        let request = Request::get("/").header(header::HOST, host).body(Body::empty()).unwrap();
        bench.asked(request).await.0
    };
    for own in ["127.0.0.1:8080", "10.1.2.3", "[::1]:8080", "localhost:8080", "bench:8080"] {
        assert_eq!(answered(own).await, StatusCode::OK, "{own}");
    }
    for other in ["elsewhere.example:8080", "127.0.0.1.elsewhere.example", ""] {
        assert_eq!(answered(other).await, StatusCode::MISDIRECTED_REQUEST, "{other:?}");
    }
    bench.end().await;
}

#[tokio::test]
async fn a_level_is_not_toggled_for_a_page_whose_stream_is_not_open() {
    let bench = Bench::lamps(PanelOptions::default());
    let (status, answer) = bench.post("/api/stand_in", json!({ "page": 4711, "target": LONE, "every_ms": 20 })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(answer["outcome"], "failed");
    bench.end().await;
}

/// How many readings of `target` a page's stream tells within `window`.
async fn told_within(events: &mut Events, target: &str, window: Duration) -> usize {
    let mut told = 0;
    let counting = async {
        loop {
            if let (name, readings) = events.next().await
                && name == "readings"
            {
                told += readings.as_array().unwrap().iter().filter(|one| one["target"] == target).count();
            }
        }
    };
    let _ = timeout(window, counting).await;
    told
}

#[tokio::test]
async fn a_page_is_told_a_target_no_more_often_than_it_asked() {
    let bench = Bench::lamps(PanelOptions::default());
    let mut events = bench.events().await;
    let page = events.next_named("page").await["page"].clone();
    // A lamp that changes far more often than the page will ask to be told.
    let toggle = json!({ "page": page, "target": LONE, "every_ms": 10 });
    assert_eq!(bench.post("/api/stand_in", toggle).await.0, StatusCode::OK);
    events.until("readings", LONE, |value| value["boolean"] == true).await;

    let (window, at_most_every) = (Duration::from_millis(900), Duration::from_millis(400));
    let asked = json!({ "page": page, "at_most_every_ms": at_most_every.as_millis() as u64 });
    assert_eq!(
        bench.post("/api/rate", asked.clone()).await,
        (StatusCode::OK, json!({ "at_most_every_ms": asked["at_most_every_ms"] }))
    );
    // What was under way at the old rate is told first.
    told_within(&mut events, LONE, Duration::from_millis(100)).await;
    let told = told_within(&mut events, LONE, window).await;
    // One reading at once where the readings are followed anew, and one per interval after it.
    let at_most = 2 + (window.as_millis() / at_most_every.as_millis()) as usize;
    assert!((1..=at_most).contains(&told), "{told} readings in {window:?}");
    bench.end().await;
}

#[tokio::test]
async fn a_rate_outside_what_a_page_may_ask_for_is_refused() {
    let options = PanelOptions::default();
    let slowest = options.freshness_every.as_millis() as u64;
    let bench = Bench::lamps(options);
    let mut events = bench.events().await;
    let page = events.next_named("page").await["page"].clone();
    for at_most_every_ms in [0, slowest + 1] {
        let (status, answer) =
            bench.post("/api/rate", json!({ "page": page, "at_most_every_ms": at_most_every_ms })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{at_most_every_ms}");
        assert_eq!(answer["outcome"], "failed");
    }
    assert_eq!(bench.post("/api/rate", json!({ "page": page, "at_most_every_ms": slowest })).await.0, StatusCode::OK);
    bench.end().await;
}

#[tokio::test]
async fn a_rate_is_not_set_for_a_page_whose_stream_is_not_open() {
    let bench = Bench::lamps(PanelOptions::default());
    let (status, answer) = bench.post("/api/rate", json!({ "page": 4711, "at_most_every_ms": 50 })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(answer["outcome"], "failed");
    bench.end().await;
}

#[tokio::test]
async fn the_description_states_the_rate_a_page_starts_at_and_the_slowest_it_may_ask_for() {
    let options = PanelOptions { at_most_every: Duration::from_millis(35), ..PanelOptions::default() };
    let (starts_at, slowest) = (options.at_most_every, options.freshness_every);
    let bench = Bench::lamps(options);
    let description = bench.description().await;
    assert_eq!(description["at_most_every_ms"], starts_at.as_millis() as u64);
    assert_eq!(description["at_most_every_ms_highest"], slowest.as_millis() as u64);
    bench.end().await;
}

fn kept_object(data: &[u8]) -> Value {
    json!({ "device": LIGHTS_DRIVE, "index": KEPT_OBJECT.0, "subindex": KEPT_OBJECT.1, "data": data })
}

#[tokio::test]
async fn an_object_written_through_a_server_started_for_debugging_is_read_back() {
    let bench = Bench::lights(ServiceOptions::default().object_access(true));
    assert_eq!(bench.description().await["object_access"], true);
    let wanted = 123_456i32.to_le_bytes();
    assert_eq!(bench.post("/api/object/write", kept_object(&wanted)).await.1["outcome"], "done");
    let read = bench.post("/api/object/read", kept_object(&[])).await.1;
    assert_eq!(read["outcome"], "done");
    assert_eq!(read["data"], json!(wanted));
    bench.end().await;
}

#[tokio::test]
async fn an_object_of_a_server_not_started_for_debugging_is_answered_as_denied() {
    let bench = Bench::lights(ServiceOptions::default());
    assert_eq!(bench.description().await["object_access"], false);
    for path in ["/api/object/read", "/api/object/write"] {
        let (status, answer) = bench.post(path, kept_object(&[0; 4])).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{path}");
        assert_eq!(answer["outcome"], "failed", "{path}");
        assert_eq!(answer["code"], "permission_denied", "{path}");
    }
    bench.end().await;
}

#[tokio::test]
async fn while_the_machines_server_does_not_answer_the_description_says_so() {
    // A port nothing listens on: it was free a moment ago.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let panel = panel(Machine::at(&free.to_string()).unwrap(), PanelOptions::default());
    let response = panel.oneshot(Request::get("/api/description").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    let answer: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(answer["outcome"], "failed");
    assert_eq!(answer["code"], "unavailable");
}

/// The files the page is made of, as the panel serves them.
const PAGE_FILES: [&str; 4] = ["/", "/panel.css", "/panel.js", "/schematic.css"];

#[tokio::test]
async fn the_page_is_served_with_a_policy_that_runs_only_its_own_script() {
    let bench = Bench::lamps(PanelOptions::default());
    let response = bench.panel.clone().oneshot(Request::get("/").body(Body::empty()).unwrap()).await.unwrap();
    let policy = response.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().to_owned();
    let script = policy.split(';').map(str::trim).find(|rule| rule.starts_with("script-src")).unwrap();
    assert_eq!(script, "script-src 'self'");
    bench.end().await;
}

#[tokio::test]
async fn the_pages_files_name_no_other_computer_to_fetch_from() {
    let bench = Bench::lamps(PanelOptions::default());
    for path in PAGE_FILES {
        let (status, body) = bench.asked(Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        let text = String::from_utf8(body).unwrap();
        for (at, _) in text.match_indices("//") {
            let before = &text[..at];
            let after = &text[at + 2..];
            // An address has a scheme before the slashes or starts a quoted value with them;
            // the name of the SVG namespace is an address nothing fetches.
            let is_address = before.ends_with(':') || before.ends_with(['"', '\'', '(']);
            assert!(
                !is_address || after.starts_with("www.w3.org/"),
                "{path} names an address at {}",
                &text[at..at + 40]
            );
        }
    }
    bench.end().await;
}

fn drawing(svg: &str) -> PanelOptions {
    PanelOptions { schematic: Some(Schematic::read(svg).unwrap()), ..PanelOptions::default() }
}

#[tokio::test]
async fn a_drawing_the_program_was_given_is_served_as_it_is() {
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><circle data-target="{LONE}" r="4"/></svg>"#);
    let bench = Bench::lamps(drawing(&svg));
    assert_eq!(bench.description().await["views"][0], view::DRAWING);
    let (status, body) = bench.asked(Request::get("/api/schematic").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(String::from_utf8(body).unwrap(), svg);
    bench.end().await;
}

#[tokio::test]
async fn without_a_drawing_the_description_says_so_and_there_is_none_to_fetch() {
    let bench = Bench::lamps(PanelOptions::default());
    assert_eq!(bench.description().await["views"][0], view::TARGETS);
    assert_eq!(bench.get("/api/schematic").await.0, StatusCode::NOT_FOUND);
    bench.end().await;
}

#[tokio::test]
async fn a_target_the_drawing_names_and_the_machine_lacks_is_reported() {
    let svg = format!(
        r#"<svg><circle data-target="{LONE}"/><rect data-target="Nowhere"/><rect data-target="{LEFT}"/></svg>"#
    );
    let bench = Bench::lamps(drawing(&svg));
    assert_eq!(bench.description().await["schematic_lacks"], json!(["Nowhere"]));
    bench.end().await;
}
