//! What the test programs of this crate share. Each is built for one set of features and uses
//! its part.
#![allow(dead_code)]

use ethercat_devices_beckhoff::Terminals;
use ethercat_machine_file::{Families, Machine};
use ethercat_server::{Arguments, Parser};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// The model the tests' machine declares behind its coupler.
pub const DECLARED: &str = "EL1008";

/// A machine of a coupler and one terminal.
pub fn machine() -> Machine {
    let text = format!(
        "machine = \"bench\"\nperiod_us = 1000\n\n\
         [[device]]\nposition = 0\nmodel = \"EK1100\"\n\n\
         [[device]]\nposition = 1\nmodel = \"{DECLARED}\"\n"
    );
    Machine::parse(&text).unwrap()
}

pub fn families() -> Families {
    Families::new().family(Terminals)
}

/// The arguments of a server asked for simulated devices, on a port of the system's choice.
pub fn on_simulated_devices() -> Arguments {
    on_simulated_devices_at("127.0.0.1:0")
}

/// The arguments of a server asked for simulated devices, listening on `address`.
pub fn on_simulated_devices_at(address: &str) -> Arguments {
    Arguments::try_parse_from(["server", "machine.toml", "--sim", "--address", address]).unwrap()
}

/// Whether a server answers a connection on `address` within `within`. A server speaks on a
/// connection only once it serves, which is after it listens for the signals that end it.
pub fn serves(address: SocketAddr, within: Duration) -> bool {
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
