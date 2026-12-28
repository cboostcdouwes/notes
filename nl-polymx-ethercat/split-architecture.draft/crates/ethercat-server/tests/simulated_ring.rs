//! `--sim` in a server built with the feature `simulated-ring`.
#![cfg(feature = "simulated-ring")]

mod common;

use common::{DECLARED, families, machine, on_simulated_devices};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_realtime::SimDevice;
use ethercat_server::{RunError, SimulatedRing, run};
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn the_simulated_devices_a_machine_supplies_are_the_ones_the_server_runs_on() {
    // Another terminal than the file declares: a server that runs on it ends on the mismatch,
    // one that runs on the file's own simulated devices serves until it is asked to end.
    let another = "EL2008";
    assert_ne!(another, DECLARED);
    let (ended, end) = mpsc::channel();
    std::thread::spawn(move || {
        let file = machine();
        let supplied: Vec<Box<dyn SimDevice>> = vec![
            Box::new(SimTerminal::new("EK1100")),
            Box::new(SimTerminal::new(another)),
        ];
        let simulated = SimulatedRing::of_the_machine(supplied);
        let config = file.config(&families());
        let result = run(config, &file, &on_simulated_devices(), Vec::new(), simulated);
        let _ = ended.send(matches!(result, Err(RunError::RingMismatch(_))));
    });
    assert_eq!(end.recv_timeout(Duration::from_secs(20)), Ok(true));
}
