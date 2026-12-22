//! What the machine states about an axis with `Config::configure`, against a driver defined
//! here that keeps no reference and takes the commands a test gives it.

use ethercat_port::{
    AxisCommand, AxisCommandKind, AxisReading, AxisRefusal, Direction, Outcome, Reason, TargetKind,
    Value,
};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisMode, AxisSetup, Binder, Config, Device, DeviceIo, Factory, Identity,
    Local, Signal, SimDevice, StartError, TargetSetup, Capabilities,
};
use ethercat_testkit::{Rig, ring};
use std::num::NonZeroU32;
use std::time::Duration;

const MODEL: &str = "PLAIN";
const AXIS: &str = "Table";

/// An axis driver that takes these commands and nothing else of what the machine states.
struct Taking(&'static [AxisCommandKind]);

impl Factory for Taking {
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
        Ok(Box::new(Taking(self.0)))
    }
}

/// What the driver answers to a move by a distance that reaches it.
const UNRESOLVED: Reason = Reason::Device("unresolved");

impl Device for Taking {
    fn configure(&mut self, _target: Local, _setup: &TargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.commands = self.0;
        Ok(capabilities)
    }

    fn decode(&mut self, _inputs: &[u8], _io: &mut DeviceIo) {}

    fn apply(&mut self, _target: Local, value: Value, _io: &mut DeviceIo) -> Result<(), Reason> {
        match value {
            Value::AxisCommand(AxisCommand::MoveBy { .. }) => Err(UNRESOLVED),
            _ => Ok(()),
        }
    }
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

/// The axis on a driver that takes `taken`, with each of `stated` stated for it, in that order.
fn start(
    taken: &'static [AxisCommandKind],
    stated: &[AxisSetup],
) -> Result<Rig, StartError> {
    let mut config = Config::new("plain", Duration::from_millis(1));
    config.device(0, MODEL, Taking(taken), (), vec![Signal::new(AXIS, ())]);
    let axis = config.axis(AXIS);
    for setup in stated {
        config.configure(axis, *setup);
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

fn used_with(commands: &'static [AxisCommandKind]) -> AxisSetup {
    AxisSetup {
        commands,
        ..Default::default()
    }
}

fn outcome(rig: &mut Rig, command: AxisCommand) -> Option<Outcome> {
    rig.command(AXIS, Value::AxisCommand(command))
}

const MOVE_TO: AxisCommand = AxisCommand::MoveTo {
    position: 10,
    speed: None,
    acceleration: None,
    direction: None,
};
const MOVE_BY: AxisCommand = AxisCommand::MoveBy {
    distance: 10,
    speed: None,
    acceleration: None,
};
const LACKED: Option<Outcome> = Some(Outcome::Rejected(Reason::NoSuchCommand));

use AxisCommandKind::{Home, MoveBy, MoveTo, Speed};

// -- a kept reference --

#[test]
fn a_kept_reference_stated_for_an_axis_whose_driver_keeps_none_stops_the_start() {
    let kept = AxisSetup {
        keeps_reference: true,
        ..Default::default()
    };
    assert_eq!(problems(start(&[], &[kept])), 1);
}

#[test]
fn a_setup_at_its_defaults_starts_with_a_driver_that_takes_none() {
    assert_eq!(problems(start(&[], &[AxisSetup::default()])), 0);
}

#[test]
fn an_axis_configured_twice_is_a_configuration_problem() {
    let unstated = AxisSetup::default();
    assert_eq!(problems(start(&[], &[unstated, unstated])), 1);
}

// -- a rotary axis --

#[test]
fn a_rotary_axis_stated_for_a_drive_that_does_not_start_its_position_over_stops_the_start() {
    let rotary = AxisSetup {
        mode: AxisMode::Rotary {
            turn: NonZeroU32::new(360).unwrap(),
        },
        ..Default::default()
    };
    assert_eq!(problems(start(&[], &[rotary])), 1);
}

#[test]
fn a_move_with_a_direction_is_rejected_on_an_axis_that_is_not_rotary() {
    let mut rig = start(&[MoveTo], &[]).unwrap();
    let round = AxisCommand::MoveTo {
        position: 10,
        speed: None,
        acceleration: None,
        direction: Some(Direction::Positive),
    };
    let not_rotary = Reason::Axis(AxisRefusal::NotRotary);
    assert_eq!(outcome(&mut rig, round), Some(Outcome::Rejected(not_rotary)));
    assert_eq!(outcome(&mut rig, MOVE_TO), Some(Outcome::Applied));
}

// -- the commands an axis is used with --

#[test]
fn each_command_the_machine_uses_and_the_driver_lacks_is_a_problem_that_stops_the_start() {
    let lacked = [used_with(&[Home, Speed, AxisCommandKind::Torque])];
    assert_eq!(problems(start(&[Home, MoveTo], &lacked)), 2);
}

#[test]
fn the_machine_starts_where_the_driver_takes_every_command_it_uses() {
    assert_eq!(problems(start(&[Home, MoveTo], &[used_with(&[Home, MoveTo])])), 0);
}

#[test]
fn a_command_the_machine_did_not_state_is_rejected_though_the_driver_takes_it() {
    let mut rig = start(&[Home, MoveTo], &[used_with(&[Home])]).unwrap();
    assert_eq!(outcome(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    assert_eq!(outcome(&mut rig, MOVE_TO), LACKED);
}

#[test]
fn without_stated_commands_an_axis_has_what_its_driver_takes_and_nothing_else() {
    let mut rig = start(&[Home, MoveTo], &[]).unwrap();
    assert_eq!(outcome(&mut rig, MOVE_TO), Some(Outcome::Applied));
    assert_eq!(outcome(&mut rig, AxisCommand::Speed { speed: 1 }), LACKED);
}

#[test]
fn a_stop_is_taken_without_being_stated_by_the_machine_or_listed_by_the_driver() {
    assert_eq!(problems(start(&[], &[used_with(&[AxisCommandKind::Stop])])), 0);
    let mut rig = start(&[Home], &[used_with(&[Home])]).unwrap();
    assert_eq!(outcome(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
}

#[test]
fn a_move_by_a_distance_is_made_from_the_drivers_move_to_a_position() {
    assert_eq!(problems(start(&[MoveTo], &[used_with(&[MoveBy])])), 0);
    assert_eq!(problems(start(&[Home], &[used_with(&[MoveBy])])), 1);
    let mut rig = start(&[MoveTo], &[]).unwrap();
    assert_eq!(outcome(&mut rig, MOVE_BY), Some(Outcome::Applied));
}
