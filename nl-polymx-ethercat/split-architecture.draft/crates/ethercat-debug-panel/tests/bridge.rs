//! What the panel serves, asked without a socket, against a simulated machine whose gRPC interface is
//! served on a free port of this computer.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use ethercat_debug_panel::{Machine, PanelOptions, Schematic, panel};
use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{ClientLimits, start};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{FollowRequest, TargetNames, Told, value};
use ethercat_grpc::{ExtraServices, ServeError, ServiceOptions, serve};
use ethercat_port::bus_target::EXCHANGE_FAILED;
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, Signal, SimBus};
use ethercat_testkit::{ring, wait_until_in_control};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tonic::Streaming;
use tower::ServiceExt;

const PERIOD: Duration = Duration::from_millis(5);
const MACHINE: &str = "one lamp";
const COUPLER: &str = "EK1100";
const OUTPUT_TERMINAL: &str = "EL2008";
const OUTPUTS: u16 = 1;
const LAMP: &str = "Lamp";
/// A signal of no device that holds an integer.
const COUNT: &str = "Count";

/// The number the tests' page gives itself.
const PAGE: u64 = 4711;
const TOGGLED_EVERY: Duration = Duration::from_millis(20);
/// How long the page may be silent before its level stops toggling.
const THERE_WITHIN: Duration = Duration::from_millis(500);

/// Long enough for anything the panel or the machine does in these tests.
const IN_TIME: Duration = Duration::from_secs(5);

/// A simulated machine behind its gRPC interface, and its panel.
struct Bench {
    panel: Router,
    /// Where the machine's gRPC interface is served.
    server: SocketAddr,
    stop: oneshot::Sender<()>,
    serving: JoinHandle<Result<(), ServeError>>,
    cycle: CycleThread,
}

impl Bench {
    /// A coupler and a lamp.
    fn new(options: PanelOptions) -> Bench {
        let mut config = Config::new(MACHINE, PERIOD);
        config.device(0, COUPLER, Terminals, NoConfig {}, vec![]);
        config.device(OUTPUTS, OUTPUT_TERMINAL, Terminals, NoConfig {}, vec![Signal::new(LAMP, Channel::new(0))]);
        config.virtual_signal(COUNT, 0).client_writable();
        let ring = ring![SimTerminal::new(COUPLER), SimTerminal::new(OUTPUT_TERMINAL)];
        let (bus, sim) = SimBus::with_ring(ring, PERIOD);
        let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
        wait_until_in_control(&sim);
        let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = listener.local_addr().unwrap();
        let machine = Machine::at(&server.to_string()).unwrap();
        let (stop, stopped) = oneshot::channel();
        let serving =
            tokio::spawn(serve(clients, ServiceOptions::default(), ExtraServices::default(), listener, async {
                drop(stopped.await)
            }));
        Bench { panel: panel(machine, options), server, stop, serving, cycle }
    }

    async fn asked(&self, request: Request<Body>) -> (StatusCode, Vec<u8>) {
        let response = self.panel.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (status, response.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::post(path).header(header::CONTENT_TYPE, "application/json");
        let (status, body) = self.asked(request.body(Body::from(body.to_string())).unwrap()).await;
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    /// The answer to a call of the machine's interface.
    async fn call(&self, name: &str, message: Value) -> (StatusCode, Value) {
        self.post(&format!("/api/{name}"), message).await
    }

    async fn description(&self) -> Value {
        self.call("Describe", json!({})).await.1
    }

    /// What came of one command sent through the panel.
    async fn outcome_of(&self, target: &str, value: Value) -> Value {
        self.call("Command", json!({ "commands": [{ "target": target, "value": value }] })).await.1
    }

    /// Asks for the readings of the machine's lamp, no more often than every so many milliseconds.
    async fn asks_to_follow(&self, query: &str, at_most_every_ms: u64) -> (StatusCode, Readings) {
        let message = json!({ "targets": [LAMP], "at_most_every_ms": at_most_every_ms });
        let request = Request::post(format!("/api/Follow{query}")).header(header::CONTENT_TYPE, "application/json");
        let response =
            self.panel.clone().oneshot(request.body(Body::from(message.to_string())).unwrap()).await.unwrap();
        (response.status(), Readings { body: response.into_body(), unread: String::new() })
    }

    /// The stream of readings of page [`PAGE`].
    async fn page(&self, at_most_every_ms: u64) -> Readings {
        let (status, readings) = self.asks_to_follow(&format!("?page={PAGE}"), at_most_every_ms).await;
        assert_eq!(status, StatusCode::OK);
        readings
    }

    /// Has the lamp toggle for page [`PAGE`]; at 0 no longer.
    async fn toggles(&self, every_ms: u64) -> (StatusCode, Value) {
        self.post("/page/stand_in", json!({ "page": PAGE, "target": LAMP, "every_ms": every_ms })).await
    }

    /// Page [`PAGE`] says that it is there: how the lamp's toggling fares.
    async fn is_there(&self) -> Value {
        let (status, levels) = self.post("/page/here", json!({ "page": PAGE })).await;
        assert_eq!(status, StatusCode::OK);
        levels[LAMP].clone()
    }

    /// A client of the machine beside the panel.
    async fn another_client(&self) -> MachineClient<tonic::transport::Channel> {
        MachineClient::connect(format!("http://{}", self.server)).await.unwrap()
    }

    /// What another client reads of a target.
    async fn read(&self, target: &str) -> Option<value::Is> {
        let targets = TargetNames { targets: vec![target.to_owned()] };
        let read = self.another_client().await.read(targets).await.unwrap().into_inner();
        read.readings[0].reading.as_ref()?.value.as_ref()?.is
    }

    /// The changes of the lamp from now on, to another client.
    async fn changes(&self) -> Streaming<Told> {
        let asked = FollowRequest { targets: vec![LAMP.to_owned()], at_most_every_ms: 0 };
        let mut changes = self.another_client().await.follow(asked).await.unwrap().into_inner();
        // Told once as it is; any telling after that is a change.
        changes.next().await.unwrap().unwrap();
        changes
    }

    /// Waits for more changes of the lamp than a toggle that was under way can make.
    async fn goes_on_toggling(&self) {
        let mut changes = self.changes().await;
        for _ in 0..4 {
            timeout(IN_TIME, changes.next()).await.expect("the level goes on toggling").unwrap().unwrap();
        }
    }

    /// Waits until the lamp does not change any longer.
    async fn no_longer_toggles(&self) {
        let mut changes = self.changes().await;
        let ended = async {
            while let Ok(change) = timeout(15 * TOGGLED_EVERY, changes.next()).await {
                change.expect("the follow goes on").unwrap();
            }
        };
        timeout(IN_TIME, ended).await.expect("the toggling ends");
    }

    /// Waits until page [`PAGE`] is told whether the last toggle of `target` was applied.
    async fn is_told(&self, target: &str, applied: bool) {
        let told = async {
            while self.post("/page/here", json!({ "page": PAGE })).await.1[target]["applied"] != applied {
                tokio::time::sleep(TOGGLED_EVERY).await;
            }
        };
        timeout(IN_TIME, told).await.expect("the page is told how its level fares");
    }

    async fn end(self) {
        let _ = self.stop.send(());
        self.serving.await.unwrap().unwrap();
        self.cycle.stop();
        self.cycle.join();
    }
}

/// A stream of readings as a page gets it: a line of JSON for each.
struct Readings {
    body: Body,
    unread: String,
}

impl Readings {
    async fn next(&mut self) -> Value {
        loop {
            if let Some(end) = self.unread.find('\n') {
                let line: String = self.unread.drain(..=end).collect();
                return serde_json::from_str(&line).unwrap();
            }
            let frame = timeout(IN_TIME, self.body.frame()).await.expect("a reading in time");
            let frame = frame.expect("the stream goes on").unwrap();
            if let Ok(data) = frame.into_data() {
                self.unread.push_str(std::str::from_utf8(&data).unwrap());
            }
        }
    }

    /// Reads on until `target` reads this level.
    async fn until(&mut self, target: &str, level: bool) -> Value {
        loop {
            let told = self.next().await;
            if told["target"] == target && told["reading"]["value"]["boolean"] == level {
                return told;
            }
        }
    }
}

fn target<'a>(description: &'a Value, name: &str) -> &'a Value {
    description["targets"].as_array().unwrap().iter().find(|target| target["name"] == name).expect("described")
}

#[tokio::test]
async fn the_machines_description_comes_as_the_interface_has_it() {
    let bench = Bench::new(PanelOptions::default());
    let description = bench.description().await;
    assert_eq!(description["machine"], MACHINE);
    assert_eq!(description["simulated"], true);
    assert_eq!(description["period_us"], PERIOD.as_micros().to_string());
    assert_eq!(description["ring_mismatches"], json!([]));
    let lamp = target(&description, LAMP);
    assert_eq!((&lamp["kind"], &lamp["writable"]), (&json!("KIND_BOOLEAN"), &json!(true)));
    assert_eq!(lamp["device"], OUTPUTS);
    assert!(target(&description, COUNT).get("device").is_none(), "of no device");
    bench.end().await;
}

#[tokio::test]
async fn a_64_bit_integer_reaches_the_machine_and_comes_back_with_all_its_digits() {
    let bench = Bench::new(PanelOptions::default());
    for integer in [i64::MIN, -40, 0, (1 << 53) + 1, i64::MAX] {
        let outcome = bench.outcome_of(COUNT, json!({ "integer": integer.to_string() })).await;
        assert!(outcome["period"].is_string() && outcome.get("rejection").is_none(), "{outcome}");
        assert_eq!(bench.read(COUNT).await, Some(value::Is::Integer(integer)));
        let read = bench.call("Read", json!({ "targets": [COUNT] })).await.1;
        assert_eq!(read["readings"][0]["reading"]["value"], json!({ "integer": integer.to_string() }));
    }
    bench.end().await;
}

#[tokio::test]
async fn what_the_machines_server_refuses_is_answered_with_its_status() {
    let bench = Bench::new(PanelOptions::default());
    let command = json!({ "commands": [{ "target": "Nowhere", "value": { "boolean": true } }] });
    let not_for_debugging = json!({ "device": OUTPUTS });
    for (call, message, code) in
        [("Command", command, "NotFound"), ("WriteObject", not_for_debugging, "PermissionDenied")]
    {
        let (status, answer) = bench.call(call, message).await;
        assert_eq!((status, &answer["code"]), (StatusCode::BAD_GATEWAY, &json!(code)), "{call}");
    }
    bench.end().await;
}

#[tokio::test]
async fn a_request_that_is_no_message_of_its_call_is_refused_and_changes_nothing() {
    let bench = Bench::new(PanelOptions::default());
    let no_messages = [
        json!({ "commands": [{ "target": LAMP, "value": { "boolean": "yes" } }] }),
        json!({ "commands": [{ "target": LAMP, "value": { "boolean": true }, "extra": 1 }] }),
        json!({ "commands": [{ "target": LAMP, "value": { "axis_command": { "fly": {} } } }] }),
        json!({ "commands": [{ "target": COUNT, "value": { "integer": "40.5" } }] }),
        json!({ "commands": [{ "target": COUNT, "value": { "integer": "9223372036854775808" } }] }),
        json!([]),
    ];
    for no_message in no_messages {
        let (status, answer) = bench.call("Command", no_message.clone()).await;
        assert_eq!((status, &answer["code"]), (StatusCode::BAD_REQUEST, &json!("InvalidArgument")), "{no_message}");
    }
    assert_eq!(bench.call("Fly", json!({})).await.0, StatusCode::NOT_FOUND);
    assert_eq!(bench.read(LAMP).await, Some(value::Is::Boolean(false)));
    assert_eq!(bench.read(COUNT).await, Some(value::Is::Integer(0)));
    bench.end().await;
}

/// A browser sends what a page of another program asks for without its leave, unless the request
/// says that it carries JSON.
#[tokio::test]
async fn a_command_that_does_not_say_it_is_json_is_refused_and_changes_nothing() {
    let bench = Bench::new(PanelOptions::default());
    let command = json!({ "commands": [{ "target": LAMP, "value": { "boolean": true } }] }).to_string();
    for content_type in [None, Some("text/plain")] {
        let mut request = Request::post("/api/Command");
        if let Some(content_type) = content_type {
            request = request.header(header::CONTENT_TYPE, content_type);
        }
        let (status, _) = bench.asked(request.body(Body::from(command.clone())).unwrap()).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{content_type:?}");
    }
    assert_eq!(bench.read(LAMP).await, Some(value::Is::Boolean(false)));
    bench.end().await;
}

#[tokio::test]
async fn a_request_larger_than_any_of_a_pages_is_refused() {
    let bench = Bench::new(PanelOptions::default());
    let (status, _) = bench.call("Read", json!({ "targets": ["x".repeat(4 << 20)] })).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    bench.end().await;
}

#[tokio::test]
async fn a_pages_stream_tells_each_target_and_then_its_changes() {
    let bench = Bench::new(PanelOptions::default());
    let mut readings = bench.page(20).await;
    let first = readings.until(LAMP, false).await;
    bench.outcome_of(LAMP, json!({ "boolean": true })).await;
    let changed = readings.until(LAMP, true).await;
    let period = |told: &Value| told["period"].as_str().unwrap().parse::<u64>().unwrap();
    assert!(period(&changed) > period(&first), "{first} then {changed}");
    bench.end().await;
}

#[tokio::test]
async fn a_stream_the_machines_server_ends_says_why_in_its_last_line() {
    let bench = Bench::new(PanelOptions::default());
    let mut readings = bench.page(20).await;
    readings.next().await;
    let Bench { stop, serving, cycle, .. } = bench;
    stop.send(()).unwrap();
    let last = async {
        loop {
            let told = readings.next().await;
            if let Some(error) = told.get("error") {
                return error["code"].clone();
            }
        }
    };
    assert_eq!(timeout(IN_TIME, last).await.expect("the stream ends"), "Unavailable");
    assert!(readings.body.frame().await.is_none());
    serving.await.unwrap().unwrap();
    cycle.stop();
    cycle.join();
}

/// Has the lamp toggle for a page that is never taken for gone: a test may take as long as it
/// takes.
async fn toggling() -> (Bench, Readings) {
    let bench = Bench::new(PanelOptions { there_within: Duration::MAX, ..PanelOptions::default() });
    let mut readings = bench.page(1).await;
    assert_eq!(bench.toggles(TOGGLED_EVERY.as_millis() as u64).await.0, StatusCode::OK);
    readings.until(LAMP, true).await;
    readings.until(LAMP, false).await;
    (bench, readings)
}

/// A page that was itself held up for longer than it may be silent, as on a busy PC, has its level
/// toggled anew and starts again.
#[tokio::test]
async fn a_level_goes_on_toggling_for_a_page_that_goes_on_saying_it_is_there() {
    let bench = Bench::new(PanelOptions { there_within: THERE_WITHIN, ..PanelOptions::default() });
    let _readings = bench.page(1).await;
    let mut there_since = None;
    let mut last_said = Instant::now();
    while there_since.is_none_or(|since: Instant| since.elapsed() < 3 * THERE_WITHIN) {
        let says_so_at = Instant::now();
        let toggling = bench.is_there().await;
        if there_since.is_none() || last_said.elapsed() > THERE_WITHIN {
            assert_eq!(bench.toggles(TOGGLED_EVERY.as_millis() as u64).await.0, StatusCode::OK);
            there_since = Some(says_so_at);
        } else {
            assert!(toggling.is_object() && toggling["silent_ms"].is_null(), "{toggling}");
        }
        last_said = says_so_at;
        tokio::time::sleep(THERE_WITHIN / 5).await;
    }
    bench.end().await;
}

/// A page has two streams for a moment while it changes to another rate.
#[tokio::test]
async fn a_level_toggles_until_the_last_stream_of_its_page_closes() {
    let (bench, readings) = toggling().await;
    let at_another_rate = bench.page(50).await;
    drop(readings);
    bench.goes_on_toggling().await;
    drop(at_another_rate);
    bench.no_longer_toggles().await;

    assert_eq!(bench.toggles(20).await.0, StatusCode::NOT_FOUND, "the page is no longer open");
    assert_eq!(bench.post("/page/here", json!({ "page": PAGE })).await.0, StatusCode::NOT_FOUND);
    bench.no_longer_toggles().await;
    bench.end().await;
}

/// The page's connection stays open, and what it is sent is still taken in: by its browser.
#[tokio::test]
async fn a_level_stops_toggling_for_a_page_that_hangs_and_the_page_is_told_once_it_goes_on() {
    let bench = Bench::new(PanelOptions { there_within: THERE_WITHIN, ..PanelOptions::default() });
    let mut readings = bench.page(1).await;
    assert_eq!(bench.toggles(TOGGLED_EVERY.as_millis() as u64).await.0, StatusCode::OK);
    let browser = tokio::spawn(async move {
        loop {
            readings.next().await;
        }
    });
    // The program looks at the page's silence with each toggle. Where a busy PC kept it from that
    // for the whole of a silence, the page hangs once more.
    let told = async {
        loop {
            tokio::time::sleep(2 * THERE_WITHIN).await;
            if let Some(silent_ms) = bench.is_there().await["silent_ms"].as_u64() {
                break silent_ms;
            }
        }
    };
    let silent_ms = timeout(20 * THERE_WITHIN, told).await.expect("told that the toggling ended");
    assert!(silent_ms >= THERE_WITHIN.as_millis() as u64, "{silent_ms} ms");
    assert!(!browser.is_finished(), "the page's stream is still open");
    assert_eq!(bench.is_there().await, Value::Null, "told once");
    bench.no_longer_toggles().await;
    browser.abort();
    bench.end().await;
}

#[tokio::test]
async fn a_page_stops_its_level() {
    let (bench, _readings) = toggling().await;
    assert_eq!(bench.toggles(0).await.0, StatusCode::OK);
    bench.no_longer_toggles().await;
    bench.end().await;
}

#[tokio::test]
async fn a_page_is_told_whether_its_toggles_are_applied() {
    let (bench, _readings) = toggling().await;
    bench.is_told(LAMP, true).await;
    // A level no client may write.
    let read_only = json!({ "page": PAGE, "target": EXCHANGE_FAILED, "every_ms": 20 });
    assert_eq!(bench.post("/page/stand_in", read_only).await.0, StatusCode::OK);
    bench.is_told(EXCHANGE_FAILED, false).await;
    bench.end().await;
}

#[tokio::test]
async fn a_browser_with_many_pages_open_gets_no_stream_for_another_until_one_closes() {
    let bench = Bench::new(PanelOptions::default());
    let page = async |number: usize, browser: u64| {
        bench.asks_to_follow(&format!("?page={number}&browser={browser}"), 20).await
    };
    let mut open = Vec::new();
    loop {
        // Fewer than the six connections a browser opens to one address.
        assert!(open.len() < 5, "{} streams for one browser", open.len());
        match page(open.len(), 1).await {
            (StatusCode::OK, readings) => open.push(readings),
            (status, _) => break assert_eq!(status, StatusCode::TOO_MANY_REQUESTS),
        }
    }
    assert_eq!(page(100, 2).await.0, StatusCode::OK, "another browser's");
    assert_eq!(page(0, 1).await.0, StatusCode::OK, "one that is open, at another rate");
    open.pop();
    assert_eq!(page(101, 1).await.0, StatusCode::OK, "a closed page makes room");
    bench.end().await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_program_ends_when_it_is_asked_to_while_a_page_is_open() {
    let bench = Bench::new(PanelOptions::default());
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
        let message = json!({ "targets": [LAMP] }).to_string();
        let request = format!(
            "POST /api/Follow?page={PAGE} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n{message}",
            message.len()
        );
        page.write_all(request.as_bytes()).unwrap();
        page.read_exact(&mut [0; 1]).unwrap();
        let asked = Command::new("kill").args(["-INT", &program.id().to_string()]).status().unwrap();
        assert!(asked.success());
        let until = Instant::now() + IN_TIME;
        while Instant::now() < until {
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
    let bench = Bench::new(named);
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
async fn the_page_is_told_the_rate_it_starts_at_and_where_the_machine_is() {
    let options = PanelOptions { at_most_every: Duration::from_millis(35), ..PanelOptions::default() };
    let starts_at = options.at_most_every;
    let bench = Bench::new(options);
    let (_, about) = bench.asked(Request::get("/panel.json").body(Body::empty()).unwrap()).await;
    let about: Value = serde_json::from_slice(&about).unwrap();
    assert_eq!(about["at_most_every_ms"], starts_at.as_millis() as u64);
    assert_eq!(about["server"], bench.server.to_string());
    assert_eq!(about["schematic"], false);
    bench.end().await;
}

#[tokio::test]
async fn while_the_machines_server_does_not_answer_the_page_is_told_so() {
    // A port nothing listens on: it was free a moment ago.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let panel = panel(Machine::at(&free.to_string()).unwrap(), PanelOptions::default());
    for call in ["Describe", "Follow"] {
        let request = Request::post(format!("/api/{call}")).header(header::CONTENT_TYPE, "application/json");
        let response = panel.clone().oneshot(request.body(Body::from("{}")).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY, "{call}");
        let answer: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(answer["code"], "Unavailable", "{call}");
    }
}

/// The files the page is made of, as the panel serves them.
const PAGE_FILES: [&str; 6] = ["/", "/panel.css", "/panel.js", "/messages.mjs", "/numbers.mjs", "/schematic.css"];

#[tokio::test]
async fn the_page_is_served_with_a_policy_that_runs_only_its_own_script() {
    let bench = Bench::new(PanelOptions::default());
    let response = bench.panel.clone().oneshot(Request::get("/").body(Body::empty()).unwrap()).await.unwrap();
    let policy = response.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().to_owned();
    let script = policy.split(';').map(str::trim).find(|rule| rule.starts_with("script-src")).unwrap();
    assert_eq!(script, "script-src 'self'");
    bench.end().await;
}

#[tokio::test]
async fn the_pages_files_name_no_other_computer_to_fetch_from() {
    let bench = Bench::new(PanelOptions::default());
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

#[tokio::test]
async fn a_drawing_the_program_was_given_is_served_as_it_is() {
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><circle data-target="{LAMP}" r="4"/></svg>"#);
    let bench = Bench::new(PanelOptions { schematic: Some(Schematic::read(&svg).unwrap()), ..Default::default() });
    let (status, body) = bench.asked(Request::get("/schematic.svg").body(Body::empty()).unwrap()).await;
    assert_eq!((status, String::from_utf8(body).unwrap()), (StatusCode::OK, svg));
    bench.end().await;

    let without = Bench::new(PanelOptions::default());
    let (status, _) = without.asked(Request::get("/schematic.svg").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    without.end().await;
}
