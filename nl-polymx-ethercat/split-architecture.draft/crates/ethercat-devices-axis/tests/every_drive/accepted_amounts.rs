//! Between which bounds an axis takes an amount, by what its machine states.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use crate::machine::{AXIS, Machine, OneDrive, comes_to_rest, command, commanded, move_to, set};
use ethercat_port::{AxisCommand, AxisRefusal, Limits, Outcome, Quantity, Reason, TargetInfo, Value, axis_part};
use ethercat_testkit::Rig;
use rstest::rstest;

fn described<'a>(rig: &'a Rig, name: &str) -> &'a TargetInfo {
    let description = &rig.port.description;
    &description.targets[usize::from(description.target(name).expect("the machine has it"))]
}

fn from_its_lowest(limits: Limits) -> [f64; 2] {
    [limits.min.unwrap(), limits.max.unwrap()]
}

/// A speed has a direction, and its limits none.
fn either_way(limits: Limits) -> [f64; 2] {
    [-limits.max.unwrap(), limits.max.unwrap()]
}

/// A client's amount is accepted at the bounds the axis is described with, and out of range one beyond them.
#[rstest]
#[case::a_position(Quantity::Position, from_its_lowest, "", |position| Value::AxisCommand(AxisCommand::MoveTo { position, direction: None }))]
#[case::a_speed(Quantity::Speed, either_way, "", |speed| Value::AxisCommand(AxisCommand::Speed { speed }))]
#[case::a_torque(Quantity::Torque, from_its_lowest, "", |torque| Value::AxisCommand(AxisCommand::Torque { torque }))]
#[case::the_speed_of_its_moves(Quantity::Speed, from_its_lowest, ".move_speed", |speed| Value::Float(Some(speed)))]
#[case::the_acceleration_of_its_moves(Quantity::Acceleration, from_its_lowest, ".move_acceleration", |amount| Value::Float(Some(amount)))]
fn an_amount_beyond_a_limit_is_out_of_range(
    #[case] quantity: Quantity,
    #[case] bounds: fn(Limits) -> [f64; 2],
    #[case] part: &str,
    #[case] sent: fn(f64) -> Value,
) {
    let stated = "signal.Axis.limits.torque = { min = -50, max = 200 }";
    let mut rig = Machine::of::<OneDrive>().with(stated).homed::<OneDrive>();
    let [lowest, highest] = bounds(described(&rig, AXIS).limits_of(quantity).expect("the axis has limits"));
    let name = format!("{AXIS}{part}");
    for (bound, beyond) in [(lowest, lowest - 1.0), (highest, highest + 1.0)] {
        assert_eq!(rig.command(&name, sent(beyond)), Some(Outcome::Rejected(Reason::OutOfRange)), "{beyond}");
        assert_eq!(rig.command(&name, sent(bound)), Some(Outcome::Applied), "{bound}");
        commanded(&mut rig, AxisCommand::Stop);
        comes_to_rest(&mut rig);
    }
}

#[rstest]
fn without_a_highest_speed_an_axis_moves_once_a_speed_is_written<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
) {
    let mut rig = Machine::of::<D>().without("signal.Axis.limits.speed").homed::<D>();
    let refused = Outcome::Rejected(Reason::Axis(AxisRefusal::SpeedNotStated));
    assert_eq!(command(&mut rig, move_to(5000)), Some(refused));
    set(&mut rig, axis_part::MOVE_SPEED, 20_000.0);
    commanded(&mut rig, move_to(5000));
    comes_to_rest(&mut rig);
    assert_eq!(rig.axis(AXIS).position, 5000);
}
