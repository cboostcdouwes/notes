//! Serving while the process cannot take a connection. In a test program of its own: it uses up
//! the open files of the whole process.
#![cfg(target_os = "linux")]

use ethercat_devices_beckhoff::{NoConfig, SimTerminal, Terminals};
use ethercat_frontend::{ClientLimits, start};
use ethercat_grpc::proto;
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::{ExtraServices, ServiceOptions, serve};
use ethercat_realtime::{Config, RealtimeConfig, SimBus};
use ethercat_testkit::ring;
use std::fs::File;
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::Duration;

const PERIOD: Duration = Duration::from_millis(5);
/// Far more than the server waits before it takes connections again, and far below a hang.
const SOON: Duration = Duration::from_secs(10);

/// Lets this process have no more than `files` files open.
fn allow_open_files(files: u32) {
    let process = std::process::id().to_string();
    let lowered = Command::new("prlimit").args(["--pid", &process, &format!("--nofile={files}:")]).status();
    assert!(lowered.expect("prlimit runs").success());
}

#[tokio::test]
async fn a_connection_that_cannot_be_taken_does_not_end_the_serving() {
    let mut config = Config::new("served", PERIOD);
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let (bus, _sim) = SimBus::with_ring(ring![SimTerminal::new("EK1100")], PERIOD);
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(serve(
        clients,
        ServiceOptions::default(),
        ExtraServices::default(),
        listener,
        std::future::pending(),
    ));

    allow_open_files(128);
    let mut open: Vec<File> = std::iter::from_fn(|| File::open("/dev/null").ok()).collect();
    // Room for the client's end of the connection, and for no other file.
    open.pop();
    let _waiting = TcpStream::connect(address).unwrap();
    assert!(File::open("/dev/null").is_err(), "the server could take the connection");
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(open);

    assert!(!serving.is_finished(), "{:?}", serving.await);
    let asked = async {
        let mut client = MachineClient::connect(format!("http://{address}")).await.unwrap();
        client.describe(proto::DescribeRequest {}).await.unwrap()
    };
    tokio::time::timeout(SOON, asked).await.expect("the server answers");
    cycle.stop();
    cycle.join();
}
