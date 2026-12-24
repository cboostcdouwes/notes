//! The process data encoding of the plain terminals, on a simulated ring.

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_port::Value;
use ethercat_machine_file::Families;
use ethercat_testkit::{Rig, ring};

const MACHINE: &str = r#"
machine = "terminals"
period_us = 1000

[[device]]
position = 0
model = "EL1008"

[[device]]
position = 1
model = "EL2008"

[[device]]
position = 2
model = "EL4002"

[signal.In0]
device = 0
channel = 0

[signal.In1]
device = 0
channel = 1

[signal.In2]
device = 0
channel = 2

[signal.Out0]
device = 1
channel = 0

[signal.Out7]
device = 1
channel = 7

[signal.Word0]
device = 2
channel = 0

[signal.Word1]
device = 2
channel = 1
"#;

fn rig() -> Rig {
    let ring = ring![
        SimTerminal::new("EL1008"),
        SimTerminal::new("EL2008"),
        SimTerminal::new("EL4002"),
    ];
    let config = ethercat_machine_file::config(MACHINE, &Families::new().family(Terminals))
        .expect("the machine file loads");
    let mut rig = Rig::new(config, ring);
    rig.step();
    rig
}

#[test]
fn digital_outputs_encode_one_bit_per_channel() {
    let mut rig = rig();
    rig.command("Out0", Value::Digital(true));
    rig.command("Out7", Value::Digital(true));
    rig.command("Out0", Value::Digital(false));
    assert_eq!(rig.sim.outputs(1), [0b1000_0000]);
}

#[test]
fn analog_outputs_encode_little_endian_words_in_channel_order() {
    let mut rig = rig();
    rig.command("Word0", Value::Number(0x1234));
    rig.command("Word1", Value::Number(i16::MAX.into()));
    assert_eq!(rig.sim.outputs(2), [0x34, 0x12, 0xff, 0x7f]);
}

#[test]
fn digital_inputs_decode_one_bit_per_channel() {
    let mut rig = rig();
    rig.sim.with_device::<SimTerminal, _>(0, |terminal| {
        terminal.set_input(0, true);
        terminal.set_input(2, true);
    });
    rig.step();
    let level = |name: &str| rig.reading(name).value;
    assert_eq!(
        [level("In0"), level("In1"), level("In2")],
        [Value::Digital(true), Value::Digital(false), Value::Digital(true)]
    );
}
