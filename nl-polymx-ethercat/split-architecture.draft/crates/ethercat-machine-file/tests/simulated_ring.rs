//! A machine file's simulated ring: the simulated devices the device families offer, one per
//! device the file declares.

mod common;

use common::{CLAMP, Rig, clamp, clamp_without_its_coupler, families};
use ethercat_machine_file::{Machine, NotSimulated};
use ethercat_realtime::{
    Binder, Device, Factory, Identity, RealtimeConfig, SimDevice, SimulatedFamily,
};

#[test]
fn a_machine_file_starts_on_the_simulated_devices_its_families_offer() {
    let ring = families().simulated_ring(&Machine::parse(CLAMP).unwrap()).unwrap();
    let rig = Rig::start(clamp(), ring, &RealtimeConfig::default()).unwrap();
    assert!(rig.port.description.ring_mismatches.is_empty());
}

#[test]
fn a_model_no_family_has_is_reported_with_its_position_and_its_name() {
    let position = 3;
    let declared = Machine::parse(CLAMP).unwrap().device(position).unwrap().model.clone();
    let machine = Machine::parse(&CLAMP.replace(&declared, "EL0000")).unwrap();
    let missing = families().simulated_ring(&machine).err().unwrap();
    assert!(matches!(
        &missing[..],
        [NotSimulated::NoneOffered { position: at, model, .. }] if *at == position && model == "EL0000"
    ));
}

/// A family that drives a model it offers no simulated device of.
#[derive(Clone)]
struct OnlyOnHardware;
const ONLY_ON_HARDWARE: &str = "HW-1";
const WHY_NOT: &str = "it is on no bench";

impl Factory for OnlyOnHardware {
    type Config = toml::Table;
    type Wiring = toml::Table;

    fn models(&self) -> Vec<&'static str> {
        vec![ONLY_ON_HARDWARE]
    }

    fn is(&self, _model: &str, _found: &Identity) -> bool {
        true
    }

    fn bind(
        &self,
        _model: &str,
        _config: toml::Table,
        _binder: &mut Binder<toml::Table>,
    ) -> Result<Box<dyn Device>, String> {
        Err("these tests bind no device".to_owned())
    }
}

impl SimulatedFamily for OnlyOnHardware {
    fn simulated(&self, _model: &str, _config: &toml::Table) -> Result<Box<dyn SimDevice>, String> {
        Err(WHY_NOT.to_owned())
    }
}

#[test]
fn a_model_its_family_offers_no_simulated_device_of_is_reported_with_the_familys_reason() {
    let position = 2;
    let declared = Machine::parse(CLAMP).unwrap().device(position).unwrap().model.clone();
    let machine = Machine::parse(&CLAMP.replace(&declared, ONLY_ON_HARDWARE)).unwrap();
    let missing = families().family(OnlyOnHardware).simulated_ring(&machine).err().unwrap();
    assert_eq!(
        missing,
        [NotSimulated::NoneOffered {
            position,
            model: ONLY_ON_HARDWARE.to_owned(),
            why: WHY_NOT.to_owned(),
        }]
    );
}

#[test]
fn a_ring_position_the_file_leaves_out_is_reported() {
    let text = clamp_without_its_coupler()
        .replace("period_us = 1000", "period_us = 1000\nallow_undeclared_devices = true");
    let machine = Machine::parse(&text).unwrap();
    let missing = families().simulated_ring(&machine).err().unwrap();
    assert_eq!(missing, [NotSimulated::LeftOutOfTheFile { position: 0 }]);
}
