use super::DriveUnderTest;
use crate::machine::Change::{self, Omit, State};
use crate::refused_at_the_start::is_refused;
use ethercat_devices_axis::ix7nh::{Ix7nhFactory, SimIx7nh};
use ethercat_machine_file::Families;
use ethercat_realtime::HomingMethod;
use rstest::rstest;

#[derive(Debug, Clone, Copy)]
pub struct Ix7nh;

impl DriveUnderTest for Ix7nh {
    type Simulated = SimIx7nh;

    fn families() -> Families {
        Families::new().family(Ix7nhFactory)
    }

    const DEVICE: &'static str = r#"model = "iX7NH""#;
    const SIGNAL: &'static str = r#"
position_window = 1000
stopper = { torque_percent = 30, hold_ms = 100 }

[signal.Axis.homing]
method = { stop = { at = "negative", at_index_pulse = false } }
switch_speed = 50_000
zero_speed = 10_000
"#;
    const USED_BY_HOMINGS: &'static [&'static str] = &[
        "device.0.positive_limit = { input = 1, normally_closed = false }",
        "device.0.negative_limit = { input = 2, normally_closed = false }",
        "signal.Axis.stopper = { torque_percent = 30, hold_ms = 100 }",
    ];

    /// None at a home switch that is on to the end of the travel.
    const KINDS_OF_HOMING: usize = HomingMethod::KINDS - 1;

    fn simulated(homing_periods: u32) -> SimIx7nh {
        let mut drive = SimIx7nh::new();
        drive.homing_periods = homing_periods;
        drive
    }

    fn fault(drive: &mut SimIx7nh) {
        drive.inject_fault(0x51);
    }

    fn lose_power(drive: &mut SimIx7nh) {
        drive.drop_power();
    }

    fn fail_next_homing(drive: &mut SimIx7nh) {
        drive.fail_next_homing();
    }

    fn act(drive: &mut SimIx7nh, acts: bool) {
        drive.set_answering(acts);
    }

    fn powered(drive: &SimIx7nh) -> bool {
        drive.powered()
    }

    const OPEN_CIRCUIT: Option<fn(&mut SimIx7nh, bool)> = Some(SimIx7nh::set_sto_open);
    const HIDE_STATUS_BITS: Option<fn(&mut SimIx7nh, u16)> = Some(SimIx7nh::hide_status_bits);

    /// It still shows a homing as attained after it left the homing mode, so many times.
    fn behave(drive: &mut SimIx7nh, degree: u32) {
        drive.keep_homing_attained(degree);
    }
}

#[rstest]
#[case::no_window(Omit("signal.Axis.position_window"), &["Axis", "needs a position_window"])]
#[case::a_homing_it_does_not_have(
    State(r#"signal.Axis.homing.method = { home_switch_to_end = { on_side = "positive", reference = { index_pulse = "negative" } } }"#),
    &["Axis", "HomeSwitchToEnd"]
)]
#[case::a_stopper_missing(Omit("signal.Axis.stopper"), &["Axis", "needs stopper"])]
#[case::a_stopper_no_homing_uses(State(r#"signal.Axis.homing.method = "here""#), &["Axis", "no stopper"])]
#[case::a_stopper_without_torque(State("signal.Axis.stopper.torque_percent = 0"), &["Axis", "torque_percent"])]
#[case::a_stopper_not_held(State("signal.Axis.stopper.hold_ms = 0"), &["Axis", "hold_ms"])]
#[case::a_torque_in_its_steps(State("signal.Axis.stopper = { torque = 300, hold_ms = 100 }"), &["Axis", "torque"])]
#[case::a_stopper_in_its_own_table(State("device.0.stopper = { torque_percent = 30, hold_ms = 100 }"), &["position 0", "stopper"])]
#[case::an_input_below_its_first(State("device.0.negative_limit = { input = 0, normally_closed = true }"), &["limit switch"])]
#[case::an_input_beyond_its_last(State("device.0.positive_limit = { input = 7, normally_closed = true }"), &["limit switch"])]
#[case::two_switches_on_one_input(
    State("device.0.positive_limit = { input = 5, normally_closed = true }\ndevice.0.negative_limit = { input = 5, normally_closed = true }"),
    &["limit switch"]
)]
#[case::a_second_axis(State("signal.Other = { device = 0 }"), &["one signal"])]
fn an_ix7nh_does_not_start_with(#[case] change: Change, #[case] names: &[&str]) {
    is_refused::<Ix7nh>(change, names);
}
