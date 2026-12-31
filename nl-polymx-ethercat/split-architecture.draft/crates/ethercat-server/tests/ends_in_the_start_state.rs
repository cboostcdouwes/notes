//! What a server leaves its devices with when it is asked to end. In a test program of its own:
//! the tests that ask the whole process to end cannot share one.
#![cfg(all(unix, feature = "simulated-ring"))]

mod common;

use common::{families, on_simulated_devices_at, serves};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_machine_file::Machine;
use ethercat_port::bus_target::CONTROL_LOSS;
use ethercat_realtime::{Identity, SimDevice};
use ethercat_server::{ExtraServices, SimulatedRing, run};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const LAMP: &str = "Lamp";

/// A machine of a coupler and an output terminal with a lamp on its first channel.
fn machine() -> Machine {
    let devices = "[[device]]\nposition = 0\nmodel = \"EK1100\"\n\n[[device]]\nposition = 1\nmodel = \"EL2008\"\n";
    let text = format!("machine = \"lamp\"\nperiod_us = 1000\n\n{devices}\n[signal.{LAMP}]\ndevice = 1\nchannel = 0\n");
    Machine::parse(&text).unwrap()
}

/// A simulated output terminal that shows what its last frame carried.
struct Shown {
    device: SimTerminal,
    outputs: Arc<AtomicU8>,
}

impl SimDevice for Shown {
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
        self.outputs.store(outputs[0], Ordering::Relaxed);
        self.device.exchange(outputs, inputs, period);
    }
}

#[test]
fn a_server_asked_to_end_with_an_output_on_switches_it_off_before_it_ends() {
    let outputs = Arc::new(AtomicU8::new(0));
    let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let (ended, end) = mpsc::channel();
    let shown = outputs.clone();
    std::thread::spawn(move || {
        let file = machine();
        let supplied: Vec<Box<dyn SimDevice>> = vec![
            Box::new(SimTerminal::new("EK1100")),
            Box::new(Shown { device: SimTerminal::new("EL2008"), outputs: shown }),
        ];
        let mut config = file.config(&families());
        let (control_loss, lamp) = (config.number_input(CONTROL_LOSS), config.output(LAMP));
        let mut lit = false;
        config.on_cycle("LightsOnce", move |io| {
            if !lit && io.read(control_loss) == Some(0.0) {
                io.set(lamp, true);
                lit = true;
            }
        });
        let arguments = on_simulated_devices_at(&address.to_string());
        let ring = SimulatedRing::of_the_machine(supplied);
        let result = run(config, &file, &arguments, Vec::new(), |_| ExtraServices::default(), ring);
        let _ = ended.send(result.is_ok());
    });
    assert!(serves(address, Duration::from_secs(20)));

    let until = Instant::now() + Duration::from_secs(20);
    while outputs.load(Ordering::Relaxed) == 0 {
        assert!(Instant::now() < until, "the lamp never came on");
        std::thread::sleep(Duration::from_millis(1));
    }

    let this_process = std::process::id().to_string();
    assert!(std::process::Command::new("kill").args(["-TERM", &this_process]).status().unwrap().success());
    assert_eq!(end.recv_timeout(Duration::from_secs(20)), Ok(true));
    assert_eq!(outputs.load(Ordering::Relaxed), 0);
}
