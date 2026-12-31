//! Moves, stops and disables that come close together, and drives that do not act on them, the same
//! behind every drive.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use crate::machine::{
    ANOTHER_AT, AT, AXIS, Machine, OneDrive, comes_to_rest, command, commanded, controlword, goes, move_to, set,
};
use ethercat_port::{AxisCommand, AxisRefusal, AxisState, Outcome, Reason, Value, axis_condition, axis_part};
use ethercat_realtime::DisableWhileMoving::{self, AtOnce, Refuse, StopFirst};
use ethercat_testkit::{Rig, axis_rules};
use rstest::rstest;

const FASTEST: i32 = 100_000;

fn moving<D: DriveUnderTest>(disable: DisableWhileMoving) -> Rig {
    let mut rig = Machine::of::<D>().disabling_in_motion(disable).homed::<D>();
    commanded(&mut rig, move_to(400_000));
    goes(&mut rig, FASTEST);
    rig
}

fn powered<D: DriveUnderTest>(rig: &Rig) -> bool {
    rig.sim.with_device(AT, |drive: &mut D::Simulated| D::powered(drive))
}

fn act<D: DriveUnderTest>(rig: &Rig, acts: bool) {
    rig.sim.with_device(AT, |drive: &mut D::Simulated| D::act(drive, acts));
}

#[rstest]
fn moves_sent_at_any_time_during_a_move_end_where_the_last_one_accepted_ends<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
) {
    let axis = axis_rules::MovedAxis {
        name: AXIS,
        positions: 0..=500_000,
        speeds: 5_000..=FASTEST,
        set_point_speed: &|rig| {
            let speed = rig.sim.with_device(AT, |drive: &mut D::Simulated| D::move_speed(drive));
            i32::try_from(speed?).ok()
        },
    };
    axis_rules::moves_sent_at_any_time_during_a_move(&|| Machine::of::<D>().homed::<D>(), &axis);
}

#[rstest]
fn a_move_sent_before_the_drive_acted_on_the_one_before_is_refused_as_busy<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
) {
    let mut rig = Machine::of::<D>().homed::<D>();
    let moves = (300_000, 200_000);
    axis_rules::a_move_sent_before_the_drive_acted_on_the_one_before_is_refused_as_busy(&mut rig, AXIS, moves, FASTEST);
}

#[rstest]
fn moves_replaced_again_and_again_are_not_given_up<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    // Three times as many periods as a drive has to act on a motion.
    const PERIODS: i32 = 300;
    let mut rig = Machine::of::<D>().homed::<D>();
    set(&mut rig, axis_part::MOVE_SPEED, 10_000.0);
    let mut accepted = 0;
    for period in 0..PERIODS {
        let id = rig.send(AXIS, Value::AxisCommand(move_to(400_000 + period)));
        rig.step();
        accepted += usize::from(rig.outcome(id).is_none());
    }
    assert!(accepted > 50, "{accepted}");
    assert_eq!(rig.edges(&format!("{AXIS}.{}", axis_condition::DRIVE_IGNORED_COMMAND)), (0, 0));
    assert_eq!(rig.axis(AXIS).state, AxisState::Moving);
}

#[rstest]
fn a_disable_and_an_enable_in_one_period_end_the_move_and_switch_the_stage_off_and_on<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
) {
    axis_rules::a_disable_and_an_enable_in_one_period_end_the_move(&mut moving::<D>(AtOnce), AXIS);
}

/// However long the axis brakes for a disable, it stays powered until it stands; one that does not
/// slow down is switched off in motion.
#[rstest]
#[case::it_brakes(true)]
#[case::it_goes_on(false)]
fn a_disable_waits_for_as_long_as_the_axis_slows_down(#[case] brakes: bool) {
    let mut rig = Machine::of::<OneDrive>().homed::<OneDrive>();
    // Two seconds from its highest speed: longer than an axis that goes on is waited for.
    set(&mut rig, axis_part::MOVE_ACCELERATION, 50_000.0);
    commanded(&mut rig, move_to(450_000));
    goes(&mut rig, FASTEST);
    act::<OneDrive>(&rig, brakes);
    commanded(&mut rig, AxisCommand::Disable);
    let mut waited = 0;
    let mut speed = rig.axis(AXIS).speed;
    while powered::<OneDrive>(&rig) && waited < 300 {
        speed = rig.axis(AXIS).speed;
        rig.step();
        waited += 1;
        // Switched off is the one thing it still does.
        if !brakes && controlword(&rig.sim.outputs(AT)) & 0x08 == 0 {
            act::<OneDrive>(&rig, true);
        }
    }
    assert!(!powered::<OneDrive>(&rig));
    match brakes {
        true => assert!(waited > 150 && speed == 0, "off after {waited} periods at {speed}"),
        false => assert!(waited < 150 && speed == FASTEST, "off after {waited} periods at {speed}"),
    }
}

#[rstest]
fn an_axis_whose_drive_ignores_a_stop_accepts_a_disable_also_where_one_in_motion_is_refused<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
) {
    let mut rig = moving::<D>(Refuse);
    act::<D>(&rig, false);
    axis_rules::an_axis_that_does_not_slow_down_for_a_stop_accepts_a_disable(&mut rig, AXIS);
    act::<D>(&rig, true);
    rig.steps(2);
    assert!(!powered::<D>(&rig));
}

#[rstest]
fn a_loss_of_control_in_a_move_brakes_the_axis_and_switches_it_off_whatever_a_disable_in_motion_does<
    D: DriveUnderTest,
>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
    #[values(StopFirst, Refuse, AtOnce)] disable: DisableWhileMoving,
) {
    const START: u16 = 1 << 4;
    let seen = axis_rules::DriveSeen {
        position: AT,
        another: ANOTHER_AT,
        powered: &powered::<D>,
        started_by: &|images| controlword(&images[usize::from(AT)]) & START != 0,
    };
    axis_rules::a_loss_of_control_ends_a_move(&|| moving::<D>(disable), AXIS, &seen);
}

#[rstest]
fn an_axis_that_was_stopped_goes_nowhere_until_it_is_moved<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let mut rig = moving::<D>(StopFirst);
    commanded(&mut rig, AxisCommand::Stop);
    comes_to_rest(&mut rig);
    let stands_at = rig.axis(AXIS).position;
    rig.steps(200);
    assert_eq!((rig.axis(AXIS).position, powered::<D>(&rig)), (stands_at, true));
    // Also where the drive had not been sent the move yet.
    rig.send(AXIS, Value::AxisCommand(move_to(10_000)));
    commanded(&mut rig, AxisCommand::Stop);
    rig.steps(200);
    assert_eq!(rig.axis(AXIS).position, stands_at);
    assert_eq!(command(&mut rig, move_to(10_000)), Some(Outcome::Applied));
    comes_to_rest(&mut rig);
    assert_eq!(rig.axis(AXIS).position, 10_000);
}

#[rstest]
fn a_reset_during_another_is_busy<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let mut rig = Machine::of::<D>().homed::<D>();
    rig.sim.with_device(AT, |drive: &mut D::Simulated| D::fault(drive));
    rig.steps(5);
    act::<D>(&rig, false);
    commanded(&mut rig, AxisCommand::ResetFault);
    let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(busy));
}
