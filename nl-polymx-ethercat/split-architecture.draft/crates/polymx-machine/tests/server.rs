//! The machine's server as a process: its check of a machine file, and a run on the simulated
//! ring that a gRPC client reaches.

use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{DescribeRequest, FollowRequest};
use ethercat_port::bus_target::EXCHANGE_FAILED;
use polymx_machine::interface_of_0_0_5::api_version;
use polymx_machine::interface_of_0_0_5::proto::bus::bus_client::BusClient;
use polymx_machine::interface_of_0_0_5::proto::bus::HelloRequest;
use polymx_machine::{LIGHT_LIFT, MACHINE_FILE_OF_THE_FIRST_STEP, PERIOD_US, translate};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use tonic::transport::{Channel, Endpoint};

const SERVER: &str = env!("CARGO_BIN_EXE_polymx-server");
const CONFIG: &str = polymx_machine::CONFIG_OF_0_0_5;

/// The machine's file, translated from the copy of the 0.0.5 server's files.
fn machine_file() -> String {
    let read = |name: &str| std::fs::read_to_string(format!("{CONFIG}/{name}")).unwrap();
    let translated = translate(&read("machine.toml"), &read("axis.toml"), &read("light-lift.toml"), PERIOD_US);
    translated.unwrap().machine
}

/// Writes a machine file where the server can read it; `test` keeps the tests' files apart.
fn written(test: &str, text: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}.toml"));
    std::fs::write(&path, text).unwrap();
    path
}

fn checked(test: &str, text: &str) -> ExitStatus {
    let file = written(test, text);
    Command::new(SERVER).arg(file).arg("--check").stderr(Stdio::null()).status().unwrap()
}

#[test]
fn a_check_of_the_machines_file_ends_with_success_without_a_ring() {
    assert!(checked("checked", &machine_file()).success());
}

#[test]
fn the_machine_file_of_the_first_step_is_one_the_server_accepts() {
    let status = Command::new(SERVER).args([MACHINE_FILE_OF_THE_FIRST_STEP, "--check"]).status().unwrap();
    assert!(status.success());
}

#[test]
fn a_check_of_a_file_whose_function_block_names_a_signal_the_machine_lacks_ends_with_a_failure() {
    let file: toml::Table = machine_file().parse().unwrap();
    let blocks = file["function"].as_table().unwrap();
    let interlock = blocks.values().find(|block| block.get("members").is_some()).expect("an interlock");
    let member = interlock["members"][0].as_str().unwrap();
    let misnamed = machine_file().replace(&format!("\"{member}\""), "\"NoSuchSignal\"");
    assert_ne!(misnamed, machine_file());
    assert!(!checked("misnamed", &misnamed).success());
}

#[test]
fn the_translate_program_writes_a_file_the_server_accepts() {
    let translate = env!("CARGO_BIN_EXE_polymx-translate");
    let translated = Command::new(translate).arg(CONFIG).stderr(Stdio::null()).output().unwrap();
    assert!(translated.status.success());
    let text = String::from_utf8(translated.stdout).unwrap();
    assert!(checked("from_the_translate_program", &text).success());
}

#[test]
fn the_translate_program_without_its_directory_ends_with_a_failure() {
    let translate = env!("CARGO_BIN_EXE_polymx-translate");
    assert!(!Command::new(translate).stderr(Stdio::null()).status().unwrap().success());
}

#[test]
fn a_file_that_cannot_be_read_ends_with_a_failure() {
    assert!(!checked("unreadable", "machine = ").success());
}

#[test]
fn a_log_filter_that_cannot_be_read_ends_with_a_failure() {
    let file = written("log_filter", &machine_file());
    let filtered = |lines: &str| {
        let mut check = Command::new(SERVER);
        check.arg(&file).arg("--check").env("RUST_LOG", lines).stderr(Stdio::null());
        check.status().unwrap().success()
    };
    assert!(filtered("warn"));
    assert!(!filtered("[device"));
}

#[test]
fn the_log_can_be_narrowed_to_the_lines_of_one_device() {
    let file: toml::Table = machine_file().parse().unwrap();
    let devices = file["device"].as_array().unwrap();
    // The safety controller lists its mapping at every start, and the sled's drive writes lines too.
    let safety = devices.iter().find(|device| device["model"].as_str() == Some("EK1960-0000")).unwrap();
    let position = &safety["position"];
    let mut server = Command::new(SERVER)
        .arg(written("one_device", &machine_file()))
        .args(["--sim", "--address", "127.0.0.1:0"])
        .env("RUST_LOG", format!("off,[device{{position={position}}}]=info"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The server prints its address once the ring is up.
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut String::new()).unwrap();
    server.kill().unwrap();
    let written = server.wait_with_output().unwrap().stderr;
    let written = String::from_utf8(written).unwrap();
    assert!(!written.is_empty());
    let of_the_device = format!("position={position} ");
    assert!(written.lines().all(|line| line.contains(&of_the_device)), "{written}");
}

/// The server on the simulated ring, and a client of it.
struct Served {
    server: Child,
    client: MachineClient<Channel>,
    /// A client of 0.0.5's interface, on the same connection.
    client_of_0_0_5: BusClient<Channel>,
}

async fn served(test: &str) -> Served {
    let file = written(test, &machine_file());
    // Port 0: any free port, which the server prints.
    let mut server = Command::new(SERVER)
        .arg(file)
        .args(["--sim", "--address", "127.0.0.1:0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut printed = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut printed).unwrap();
    let address = printed.trim().rsplit(' ').next().expect("the server printed its address");
    let endpoint = Endpoint::from_shared(format!("http://{address}")).unwrap();
    let connection = endpoint.connect().await.expect("the server listens");
    let client = MachineClient::new(connection.clone());
    Served { server, client, client_of_0_0_5: BusClient::new(connection) }
}

impl Served {
    /// Asks the server to end, as its supervisor does, and waits for it.
    fn ended(mut self) -> (ExitStatus, Duration) {
        let asked_at = Instant::now();
        let asked = Command::new("kill").args(["-TERM", &self.server.id().to_string()]).status().unwrap();
        assert!(asked.success());
        (self.server.wait().unwrap(), asked_at.elapsed())
    }
}

// The server ends while the client is still connected: the client's side of the connection has
// to run on another thread than the one that waits for the server.

#[tokio::test(flavor = "multi_thread")]
async fn on_the_simulated_ring_the_server_answers_a_client_and_ends_with_success_when_asked_to() {
    let mut served = served("served").await;
    let description = served.client.describe(DescribeRequest {}).await.unwrap().into_inner();
    let stated: toml::Table = machine_file().parse().unwrap();
    assert_eq!(Some(description.machine.as_str()), stated["machine"].as_str());
    assert!(description.ring_mismatches.is_empty());
    assert!(served.ended().0.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn every_target_the_server_describes_is_shown_in_a_group() {
    let mut served = served("grouped").await;
    let description = served.client.describe(DescribeRequest {}).await.unwrap().into_inner();
    let without: Vec<&str> = (description.targets.iter())
        .filter(|target| target.display_group.is_none())
        .map(|target| target.name.as_str())
        .collect();
    assert!(without.is_empty(), "{without:?}");
    assert!(served.ended().0.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_document_written_without_a_ring_names_every_target_and_function_block_a_client_is_told_of() {
    let mut served = served("described").await;
    let description = served.client.describe(DescribeRequest {}).await.unwrap().into_inner();
    assert!(served.ended().0.success());

    let file = written("to_describe", &machine_file());
    let described = Command::new(SERVER).arg(file).arg("--describe").stderr(Stdio::null()).output().unwrap();
    assert!(described.status.success());
    let document = String::from_utf8(described.stdout).unwrap();
    // The machine's abstraction and its function blocks are among them.
    assert!(description.targets.iter().any(|target| target.name == LIGHT_LIFT));
    assert!(!description.function_blocks.is_empty());
    for name in description.targets.iter().map(|target| &target.name).chain(&description.function_blocks) {
        assert!(document.contains(&format!("`{name}`")), "{name}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_follows_a_target_does_not_keep_the_server_from_ending() {
    let mut served = served("followed").await;
    let follow = FollowRequest { targets: vec![EXCHANGE_FAILED.to_owned()], at_most_every_ms: 0 };
    let mut told = served.client.follow(follow).await.unwrap().into_inner();
    told.message().await.unwrap().expect("the present reading");
    let (status, took) = served.ended();
    assert!(status.success());
    // The stream is ended by the server; nothing waits for the client to leave.
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert!(told.message().await.is_err(), "the server ended the stream");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_of_0_0_5_and_one_of_the_new_interface_are_told_of_the_same_run_of_the_same_machine() {
    let mut served = served("both_interfaces").await;
    let description = served.client.describe(DescribeRequest {}).await.unwrap().into_inner();
    let request = HelloRequest { api_semver: api_version().to_owned(), ..HelloRequest::default() };
    let hello = served.client_of_0_0_5.hello(request).await.unwrap().into_inner();
    assert!(hello.compatible);
    assert_eq!(hello.machine, description.machine);
    assert_eq!(hello.boot_id, description.boot_id.to_string());
    assert!(served.ended().0.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_of_another_version_than_0_0_5_is_told_it_is_incompatible_and_with_what() {
    let mut served = served("another_version").await;
    let request = HelloRequest { api_semver: "0.0.4".to_owned(), ..HelloRequest::default() };
    let hello = served.client_of_0_0_5.hello(request).await.unwrap().into_inner();
    assert!(!hello.compatible);
    assert_eq!(hello.api_semver, api_version());
    assert!(served.ended().0.success());
}

#[test]
fn a_server_that_is_given_neither_a_ring_nor_a_check_does_not_start() {
    let file = written("no_ring", &machine_file());
    let status = Command::new(SERVER).arg(file).stderr(Stdio::null()).status().unwrap();
    assert!(!status.success());
}
