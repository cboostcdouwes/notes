//! What the machine states about an axis with `Config::configure`, against a driver defined
//! here that keeps no reference and has the features a test gives it.

use ethercat_port::axis_part::{MOVE_ACCELERATION, MOVE_SPEED};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Direction, Limits, Outcome, Quantity, Reason, Value,
};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisMode, AxisSetup, AxisTargetSetup, Binder, Capabilities, Config, Device, DeviceIo, Factory,
    Homing, HomingMethod, Identity, Local, RealtimeConfig, Signal, SimBus, SimDevice, StartError, check,
};
use ethercat_testkit::{Rig, ring};
use rstest::rstest;
use std::num::NonZeroU32;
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

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            binder.output(entry, Value::Axis(AxisState::NotHomed))?;
        }
        Ok(Box::new(Having(self.0)))
    }
}

impl Device for Having {
    fn configure_axis(&mut self, _axis: Local, _setup: &AxisTargetSetup) -> Result<Capabilities, String> {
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
        Identity { name: MODEL.into(), vendor: 1, product: 1, revision: 1 }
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

fn outcome(rig: &mut Rig, command: AxisCommand) -> Option<Outcome> {
    rig.command(AXIS, Value::AxisCommand(command))
}

const MOVE_TO: AxisCommand = AxisCommand::MoveTo { position: 10.0, direction: None };

use AxisFeature::{Positioning, RelativePositioning, Speed, Torque};

// -- what the machine states --

fn used_for(features: &'static [AxisFeature]) -> AxisSetup {
    AxisSetup::default().features(features)
}

/// How many problems the machine has with an axis of which this is stated.
#[rstest]
#[case::nothing(&[], &[], 0)]
#[case::the_defaults(&[], &[AxisSetup::default()], 0)]
#[case::twice(&[], &[AxisSetup::default(), AxisSetup::default()], 1)]
#[case::kept_reference_of_a_driver_that_keeps_none(&[], &[AxisSetup::default().keeps_reference(true)], 1)]
#[case::homing_backwards(&[], &[AxisSetup::default().homing(Homing::new(HomingMethod::Here, -1.0))], 1)]
#[case::position_window_below_zero(&[], &[AxisSetup::default().position_window(-1.0)], 1)]
#[case::a_feature_the_driver_has(&[Positioning, Speed], &[used_for(&[Speed])], 0)]
#[case::two_features_the_driver_lacks(&[Positioning], &[used_for(&[Positioning, Speed, Torque])], 2)]
#[case::no_feature(&[Positioning], &[used_for(&[])], 1)]
fn a_machine_starts_only_where_the_axis_driver_has_what_is_stated_of_it(
    #[case] had: &'static [AxisFeature],
    #[case] stated: &[AxisSetup],
    #[case] problems: usize,
) {
    match start(had, stated) {
        Ok(_) => assert_eq!(problems, 0),
        Err(StartError::Config(told)) => {
            assert_eq!(told.len(), problems, "{told:?}");
            assert!(told.iter().all(|problem| problem.contains(AXIS)), "{told:?}");
        }
        Err(other) => panic!("the start fails with {other}"),
    }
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
    let round = AxisCommand::MoveTo { position: 10.0, direction: Some(Direction::Positive) };
    let not_rotary = Reason::Axis(AxisRefusal::NotRotary);
    assert_eq!(outcome(&mut rig, round), Some(Outcome::Rejected(not_rotary)));
    assert_eq!(outcome(&mut rig, MOVE_TO), Some(Outcome::Applied));
}

// -- what an axis is used for --

/// Each row is what the driver has, what the machine states and what the axis then offers.
#[rstest]
#[case::nothing(&[], None, &[])]
#[case::what_the_driver_has(&[Positioning, Speed], None, &[Positioning, Speed])]
#[case::what_the_machine_states(&[Positioning, Speed], Some(&[Speed][..]), &[Speed])]
#[case::moves_to_positions(&[Positioning], None, &[Positioning])]
#[case::moves_by_distances(&[RelativePositioning], None, &[RelativePositioning])]
#[case::torque(&[Positioning, RelativePositioning, Speed, Torque], Some(&[Torque][..]), &[Torque])]
fn an_axis_accepts_the_commands_of_the_features_it_offers_and_those_that_need_none(
    #[case] had: &'static [AxisFeature],
    #[case] stated: Option<&'static [AxisFeature]>,
    #[case] offered: &[AxisFeature],
) {
    let stated: Vec<AxisSetup> = stated.map(used_for).into_iter().collect();
    let mut rig = start(had, &stated).unwrap();
    let described = |rig: &Rig, name: &str| {
        let description = &rig.port.description;
        description.targets[usize::from(description.target(name).expect("described"))].clone()
    };
    assert_eq!(described(&rig, AXIS).features, offered);

    for command in AxisCommand::ONE_OF_EACH {
        // No axis here is rotary.
        let command = match command {
            AxisCommand::MoveTo { .. } => MOVE_TO,
            other => other,
        };
        let is_offered = command.feature().is_none_or(|feature| offered.contains(&feature));
        let expected = if is_offered { Outcome::Applied } else { Outcome::Rejected(Reason::NoSuchCommand) };
        assert_eq!(outcome(&mut rig, command), Some(expected), "{command:?}");
    }

    let moves = offered.iter().any(|feature| [Positioning, RelativePositioning].contains(feature));
    for part in [MOVE_SPEED, MOVE_ACCELERATION] {
        assert_eq!(described(&rig, &setting(part)).writable, moves, "{part}");
        let written = rig.command(&setting(part), Value::Float(Some(5.0)));
        let expected = if moves { Outcome::Applied } else { Outcome::Rejected(Reason::ReadOnly) };
        assert_eq!(written, Some(expected), "{part}");
    }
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
        assert_eq!(rig.command(&setting(unset), Value::Float(Some(5.0))), Some(Outcome::Applied));
        assert_eq!(outcome(&mut rig, MOVE_TO), Some(Outcome::Applied), "{unset}");
    }
}

#[rstest]
#[case::of_one_axis(&[(1, 100)], (1, 100))]
#[case::of_two_axes(&[(1, 100), (5, 200)], (5, 100))]
fn a_number_held_to_a_quantity_of_axes_has_the_limits_all_of_them_have_for_it(
    #[case] axes: &[(i32, i32)],
    #[case] (lowest, highest): (i32, i32),
) {
    const NAME: &str = "WantedSpeed";
    let mut config = Config::new("plain", Duration::from_millis(1));
    let names: Vec<String> = (0..axes.len()).map(|axis| format!("{AXIS}{axis}")).collect();
    let signals = names.iter().map(|name| Signal::new(name, ())).collect();
    config.device(0, MODEL, Having(&[Positioning]), (), signals);
    let wanted = config.virtual_signal(NAME, 5).client_writable();
    for (name, (min, max)) in names.iter().zip(axes) {
        let axis = config.axis(name);
        config.limit(wanted, Quantity::Value, axis.limits_of(Quantity::Speed));
        config.limit(axis, Quantity::Speed, Limits::between(*min, *max));
    }
    let mut rig = Rig::start(config, ring![SimPlain]).unwrap();
    let held = &rig.port.description.targets[usize::from(wanted.id())];
    assert_eq!(held.limits_of(Quantity::Value), Some(Limits::between(lowest, highest)));
    for (value, expected) in [
        (lowest - 1, Outcome::Rejected(Reason::OutOfRange)),
        (lowest, Outcome::Applied),
        (highest, Outcome::Applied),
        (highest + 1, Outcome::Rejected(Reason::OutOfRange)),
    ] {
        assert_eq!(rig.command(NAME, Value::Integer(value.into())), Some(expected), "{value}");
    }
}

/// Only a virtual signal is held to the limits of an axis.
#[test]
fn a_devices_signal_held_to_the_limits_of_an_axis_stops_the_start() {
    let mut config = stating(&[Positioning], &[], &HIGHEST);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Position, axis.limits_of(Quantity::Speed));
    assert!(matches!(check(config), Err(StartError::Config(problems)) if problems.len() == 1));
}

#[test]
fn limits_stated_for_a_setting_of_an_axis_narrow_those_of_the_axis() {
    let mut config = stating(&[Positioning], &[], &HIGHEST);
    let speed = config.float_output(&setting(MOVE_SPEED));
    config.limit(speed, Quantity::Value, Limits::between(2, 50));
    let mut rig = Rig::start(config, ring![SimPlain]).unwrap();
    rig.step();
    assert_eq!(rig.reading(&setting(MOVE_SPEED)).value, Value::Float(Some(50.0)));
    let beyond = rig.command(&setting(MOVE_SPEED), Value::Float(Some(51.0)));
    assert_eq!(beyond, Some(Outcome::Rejected(Reason::OutOfRange)));
}
