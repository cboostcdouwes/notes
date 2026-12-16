#![allow(dead_code)]

use ethercat_devices_beckhoff::SimTerminal;
use ethercat_machine_file::Machine;
use ethercat_port::Value;
use ethercat_realtime::Config;
use ethercat_testkit::Rig;
use polymx_demos::{families, simulated_ring, wiring};

/// The demonstrations' machine file.
pub fn machine() -> Machine {
    Machine::parse(include_str!("../../config/machine.toml")).unwrap()
}

/// The machine with the function blocks `add` gives it, on its simulated ring.
pub fn rig(add: impl FnOnce(&mut Config)) -> Rig {
    let machine = machine();
    let mut config = machine.config(&families());
    add(&mut config);
    Rig::new(config, simulated_ring(&machine))
}

/// Sets what the field wiring presents to the input the machine file wires `signal` to.
pub fn set_input(rig: &Rig, signal: &str, level: bool) {
    let (position, channel) = wiring(&machine(), signal).unwrap();
    rig.sim
        .with_device::<SimTerminal, _>(position, |terminal| terminal.set_input(channel, level));
}

/// The cycle the rig stepped last.
pub fn cycle(rig: &Rig) -> u64 {
    rig.state.as_ref().expect("stepped at least once").period
}

pub fn is_on(rig: &Rig, signal: &str) -> bool {
    rig.reading(signal).value == Value::Digital(true)
}
