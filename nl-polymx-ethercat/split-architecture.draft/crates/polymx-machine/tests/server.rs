//! The machine's server as a process: its check of a machine file, and a run on the simulated
//! ring that a gRPC client reaches.

use ethercat_grpc::proto::DescribeRequest;
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_testkit::server_program::ServerProgram;
use polymx_interface_0_0_5::api_version;
use polymx_interface_0_0_5::proto::bus::HelloRequest;
use polymx_interface_0_0_5::proto::bus::bus_client::BusClient;
use polymx_machine::{LIGHT_LIFT, MACHINE_FILE, MACHINE_FILE_OF_THE_FIRST_STEP};
use rstest::rstest;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use tonic::transport::{Channel, Endpoint};

const SERVER: &str = env!("CARGO_BIN_EXE_polymx-server");

/// The machine's file.
fn machine_file() -> String {
    std::fs::read_to_string(MACHINE_FILE).unwrap()
}

/// Writes a machine file where the server can read it; `test` keeps the tests' files apart.
fn written(test: &str, text: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}.toml"));
    std::fs::write(&path, text).unwrap();
    path
}

/// The machine's file with an interlock of a signal the machine lacks.
fn with_a_misnamed_member() -> String {
    let file: toml::Table = machine_file().parse().unwrap();
    let blocks = file["function"].as_table().unwrap();
    let interlock = blocks.values().find(|block| block.get("members").is_some()).expect("an interlock");
    let member = interlock["members"][0].as_str().unwrap();
    let misnamed = machine_file().replace(&format!("\"{member}\""), "\"NoSuchSignal\"");
    assert_ne!(misnamed, machine_file());
    misnamed
}

/// `log` is the filter of the log's lines.
#[rstest]
#[case::a_check_of_the_machines_file("checked", machine_file(), &["--check"], "warn", true)]
#[case::a_check_of_the_file_of_the_first_step(
    "first_step", std::fs::read_to_string(MACHINE_FILE_OF_THE_FIRST_STEP).unwrap(), &["--check"], "warn", true)]
#[case::a_check_of_a_block_of_a_signal_the_machine_lacks(
    "misnamed", with_a_misnamed_member(), &["--check"], "warn", false)]
#[case::a_check_of_a_file_that_cannot_be_read("unreadable", "machine = ".to_owned(), &["--check"], "warn", false)]
#[case::a_log_filter_that_cannot_be_read("log_filter", machine_file(), &["--check"], "[device", false)]
#[case::neither_a_ring_nor_a_check("no_ring", machine_file(), &[], "warn", false)]
fn without_a_ring_the_server_ends_with_success_only_where_it_checked_a_machine_that_can_run(
    #[case] test: &str,
    #[case] file: String,
    #[case] arguments: &[&str],
    #[case] log: &str,
    #[case] succeeds: bool,
) {
    let mut server = Command::new(SERVER);
    server.arg(written(test, &file)).args(arguments).env("RUST_LOG", log).stderr(Stdio::null());
    assert_eq!(server.status().unwrap().success(), succeeds);
}

#[test]
fn the_log_can_be_narrowed_to_the_lines_of_one_device() {
    let file: toml::Table = machine_file().parse().unwrap();
    let devices = file["device"].as_array().unwrap();
    // The safety controller lists its mapping at every start, and the sled's drive writes lines too.
    let safety = devices.iter().find(|device| device["model"].as_str() == Some("EK1960-0000")).unwrap();
    let position = &safety["position"];
    let of_the_device_alone = format!("off,[device{{position={position}}}]=info");
    let written = ServerProgram::logging(SERVER, MACHINE_FILE, &of_the_device_alone).logged();
    assert!(!written.is_empty());
    let of_the_device = format!("position={position} ");
    assert!(written.lines().all(|line| line.contains(&of_the_device)), "{written}");
}

/// The server on the simulated ring, and a client's connection to it.
async fn served() -> (ServerProgram, Channel) {
    let server = ServerProgram::on_a_simulated_ring(SERVER, MACHINE_FILE);
    let endpoint = Endpoint::from_shared(format!("http://{}", server.address)).unwrap();
    let connection = endpoint.connect().await.expect("the server listens");
    (server, connection)
}

// The server ends while the client is still connected: the client's side of the connection has
// to run on another thread than the one that waits for the server.

#[tokio::test(flavor = "multi_thread")]
async fn on_the_simulated_ring_the_server_answers_both_interfaces_and_ends_with_success_when_asked_to() {
    let (server, connection) = served().await;
    let description = MachineClient::new(connection.clone()).describe(DescribeRequest {}).await.unwrap().into_inner();
    let stated: toml::Table = machine_file().parse().unwrap();
    assert_eq!(Some(description.machine.as_str()), stated["machine"].as_str());
    assert!(description.ring_mismatches.is_empty());
    let request = HelloRequest { api_semver: api_version().to_owned(), ..HelloRequest::default() };
    let hello = BusClient::new(connection.clone()).hello(request).await.unwrap().into_inner();
    assert_eq!((hello.machine, hello.boot_id), (description.machine, description.boot_id.to_string()));
    assert!(server.ended().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn every_target_a_client_is_told_of_is_in_a_group_and_in_the_document_written_without_a_ring() {
    let (server, connection) = served().await;
    let description = MachineClient::new(connection.clone()).describe(DescribeRequest {}).await.unwrap().into_inner();
    assert!(server.ended().success());

    let described = Command::new(SERVER).args([MACHINE_FILE, "--describe"]).stderr(Stdio::null()).output().unwrap();
    assert!(described.status.success());
    let document = String::from_utf8(described.stdout).unwrap();
    // The machine's abstraction and its function blocks are among them.
    assert!(description.targets.iter().any(|target| target.name == LIGHT_LIFT));
    assert!(!description.function_blocks.is_empty());
    let mut in_no_group = description.targets.iter().filter(|target| target.display_group.is_none());
    assert_eq!(in_no_group.next().map(|target| &target.name), None);
    for name in description.targets.iter().map(|target| &target.name).chain(&description.function_blocks) {
        assert!(document.contains(&format!("`{name}`")), "{name}");
    }
}
