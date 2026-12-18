//! What the machine states about an axis with `Config::capabilities`, against a driver defined
//! here that does none of it itself.

use ethercat_port::{AxisReading, TargetKind, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisCapabilities, Binder, Config, Device, DeviceIo, Factory, Identity, Signal,
    SimDevice, StartError,
};
use ethercat_testkit::{Rig, ring};
use std::time::Duration;

const MODEL: &str = "PLAIN";
const AXIS: &str = "Table";

/// An axis driver that takes nothing of what the machine states.
struct Plain;

impl Factory for Plain {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn is(&self, model: &str, found: &Identity) -> bool {
        found.name == model
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            binder.target(entry, TargetKind::Axis, Value::Axis(AxisReading::INITIAL))?;
        }
        Ok(Box::new(Plain))
    }
}

impl Device for Plain {
    fn decode(&mut self, _inputs: &[u8], _io: &mut DeviceIo) {}
}

struct SimPlain;

impl SimDevice for SimPlain {
    fn identity(&self) -> Identity {
        Identity {
            name: MODEL.into(),
            vendor: 1,
            product: 1,
            revision: 1,
        }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (0, 0)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: Duration) {}
}

/// The axis with each of `stated` stated for it, in that order.
fn start(stated: &[AxisCapabilities]) -> Result<Rig, StartError> {
    let mut config = Config::new("plain", Duration::from_millis(1));
    config.device(0, MODEL, Plain, (), vec![Signal::new(AXIS, ())]);
    let axis = config.axis(AXIS);
    for capabilities in stated {
        config.capabilities(axis, *capabilities);
    }
    Rig::start(config, ring![SimPlain])
}

/// The configuration's problems that name the axis.
fn problems(start: Result<Rig, StartError>) -> usize {
    match start.err() {
        Some(StartError::Config(errors)) => {
            errors.iter().filter(|error| error.contains(AXIS)).count()
        }
        Some(other) => panic!("the start fails with {other}"),
        None => 0,
    }
}

const KEPT: AxisCapabilities = AxisCapabilities {
    keeps_reference: true,
};

#[test]
fn a_kept_reference_stated_for_an_axis_whose_driver_keeps_none_stops_the_start() {
    assert_eq!(problems(start(&[KEPT])), 1);
}

#[test]
fn capabilities_at_their_defaults_start_with_a_driver_that_takes_none() {
    assert_eq!(problems(start(&[AxisCapabilities::default()])), 0);
}

#[test]
fn capabilities_stated_twice_for_one_axis_are_a_configuration_problem() {
    let unstated = AxisCapabilities::default();
    assert_eq!(problems(start(&[unstated, unstated])), 1);
}
