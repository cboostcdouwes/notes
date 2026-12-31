//! A machine built entirely in code: no machine file, and none of the crate's `machine-file`
//! feature.

use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_realtime::{Config, RealtimeConfig, Signal, SimBus, SimHandle, StartError, build};
use ethercat_testkit::{Rig, SimDevice, ring};
use rstest::rstest;
use std::time::Duration;

const INPUTS: u16 = 1;
const LAMPS: u16 = 2;
const PALLET: u8 = 0;
const GREEN: u8 = 3;

/// A coupler, an input terminal with the pallet switch and an output terminal with the lamp.
fn devices() -> Config {
    let mut config = Config::new("lamp", Duration::from_millis(1));
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    config.device(INPUTS, "EL1008", Terminals, NoConfig {}, vec![Signal::new("PalletAtA", Channel::new(PALLET))]);
    config.device(LAMPS, "EL2008", Terminals, NoConfig {}, vec![Signal::new("Green", Channel::new(GREEN))]);
    config
}

fn terminals() -> Vec<Box<dyn SimDevice>> {
    ring![SimTerminal::new("EK1100"), SimTerminal::new("EL1008"), SimTerminal::new("EL2008"),]
}

#[rstest]
#[case::a_device_before_an_earlier_position(INPUTS, "EL1008", None)]
#[case::a_model_its_factory_does_not_make(3, "EL9999", None)]
#[case::a_signal_its_device_cannot_wire(3, "EL2008", Some(Channel::new(u8::MAX)))]
fn a_device_that_cannot_be_added_is_a_configuration_error(
    #[case] position: u16,
    #[case] model: &str,
    #[case] wired_to: Option<Channel>,
) {
    let mut config = devices();
    let signals = wired_to.map(|channel| Signal::new("Red", channel)).into_iter().collect();
    config.device(position, model, Terminals, NoConfig {}, signals);
    let mut ring = terminals();
    ring.push(Box::new(SimTerminal::new("EL2008")));
    let error = Rig::start(config, ring).err();
    assert!(matches!(error, Some(StartError::Config(_))), "{error:?}");
}

/// What a ring takes of what the bus has a limit for, and the limit set.
#[rstest]
#[case::process_data(
    terminals().iter().map(|device| device.image_sizes()).map(|(inputs, outputs)| inputs + outputs).sum(),
    SimHandle::set_pdi_len
)]
#[case::devices(terminals().len(), SimHandle::set_max_devices)]
fn a_ring_starts_with_all_the_bus_carries_and_not_with_one_more(
    #[case] needed: usize,
    #[case] carries: fn(&SimHandle, usize),
) {
    let start = |carried| {
        let config = devices();
        let (bus, sim) = SimBus::with_ring(terminals(), config.period());
        carries(&sim, carried);
        build(config, bus, &RealtimeConfig::default()).map(drop)
    };
    assert!(matches!(start(needed - 1), Err(StartError::Bus(_))));
    assert!(start(needed).is_ok());
}
