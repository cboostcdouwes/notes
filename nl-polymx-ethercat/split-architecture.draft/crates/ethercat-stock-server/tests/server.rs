//! The server as a process, on machine files.

use ethercat_grpc::proto::DescribeRequest;
use ethercat_grpc::proto::machine_client::MachineClient;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

const SERVER: &str = env!("CARGO_BIN_EXE_ethercat-stock-server");
const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/example.toml");
const COMPLETE_EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/complete-example.toml");
const COMPLETE_EXAMPLES_DRAWING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/complete-example.svg");

/// Ends the server with the test.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The signals and function blocks the server tells a client of, on simulated devices.
async fn described(file: &Path) -> (Vec<String>, Vec<String>) {
    let mut server = Command::new(SERVER)
        .arg(file)
        .args(["--sim", "--address", "127.0.0.1:0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut printed = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut printed).unwrap();
    let _running = Running(server);
    let address = printed.trim().rsplit(' ').next().expect("the server printed its address").to_owned();
    let mut client = MachineClient::connect(format!("http://{address}")).await.unwrap();
    let description = client.describe(DescribeRequest {}).await.unwrap().into_inner();
    (description.targets.into_iter().map(|target| target.name).collect(), description.function_blocks)
}

/// The names in a file's table of signals or function blocks.
fn names(file: &Path, table: &str) -> Vec<String> {
    let file: toml::Table = std::fs::read_to_string(file).unwrap().parse().unwrap();
    let named = file.get(table).and_then(toml::Value::as_table);
    named.map(|named| named.keys().cloned().collect()).unwrap_or_default()
}

#[tokio::test]
async fn a_machine_file_alone_makes_a_server_with_its_signals_and_function_blocks() {
    for file in [EXAMPLE, COMPLETE_EXAMPLE].map(Path::new) {
        let (targets, function_blocks) = described(file).await;
        for target in names(file, "signal") {
            assert!(targets.contains(&target), "{target}");
        }
        for block in names(file, "function") {
            assert!(function_blocks.contains(&block), "{block}");
        }
    }
}

#[tokio::test]
async fn the_complete_examples_drawing_names_only_targets_its_machine_has() {
    let (targets, _) = described(Path::new(COMPLETE_EXAMPLE)).await;
    let drawing = ethercat_debug_panel::Schematic::of_file(Path::new(COMPLETE_EXAMPLES_DRAWING)).unwrap();
    assert!(!drawing.targets().is_empty());
    for name in drawing.targets() {
        assert!(targets.contains(name), "{name}");
    }
}
