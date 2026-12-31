use super::DriveUnderTest;
use crate::machine::Change::{self, Omit, State};
use crate::machine::{AT, AXIS, Machine, comes_to_rest, commanded, controlword, goes, move_to};
use crate::refused_at_the_start::is_refused;
use crate::set_up_at_the_start::{
    Object,
    Then::{self, *},
    a_start_with, is_written,
};
use ethercat_devices_axis::ix7nh::{Ix7nhFactory, SimIx7nh};
use ethercat_machine_file::Families;
use ethercat_port::{AxisCommand, AxisState, axis_condition};
use ethercat_realtime::{HomingMethod, StartError};
use ethercat_testkit::Rig;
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

    /// An earlier program left a set-point in it, which nothing asks for now.
    fn simulated(homing_periods: u32) -> SimIx7nh {
        let mut drive = SimIx7nh::new();
        drive.leave_setpoint(300_000, 100_000, 500_000);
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

    /// By Halt.
    fn asks_to_stand(controlword: u16) -> bool {
        controlword & 1 << 8 != 0
    }

    fn move_speed(drive: &SimIx7nh) -> Option<u32> {
        drive.setpoint_speed_uu()
    }

    const OPEN_CIRCUIT: Option<fn(&mut SimIx7nh, bool)> = Some(SimIx7nh::set_sto_open);
    const HIDE_STATUS_BITS: Option<fn(&mut SimIx7nh, u16)> = Some(SimIx7nh::hide_status_bits);

    /// It still shows a homing as attained after it left the homing mode, so many times.
    fn behave(drive: &mut SimIx7nh, degree: u32) {
        drive.keep_homing_attained(degree);
    }
}

impl Ix7nh {
    /// Something pushes the axis there.
    pub fn is_pushed_to(drive: &mut SimIx7nh, position: i32) {
        drive.set_position_uu(position);
    }
}

#[rstest]
#[case::no_window(Omit("signal.Axis.position_window"), &["Axis", "needs a position_window"])]
#[case::a_window_of_nothing(State("signal.Axis.position_window = 0"), &["Axis", "needs a position_window"])]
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

const FUNCTION_OF_INPUT_1: u16 = 0x2200;
/// Input functions: travel prohibited while the switch is on, and the bit of a contact that opens.
const POSITIVE_LIMIT: i64 = 0x01;
const NEGATIVE_LIMIT: i64 = 0x02;
const OPENS: i64 = 0x8000;

/// By the manual of the drive, which holds its limit functions on inputs 1 and 2 when it is delivered.
#[rstest]
#[case::the_homing(&[], &[((0x6099, 1), Some(50_000)), ((0x6099, 2), Some(10_000)), ((0x6098, 0), Some(-3))])]
#[case::the_position_window(&[], &[((0x6067, 0), Some(1000))])]
#[case::a_stopper(&[], &[((0x2409, 0), Some(300)), ((0x240A, 0), Some(100))])]
#[case::a_stopper_with_a_decimal(&[State("signal.Axis.stopper.torque_percent = 12.5")], &[((0x2409, 0), Some(125))])]
#[case::no_stopper(
    &[State(r#"signal.Axis.homing.method = "here""#), Omit("signal.Axis.stopper")],
    &[((0x6098, 0), Some(35)), ((0x2409, 0), None), ((0x240A, 0), None)]
)]
#[case::a_travel(
    &[State("signal.Axis.limits.position.min = -5000")],
    &[((0x607D, 1), Some(-5000)), ((0x607D, 2), Some(500_000)), ((0x2400, 0), Some(3))]
)]
#[case::no_travel(&[Omit("signal.Axis.limits.position")], &[((0x607D, 1), None), ((0x607D, 2), None), ((0x2400, 0), Some(0))])]
#[case::no_torque_limit(&[], &[((0x6072, 0), Some(3000)), ((0x2110, 0), Some(1))])]
#[case::the_larger_torque_limit(
    &[State("signal.Axis.limits.torque = { min = -50, max = 120.5 }")], &[((0x6072, 0), Some(1205))]
)]
#[case::the_larger_torque_limit_backwards(
    &[State("signal.Axis.limits.torque = { min = -70, max = 50 }")], &[((0x6072, 0), Some(700))]
)]
#[case::its_limit_switches(
    &[State(
        "device.0.positive_limit = { input = 5, normally_closed = true }\n\
         device.0.negative_limit = { input = 6, normally_closed = false }"
    )],
    &[
        ((FUNCTION_OF_INPUT_1 + 4, 0), Some(OPENS | POSITIVE_LIMIT)),
        ((FUNCTION_OF_INPUT_1 + 5, 0), Some(NEGATIVE_LIMIT)),
    ]
)]
#[case::no_limit_switch(
    &[],
    &[
        ((FUNCTION_OF_INPUT_1, 0), Some(0)),
        ((FUNCTION_OF_INPUT_1 + 1, 0), Some(0)),
        ((FUNCTION_OF_INPUT_1 + 2, 0), None),
        ((FUNCTION_OF_INPUT_1 + 5, 0), None),
    ]
)]
#[case::nothing_at_its_encoder_output(&[], &[((0x2422, 0), None)])]
fn an_ix7nh_is_set_up_with(#[case] changes: &[Change], #[case] objects: &[(Object, Option<i64>)]) {
    is_written::<Ix7nh>(changes, objects);
}

#[rstest]
#[case::halt_option(None, |drive: &mut SimIx7nh| drive.refuse_write(0x605D, 0), NoMotion)]
#[case::use_of_the_travel(None, |drive: &mut SimIx7nh| drive.refuse_write(0x2400, 0), NoStart)]
#[case::maximum_torque(None, |drive: &mut SimIx7nh| drive.refuse_write(0x6072, 0), NoStart)]
#[case::maximum_torque_as_the_torque_limit(None, |drive: &mut SimIx7nh| drive.refuse_write(0x2110, 0), NoStart)]
#[case::a_limit_switch(
    Some(State("device.0.positive_limit = { input = 5, normally_closed = true }")),
    |drive: &mut SimIx7nh| drive.refuse_write(FUNCTION_OF_INPUT_1 + 4, 0),
    NoStart
)]
#[case::the_entries_an_axis_needs(None, |drive: &mut SimIx7nh| drive.max_tx_entries = 4, NoStart)]
fn an_ix7nh_does_not_take(#[case] change: Option<Change>, #[case] refuses: fn(&mut SimIx7nh), #[case] then: Then) {
    a_start_with::<Ix7nh>(change, refuses, then);
}

/// The axis works without them, and tells what it does not know.
#[rstest]
#[case::every_entry(|_: &mut SimIx7nh| (), true, true)]
#[case::no_inputs_entry(|drive: &mut SimIx7nh| drive.refuse_write(0x1A00, 7), false, true)]
#[case::six_entries_at_most(|drive: &mut SimIx7nh| drive.max_tx_entries = 6, false, true)]
#[case::no_error_code_entry(|drive: &mut SimIx7nh| drive.refuse_write(0x1A00, 6), false, false)]
fn an_ix7nh_may_report_less(
    #[case] refuses: fn(&mut SimIx7nh),
    #[case] tells_of_its_safety_circuit: bool,
    #[case] tells_the_code: bool,
) {
    let mut drive = Ix7nh::simulated(20);
    refuses(&mut drive);
    let mut rig = Machine::of::<Ix7nh>().started::<Ix7nh>(drive).expect("the machine starts");
    assert_eq!(rig.axis(AXIS).safe_torque_off, tells_of_its_safety_circuit.then_some(false));
    // The last is a fault the drive has no code for.
    for (code, known) in [(0x21, tells_the_code), (0, false)] {
        rig.sim.with_device(AT, |drive: &mut SimIx7nh| drive.inject_fault(code));
        rig.step();
        assert_eq!(rig.axis(AXIS).state, AxisState::Error);
        assert_eq!(rig.axis(AXIS).fault_code, known.then_some(code.into()));
    }
}

/// A setting that the drive keeps and takes at its next power-on is saved where it differs, by itself, and the
/// drive restarted: it runs on the old one until then, so there is no start.
#[rstest]
#[case::another_pulse_count(&[State("device.0.encoder_output_pulses = 2048")], |_: &mut SimIx7nh| (), &[(0x2422, 0)])]
#[case::the_same_pulse_count(
    &[State("device.0.encoder_output_pulses = 2048")], |drive: &mut SimIx7nh| drive.store_encoder_output(2048), &[]
)]
#[case::a_modulo_of_an_earlier_use(&[], |drive: &mut SimIx7nh| drive.store(0x240B, 0, &4u16.to_le_bytes()), &[(0x240B, 0)])]
fn an_ix7nh_restarts_to_take(#[case] changes: &[Change], #[case] prepare: fn(&mut SimIx7nh), #[case] saved: &[Object]) {
    const INDIVIDUAL_SAVING: u16 = 0x240E;
    let mut drive = Ix7nh::simulated(20);
    prepare(&mut drive);
    let machine = changes.iter().fold(Machine::of::<Ix7nh>(), |machine, change| machine.changed(*change));
    let (built, sim) = machine.built::<Ix7nh>(drive);
    assert_eq!(matches!(built, Err(StartError::Bus(_))), !saved.is_empty(), "{built:?}");
    let restarts = sim.with_device(AT, |drive: &mut SimIx7nh| {
        assert_eq!(drive.saved(), saved);
        drive.restarts()
    });
    assert_eq!(restarts, u32::from(!saved.is_empty()));
    let saving = sim.sdo_writes().into_iter().rev().find(|(_, index, ..)| *index == INDIVIDUAL_SAVING);
    assert_eq!(saving.map(|(.., bytes, _)| bytes), (!saved.is_empty()).then(|| vec![0, 0]));
}

// -- how it is asked to stand, and to leave a fault --

const FAULT_RESET: u16 = 1 << 7;

fn drive<R>(rig: &Rig, does: impl FnOnce(&mut SimIx7nh) -> R) -> R {
    rig.sim.with_device(AT, does)
}

/// The controlwords of the next periods.
fn sent_in(rig: &mut Rig, periods: usize) -> Vec<u16> {
    rig.sim.record();
    rig.steps(periods);
    rig.sim.recorded().iter().map(|images| controlword(&images[usize::from(AT)])).collect()
}

fn is_halted(rig: &Rig) -> bool {
    Ix7nh::asks_to_stand(controlword(&rig.sim.outputs(AT)))
}

/// In the mode of moves it would go to the set-point it still holds.
#[test]
fn a_homing_that_is_stopped_is_halted_in_the_mode_of_homings() {
    const HOMING: u8 = 6;
    let mut rig = Machine::of::<Ix7nh>().started::<Ix7nh>(Ix7nh::simulated(200)).expect("the machine starts");
    commanded(&mut rig, AxisCommand::Enable);
    rig.step_until("the axis is on", 100, |rig| rig.axis(AXIS).state == AxisState::NotHomed);
    commanded(&mut rig, AxisCommand::Home);
    goes(&mut rig, 1);
    commanded(&mut rig, AxisCommand::Stop);
    assert_eq!((is_halted(&rig), rig.sim.outputs(AT)[18]), (true, HOMING));
}

/// An axis that was stopped is halted for as long as it is on, and not while it is off, whether a client or
/// its safety circuit switched it off.
#[rstest]
#[case::by_a_disable(|rig: &mut Rig| commanded(rig, AxisCommand::Disable))]
#[case::by_its_safety_circuit(|rig: &mut Rig| {
    drive(rig, |drive| drive.set_sto_open(true));
    rig.steps(5);
    drive(rig, |drive| drive.set_sto_open(false));
})]
fn a_stopped_axis_is_halted_again_once_it_is_back_on(#[case] switches_off: fn(&mut Rig)) {
    let mut rig = Machine::of::<Ix7nh>().homed::<Ix7nh>();
    commanded(&mut rig, move_to(400_000));
    goes(&mut rig, 50_000);
    commanded(&mut rig, AxisCommand::Stop);
    comes_to_rest(&mut rig);
    assert!(is_halted(&rig));
    switches_off(&mut rig);
    rig.steps(5);
    assert!(!is_halted(&rig));
    commanded(&mut rig, AxisCommand::Enable);
    rig.step_until("the axis is on", 100, |rig| drive(rig, |drive| drive.powered()));
    rig.steps(2);
    assert!(is_halted(&rig));
}

/// One that is halted stays enabled under an open circuit until it is sent this.
#[test]
fn the_first_word_after_the_safety_circuit_opened_is_shutdown() {
    const SHUTDOWN: u16 = 0x06;
    let mut rig = Machine::of::<Ix7nh>().homed::<Ix7nh>();
    commanded(&mut rig, move_to(400_000));
    goes(&mut rig, 50_000);
    commanded(&mut rig, AxisCommand::Stop);
    comes_to_rest(&mut rig);
    drive(&rig, |drive| drive.set_sto_open(true));
    // The driver learns of the open circuit from this exchange.
    rig.step();
    assert_eq!(sent_in(&mut rig, 1), [SHUTDOWN]);
}

#[test]
fn a_reset_during_the_fault_reaction_is_sent_once_the_drive_is_in_its_fault() {
    let mut rig = Machine::of::<Ix7nh>().homed::<Ix7nh>();
    drive(&rig, |drive| drive.react_to_fault(0x21));
    rig.step();
    commanded(&mut rig, AxisCommand::ResetFault);
    assert!(sent_in(&mut rig, 5).iter().all(|word| word & FAULT_RESET == 0));
    drive(&rig, |drive| drive.inject_fault(0x21));
    let resets = sent_in(&mut rig, 5).iter().filter(|word| **word & FAULT_RESET != 0).count();
    assert_eq!(resets, 1);
    assert_eq!(rig.axis(AXIS).state, AxisState::Disabled);
}

/// It keeps the bit for good, where [`DriveUnderTest::behave`] has it for some homings.
#[test]
fn a_homing_whose_attained_bit_never_falls_is_given_up() {
    let mut simulated = Ix7nh::simulated(20);
    simulated.keep_homing_attained(u32::MAX);
    let mut rig = Machine::of::<Ix7nh>().started::<Ix7nh>(simulated).expect("the machine starts");
    commanded(&mut rig, AxisCommand::Enable);
    rig.step_until("the axis is on", 100, |rig| rig.axis(AXIS).state == AxisState::NotHomed);
    commanded(&mut rig, AxisCommand::Home);
    comes_to_rest(&mut rig);
    assert_eq!((rig.axis(AXIS).state, rig.axis(AXIS).referenced), (AxisState::Error, false));
    assert_eq!(rig.edges(&format!("{AXIS}.{}", axis_condition::DRIVE_IGNORED_COMMAND)), (1, 0));
}
