//! A machine built entirely in code: no machine file, and none of the crate's `machine-file`
//! feature.

use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_port::Value;
use ethercat_realtime::{Config, RealtimeConfig, Signal, SimBus, StartError, build};
use ethercat_testkit::{Rig, SimDevice, ring};
use std::time::Duration;

const INPUTS: u16 = 1;
const LAMPS: u16 = 2;
const PALLET: u8 = 0;
const GREEN: u8 = 3;

/// A coupler, an input terminal with the pallet switch and an output terminal with the lamp.
fn devices() -> Config {
    let mut config = Config::new("lamp", Duration::from_millis(1));
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    config.device(
        INPUTS,
        "EL1008",
        Terminals,
        NoConfig {},
        vec![Signal::new("PalletAtA", Channel::new(PALLET))],
    );
    config.device(
        LAMPS,
        "EL2008",
        Terminals,
        NoConfig {},
        vec![Signal::new("Green", Channel::new(GREEN))],
    );
    config
}

fn terminals() -> Vec<Box<dyn SimDevice>> {
    ring![
        SimTerminal::new("EK1100"),
        SimTerminal::new("EL1008"),
        SimTerminal::new("EL2008"),
    ]
}

#[test]
fn a_machine_built_in_code_runs_the_green_lamp_from_the_pallet_input() {
    let mut config = devices();
    let (pallet, green) = (config.input("PalletAtA"), config.output("Green"));
    config.on_cycle("GreenFollowsPallet", move |io| {
        io.set(green, io.read(pallet) == Some(true));
    });
    let mut rig = Rig::new(config, terminals());
    let lamp_bit = |rig: &Rig| rig.sim.outputs(LAMPS)[0] & (1 << GREEN) != 0;

    rig.sim
        .with_device::<SimTerminal, _>(INPUTS, |terminal| terminal.set_input(PALLET, true));
    rig.step();
    assert_eq!(rig.reading("Green").value, Value::Digital(true));
    assert!(!lamp_bit(&rig), "set in this period, exchanged in the next");
    rig.step();
    assert!(lamp_bit(&rig));

    rig.sim
        .with_device::<SimTerminal, _>(INPUTS, |terminal| terminal.set_input(PALLET, false));
    rig.steps(2);
    assert_eq!(rig.reading("Green").value, Value::Digital(false));
    assert!(!lamp_bit(&rig));
}

#[test]
fn a_device_added_before_an_earlier_ring_position_is_a_configuration_error() {
    let mut config = devices();
    config.device(INPUTS, "EL1008", Terminals, NoConfig {}, vec![]);
    let error = Rig::start(config, terminals()).err();
    assert!(matches!(error, Some(StartError::Config(_))), "{error:?}");
}

#[test]
fn a_model_its_factory_doesnt_make_is_a_configuration_error() {
    let mut config = devices();
    config.device(3, "EL9999", Terminals, NoConfig {}, vec![]);
    let error = Rig::start(config, terminals()).err();
    assert!(matches!(error, Some(StartError::Config(_))), "{error:?}");
}

#[test]
fn a_signal_its_device_cant_wire_is_a_configuration_error() {
    let mut config = devices();
    let beyond_the_terminal = Channel::new(u8::MAX);
    config.device(
        3,
        "EL2008",
        Terminals,
        NoConfig {},
        vec![Signal::new("Red", beyond_the_terminal)],
    );
    let mut ring = terminals();
    ring.push(Box::new(SimTerminal::new("EL2008")));
    let rig = Rig::start(config, ring);
    assert!(matches!(rig.err(), Some(StartError::Config(_))));
}

#[test]
fn a_ring_with_more_process_data_than_the_bus_carries_does_not_start() {
    let start = |carried| {
        let config = devices();
        let (bus, sim) = SimBus::with_ring(terminals(), config.period());
        sim.set_pdi_len(carried);
        build(config, bus, &RealtimeConfig::default()).map(drop)
    };
    let needed: usize = terminals().iter().map(|device| device.image_sizes()).map(|(i, o)| i + o).sum();
    assert!(matches!(start(needed - 1), Err(StartError::Bus(_))));
    assert!(start(needed).is_ok());
}

#[test]
fn a_ring_with_more_devices_than_the_bus_carries_does_not_start() {
    let start = |carried| {
        let config = devices();
        let (bus, sim) = SimBus::with_ring(terminals(), config.period());
        sim.set_max_devices(carried);
        build(config, bus, &RealtimeConfig::default()).map(drop)
    };
    let on_the_ring = terminals().len();
    assert!(matches!(start(on_the_ring - 1), Err(StartError::Bus(_))));
    assert!(start(on_the_ring).is_ok());
}
