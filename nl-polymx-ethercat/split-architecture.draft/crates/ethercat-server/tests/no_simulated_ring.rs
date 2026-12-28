//! `--sim` in a server built without the feature `simulated-ring`.
#![cfg(not(feature = "simulated-ring"))]

mod common;

use common::{families, machine, on_simulated_devices};
use ethercat_server::{RunError, SimulatedRing, run};

#[test]
fn a_server_built_without_simulated_devices_refuses_to_run_on_them() {
    let (file, families) = (machine(), families());
    let config = file.config(&families);
    let simulated = SimulatedRing::of_the_file(&families);
    let result = run(config, &file, &on_simulated_devices(), Vec::new(), simulated);
    assert!(matches!(result, Err(RunError::NoSimulatedRing)));
}
