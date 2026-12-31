//! A move by a distance on an axis whose driver states that its drive makes such a move itself:
//! what the cycle does with the command before that driver gets it. No drive
//! here moves by a distance, so its driver is a stand-in.

use ethercat_port::axis_part::{MOVE_ACCELERATION, MOVE_SPEED};
use ethercat_port::{AxisCommand, AxisFeature, AxisRefusal, AxisState, Limits, Outcome, Quantity, Reason, Value};
use ethercat_realtime::{AxisReading, Config, DriveCommand, Scale};
use ethercat_testkit::stated_axis::StatedAxis;
use ethercat_testkit::{Rig, ring};
use std::num::NonZeroI32;
use std::time::Duration;

const AXIS: &str = "Table";

/// An axis that stands there whatever it is commanded, in the drive's units.
fn standing_at(position: i32) -> StatedAxis {
    let driver = StatedAxis::with(&[AxisFeature::Positioning, AxisFeature::RelativePositioning]);
    driver.reads(AxisReading { state: AxisState::Idle, position, referenced: true, ..AxisReading::INITIAL });
    driver
}

/// The highest speed and acceleration the test's machine states, in the axis's unit.
const SPEED: i32 = 100;
const ACCELERATION: i32 = 1000;

/// The machine's configuration with the axis on `driver`, its highest speed and acceleration
/// stated.
fn with(driver: &StatedAxis) -> Config {
    let mut config = Config::new("moves by", Duration::from_millis(1));
    driver.add_to(&mut config, 0, &[AXIS]);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Speed, Limits::between(1, SPEED));
    config.limit(axis, Quantity::Acceleration, Limits::between(1, ACCELERATION));
    config
}

/// The machine started and stepped until the axis has reported where it stands.
fn started(config: Config, driver: &StatedAxis) -> Rig {
    let mut rig = Rig::start(config, ring![driver.clone()]).expect("the machine starts");
    rig.steps(2);
    rig
}

fn moves_of(driver: &StatedAxis) -> Vec<DriveCommand> {
    driver.given().into_iter().map(|(command, _)| command).collect()
}

fn by(distance: i32) -> AxisCommand {
    AxisCommand::MoveBy { distance: distance.into() }
}

fn outcome(rig: &mut Rig, command: AxisCommand) -> Option<Outcome> {
    rig.command(AXIS, Value::AxisCommand(command))
}

const OUT_OF_RANGE: Option<Outcome> = Some(Outcome::Rejected(Reason::OutOfRange));

#[test]
fn the_driver_gets_the_distance_in_the_drives_units_and_no_position() {
    let driver = standing_at(0);
    let mut config = with(&driver);
    let axis = config.axis(AXIS);
    // The drive counts ten to the unit, the other way round.
    config.convert(axis, Scale::new(NonZeroI32::new(-10).unwrap(), "mm"));
    let mut rig = started(config, &driver);
    assert_eq!(outcome(&mut rig, by(3)), Some(Outcome::Applied));
    assert_eq!(moves_of(&driver), [DriveCommand::MoveBy { distance: -30 }]);
}

#[test]
fn the_move_is_made_with_the_axis_two_settings_and_refused_while_one_holds_none() {
    let driver = standing_at(0);
    let mut config = Config::new("moves by", Duration::from_millis(1));
    driver.add_to(&mut config, 0, &[AXIS]);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Acceleration, Limits::between(1, ACCELERATION));
    let mut rig = started(config, &driver);

    let unset = Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SpeedNotStated)));
    assert_eq!(outcome(&mut rig, by(3)), unset);
    assert!(driver.given().is_empty());

    let written = rig.command(&format!("{AXIS}.{MOVE_SPEED}"), Value::Float(Some(7.0)));
    assert_eq!(written, Some(Outcome::Applied));
    assert_eq!(outcome(&mut rig, by(3)), Some(Outcome::Applied));
    let (_, rates) = driver.given()[0];
    let Value::Float(Some(acceleration)) = rig.reading(&format!("{AXIS}.{MOVE_ACCELERATION}")).value else {
        panic!("the acceleration setting holds no value");
    };
    assert_eq!(rates.map(|rates| (rates.speed, f64::from(rates.acceleration))), Some((7, acceleration)));
}

#[test]
fn a_move_that_ends_outside_the_axis_positions_is_rejected_and_does_not_reach_the_driver() {
    const STANDS_AT: i32 = 4;
    let travel = Limits::between(0, 12);
    let driver = standing_at(STANDS_AT);
    let mut config = with(&driver);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Position, travel);
    let mut rig = started(config, &driver);
    let left = travel.max.unwrap() as i32 - STANDS_AT;

    assert_eq!(outcome(&mut rig, by(left + 1)), OUT_OF_RANGE);
    assert_eq!(outcome(&mut rig, by(-STANDS_AT - 1)), OUT_OF_RANGE);
    assert!(driver.given().is_empty());
    assert_eq!(outcome(&mut rig, by(left)), Some(Outcome::Applied));
    // From the end of that move no further distance is left.
    rig.step();
    assert_eq!(outcome(&mut rig, by(1)), OUT_OF_RANGE);
    assert_eq!(outcome(&mut rig, by(i32::MAX)), OUT_OF_RANGE);
    assert_eq!(moves_of(&driver), [DriveCommand::MoveBy { distance: left }]);
}
