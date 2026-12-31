//! Machine files that an axis does not start with, whatever its drive. What only one drive refuses
//! is a row of its own file in `drives`.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use crate::machine::Change::{self, Omit, State};
use crate::machine::Machine;
use ethercat_realtime::StartError;
use rstest::rstest;

/// The start fails before anything is written to the drive, and one of its problems names all of `names`.
#[track_caller]
pub fn is_refused<D: DriveUnderTest>(change: Change, names: &[&str]) {
    let (built, sim) = Machine::of::<D>().changed(change).built::<D>(D::simulated(1));
    let Err(StartError::Config(problems)) = built else { panic!("not refused for its configuration: {built:?}") };
    assert!(sim.sdo_writes().is_empty());
    assert!(problems.iter().any(|problem| names.iter().all(|name| problem.contains(name))), "{problems:?}");
}

#[rstest]
#[case::no_homing(Omit("signal.Axis.homing"), &["Axis", "homing"])]
#[case::a_homing_that_stands(State("signal.Axis.homing.switch_speed = 0"), &["Axis", "speed"])]
#[case::a_homing_backwards(State("signal.Axis.homing.switch_speed = -50"), &["Axis", "homing"])]
#[case::a_homing_that_stands_at_the_switch(State("signal.Axis.homing.zero_speed = 0"), &["Axis", "speed"])]
#[case::a_homing_without_its_second_speed(Omit("signal.Axis.homing.zero_speed"), &["Axis", "zero_speed"])]
#[case::a_homing_that_never_gains_speed(State("signal.Axis.homing.acceleration = 0"), &["Axis", "acceleration"])]
#[case::a_homing_key_there_is_none_of(State("signal.Axis.homing.zero = 10"), &["Axis", "zero"])]
#[case::no_highest_acceleration(Omit("signal.Axis.limits.acceleration"), &["Axis", "acceleration"])]
#[case::an_acceleration_beyond_32_bits(State("signal.Axis.limits.acceleration.max = 5_000_000_000"), &["Axis", "acceleration"])]
#[case::a_speed_beyond_32_bits(State("signal.Axis.limits.speed.max = 5_000_000_000"), &["Axis", "speed"])]
#[case::a_travel_without_an_end(State("signal.Axis.limits.position = { min = 0 }"), &["Axis", "position"])]
#[case::a_travel_without_a_start(State("signal.Axis.limits.position = { max = 9 }"), &["Axis", "position"])]
#[case::a_travel_that_ends_before_it_starts(State("signal.Axis.limits.position = { min = 9, max = -5 }"), &["Axis", "osition"])]
#[case::a_travel_of_one_position(State("signal.Axis.limits.position = { min = 9, max = 9 }"), &["Axis", "position"])]
#[case::a_travel_beyond_32_bits(State("signal.Axis.limits.position.max = 2_147_483_648"), &["Axis", "position"])]
#[case::a_window_below_zero(State("signal.Axis.position_window = -1"), &["Axis", "position window"])]
#[case::a_feature_no_drive_here_has(State(r#"signal.Axis.features = ["relative_positioning"]"#), &["Axis"])]
#[case::features_that_name_none(State("signal.Axis.features = []"), &["Axis", "feature"])]
#[case::a_feature_there_is_none_of(State(r#"signal.Axis.features = ["flying"]"#), &["Axis", "flying"])]
#[case::a_disable_there_is_none_of(State(r#"signal.Axis.disable_while_moving = "coast""#), &["Axis", "coast"])]
#[case::a_key_of_the_signal_there_is_none_of(State("signal.Axis.window = 1"), &["Axis", "window"])]
#[case::a_key_of_the_drive_there_is_none_of(State("device.0.window = 1"), &["position 0", "window"])]
#[case::a_setup_of_what_is_no_axis(
    State("device.1.position = 1\ndevice.1.model = \"EL1008\"\nsignal.Door = { device = 1, channel = 0, keeps_reference = true }"),
    &["Door"]
)]
#[case::features_of_what_is_no_axis(
    State("device.1.position = 1\ndevice.1.model = \"EL1008\"\nsignal.Door = { device = 1, channel = 0, features = [\"positioning\"] }"),
    &["Door"]
)]
#[case::a_profile_whose_moves_come_after_the_protection(
    State(
        "device.1.position = 1\ndevice.1.model = \"EL1008\"\ndevice.2.position = 2\ndevice.2.model = \"EL2008\"\n\
         signal.Lower = { device = 2, channel = 0 }\nsignal.Clear = { device = 1, channel = 0 }\n\
         function.A = { type = \"collision_protection\", axis = \"Axis\", partly_under = { from = 1, to = 2 }, lowers = \"Lower\", confirms_clear = \"Clear\" }\n\
         function.B = { type = \"move_profile\", axis = \"Axis\" }"
    ),
    &["B", "collision_protection"]
)]
fn no_axis_starts_with<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
    #[case] change: Change,
    #[case] names: &[&str],
) {
    is_refused::<D>(change, names);
}
