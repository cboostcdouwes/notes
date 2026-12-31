//! `--sim` in a server built with the feature `simulated-ring`.
#![cfg(feature = "simulated-ring")]

mod common;

use common::{DECLARED, families, machine, on_simulated_devices, on_simulated_devices_at, serves};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_realtime::{Identity, SimDevice};
use ethercat_server::{Arguments, ExtraServices, RunError, SimulatedRing, run};
use flate2::read::GzDecoder;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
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
        let supplied: Vec<Box<dyn SimDevice>> =
            vec![Box::new(SimTerminal::new("EK1100")), Box::new(SimTerminal::new(another))];
        let simulated = SimulatedRing::of_the_machine(supplied);
        let config = file.config(&families());
        let result = run(config, &file, &on_simulated_devices(), Vec::new(), |_| ExtraServices::default(), simulated);
        let _ = ended.send(matches!(result, Err(RunError::RingMismatch(_))));
    });
    assert_eq!(end.recv_timeout(Duration::from_secs(20)), Ok(true));
}

/// A simulated device that counts its exchanges with the ring.
struct Counted {
    device: SimTerminal,
    exchanges: Arc<AtomicU64>,
}

impl SimDevice for Counted {
    fn identity(&self) -> Identity {
        self.device.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.device.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.device.sdo_read(index, sub)
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        self.exchanges.fetch_add(1, Ordering::Relaxed);
        self.device.exchange(outputs, inputs, period);
    }
}

#[cfg(unix)]
#[test]
fn a_server_asked_to_end_stops_its_cycle_and_ends_without_an_error_and_with_its_recording_written() {
    let exchanges = Arc::new(AtomicU64::new(0));
    let recordings = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("recordings");
    let _ = std::fs::remove_dir_all(&recordings);
    std::fs::create_dir(&recordings).unwrap();
    let record_in = Some(recordings.clone());
    // An address that is free now.
    let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let (ended, end) = mpsc::channel();
    let counted = exchanges.clone();
    std::thread::spawn(move || {
        let file = machine();
        let supplied: Vec<Box<dyn SimDevice>> = vec![
            Box::new(SimTerminal::new("EK1100")),
            Box::new(Counted { device: SimTerminal::new(DECLARED), exchanges: counted }),
        ];
        let config = file.config(&families());
        let arguments = Arguments { record_in, ..on_simulated_devices_at(&address.to_string()) };
        let result = run(
            config,
            &file,
            &arguments,
            Vec::new(),
            |_| ExtraServices::default(),
            SimulatedRing::of_the_machine(supplied),
        );
        let _ = ended.send(result.is_ok());
    });
    assert!(serves(address, Duration::from_secs(20)));

    let this_process = std::process::id().to_string();
    assert!(std::process::Command::new("kill").args(["-TERM", &this_process]).status().unwrap().success());
    assert_eq!(end.recv_timeout(Duration::from_secs(20)), Ok(true));
    let at_the_end = exchanges.load(Ordering::Relaxed);
    assert!(at_the_end > 0);
    let recording = std::fs::read_dir(&recordings).unwrap().next().unwrap().unwrap().path();
    let recording = std::io::read_to_string(GzDecoder::new(std::fs::File::open(recording).unwrap())).unwrap();
    assert!(recording.lines().any(|line| line.contains(" 1 inputs ")), "{recording}");
    // Many periods later no exchange was added: the cycle is gone.
    std::thread::sleep(100 * machine().period);
    assert_eq!(exchanges.load(Ordering::Relaxed), at_the_end);
}
