//! A server whose front end ends on a mistake in the machine's code. In a test program of its
//! own: other tests ask the whole process to end.
#![cfg(feature = "simulated-ring")]

mod common;

use common::{families, machine, on_simulated_devices_at, serves};
use ethercat_frontend::targets::FrontTarget;
use ethercat_grpc::proto;
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_port::{Description, Origin, Reading, Reason, TargetId, TargetInfo, TargetKind, Value};
use ethercat_server::{ExtraServices, RunError, SimulatedRing, run};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

/// A number of the front end whose code has a mistake that ends the thread that reads it. The
/// log reads no numbers, so the test's client is the first who asks for it.
struct Broken;

impl FrontTarget for Broken {
    fn info(&self, _: &Description) -> TargetInfo {
        TargetInfo {
            name: "Broken".into(),
            kind: TargetKind::Number,
            writable: false,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: Vec::new(),
            unit: None,
            fault_codes: &[],
            part_of: None,
        }
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, _: &[Reading]) -> Reading {
        panic!("a mistake in an abstraction");
    }
}

#[test]
fn a_server_whose_front_end_ended_on_a_mistake_ends_with_an_error() {
    let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let (ended, end) = mpsc::channel();
    std::thread::spawn(move || {
        let file = machine();
        let arguments = on_simulated_devices_at(&address.to_string());
        let families = families();
        let config = file.config(&families);
        let simulated = SimulatedRing::of_the_file(&families);
        let result = run(config, &file, &arguments, vec![Box::new(Broken)], |_| ExtraServices::default(), simulated);
        let _ = ended.send(matches!(result, Err(RunError::EndedUnasked)));
    });
    assert!(serves(address, Duration::from_secs(20)));
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let mut client = MachineClient::connect(format!("http://{address}")).await.unwrap();
        let follow = proto::FollowRequest { targets: vec!["Broken".into()], at_most_every_ms: 0 };
        let mut told = client.follow(follow).await.unwrap().into_inner();
        assert!(matches!(told.message().await, Err(_) | Ok(None)));
    });
    assert_eq!(end.recv_timeout(Duration::from_secs(20)), Ok(true));
}
