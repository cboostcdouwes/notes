//! The plain terminals' process data, on a simulated ring.

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_port::Value;
use ethercat_machine_file::Families;
use ethercat_realtime::{Config, RealtimeConfig, SimBus, build};
use ethercat_testkit::{Rig, SimDevice, ring};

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

/// A supply terminal, alone on the ring. It takes no signal.
const SUPPLY: &str = r#"
machine = "supply"
period_us = 1000

[[device]]
position = 0
model = "EL9410"
"#;
/// The EL9410's conditions, by the bit that reports each.
const UNDERVOLTAGES: [&str; 2] =
    ["EL9410@0.bus_supply_undervoltage", "EL9410@0.power_contacts_undervoltage"];

fn supply(machine: &str) -> (Config, Vec<Box<dyn SimDevice>>) {
    let config = ethercat_machine_file::config(machine, &Families::new().family(Terminals))
        .expect("the machine file loads");
    (config, ring![SimTerminal::new("EL9410")])
}

#[test]
fn a_supply_terminal_raises_the_undervoltage_of_the_supply_that_is_low_while_it_is() {
    let (config, ring) = supply(SUPPLY);
    let mut rig = Rig::new(config, ring);
    for low in [[false, false], [true, false], [false, true], [true, true], [false, false]] {
        rig.sim.with_device::<SimTerminal, _>(0, |terminal| {
            (0..).zip(low).for_each(|(bit, low)| terminal.set_input(bit, low));
        });
        rig.step();
        assert_eq!(UNDERVOLTAGES.map(|name| rig.reading(name).value), low.map(Value::Digital));
    }
}

#[test]
fn a_signal_on_a_supply_terminal_is_refused_by_its_name() {
    let (config, ring) = supply(&format!("{SUPPLY}\n[signal.Supply]\ndevice = 0\nchannel = 0\n"));
    let (bus, _) = SimBus::with_ring(ring, config.period());
    let error = build(config, bus, &RealtimeConfig::default()).err().expect("the start fails");
    assert!(error.to_string().contains("Supply"), "{error}");
}
