//! The plain terminals' process data, on a simulated ring.
//!
//! A terminal's driver and its simulated device take their layout from the same table, so the
//! bytes here are written by hand, from Beckhoff's documentation:
//!
//! - Levels: "bit 0 for channel 1 to bit 7 for channel 8" (EL40xx documentation 4.6, on the link
//!   of several process data at once, with an EL2008 as its example). An EL1008 takes 8 and an
//!   EL1084 4 input bits (EL10xx documentation 5.0.0, "Technical data").
//! - Counts: an EL4002 takes "2 x 16-bit AO output" (EL40xx documentation, "Technical data"),
//!   channel 1 first by its device description, each in EtherCAT's order, lowest byte first.
//! - An EL9410's device description has `Status Us` (0x1A00) before `Status Up` (0x1A01), each
//!   one bit, "Undervoltage".

use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_machine_file::Families;
use ethercat_port::{Reason, Value};
use ethercat_realtime::{Config, OUTPUTS_LET_GO_AFTER, RealtimeConfig, Signal, SimBus, build, drivers_alone};
use ethercat_testkit::{Rig, SimDevice, ring};
use std::time::Duration;

/// The byte in which one channel alone is on, by channel.
const ALONE_ON: [u8; 8] =
    [0b0000_0001, 0b0000_0010, 0b0000_0100, 0b0000_1000, 0b0001_0000, 0b0010_0000, 0b0100_0000, 0b1000_0000];

/// A machine with one terminal, and a signal on each of its channels, named by the channel.
fn alone(model: &str, channels: usize) -> Rig {
    let mut machine =
        format!("machine = \"terminal\"\nperiod_us = 1000\n[[device]]\nposition = 0\nmodel = \"{model}\"\n");
    for channel in 0..channels {
        machine += &format!("[signal.{}]\ndevice = 0\nchannel = {channel}\n", signal(channel));
    }
    let config =
        ethercat_machine_file::config(&machine, &Families::new().family(Terminals)).expect("the machine file loads");
    let mut rig = Rig::new(config, ring![SimTerminal::new(model)]);
    rig.step();
    rig
}

fn signal(channel: usize) -> String {
    format!("Channel{channel}")
}

#[test]
fn a_digital_input_terminal_has_the_level_of_each_channel_in_its_own_bit() {
    for (model, channels) in [("EL1008", 8), ("EL1084", 4)] {
        let mut rig = alone(model, channels);
        for (on, byte) in ALONE_ON.iter().enumerate().take(channels) {
            // What the simulated terminal sends for the level, then what the driver reads in the byte.
            rig.sim.with_device::<SimTerminal, _>(0, |terminal| {
                (0..channels).for_each(|channel| terminal.set_input(channel as u8, channel == on));
                assert_eq!(terminal.inputs, [*byte], "{model} channel {on}");
                terminal.inputs = vec![*byte];
            });
            rig.step();
            for channel in 0..channels {
                let level = rig.reading(&signal(channel)).value;
                assert_eq!(level, Value::Boolean(channel == on), "{model} channel {channel} at {byte:#010b}");
            }
        }
    }
}

#[test]
fn a_digital_output_terminal_takes_the_level_of_each_channel_in_its_own_bit() {
    let mut rig = alone("EL2008", ALONE_ON.len());
    for (channel, byte) in ALONE_ON.iter().enumerate() {
        rig.command(&signal(channel), Value::Boolean(true));
        assert_eq!(rig.sim.outputs(0), [*byte], "channel {channel}");
        rig.command(&signal(channel), Value::Boolean(false));
        assert_eq!(rig.sim.outputs(0), [0], "channel {channel}");
    }
}

#[test]
fn analog_outputs_encode_little_endian_words_in_channel_order() {
    let mut rig = alone("EL4002", 2);
    rig.command(&signal(0), Value::Integer(0x1234));
    rig.command(&signal(1), Value::Integer(i16::MAX.into()));
    assert_eq!(rig.sim.outputs(0), [0x34, 0x12, 0xff, 0x7f]);
}

#[test]
fn an_analog_outputs_driver_refuses_by_itself_what_its_word_cannot_hold_and_sends_what_it_sent() {
    const ANALOG: u16 = 0;
    let mut config = Config::new("analog", Duration::from_millis(1));
    let signals = vec![Signal::new("Word0", Channel::new(0)), Signal::new("Word1", Channel::new(1))];
    config.device(ANALOG, "EL4002", Terminals, NoConfig {}, signals);
    let mut drivers = drivers_alone(config).unwrap();
    let mut given = |value| {
        let answer = drivers.apply(ANALOG, 1, 0, value, None);
        let mut sent = [0; 4];
        drivers.encode(ANALOG, &mut sent);
        (answer, sent)
    };
    let (answer, held) = given(Value::Integer(i16::MIN.into()));
    assert_eq!((answer, &held[..2]), (Ok(()), &i16::MIN.to_le_bytes()[..]));
    for beyond in [i64::from(i16::MIN) - 1, i64::from(i16::MAX) + 1, 1 << 32, i64::MAX] {
        assert_eq!(given(Value::Integer(beyond)), (Err(Reason::OutOfRange), held), "{beyond}");
    }
    assert_eq!(given(Value::Float(Some(40.0))), (Err(Reason::WrongValueKind), held));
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
const UNDERVOLTAGES: [&str; 2] = ["EL9410@0.bus_supply_undervoltage", "EL9410@0.power_contacts_undervoltage"];

fn supply(machine: &str) -> (Config, Vec<Box<dyn SimDevice>>) {
    let config =
        ethercat_machine_file::config(machine, &Families::new().family(Terminals)).expect("the machine file loads");
    (config, ring![SimTerminal::new("EL9410")])
}

#[test]
fn a_supply_terminal_raises_the_undervoltage_of_the_supply_that_is_low_while_it_is() {
    let (config, ring) = supply(SUPPLY);
    let mut rig = Rig::new(config, ring);
    // The bits without a meaning are on whatever is low, as an EL9410 on the bench had them.
    let bytes = [
        (0b1111_1100, [false, false]),
        (0b1111_1101, [true, false]),
        (0b1111_1110, [false, true]),
        (0b1111_1111, [true, true]),
        (0b0000_0000, [false, false]),
    ];
    for (byte, low) in bytes {
        rig.sim.with_device::<SimTerminal, _>(0, |terminal| terminal.inputs = vec![byte]);
        rig.step();
        assert_eq!(UNDERVOLTAGES.map(|name| rig.reading(name).value), low.map(Value::Boolean));
    }
}

#[test]
fn a_signal_on_a_supply_terminal_is_refused_by_its_name() {
    let (config, ring) = supply(&format!("{SUPPLY}\n[signal.Supply]\ndevice = 0\nchannel = 0\n"));
    let (bus, _) = SimBus::with_ring(ring, config.period());
    let error = build(config, bus, &RealtimeConfig::default()).err().expect("the start fails");
    assert!(error.to_string().contains("Supply"), "{error}");
}

#[test]
fn a_simulated_terminal_sends_what_is_behind_its_last_bit_with_a_meaning_as_the_bench_had_it() {
    for (model, behind_the_last) in [("EL1084", 0b0000_0000), ("EL9410", 0b1111_1100)] {
        for set in [0b0000_0000, 0b1111_1111] {
            let mut terminal = SimTerminal::new(model);
            terminal.inputs = vec![set];
            let mut sent = [0];
            terminal.exchange(&[], &mut sent, Duration::ZERO);
            let meaningful: u8 = if model == "EL1084" { 0b0000_1111 } else { 0b0000_0011 };
            assert_eq!(sent, [set & meaningful | behind_the_last], "{model}");
        }
    }
}

#[test]
fn a_simulated_output_terminal_lets_go_of_its_outputs_without_a_frame_a_supply_or_op() {
    let lets_go: [fn(&mut SimTerminal); 3] = [
        |terminal| terminal.without_a_frame(OUTPUTS_LET_GO_AFTER),
        |terminal| terminal.lose_supply(),
        |terminal| terminal.enter_pre_op(),
    ];
    for (model, driven) in [("EL2008", vec![0b1000_0001]), ("EL4002", vec![0x34, 0x12, 0xff, 0x7f])] {
        for let_go in lets_go {
            let mut terminal = SimTerminal::new(model);
            for _ in 0..2 {
                terminal.exchange(&driven, &mut [], Duration::ZERO);
                assert_eq!(terminal.outputs(), driven, "{model}");
                let_go(&mut terminal);
                assert!(terminal.outputs().iter().all(|byte| *byte == 0), "{model}");
            }
        }
    }
}
