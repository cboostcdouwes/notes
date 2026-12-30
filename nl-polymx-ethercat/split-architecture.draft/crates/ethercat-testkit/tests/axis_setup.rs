//! What the machine states about an axis with `Config::configure`, against a driver defined
//! here that keeps no reference and has the features a test gives it.

use ethercat_port::axis_part::{MOVE_ACCELERATION, MOVE_SPEED};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Direction, Limits, Outcome, Quantity, Reason,
    Value,
};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisMode, AxisSetup, Binder, Config, Device, DeviceIo, Factory, Identity,
    Local, RealtimeConfig, Signal, SimBus, SimDevice, StartError, TargetSetup, Capabilities, described,
};
use ethercat_testkit::{Rig, ring};
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MODEL: &str = "PLAIN";
const AXIS: &str = "Table";

/// An axis driver that has these features and nothing else of what the machine states.
#[derive(Clone)]
struct Having(&'static [AxisFeature]);

impl Factory for Having {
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
            binder.output(entry, Value::Axis(AxisState::NotHomed))?;
        }
        Ok(Box::new(Having(self.0)))
    }
}

impl Device for Having {
    fn configure(&mut self, _target: Local, _setup: &TargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = self.0;
        Ok(capabilities)
    }

    fn decode(&mut self, _inputs: &[u8], _io: &mut DeviceIo) {}

    fn apply(&mut self, _target: Local, _value: Value, _io: &mut DeviceIo) -> Result<(), Reason> {
        Ok(())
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

/// The highest speed and acceleration the test's machine states for the axis.
const HIGHEST: [(Quantity, i32); 2] = [(Quantity::Speed, 100), (Quantity::Acceleration, 1000)];

/// The configuration of the axis on a driver that has `had`, with each of `stated` stated for
/// it, in that order, and the highest of each of `highest`.
fn stating(had: &'static [AxisFeature], stated: &[AxisSetup], highest: &[(Quantity, i32)]) -> Config {
    let mut config = Config::new("plain", Duration::from_millis(1));
    config.device(0, MODEL, Having(had), (), vec![Signal::new(AXIS, ())]);
    let axis = config.axis(AXIS);
    for setup in stated {
        config.configure(axis, setup.clone());
    }
    for (quantity, highest) in highest {
        config.limit(axis, *quantity, Limits::between(1, *highest));
    }
    config
}

/// The machine of [`stating`], started and in control.
fn start_stating(
    had: &'static [AxisFeature],
    stated: &[AxisSetup],
    highest: &[(Quantity, i32)],
) -> Result<Rig, StartError> {
    let mut rig = Rig::start(stating(had, stated, highest), ring![SimPlain])?;
    rig.step();
    Ok(rig)
}

/// The same, with the highest speed and acceleration of [`HIGHEST`].
fn start(had: &'static [AxisFeature], stated: &[AxisSetup]) -> Result<Rig, StartError> {
    start_stating(had, stated, &HIGHEST)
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

fn used_for(features: &'static [AxisFeature]) -> AxisSetup {
    AxisSetup::default().features(features)
}

fn outcome(rig: &mut Rig, command: AxisCommand) -> Option<Outcome> {
    rig.command(AXIS, Value::AxisCommand(command))
}

const MOVE_TO: AxisCommand = AxisCommand::MoveTo {
    position: 10.0,
    direction: None,
};
const MOVE_BY: AxisCommand = AxisCommand::MoveBy { distance: 10.0 };
const LACKED: Option<Outcome> = Some(Outcome::Rejected(Reason::NoSuchCommand));

use AxisFeature::{Positioning, Speed, Torque};

// -- a kept reference --

#[test]
fn a_kept_reference_stated_for_an_axis_whose_driver_keeps_none_stops_the_start() {
    let kept = AxisSetup::default().keeps_reference(true);
    assert_eq!(problems(start(&[], &[kept])), 1);
}

#[test]
fn a_setup_at_its_defaults_starts_with_a_driver_that_takes_none() {
    assert_eq!(problems(start(&[], &[AxisSetup::default()])), 0);
}

#[test]
fn an_axis_configured_twice_is_a_configuration_problem() {
    let unstated = AxisSetup::default();
    assert_eq!(problems(start(&[], &[unstated.clone(), unstated])), 1);
}

// -- a rotary axis --

#[test]
fn a_machine_that_states_a_rotary_axis_does_not_start_and_its_ring_is_not_touched() {
    let turn = NonZeroU32::new(360).unwrap();
    let rotary = AxisSetup::default().mode(AxisMode::Rotary { turn });
    let config = stating(&[Positioning], &[rotary], &HIGHEST);
    let (bus, sim) = SimBus::with_ring(ring![SimPlain], config.period());
    // As a server starts it: the start panics on the cycle's thread.
    assert!(ethercat_realtime::start(config, bus, RealtimeConfig::default()).is_err());
    assert_eq!(sim.set_ups(), 0);
}

#[test]
fn a_move_with_a_direction_is_rejected_on_an_axis_that_is_not_rotary() {
    let mut rig = start(&[Positioning], &[]).unwrap();
    let round = AxisCommand::MoveTo {
        position: 10.0,
        direction: Some(Direction::Positive),
    };
    let not_rotary = Reason::Axis(AxisRefusal::NotRotary);
    assert_eq!(outcome(&mut rig, round), Some(Outcome::Rejected(not_rotary)));
    assert_eq!(outcome(&mut rig, MOVE_TO), Some(Outcome::Applied));
}

// -- what an axis is used for --

#[test]
fn each_feature_the_machine_uses_and_the_driver_lacks_is_a_problem_that_stops_the_start() {
    let lacked = [used_for(&[Positioning, Speed, Torque])];
    assert_eq!(problems(start(&[Positioning], &lacked)), 2);
}

#[test]
fn stated_features_that_name_none_stop_the_start() {
    assert_eq!(problems(start(&[Positioning], &[used_for(&[])])), 1);
}

#[test]
fn the_machine_starts_where_the_driver_has_every_feature_it_uses() {
    assert_eq!(problems(start(&[Positioning, Speed], &[used_for(&[Speed])])), 0);
}

#[test]
fn a_command_of_a_feature_the_machine_did_not_state_is_rejected_though_the_driver_has_it() {
    let mut rig = start(&[Positioning, Speed], &[used_for(&[Speed])]).unwrap();
    assert_eq!(outcome(&mut rig, AxisCommand::Speed { speed: 1.0 }), Some(Outcome::Applied));
    assert_eq!(outcome(&mut rig, MOVE_TO), LACKED);
}

#[test]
fn a_function_blocks_command_of_a_feature_the_axis_does_not_offer_is_rejected() {
    let answers = Arc::new(Mutex::new(Vec::new()));
    let told = answers.clone();
    let mut config = stating(&[Positioning, Speed], &[used_for(&[Speed])], &HIGHEST);
    let axis = config.axis(AXIS);
    config.on_cycle("Mover", move |io| {
        let given = [MOVE_TO, AxisCommand::Speed { speed: 1.0 }].map(|command| io.set(axis, command));
        *told.lock().unwrap() = given.to_vec();
    });
    let mut rig = Rig::start(config, ring![SimPlain]).unwrap();
    rig.steps(2);
    assert_eq!(*answers.lock().unwrap(), [Err(Reason::NoSuchCommand), Ok(())]);
}

#[test]
fn without_stated_features_an_axis_has_what_its_driver_has_and_nothing_else() {
    let mut rig = start(&[Positioning], &[]).unwrap();
    assert_eq!(outcome(&mut rig, MOVE_TO), Some(Outcome::Applied));
    assert_eq!(outcome(&mut rig, AxisCommand::Speed { speed: 1.0 }), LACKED);
}

#[test]
fn every_axis_can_be_switched_on_and_off_homed_stopped_and_reset_whatever_it_is_used_for() {
    let mut rig = start(&[Speed], &[used_for(&[Speed])]).unwrap();
    let always = [
        AxisCommand::Enable,
        AxisCommand::Disable,
        AxisCommand::Home,
        AxisCommand::Stop,
        AxisCommand::ResetFault,
    ];
    for command in always {
        assert_eq!(outcome(&mut rig, command), Some(Outcome::Applied), "{command:?}");
    }
}

#[test]
fn a_move_by_a_distance_is_rejected_on_an_axis_whose_driver_only_moves_to_positions() {
    let mut rig = start(&[Positioning], &[]).unwrap();
    assert_eq!(outcome(&mut rig, MOVE_BY), LACKED);
    assert_eq!(outcome(&mut rig, MOVE_TO), Some(Outcome::Applied));
}

#[test]
fn the_description_shows_the_features_an_axis_is_used_for() {
    let shown = |stated: &[AxisSetup]| {
        let rig = start(&[Positioning, Speed], stated).unwrap();
        let description = &rig.port.description;
        let axis = description.target(AXIS).unwrap();
        description.targets[usize::from(axis)].features.clone()
    };
    assert_eq!(shown(&[]), [Positioning, Speed]);
    assert_eq!(shown(&[used_for(&[Speed])]), [Speed]);
}

// -- the speed and the acceleration of an axis's moves --

fn setting(part: &str) -> String {
    format!("{AXIS}.{part}")
}

#[test]
fn a_move_is_refused_while_a_setting_holds_none_and_made_once_both_are_written() {
    let refusals = [
        (MOVE_SPEED, Quantity::Acceleration, AxisRefusal::SpeedNotStated),
        (MOVE_ACCELERATION, Quantity::Speed, AxisRefusal::AccelerationNotStated),
    ];
    for (unset, stated, refusal) in refusals {
        let mut rig = start_stating(&[Positioning], &[], &[(stated, 100)]).unwrap();
        let refused = Some(Outcome::Rejected(Reason::Axis(refusal)));
        assert_eq!(outcome(&mut rig, MOVE_TO), refused, "{unset}");
        assert_eq!(rig.command(&setting(unset), Value::Number(Some(5.0))), Some(Outcome::Applied));
        assert_eq!(outcome(&mut rig, MOVE_TO), Some(Outcome::Applied), "{unset}");
    }
}

#[test]
fn an_axis_that_takes_no_moves_has_its_two_settings_read_only() {
    let mut rig = start(&[Speed], &[]).unwrap();
    for part in [MOVE_SPEED, MOVE_ACCELERATION] {
        let description = &rig.port.description;
        let target = description.target(&setting(part)).expect("named after the axis");
        assert!(!description.targets[usize::from(target)].writable, "{part}");
        let written = rig.command(&setting(part), Value::Number(Some(5.0)));
        assert_eq!(written, Some(Outcome::Rejected(Reason::ReadOnly)), "{part}");
    }
}

#[test]
fn a_number_held_to_a_quantity_of_an_axis_has_the_limits_the_axis_has_for_it() {
    let mut config = Config::new("plain", Duration::from_millis(1));
    config.device(0, MODEL, Having(&[Positioning]), (), vec![Signal::new(AXIS, ())]);
    let axis = config.axis(AXIS);
    let wanted = config.virtual_signal("WantedSpeed", 5).client_writable();
    config.limit(wanted, Quantity::Value, axis.limits_of(Quantity::Speed));
    config.limit(axis, Quantity::Speed, Limits::between(1, 100));
    let mut rig = Rig::start(config, ring![SimPlain]).unwrap();
    let description = &rig.port.description;
    let held = &description.targets[usize::from(description.target("WantedSpeed").unwrap())];
    assert_eq!(held.limits_of(Quantity::Value), Some(Limits::between(1, 100)));
    let beyond = rig.command("WantedSpeed", Value::whole(101));
    assert_eq!(beyond, Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(rig.command("WantedSpeed", Value::whole(100)), Some(Outcome::Applied));
}

#[test]
fn a_number_held_to_a_quantity_of_two_axes_has_the_limits_both_have_for_it() {
    let mut config = Config::new("plain", Duration::from_millis(1));
    config.device(0, MODEL, Having(&[Positioning]), (), [AXIS, "Second"].map(|axis| Signal::new(axis, ())).into());
    let wanted = config.virtual_signal("WantedSpeed", 5).client_writable();
    for (axis, limits) in [(AXIS, Limits::between(1, 100)), ("Second", Limits::between(5, 200))] {
        let axis = config.axis(axis);
        config.limit(axis, Quantity::Speed, limits);
        config.limit(wanted, Quantity::Value, axis.limits_of(Quantity::Speed));
    }
    let description = described(config).unwrap();
    let held = &description.targets[usize::from(wanted.id())];
    assert_eq!(held.limits_of(Quantity::Value), Some(Limits::between(5, 100)));
}

#[test]
fn a_devices_signal_held_to_the_limits_of_an_axis_is_a_configuration_problem() {
    let mut config = stating(&[Positioning], &[], &HIGHEST);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Position, axis.limits_of(Quantity::Speed));
    assert!(matches!(described(config), Err(StartError::Config(problems)) if problems.len() == 1));
}

#[test]
fn limits_stated_for_a_setting_of_an_axis_narrow_those_of_the_axis() {
    let mut config = stating(&[Positioning], &[], &HIGHEST);
    let speed = config.number_output(&setting(MOVE_SPEED));
    config.limit(speed, Quantity::Value, Limits::between(2, 50));
    let mut rig = Rig::start(config, ring![SimPlain]).unwrap();
    rig.step();
    assert_eq!(rig.reading(&setting(MOVE_SPEED)).value, Value::Number(Some(50.0)));
    let beyond = rig.command(&setting(MOVE_SPEED), Value::Number(Some(51.0)));
    assert_eq!(beyond, Some(Outcome::Rejected(Reason::OutOfRange)));
}

#[test]
fn a_function_reads_the_move_settings_of_an_axis_that_takes_no_moves() {
    let mut config = stating(&[Speed], &[], &HIGHEST);
    let speed = config.number_output(&setting(MOVE_SPEED));
    let seen = config.virtual_signal("SpeedSeen", -1.0).read_only();
    config.on_cycle("Reads", move |io| io.set(seen, io.read(speed)).unwrap());
    let mut rig = Rig::start(config, ring![SimPlain]).unwrap();
    rig.step();
    assert_eq!(rig.reading("SpeedSeen").value, Value::Number(Some(0.0)));
}
