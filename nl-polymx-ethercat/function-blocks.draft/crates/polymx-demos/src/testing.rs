//! What the demonstrations' tests share. Not part of the library: each binary's test module
//! includes this file.

use ethercat_machine_file::Machine;
use ethercat_port::Value;
use ethercat_realtime::Config;
use ethercat_testkit::Rig;
use polymx_demos::{families, simulated_ring};

/// A machine file of `config/`, from its text.
pub fn machine(file: &str) -> Machine {
    Machine::parse(file).unwrap()
}

/// The machine of `file` with the function blocks `add` gives it, on its simulated ring.
pub fn rig(file: &str, add: impl FnOnce(&mut Config)) -> Rig {
    let machine = machine(file);
    let mut config = machine.config(&families());
    add(&mut config);
    Rig::new(config, simulated_ring(&machine))
}

pub fn is_on(rig: &Rig, signal: &str) -> bool {
    rig.reading(signal).value == Value::Digital(true)
}
