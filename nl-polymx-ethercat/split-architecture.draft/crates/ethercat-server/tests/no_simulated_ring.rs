//! `--sim` in a server built without the feature `simulated-ring`.
#![cfg(not(feature = "simulated-ring"))]

mod common;

use common::{families, machine, on_simulated_devices, on_simulated_devices_at};
use ethercat_server::{ExtraServices, RunError, SimulatedRing, run};

#[test]
fn a_server_built_without_simulated_devices_refuses_to_run_on_them() {
    let (file, families) = (machine(), families());
    let config = file.config(&families);
    let simulated = SimulatedRing::of_the_file(&families);
    let result = run(config, &file, &on_simulated_devices(), Vec::new(), |_| ExtraServices::default(), simulated);
    assert!(matches!(result, Err(RunError::NoSimulatedRing)));
}

#[test]
fn what_the_build_lacks_is_the_reason_given_also_where_the_address_is_taken() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let arguments = on_simulated_devices_at(&taken.local_addr().unwrap().to_string());
    let (file, families) = (machine(), families());
    let config = file.config(&families);
    let result =
        run(config, &file, &arguments, Vec::new(), |_| ExtraServices::default(), SimulatedRing::of_the_file(&families));
    assert!(matches!(result, Err(RunError::NoSimulatedRing)), "{result:?}");
}
