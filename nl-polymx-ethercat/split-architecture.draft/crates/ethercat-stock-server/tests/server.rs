//! The server as a process, on machine files.

use ethercat_grpc::proto::DescribeRequest;
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_testkit::server_program::ServerProgram;
use std::path::Path;

const SERVER: &str = env!("CARGO_BIN_EXE_ethercat-stock-server");
const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/example.toml");
const COMPLETE_EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/complete-example.toml");
const COMPLETE_EXAMPLES_DRAWING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/complete-example.svg");

/// The signals and function blocks the server tells a client of, on simulated devices.
async fn described(file: &str) -> (Vec<String>, Vec<String>) {
    let server = ServerProgram::on_a_simulated_ring(SERVER, file);
    let mut client = MachineClient::connect(format!("http://{}", server.address)).await.unwrap();
    let description = client.describe(DescribeRequest {}).await.unwrap().into_inner();
    (description.targets.into_iter().map(|target| target.name).collect(), description.function_blocks)
}

/// The names in a file's table of signals or function blocks.
fn names(file: &str, table: &str) -> Vec<String> {
    let file: toml::Table = std::fs::read_to_string(file).unwrap().parse().unwrap();
    let named = file.get(table).and_then(toml::Value::as_table);
    named.map(|named| named.keys().cloned().collect()).unwrap_or_default()
}

#[tokio::test]
async fn a_machine_file_alone_makes_a_server_with_its_signals_and_function_blocks() {
    for file in [EXAMPLE, COMPLETE_EXAMPLE] {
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
    let (targets, _) = described(COMPLETE_EXAMPLE).await;
    let drawing = ethercat_debug_panel::Schematic::of_file(Path::new(COMPLETE_EXAMPLES_DRAWING)).unwrap();
    assert!(!drawing.targets().is_empty());
    for name in drawing.targets() {
        assert!(targets.contains(name), "{name}");
    }
}
