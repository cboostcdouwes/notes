use super::DriveUnderTest;
use crate::machine::Change::{self, Omit, State};
use crate::machine::Machine;
use crate::refused_at_the_start::is_refused;
use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_machine_file::Families;
use rstest::rstest;

/// The first of its two axes.
#[derive(Debug, Clone, Copy)]
pub struct Ecomodul;

const AXIS: usize = 1;

impl DriveUnderTest for Ecomodul {
    type Simulated = SimEcomodul;

    fn families() -> Families {
        Families::new().family(EcomodulFactory)
    }

    const DEVICE: &'static str = r#"model = "ECOMODUL"
axis.1.increments_per_revolution = 8000"#;
    const SIGNAL: &'static str = r#"
axis = 1
rated_current = 2000
inputs.positive_limit = { input = 1, normally_closed = false }

[signal.Axis.homing]
method = { limit_switch = { at = "positive", at_index_pulse = false } }
switch_speed = 40_000
zero_speed = 800
acceleration = 400_000
"#;
    const USED_BY_HOMINGS: &'static [&'static str] = &[
        "signal.Axis.inputs.positive_limit = { input = 1, normally_closed = false }",
        "signal.Axis.inputs.negative_limit = { input = 2, normally_closed = false }",
        "signal.Axis.inputs.reference = { input = 3, normally_closed = false }",
        "signal.Axis.end_stop = { current = 1000, time_ms = 100 }",
    ];

    fn simulated(homing_periods: u32) -> SimEcomodul {
        let mut module = SimEcomodul::new();
        module.homing_periods = homing_periods;
        module
    }

    fn fault(module: &mut SimEcomodul) {
        module.inject_fault(AXIS, 0x7305);
    }

    fn lose_power(module: &mut SimEcomodul) {
        module.drop_power(AXIS);
    }

    fn fail_next_homing(module: &mut SimEcomodul) {
        module.fail_next_homing(AXIS);
    }

    fn act(module: &mut SimEcomodul, acts: bool) {
        module.set_answering(acts);
    }

    fn powered(module: &SimEcomodul) -> bool {
        module.powered(AXIS)
    }

    const BRAKE: Option<fn(&mut SimEcomodul)> = Some(|module| module.quick_stop(AXIS));
    const HIDE_STATUS_BITS: Option<fn(&mut SimEcomodul, u16)> = Some(SimEcomodul::hide_status_bits);
}

#[rstest]
#[case::a_window(State("signal.Axis.position_window = 10"), &["Axis", "no position_window"])]
#[case::a_homing_without_acceleration(Omit("signal.Axis.homing.acceleration"), &["Axis", "acceleration"])]
#[case::a_speed_beyond_its_object(State("signal.Axis.limits.speed.max = 8_388_608"), &["Axis", "speed"])]
#[case::a_homing_speed_beyond_its_object(State("signal.Axis.homing.switch_speed = 8_388_608"), &["Axis", "speed"])]
#[case::an_end_stop_missing(
    State(r#"signal.Axis.homing.method = { stop = { at = "negative", at_index_pulse = true } }"#),
    &["Axis", "needs end_stop"]
)]
#[case::an_end_stop_no_homing_uses(State("signal.Axis.end_stop = { current = 2000, time_ms = 100 }"), &["Axis", "no end_stop"])]
#[case::an_end_stop_current_beyond_its_object(
    State("signal.Axis.end_stop = { current = 16_384, time_ms = 100 }"),
    &["Axis", "end stop current"]
)]
#[case::an_end_stop_time_beyond_its_object(
    State("signal.Axis.end_stop = { current = 2000, time_ms = 1024 }"),
    &["Axis", "end stop time"]
)]
#[case::no_rated_current(State("signal.Axis.rated_current = 0"), &["Axis", "rated_current"])]
#[case::a_rated_current_beyond_its_object(State("signal.Axis.rated_current = 16_384"), &["Axis", "rated_current"])]
#[case::a_torque_with_one_end(State("signal.Axis.limits.torque = { max = 10 }"), &["Axis", "torque"])]
#[case::a_torque_beyond_its_object(State("signal.Axis.limits.torque = { min = -70_000, max = 10 }"), &["Axis", "torque"])]
#[case::an_input_below_its_first(State("signal.Axis.inputs.positive_limit.input = 0"), &["Axis", "positive_limit"])]
#[case::an_input_beyond_its_last(State("signal.Axis.inputs.positive_limit.input = 9"), &["Axis", "positive_limit"])]
#[case::two_switches_on_one_input(
    State("signal.Axis.inputs.reference = { input = 1, normally_closed = true }"),
    &["Axis", "positive_limit", "reference"]
)]
#[case::no_increments(State("device.0.axis.1.increments_per_revolution = 0"), &["Axis", "increments_per_revolution"])]
#[case::increments_beyond_its_object(
    State("device.0.axis.1.increments_per_revolution = 2_147_483_648"),
    &["Axis", "increments_per_revolution"]
)]
#[case::a_key_no_axis_table_has(State("device.0.axis.1.increments = 8000"), &["position 0", "increments"])]
#[case::a_switch_in_the_axis_table(
    State("device.0.axis.1.inputs = { positive_limit = { input = 1, normally_closed = false } }"),
    &["position 0", "inputs"]
)]
#[case::a_motor_in_the_axis_table(State("device.0.axis.1.rated_current = 2000"), &["position 0", "rated_current"])]
#[case::an_end_stop_in_the_axis_table(
    State("device.0.axis.1.end_stop = { current = 2000, time_ms = 100 }"),
    &["position 0", "end_stop"]
)]
#[case::an_axis_it_does_not_have(State("signal.Axis.axis = 3"), &["Axis", "axis 3"])]
#[case::a_table_for_an_axis_it_does_not_have(State("device.0.axis.3.increments_per_revolution = 8000"), &["axis.3"])]
#[case::a_table_for_an_axis_without_a_signal(State("device.0.axis.2.increments_per_revolution = 8000"), &["axis 2"])]
#[case::an_axis_without_a_table(State("signal.Other = { device = 0, axis = 2 }"), &["Other", "axis 2"])]
#[case::two_signals_on_one_axis(State("signal.Other = { device = 0, axis = 1 }"), &["Other", "axis 1"])]
fn an_ecomodul_does_not_start_with(#[case] change: Change, #[case] names: &[&str]) {
    is_refused::<Ecomodul>(change, names);
}

/// The highest number each of its objects holds, as its manual gives it.
#[test]
fn an_ecomodul_starts_with_the_highest_numbers_its_objects_hold() {
    let machine = Machine::of::<Ecomodul>().changed(State(
        "signal.Axis.homing.method = { stop = { at = \"negative\", at_index_pulse = true } }\n\
         signal.Axis.homing.switch_speed = 8_388_607\n\
         signal.Axis.limits.speed.max = 8_388_607\n\
         signal.Axis.end_stop = { current = 16_383, time_ms = 1023 }\n\
         signal.Axis.rated_current = 16_383\n\
         signal.Axis.inputs.positive_limit.input = 8\n\
         device.0.axis.1.increments_per_revolution = 2_147_483_647",
    ));
    let (built, _) = machine.built::<Ecomodul>(SimEcomodul::new());
    assert!(built.is_ok(), "{built:?}");
}
