//! The server as a process, on machine files.

use ethercat_grpc::proto::DescribeRequest;
use ethercat_grpc::proto::machine_client::MachineClient;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const SERVER: &str = env!("CARGO_BIN_EXE_ethercat-stock-server");
const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/example.toml");
/// A machine with a device of every family.
const POLYMX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../polymx-machine/first-step/machine.toml");

/// PolyMX's file, with its abstraction or without.
fn polymx(test: &str, with_its_abstraction: bool) -> PathBuf {
    let mut file: toml::Table = std::fs::read_to_string(POLYMX).unwrap().parse().unwrap();
    assert!(file.contains_key("abstraction"));
    if !with_its_abstraction {
        file.remove("abstraction");
    }
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}.toml"));
    std::fs::write(&path, file.to_string()).unwrap();
    path
}

fn accepted(file: &Path) -> bool {
    Command::new(SERVER).arg(file).arg("--check").stderr(Stdio::null()).status().unwrap().success()
}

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
    file[table].as_table().unwrap().keys().cloned().collect()
}

#[tokio::test]
async fn a_machine_file_alone_makes_a_server_with_its_signals_and_function_blocks() {
    for file in [PathBuf::from(EXAMPLE), polymx("every_family", false)] {
        let (targets, function_blocks) = described(&file).await;
        for signal in names(&file, "signal") {
            assert!(targets.contains(&signal), "{signal}");
        }
        for block in names(&file, "function") {
            assert!(function_blocks.contains(&block), "{block}");
        }
    }
}

#[test]
fn a_file_with_an_abstraction_is_refused() {
    assert!(accepted(&polymx("no_abstraction", false)));
    assert!(!accepted(&polymx("an_abstraction", true)));
}
