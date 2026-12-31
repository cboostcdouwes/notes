use super::DriveUnderTest;
use crate::machine::Change::{self, Omit, State};
use crate::machine::{AT, AXIS as ONLY, Machine, command, controlword, move_to};
use crate::refused_at_the_start::is_refused;
use crate::set_up_at_the_start::{
    Object,
    Then::{self, *},
    a_start_with, is_written,
};
use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_machine_file::Families;
use ethercat_port::{AxisCommand, AxisFeature, AxisRefusal, AxisState, Outcome, Reason, Value};
use ethercat_testkit::{Rig, SimDevice};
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

    /// By Quick Stop.
    fn asks_to_stand(controlword: u16) -> bool {
        controlword == 0x0B
    }

    fn move_speed(module: &SimEcomodul) -> Option<u32> {
        module.setpoint_speed(AXIS)
    }

    const BRAKE: Option<fn(&mut SimEcomodul)> = Some(|module| module.quick_stop(AXIS));
    const HIDE_STATUS_BITS: Option<fn(&mut SimEcomodul, u16)> = Some(SimEcomodul::hide_status_bits);
}

#[rstest]
#[case::a_window(State("signal.Axis.position_window = 10"), &["Axis", "no position_window"])]
#[case::a_homing_without_acceleration(Omit("signal.Axis.homing.acceleration"), &["Axis", "acceleration"])]
#[case::a_second_speed_its_homing_does_not_use(State(r#"signal.Axis.homing.method = "here""#), &["Axis", "no zero_speed"])]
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

/// By the manual of the module. Its first axis has every object at the index CiA 402 gives it.
#[rstest]
#[case::the_homing(
    &[],
    // The speeds in increments per 64 s, the acceleration in 16 increments per second squared.
    &[
        ((0x6098, 0), Some(18)),
        ((0x6099, 1), Some(40_000 * 64)),
        ((0x6099, 2), Some(800 * 64)),
        ((0x609A, 0), Some(400_000 / 16)),
    ]
)]
#[case::its_scale(&[], &[((0x608F, 1), Some(8000))])]
#[case::a_travel(
    &[State("signal.Axis.limits.position.min = -5000")], &[((0x607D, 1), Some(-5000)), ((0x607D, 2), Some(500_000))]
)]
// Which switches the limits off.
#[case::no_travel(&[Omit("signal.Axis.limits.position")], &[((0x607D, 1), Some(0)), ((0x607D, 2), Some(0))])]
// One hexadecimal digit of the functions and one bit of the polarity for each input.
#[case::its_switches(
    &[State(
        "signal.Axis.inputs.positive_limit = { input = 1, normally_closed = false }\n\
         signal.Axis.inputs.negative_limit = { input = 3, normally_closed = true }\n\
         signal.Axis.inputs.reference = { input = 8, normally_closed = true }"
    )],
    &[((0x2169, 1), Some(0x5000_0403)), ((0x2170, 1), Some(0b1000_0100))]
)]
#[case::an_end_stop(
    &[
        State(r#"signal.Axis.homing.method = { stop = { at = "negative", at_index_pulse = false } }"#),
        Omit("signal.Axis.homing.zero_speed"),
        State("signal.Axis.end_stop = { current = 2000, time_ms = 100 }"),
    ],
    &[((0x6098, 0), Some(-17)), ((0x2699, 1), Some(2000)), ((0x2699, 2), Some(100))]
)]
#[case::no_end_stop(&[], &[((0x2699, 1), None), ((0x2699, 2), None)])]
fn an_ecomodul_is_set_up_with(#[case] changes: &[Change], #[case] objects: &[(Object, Option<i64>)]) {
    is_written::<Ecomodul>(changes, objects);
}

#[rstest]
#[case::another_number_of_axes(|module: &mut SimEcomodul| module.set_axis_count(4), NoStart)]
#[case::its_homing_method(|module: &mut SimEcomodul| module.refuse_write(0x6098, 0), NoStart)]
#[case::the_quick_stop_option(|module: &mut SimEcomodul| module.refuse_write(0x605A, 0), NoMotion)]
#[case::its_input_functions(|module: &mut SimEcomodul| module.forget(0x2169, 1), NoMotion)]
#[case::its_scale(|module: &mut SimEcomodul| module.forget(0x608F, 1), NoMotion)]
fn an_ecomodul_does_not_take(#[case] refuses: fn(&mut SimEcomodul), #[case] then: Then) {
    a_start_with::<Ecomodul>(None, refuses, then);
}

/// The drive takes a torque as a part of that current.
#[rstest]
#[case::stated(None, true)]
#[case::not_stated(Some(Omit("signal.Axis.rated_current")), false)]
fn an_ecomodul_has_a_torque_where_the_rated_current_is(#[case] change: Option<Change>, #[case] has: bool) {
    let machine = change.into_iter().fold(Machine::of::<Ecomodul>(), Machine::changed);
    let mut rig = machine.homed::<Ecomodul>();
    let description = &rig.port.description;
    let axis = &description.targets[usize::from(description.target(ONLY).expect("the axis"))];
    assert_eq!(axis.features.contains(&AxisFeature::Torque), has);
    let answer = command(&mut rig, AxisCommand::Torque { torque: 1.0 });
    let lacks_it = Outcome::Rejected(Reason::NoSuchCommand);
    assert_eq!(answer, Some(if has { Outcome::Applied } else { lacks_it }));
}

// -- its two axes --

const SECOND: &str = "Second";
const SECOND_AXIS: usize = 2;
/// From an object of its first axis to the same of the second.
const TO_THE_SECOND: u16 = 0x800;

fn with_both_axes() -> Machine {
    Machine::of::<Ecomodul>().changed(State(
        r#"device.0.axis.2.increments_per_revolution = 8000
signal.Second = { device = 0, kind = "axis", axis = 2 }
signal.Second.inputs.positive_limit = { input = 3, normally_closed = true }
signal.Second.limits.position = { min = 0, max = 500_000 }
signal.Second.limits.speed.max = 100_000
signal.Second.limits.acceleration.max = 500_000
signal.Second.homing = { switch_speed = 20_000, zero_speed = 800, acceleration = 400_000 }
signal.Second.homing.method = { limit_switch = { at = "positive", at_index_pulse = false } }"#,
    ))
}

fn module<R>(rig: &Rig, does: impl FnOnce(&mut SimEcomodul) -> R) -> R {
    rig.sim.with_device(AT, does)
}

fn commands(rig: &mut Rig, name: &str, given: AxisCommand) -> Option<Outcome> {
    rig.command(name, Value::AxisCommand(given))
}

fn homes_both(rig: &mut Rig) {
    for command in [AxisCommand::Enable, AxisCommand::Home] {
        for name in [ONLY, SECOND] {
            assert_eq!(commands(rig, name, command), Some(Outcome::Applied));
        }
        rig.steps(100);
    }
}

#[test]
fn each_axis_gets_its_own_settings_wherever_the_axis_switch_was_left() {
    let mut left_on_the_second = SimEcomodul::new();
    let second = left_on_the_second.sdo_read(0x3000, SECOND_AXIS as u8).unwrap();
    left_on_the_second.sdo_write(0x3001, 0, &second[..1]).unwrap();
    let rig = with_both_axes().started::<Ecomodul>(left_on_the_second).expect("the machine starts");
    let of_each = |index, sub| [AXIS, SECOND_AXIS].map(|axis| module(&rig, |module| module.switched(axis, index, sub)));
    assert_eq!(of_each(0x2169, 1), [0x3, 0x300]);
    assert_eq!(of_each(0x2170, 1), [0b0, 0b100]);
    let homing_speeds = [0, TO_THE_SECOND].map(|further| module(&rig, |module| module.sdo_read(0x6099 + further, 1)));
    assert_eq!(homing_speeds, [40_000u32, 20_000].map(|speed| Ok((speed * 64).to_le_bytes().to_vec())));
}

#[test]
fn an_axis_moves_on_through_a_fault_of_the_other() {
    let mut rig = with_both_axes().started::<Ecomodul>(Ecomodul::simulated(20)).expect("the machine starts");
    homes_both(&mut rig);
    for (name, end) in [(ONLY, 300_000), (SECOND, 200_000)] {
        assert_eq!(commands(&mut rig, name, move_to(end)), Some(Outcome::Applied));
    }
    rig.steps(50);
    module(&rig, |module| module.inject_fault(AXIS, 0x7305));
    rig.step_until("the second arrives", 1000, |rig| rig.axis(SECOND).state == AxisState::Idle);
    let [first, second] = [ONLY, SECOND].map(|name| rig.axis(name));
    assert_eq!((first.state, first.fault_code), (AxisState::Error, Some(0x7305)));
    assert_eq!((second.position, second.fault_code), (200_000, None));
    assert_eq!(rig.edges(&format!("{SECOND}.drive_fault")), (0, 0));
    assert!(first.position < 300_000);
}

#[test]
fn a_setting_that_one_axis_does_not_take_blocks_that_axis_alone() {
    let mut module = Ecomodul::simulated(20);
    module.refuse_write(0x605A + TO_THE_SECOND, 0);
    let mut rig = with_both_axes().started::<Ecomodul>(module).expect("the machine starts");
    for name in [ONLY, SECOND] {
        assert_eq!(commands(&mut rig, name, AxisCommand::Enable), Some(Outcome::Applied));
    }
    rig.steps(20);
    let unverified = Outcome::Rejected(Reason::Axis(AxisRefusal::SetupUnverified));
    assert_eq!(commands(&mut rig, SECOND, AxisCommand::Home), Some(unverified));
    assert_eq!(commands(&mut rig, ONLY, AxisCommand::Home), Some(Outcome::Applied));
}

#[test]
fn an_axis_without_a_signal_is_never_powered_and_still_tells_its_fault() {
    let mut rig = Machine::of::<Ecomodul>().homed::<Ecomodul>();
    let sent = rig.sim.outputs(AT);
    assert_eq!(controlword(&sent[sent.len() / 2..]), 0);
    assert!(!module(&rig, |module| module.powered(SECOND_AXIS)));
    module(&rig, |module| module.inject_fault(SECOND_AXIS, 0x2320));
    rig.steps(2);
    assert_eq!(rig.edges(&format!("ECOMODUL@{AT}.axis_{SECOND_AXIS}.drive_fault")), (1, 0));
}
