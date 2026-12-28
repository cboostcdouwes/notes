//! `--sim` in a server built with the feature `simulated-ring`.
#![cfg(feature = "simulated-ring")]

mod common;

use common::{DECLARED, families, machine, on_simulated_devices, on_simulated_devices_at};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_realtime::{Identity, SimDevice};
use ethercat_server::{RunError, SimulatedRing, run};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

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

/// Whether a server answers a connection on `address` within `within`. A server speaks on a
/// connection only once it serves, which is after it listens for the signals that end it.
fn serves(address: SocketAddr, within: Duration) -> bool {
    let until = Instant::now() + within;
    while Instant::now() < until {
        let greeted = TcpStream::connect(address).and_then(|mut connection| {
            connection.set_read_timeout(Some(Duration::from_millis(200)))?;
            // What a client of HTTP/2 opens with, and its settings, which are none.
            connection.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\x00\x00\x00\x04\x00\x00\x00\x00\x00")?;
            connection.read(&mut [0; 1])
        });
        if matches!(greeted, Ok(read) if read > 0) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[cfg(unix)]
#[test]
fn a_server_asked_to_end_stops_its_cycle_and_ends_without_an_error() {
    let exchanges = Arc::new(AtomicU64::new(0));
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
        let arguments = on_simulated_devices_at(&address.to_string());
        let result = run(config, &file, &arguments, Vec::new(), SimulatedRing::of_the_machine(supplied));
        let _ = ended.send(result.is_ok());
    });
    assert!(serves(address, Duration::from_secs(20)));

    let this_process = std::process::id().to_string();
    assert!(std::process::Command::new("kill").args(["-TERM", &this_process]).status().unwrap().success());
    assert_eq!(end.recv_timeout(Duration::from_secs(20)), Ok(true));
    let at_the_end = exchanges.load(Ordering::Relaxed);
    assert!(at_the_end > 0);
    // Many periods later no exchange was added: the cycle is gone.
    std::thread::sleep(100 * machine().period);
    assert_eq!(exchanges.load(Ordering::Relaxed), at_the_end);
}
