//! What the test programs of this crate share. Each is built for one set of features and uses
//! its part.
#![allow(dead_code)]

use ethercat_devices_beckhoff::Terminals;
use ethercat_machine_file::{Families, Machine};
use ethercat_server::{Arguments, Parser};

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
