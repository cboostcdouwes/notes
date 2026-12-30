//! The iX7NH driver on a simulated ring, through the cycle: startup, homing, moves, stops,
//! faults and a bus failure.

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_devices_axis::ix7nh::{Ix7nhFactory, SimIx7nh};
use ethercat_port::axis_part::{
    FAULT_CODE, HELD, MOVE_ACCELERATION, MOVE_END, MOVE_SPEED, POSITION, REFERENCED,
    SAFE_TORQUE_OFF, SPEED,
    TORQUE,
};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, CommandId, Direction, Limits, NotReached, Outcome,
    Quantity, Reading, Reason, TargetInfo, TargetKind, Value, axis_condition,
};
use ethercat_machine_file::{Families, FunctionBlockTypes, LoadError, Machine};
use ethercat_realtime::functions::utility::{PROTECTION_BYPASSED, fallback, move_profile};
use ethercat_realtime::{
    AxisMode, AxisReading, AxisSetup, Config, DisableWhileMoving, Homing, HomingMethod, Identity,
    OUTPUTS_LET_GO_AFTER, Refusal, Scale, Side, SimDevice, StartError, SwitchReference,
};
use ethercat_testkit::{CountingAllocator, Rig, axis_rules, ring};
use std::num::{NonZeroI32, NonZeroU32};
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const SLIDE: &str = include_str!("machines/slide.toml");
const DOOR: u16 = 1;
const DRIVE: u16 = 2;
/// The drive's units per millimetre of the slide: the test machine's own fact, which its
/// conversion carries.
const UU_PER_MM: i32 = 1000;

fn families() -> Families {
    Families::new().family(Terminals).family(Ix7nhFactory)
}

const DOOR_STOPS_SLIDE: &str = "DoorStopsSlide";

/// The travel the test machine states for its slide, in millimetres.
const TRAVEL_MM: Limits = Limits {
    min: Some(10.0),
    max: Some(500.0),
};

/// The slide's travel in the drive's units.
fn travel_uu() -> Limits {
    let uu = |mm: Option<f64>| mm.map(|mm| mm * f64::from(UU_PER_MM));
    Limits {
        min: uu(TRAVEL_MM.min),
        max: uu(TRAVEL_MM.max),
    }
}

fn mm() -> Scale {
    Scale::new(NonZeroI32::new(UU_PER_MM).unwrap(), "mm")
}

/// The highest speed and acceleration the test machine states for its slide, in mm/s and mm/s².
const SPEED_MAX_MM: i64 = 400;
const ACCELERATION_MAX_MM: i64 = 2000;

/// How the test machine's slide finds its reference and how close to a target counts as there,
/// with speeds and distances `per_mm` to the millimetre.
fn slide_setup(per_mm: u32) -> AxisSetup {
    AxisSetup::default()
        .homing(homing(INTO_THE_NEGATIVE_STOP, per_mm))
        .position_window(per_mm)
}

const INTO_THE_NEGATIVE_STOP: HomingMethod = HomingMethod::Stop {
    at: Side::Negative,
    at_index_pulse: false,
};

fn homing(method: HomingMethod, per_mm: u32) -> Homing {
    Homing::new(method, 50 * per_mm).zero_speed(10 * per_mm)
}

/// The configuration a machine file gives with the test's device models: every signal in its
/// device's values, and nothing stated about the slide.
fn file(machine: &str) -> Config {
    ethercat_machine_file::config(machine, &families()).expect("the machine file loads")
}

/// States the slide's highest speed and acceleration, each `per_unit` to the millimetre.
fn state_speeds(config: &mut Config, per_unit: i64) {
    let slide = config.axis("Slide");
    let up_to = |max: i64| Limits {
        min: None,
        max: Some((max * per_unit) as f64),
    };
    config.limit(slide, Quantity::Speed, up_to(SPEED_MAX_MM));
    config.limit(slide, Quantity::Acceleration, up_to(ACCELERATION_MAX_MM));
}

/// A machine file's configuration with the slide's speeds stated in the drive's units, and no
/// travel.
fn without_travel(machine: &str) -> Config {
    let mut config = file(machine);
    let slide = config.axis("Slide");
    config.configure(slide, slide_setup(UU_PER_MM.unsigned_abs()));
    state_speeds(&mut config, UU_PER_MM.into());
    config
}

/// A machine file's configuration with the slide's travel and speeds stated in the drive's
/// units.
fn in_device_values(machine: &str) -> Config {
    let mut config = without_travel(machine);
    let slide = config.axis("Slide");
    config.limit(slide, Quantity::Position, travel_uu());
    config
}

/// A machine file's configuration with the slide commanded, read and limited in millimetres.
fn devices(machine: &str) -> Config {
    devices_set_up(machine, slide_setup(1))
}

/// As `devices`, with what the machine states about the slide given.
fn devices_set_up(machine: &str, setup: AxisSetup) -> Config {
    let mut config = file(machine);
    let slide = config.axis("Slide");
    config.convert(slide, mm());
    config.configure(slide, setup);
    config.limit(slide, Quantity::Position, TRAVEL_MM);
    state_speeds(&mut config, 1);
    config
}

/// A machine file's configuration with a function that stops the slide in every period that
/// doesn't read the door closed.
fn config(machine: &str) -> Config {
    config_set_up(machine, slide_setup(1))
}

fn config_set_up(machine: &str, setup: AxisSetup) -> Config {
    let mut config = devices_set_up(machine, setup);
    let (door, slide) = (config.input("DoorClosed"), config.axis("Slide"));
    config.on_cycle(DOOR_STOPS_SLIDE, move |io| {
        if io.read(door) != Some(true) {
            io.stop(slide);
        }
    });
    config
}

/// The slide's ring with the drive prepared by `prepare`, under any configuration.
fn start_on(config: Config, prepare: impl FnOnce(&mut SimIx7nh)) -> Result<Rig, StartError> {
    let mut drive = SimIx7nh::new();
    prepare(&mut drive);
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL1008"), drive];
    Rig::start(config, ring)
}

/// A machine file with the door function, on the slide's ring.
fn start(machine: &str, prepare: impl FnOnce(&mut SimIx7nh)) -> Result<Rig, StartError> {
    start_on(config(machine), prepare)
}

fn drive<R>(rig: &Rig, f: impl FnOnce(&mut SimIx7nh) -> R) -> R {
    rig.sim.with_device::<SimIx7nh, _>(DRIVE, f)
}

fn set_door(rig: &Rig, closed: bool) {
    rig.sim
        .with_device::<SimTerminal, _>(DOOR, |terminal| terminal.set_input(0, closed));
}

/// A started machine with the door closed and the drive prepared by `prepare`.
fn started(prepare: impl FnOnce(&mut SimIx7nh)) -> Rig {
    started_on(SLIDE, prepare)
}

fn started_on(machine: &str, prepare: impl FnOnce(&mut SimIx7nh)) -> Rig {
    started_with(config(machine), prepare)
}

/// Started, with the door closed and the power stage on.
fn started_with(config: Config, prepare: impl FnOnce(&mut SimIx7nh)) -> Rig {
    let mut rig = switched_off(config, prepare);
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    rig
}

/// Started, with the door closed and the power stage as the start leaves it.
fn switched_off(config: Config, prepare: impl FnOnce(&mut SimIx7nh)) -> Rig {
    let mut rig = start_on(config, prepare).expect("the machine starts");
    set_door(&rig, true);
    rig.steps(2);
    rig
}

fn axis(rig: &Rig) -> AxisReading {
    rig.axis("Slide")
}

/// A command as a client gives it. A move comes with the speed and the acceleration its group
/// writes to the axis's settings before it, in the unit the axis is shown in.
#[derive(Debug, Clone, Copy)]
struct Given {
    command: AxisCommand,
    rates: Option<(i64, i64)>,
}

impl From<AxisCommand> for Given {
    fn from(command: AxisCommand) -> Given {
        Given {
            command,
            rates: None,
        }
    }
}

fn setting(part: &str) -> String {
    format!("Slide.{part}")
}

/// Queues a command for the slide, a move's speed and acceleration before it, so that one
/// cycle takes them together. The ids of the writes to the settings, and of the command.
fn send(rig: &mut Rig, given: impl Into<Given>) -> (Vec<CommandId>, CommandId) {
    let given = given.into();
    let rates = given.rates.map(|(speed, acceleration)| [(MOVE_SPEED, speed), (MOVE_ACCELERATION, acceleration)]);
    let written = rates.into_iter().flatten().map(|(part, rate)| {
        // A rate no setting's number holds is beyond every limit.
        let rate = i32::try_from(rate).unwrap_or(i32::MAX);
        rig.send(&setting(part), Value::Decimal(Some(rate.into())))
    });
    let written = written.collect();
    (written, rig.send("Slide", Value::AxisCommand(given.command)))
}

/// Gives the slide a command and steps until its outcome is there. Where a write to a setting
/// that came with it was rejected, that rejection.
fn command(rig: &mut Rig, given: impl Into<Given>) -> Option<Outcome> {
    let (written, id) = send(rig, given);
    for _ in 0..2 {
        rig.step();
        if rig.outcome(id).is_some() {
            break;
        }
    }
    let rejected = |id: &CommandId| rig.outcome(*id).filter(|outcome| *outcome != Outcome::Applied);
    written.iter().find_map(rejected).or(rig.outcome(id))
}

fn move_to(position_mm: i32, speed_mm_s: u32) -> Given {
    let to = AxisCommand::MoveTo {
        position: position_mm.into(),
        direction: None,
    };
    Given {
        command: to,
        rates: Some((speed_mm_s.into(), 500)),
    }
}

fn homed() -> Rig {
    let mut rig = started(|_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    rig
}

/// Homed, and moving towards 300 mm at 100 mm/s.
fn moving() -> Rig {
    let mut rig = homed();
    assert_eq!(command(&mut rig, move_to(300, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| {
        axis(rig).speed >= 50
    });
    rig
}

fn controlword(image: &[u8]) -> u16 {
    u16::from_le_bytes([image[0], image[1]])
}

const START: u16 = 1 << 4;
const HALT: u16 = 1 << 8;
const FAULT_RESET: u16 = 1 << 7;

// -- startup --

#[test]
fn a_drive_that_takes_every_mapping_entry_reports_safe_torque_off_and_its_alarm_code() {
    let mut rig = started(|_| ());
    assert_eq!(axis(&rig).safe_torque_off, Some(false));
    drive(&rig, |drive| drive.inject_fault(0x21));
    rig.step();
    assert_eq!(axis(&rig).fault_code, Some(0x21));
}

#[test]
fn a_drive_that_refuses_the_digital_inputs_entry_starts_and_reports_safe_torque_off_unknown() {
    let mut rig = started(|drive| drive.refuse_write(0x1A00, 7));
    assert_eq!(axis(&rig).safe_torque_off, None);
    drive(&rig, |drive| drive.inject_fault(0x21));
    rig.step();
    assert_eq!(axis(&rig).fault_code, Some(0x21));
}

#[test]
fn a_drive_that_refuses_the_error_code_entry_starts_and_reports_a_fault_without_its_code() {
    let mut rig = started(|drive| drive.refuse_write(0x1A00, 6));
    assert_eq!(axis(&rig).safe_torque_off, None);
    drive(&rig, |drive| drive.inject_fault(0x21));
    rig.step();
    assert_eq!(axis(&rig).state, AxisState::Error);
    assert_eq!(axis(&rig).fault_code, None);
}

#[test]
fn a_drive_that_refuses_the_seven_entry_count_keeps_the_alarm_code() {
    let mut rig = started(|drive| drive.max_tx_entries = 6);
    assert_eq!(axis(&rig).safe_torque_off, None);
    drive(&rig, |drive| drive.inject_fault(0x21));
    rig.step();
    assert_eq!(axis(&rig).fault_code, Some(0x21));
}

#[test]
fn a_drive_that_refuses_the_five_entry_count_stops_the_start_naming_the_device() {
    let error = start(SLIDE, |drive| drive.max_tx_entries = 4)
    .err()
    .expect("the start fails");
    let StartError::Bus(message) = error else {
        panic!("expected a bus error, got {error:?}");
    };
    assert!(message.contains(&format!("position {DRIVE}")), "{message}");
}

#[test]
fn a_drive_whose_halt_option_cant_be_verified_starts_and_refuses_motion() {
    let mut rig = started(|drive| drive.refuse_write(0x605D, 0));
    assert_eq!(
        command(&mut rig, AxisCommand::Home),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SetupUnverified)))
    );
}

// -- what is wired to the drive --

/// The slide's machine file with `keys` added to the drive's table.
fn slide_with(keys: &str) -> String {
    let mut file: toml::Table = SLIDE.parse().unwrap();
    let drive = &mut file["device"].as_array_mut().unwrap()[usize::from(DRIVE)];
    drive.as_table_mut().unwrap().extend(keys.parse::<toml::Table>().unwrap());
    file.to_string()
}

/// Digital Input Signal Selection of an input, DI#1 being 1.
fn input_selection(input: u16) -> u16 {
    0x2200 + input - 1
}

/// What the drive holds as an input's selection.
fn selected(rig: &Rig, input: u16) -> u32 {
    drive(rig, |drive| drive.u32_object(input_selection(input), 0))
}

const POT: u32 = 0x01;
const NOT: u32 = 0x02;
const CONTACT_B: u32 = 0x8000;

#[test]
fn a_limit_switch_gives_its_input_the_limit_function_with_its_contact_type() {
    let wired = "positive_limit = { input = 5, normally_closed = true }
                 negative_limit = { input = 6, normally_closed = false }";
    let rig = started_on(&slide_with(wired), |_| ());
    assert_eq!(selected(&rig, 5), CONTACT_B | POT);
    assert_eq!(selected(&rig, 6), NOT);
}

#[test]
fn an_input_without_a_limit_switch_loses_a_limit_function_and_keeps_any_other() {
    let fresh = SimIx7nh::new();
    let stored: Vec<u32> =
        (1..=6).map(|input| fresh.u32_object(input_selection(input), 0)).collect();
    let limit = |selection: u32| [POT, NOT].contains(&(selection & 0xFF));
    assert!(stored.iter().any(|selection| limit(*selection)));
    assert!(stored.iter().any(|selection| !limit(*selection)));

    let wired = "positive_limit = { input = 5, normally_closed = true }";
    let rig = started_on(&slide_with(wired), |_| ());
    for (input, stored) in (1..=6).zip(stored).filter(|(input, _)| *input != 5) {
        let expected = if limit(stored) { 0 } else { stored };
        assert_eq!(selected(&rig, input), expected, "DI#{input}");
    }
}

#[test]
fn a_limit_switch_the_drive_refuses_stops_the_start() {
    let wired = "positive_limit = { input = 5, normally_closed = true }";
    let refuse = |drive: &mut SimIx7nh| drive.refuse_write(input_selection(5), 0);
    let error = start(&slide_with(wired), refuse).err().expect("the start fails");
    assert!(matches!(error, StartError::Bus(_)), "{error:?}");
}

#[test]
fn a_limit_switch_on_an_input_the_drive_does_not_have_is_refused_before_the_bus_is_touched() {
    for input in [0, 7] {
        let wired = format!("negative_limit = {{ input = {input}, normally_closed = true }}");
        let error = start(&slide_with(&wired), |_| ()).err().expect("the start fails");
        assert!(matches!(error, StartError::Config(_)), "{error:?}");
    }
}

#[test]
fn two_limit_switches_on_one_input_are_refused_before_the_bus_is_touched() {
    let wired = "positive_limit = { input = 5, normally_closed = true }
                 negative_limit = { input = 5, normally_closed = true }";
    let error = start(&slide_with(wired), |_| ()).err().expect("the start fails");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}

const ENCODER_OUTPUT: (u16, u8) = (0x2422, 0);

/// The slide's ring with a drive prepared by `prepare`, started without a rig, so that the
/// drive can be looked at after a start that failed.
fn start_attempt(
    machine: &str,
    prepare: impl FnOnce(&mut SimIx7nh),
) -> (Result<(), StartError>, ethercat_realtime::SimHandle) {
    start_attempt_on(config(machine), prepare)
}

fn start_attempt_on(
    config: Config,
    prepare: impl FnOnce(&mut SimIx7nh),
) -> (Result<(), StartError>, ethercat_realtime::SimHandle) {
    let mut drive = SimIx7nh::new();
    prepare(&mut drive);
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL1008"), drive];
    let (bus, sim) = ethercat_realtime::SimBus::with_ring(ring, config.period());
    let realtime = ethercat_realtime::RealtimeConfig::default();
    (ethercat_realtime::build(config, bus, &realtime).map(drop), sim)
}

#[test]
fn a_changed_encoder_output_is_saved_the_drive_restarted_and_the_start_stopped() {
    let pulses = 2048;
    let machine = slide_with(&format!("encoder_output_pulses = {pulses}"));
    let (started, sim) = start_attempt(&machine, |_| ());
    // The drive's output runs on the old value until it has restarted: no start with that.
    assert!(matches!(started, Err(StartError::Bus(_))), "{started:?}");
    let (index, sub) = ENCODER_OUTPUT;
    let drive = |f: fn(&mut SimIx7nh) -> u32| sim.with_device::<SimIx7nh, _>(DRIVE, f);
    assert_eq!(drive(|drive| drive.u32_object(0x2422, 0)), pulses);
    assert_eq!(sim.with_device::<SimIx7nh, _>(DRIVE, |drive| drive.saved().to_vec()), [(index, sub)]);
    assert_eq!(drive(|drive| drive.restarts()), 1);
    let saving = sim
        .sdo_writes()
        .into_iter()
        .rev()
        .find(|(_, index, ..)| *index == 0x240E)
        .expect("individual saving was switched");
    assert_eq!(saving.3, 0u16.to_le_bytes());
}

#[test]
fn an_encoder_output_the_drive_already_has_starts_without_a_restart() {
    let pulses = 2048u32;
    let machine = slide_with(&format!("encoder_output_pulses = {pulses}"));
    let rig = started_on(&machine, |drive| drive.store_encoder_output(pulses));
    assert_eq!(drive(&rig, |drive| (drive.restarts(), drive.saved().len())), (0, 0));
}

#[test]
fn without_encoder_output_pulses_stated_the_drives_stored_value_is_not_written() {
    let rig = started(|_| ());
    let written = |(_, index, ..): &(u16, u16, u8, Vec<u8>, bool)| *index == ENCODER_OUTPUT.0;
    assert!(!rig.sim.sdo_writes().iter().any(written));
    assert!(drive(&rig, |drive| drive.saved().is_empty()));
}

#[test]
fn a_travel_that_starts_below_zero_is_written_to_the_drive_as_its_backstop() {
    let mut config = without_travel(SLIDE);
    let slide = config.axis("Slide");
    let lowest = -5 * UU_PER_MM;
    let travel = Limits::between(lowest, travel_uu().max.unwrap());
    config.limit(slide, Quantity::Position, travel);
    let rig = started_with(config, |_| ());
    let writes = rig.sim.sdo_writes();
    let written = writes.iter().rev().find(|(_, index, sub, ..)| (*index, *sub) == (0x607D, 1));
    let bytes = &written.expect("the lower limit was written").3;
    assert_eq!(i32::from_le_bytes(bytes[..].try_into().unwrap()), lowest);
}

// -- homing methods --

/// The key of the slide's signal by which the drive counts its stopper as found.
const STOPPER_KEY: &str = "stopper";

/// The slide's machine file without the stopper settings in the slide's table.
fn without_stopper() -> String {
    let mut file: toml::Table = SLIDE.parse().unwrap();
    let slide = file["signal"]["Slide"].as_table_mut().unwrap();
    slide.remove(STOPPER_KEY).expect("the slide has a stopper");
    file.to_string()
}

/// The slide's machine file with the stopper settings moved from the slide's table to the
/// drive's.
fn with_the_stopper_in_the_drives_table() -> String {
    let mut file: toml::Table = SLIDE.parse().unwrap();
    let slide = file["signal"]["Slide"].as_table_mut().unwrap();
    let stopper = slide.remove(STOPPER_KEY).expect("the slide has a stopper");
    let drive = &mut file["device"].as_array_mut().unwrap()[usize::from(DRIVE)];
    drive.as_table_mut().unwrap().insert(STOPPER_KEY.into(), stopper);
    file.to_string()
}

/// A machine file's configuration with the slide homing by `method`.
fn homing_by(machine: &str, method: HomingMethod) -> Config {
    config_set_up(machine, slide_setup(1).homing(homing(method, 1)))
}

/// Stopper Torque Limit and Stopper Hold Time.
const STOPPER_OBJECTS: [u16; 2] = [0x2409, 0x240A];

fn refused_before_the_bus(config: Config) {
    let error = start_on(config, |_| ()).err().expect("the start fails");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}

#[test]
fn a_homing_method_the_drive_does_not_have_is_refused_before_the_bus_is_touched() {
    let on_a_home_switch_to_the_end = HomingMethod::HomeSwitchToEnd {
        on_side: Side::Positive,
        reference: SwitchReference::IndexPulse(Side::Negative),
    };
    refused_before_the_bus(homing_by(SLIDE, on_a_home_switch_to_the_end));
}

#[test]
fn a_stopper_is_required_by_the_stopper_methods_and_refused_by_the_others() {
    refused_before_the_bus(homing_by(&without_stopper(), INTO_THE_NEGATIVE_STOP));
    refused_before_the_bus(homing_by(SLIDE, HomingMethod::Here));
}

#[test]
fn the_stopper_is_a_key_of_the_axis_s_signal_and_the_drives_table_refuses_it() {
    // A method that uses no stopper, so that nothing but the key's place is amiss.
    let misplaced = homing_by(&with_the_stopper_in_the_drives_table(), HomingMethod::Here);
    let Err(StartError::Config(problems)) = start_on(misplaced, |_| ()) else {
        panic!("the start does not fail on its configuration")
    };
    assert!(problems.iter().any(|problem| problem.contains(STOPPER_KEY)), "{problems:?}");
}

#[test]
fn a_stopper_whose_torque_or_hold_time_is_zero_is_refused_before_the_bus_is_touched() {
    for zeroed in ["torque_percent = 30", "hold_ms = 100"] {
        let (key, _) = zeroed.split_once(" = ").unwrap();
        assert!(SLIDE.contains(zeroed));
        let machine = SLIDE.replace(zeroed, &format!("{key} = 0"));
        refused_before_the_bus(homing_by(&machine, INTO_THE_NEGATIVE_STOP));
    }
}

#[test]
fn an_axis_without_a_stated_homing_or_position_window_is_refused_before_the_bus_is_touched() {
    let mut no_homing = slide_setup(1);
    no_homing.homing = None;
    // Without the stopper's settings, so that nothing else about a homing is amiss.
    refused_before_the_bus(config_set_up(&without_stopper(), no_homing));
    let mut no_window = slide_setup(1);
    no_window.position_window = None;
    refused_before_the_bus(config_set_up(SLIDE, no_window));
}

/// The slide's machine file with the setup of `slide_setup(1)` in the slide's table, which is
/// the file's last.
fn with_setup() -> String {
    format!(
        r#"{SLIDE}position_window = 1

[signal.Slide.homing]
method = {{ stop = {{ at = "negative", at_index_pulse = false }} }}
switch_speed = 50
zero_speed = 10
"#
    )
}

#[test]
fn a_setup_in_the_machine_file_is_the_one_stated_in_code_and_code_can_add_to_it() {
    let mut machine = Machine::parse(&with_setup()).unwrap();
    let slide = machine.signals.iter_mut().find(|signal| signal.name == "Slide").unwrap();
    assert_eq!(slide.setup, Some(slide_setup(1)));
    slide.setup = slide.setup.take().map(|setup| setup.keeps_reference(true));
    // What the setup did not take is left for the device.
    assert_eq!(slide.config.keys().collect::<Vec<_>>(), [STOPPER_KEY]);

    let mut config = machine.config(&families());
    let axis = config.axis("Slide");
    config.convert(axis, mm());
    config.limit(axis, Quantity::Position, TRAVEL_MM);
    state_speeds(&mut config, 1);
    let mut rig = started_with(config, |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| self::axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.step_until("the power stage is off", 20, |rig| !drive(rig, |drive| drive.powered()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the reference still holds", 20, |rig| {
        self::axis(rig).state == AxisState::Idle
    });
}

#[test]
fn a_homing_with_a_field_no_homing_has_is_refused_with_the_signals_name() {
    let LoadError(problems) =
        Machine::parse(&with_setup().replace("zero_speed", "zero")).unwrap_err();
    assert!(problems.iter().any(|problem| problem.contains("Slide")), "{problems:?}");
}

#[test]
fn a_key_of_a_signal_that_no_axis_setup_has_is_its_devices_which_refuses_one_it_lacks() {
    let unknown = file(&with_setup().replace("position_window", "window"));
    let Err(StartError::Config(problems)) = start_on(unknown, |_| ()) else {
        panic!("the start does not fail on its configuration")
    };
    assert!(problems.iter().any(|problem| problem.contains("window")), "{problems:?}");
}

#[test]
fn a_setup_for_a_signal_that_is_no_axis_stops_the_start() {
    let door = "[signal.DoorClosed]";
    for key in ["keeps_reference = true", r#"features = ["positioning"]"#] {
        refused_before_the_bus(file(&SLIDE.replace(door, &format!("{door}\n{key}"))));
    }
}

/// The slide's machine file with its setup and these features stated for the slide.
fn offering(features: &str) -> String {
    let window = "position_window = 1\n";
    assert!(with_setup().contains(window));
    with_setup().replace(window, &format!("{window}features = {features}\n"))
}

/// The configuration of a machine file that states the slide's setup, with the slide in
/// millimetres.
fn with_the_files_setup(machine: &str) -> Config {
    let mut config = file(machine);
    let axis = config.axis("Slide");
    config.convert(axis, mm());
    config.limit(axis, Quantity::Position, TRAVEL_MM);
    state_speeds(&mut config, 1);
    config
}

fn features(rig: &Rig) -> Vec<AxisFeature> {
    let description = &rig.port.description;
    let slide = description.target("Slide").expect("the machine has the slide");
    description.targets[usize::from(slide)].features.clone()
}

#[test]
fn the_features_a_machine_file_states_for_an_axis_are_the_only_ones_it_offers() {
    let follows = [AxisCommand::Speed { speed: 1.0 }, AxisCommand::Torque { torque: 1.0 }];
    let lacked = Some(Outcome::Rejected(Reason::NoSuchCommand));

    let mut all = started_with(with_the_files_setup(&with_setup()), |_| ());
    let mut moves_only = started_with(with_the_files_setup(&offering(r#"["positioning"]"#)), |_| ());
    assert_eq!(features(&moves_only), [AxisFeature::Positioning]);
    for follow in follows {
        assert!(features(&all).contains(&follow.feature().unwrap()), "{follow:?}");
        assert_ne!(command(&mut all, follow), lacked, "{follow:?}");
        assert_eq!(command(&mut moves_only, follow), lacked, "{follow:?}");
    }
}

#[test]
fn a_feature_in_a_machine_file_that_is_none_is_refused_with_the_signals_name_and_the_word() {
    let LoadError(problems) = Machine::parse(&offering(r#"["flying"]"#)).unwrap_err();
    let named = |problem: &String| problem.contains("Slide") && problem.contains("flying");
    assert!(problems.iter().any(named), "{problems:?}");
}

#[test]
fn a_move_by_a_distance_stated_in_a_machine_file_for_this_drive_stops_the_start() {
    let by = AxisCommand::MoveBy { distance: 1.0 }.feature().unwrap();
    let word = toml::Value::try_from(by).unwrap().to_string();
    refused_before_the_bus(with_the_files_setup(&offering(&format!("[{word}]"))));
}

#[test]
fn features_in_a_machine_file_that_name_none_stop_the_start() {
    refused_before_the_bus(with_the_files_setup(&offering("[]")));
}

#[test]
fn a_method_without_a_stopper_is_written_to_the_drive_and_no_stopper_setting_is() {
    let rig = started_with(homing_by(&without_stopper(), HomingMethod::Here), |_| ());
    assert_eq!(drive(&rig, |drive| drive.u32_object(0x6098, 0) as u8 as i8), 35);
    let stopper = |(_, index, ..): &(u16, u16, u8, Vec<u8>, bool)| STOPPER_OBJECTS.contains(index);
    assert!(!rig.sim.sdo_writes().iter().any(stopper));
}

#[test]
fn the_stoppers_torque_reaches_the_drive_in_its_steps_with_the_decimal_it_resolves() {
    for (percent, steps) in [("30", 300), ("12.5", 125)] {
        assert!(SLIDE.contains("torque_percent = 30"));
        let machine = SLIDE.replace("torque_percent = 30", &format!("torque_percent = {percent}"));
        let rig = started_with(homing_by(&machine, INTO_THE_NEGATIVE_STOP), |_| ());
        assert_eq!(drive(&rig, |drive| drive.u32_object(STOPPER_OBJECTS[0], 0)), steps, "{percent}");
    }
}

#[test]
fn a_stopper_that_states_its_torque_in_the_drives_steps_is_refused() {
    let in_steps = SLIDE.replace("torque_percent = 30", "torque = 300");
    refused_before_the_bus(homing_by(&in_steps, INTO_THE_NEGATIVE_STOP));
}

#[test]
fn the_homing_and_the_position_window_reach_the_drive_in_its_own_units() {
    let rig = started_with(devices(SLIDE), |_| ());
    let object = |index, sub| drive(&rig, |drive| drive.u32_object(index, sub));
    let uu = UU_PER_MM.unsigned_abs();
    assert_eq!((object(0x6099, 1), object(0x6099, 2)), (50 * uu, 10 * uu));
    assert_eq!(object(0x6067, 0), uu);
}

#[test]
fn an_axis_whose_travel_is_not_stated_gets_no_backstop_and_takes_a_move_to_any_position() {
    let mut rig = started_with(without_travel(SLIDE), |_| ());
    let backstop = |(_, index, ..): &(u16, u16, u8, Vec<u8>, bool)| *index == 0x607D;
    assert!(!rig.sim.sdo_writes().iter().any(backstop));

    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    let beyond_the_slide = AxisCommand::MoveTo {
        position: travel_uu().max.unwrap() * 2.0,
        direction: None,
    };
    assert_eq!(command(&mut rig, beyond_the_slide), Some(Outcome::Applied));
}

/// Software Position Limit Function Select: both of the drive's software limits in use.
const BOTH_SOFTWARE_LIMITS: u16 = 3;

/// What the drive's Software Position Limit Function Select holds.
fn software_limit_select(rig: &Rig) -> u32 {
    drive(rig, |drive| drive.u32_object(0x2400, 0))
}

#[test]
fn an_axis_whose_travel_is_not_stated_has_the_drives_stored_software_limits_switched_off() {
    let stored = |drive: &mut SimIx7nh| drive.store(0x2400, 0, &BOTH_SOFTWARE_LIMITS.to_le_bytes());
    let rig = started_with(without_travel(SLIDE), stored);
    assert_eq!(software_limit_select(&rig), 0);
}

#[test]
fn an_axis_with_a_stated_travel_has_both_of_the_drives_software_limits_switched_on() {
    // Whatever the drive has stored: its factory value is neither.
    for stored in [0, 1, BOTH_SOFTWARE_LIMITS] {
        let rig = started(|drive| drive.store(0x2400, 0, &stored.to_le_bytes()));
        assert_eq!(software_limit_select(&rig), u32::from(BOTH_SOFTWARE_LIMITS));
    }
}

#[test]
fn a_drive_that_refuses_to_switch_its_software_limits_on_stops_the_start() {
    let error = start(SLIDE, |drive| drive.refuse_write(0x2400, 0)).err().expect("the start refuses");
    assert!(matches!(error, StartError::Bus(_)), "{error:?}");
}

#[test]
fn the_travel_the_machine_states_in_mm_is_written_to_the_drive_in_its_units_as_the_backstop() {
    let rig = started(|_| ());
    let written = |sub: u8| {
        let writes = rig.sim.sdo_writes();
        let write = writes.iter().rev().find(|(_, index, at, ..)| (*index, *at) == (0x607D, sub));
        let bytes = &write.expect("the limit was written").3;
        f64::from(i32::from_le_bytes(bytes[..].try_into().unwrap()))
    };
    assert_eq!((Some(written(1)), Some(written(2))), (travel_uu().min, travel_uu().max));
}

#[test]
fn a_second_signal_on_the_drive_is_refused() {
    let text = format!("{SLIDE}\n[signal.Extra]\ndevice = 2\n");
    let error = start(&text, |_| ())
        .err()
        .expect("the start fails");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}

// -- motion --

#[test]
fn homing_ends_idle_at_the_reference() {
    let rig = homed();
    assert_eq!(axis(&rig).position, 0);
    assert_eq!(rig.reading("Slide").fresh_at, Some(rig.state.as_ref().unwrap().period));
}

#[test]
fn a_failed_homing_is_raised_leaves_the_axis_unhomed_and_clears_when_homing_starts_again() {
    let mut rig = started(|drive| drive.fail_next_homing());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::NotHomed);
    assert_eq!(rig.edges("Slide.homing_failed"), (1, 0));
    // The drive still shows the last run's error when this one starts.
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(rig.edges("Slide.homing_failed"), (1, 1));
}

#[test]
fn a_fault_the_drive_has_no_code_for_reads_as_a_fault_without_a_code() {
    let mut rig = started(|_| ());
    drive(&rig, |drive| drive.inject_fault(0));
    rig.step();
    assert_eq!(axis(&rig).state, AxisState::Error);
    assert_eq!(axis(&rig).fault_code, None);
}

#[test]
fn a_hold_on_an_axis_that_is_not_homed_is_refused_for_having_no_move() {
    let mut rig = started(|_| ());
    let no_move = Reason::Axis(AxisRefusal::NoMove);
    assert_eq!(command(&mut rig, AxisCommand::Hold), Some(Outcome::Rejected(no_move)));
}

#[test]
fn a_move_before_homing_is_refused() {
    let mut rig = started(|_| ());
    assert_eq!(
        command(&mut rig, move_to(100, 100)),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotHomed)))
    );
}

#[test]
fn a_move_outside_the_travel_bounds_is_refused() {
    let mut rig = homed();
    assert_eq!(
        command(&mut rig, move_to(501, 100)),
        Some(Outcome::Rejected(Reason::OutOfRange))
    );
}

#[test]
fn a_move_ends_idle_at_its_target() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, move_to(120, 100)), Some(Outcome::Applied));
    assert_eq!(axis(&rig).state, AxisState::Moving);
    rig.step_until("the move ends", 500, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(axis(&rig).position, 120);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), 120 * UU_PER_MM);
}

#[test]
fn a_moving_axis_reports_its_state_changes_and_not_its_positions() {
    let mut rig = homed();
    let before = rig.changes("Slide").len();
    assert_eq!(command(&mut rig, move_to(120, 100)), Some(Outcome::Applied));
    rig.step_until("the move ends", 500, |rig| axis(rig).state == AxisState::Idle);
    let states: Vec<AxisState> = rig.changes("Slide")[before..]
        .iter()
        .map(|value| match value {
            Value::Axis(state) => *state,
            other => panic!("the axis reported {other:?}"),
        })
        .collect();
    assert_eq!(states, [AxisState::Moving, AxisState::Idle]);
}

// -- what an axis reports: its state, and its parts --

fn part(rig: &Rig, part: &str) -> Reading {
    rig.reading(&format!("Slide.{part}"))
}

fn part_described<'a>(rig: &'a Rig, part: &str) -> &'a TargetInfo {
    let description = &rig.port.description;
    let target = description.target(&format!("Slide.{part}")).expect("the slide has the part");
    &description.targets[usize::from(target)]
}

#[test]
fn an_axis_reads_as_its_state_and_what_else_it_reports_is_a_part_of_it() {
    let rig = homed();
    assert_eq!(rig.reading("Slide").value, Value::Axis(AxisState::Idle));
    let slide = rig.port.description.target("Slide");
    let parts = [
        (POSITION, TargetKind::Decimal),
        (SPEED, TargetKind::Decimal),
        (TORQUE, TargetKind::Decimal),
        (MOVE_END, TargetKind::Decimal),
        (HELD, TargetKind::Digital),
        (FAULT_CODE, TargetKind::Number),
        (SAFE_TORQUE_OFF, TargetKind::Digital),
        (REFERENCED, TargetKind::Digital),
    ];
    for (part, kind) in parts {
        let described = part_described(&rig, part);
        assert_eq!((described.kind, described.writable, described.part_of), (kind, false, slide), "{part}");
    }
}

#[test]
fn an_axis_parts_are_described_in_the_axis_unit_and_its_position_with_the_travel() {
    let rig = started(|_| ());
    let unit = |part: &str| part_described(&rig, part).unit.clone();
    let slide = rig.port.description.target("Slide").unwrap();
    let length = rig.port.description.targets[usize::from(slide)].unit.clone().expect("a unit");
    assert_eq!(unit(POSITION), Some(length.clone()));
    assert_eq!(unit(MOVE_END), Some(length.clone()));
    for per_time in [SPEED, MOVE_SPEED, MOVE_ACCELERATION] {
        let unit = unit(per_time).expect("a unit");
        assert!(unit.starts_with(&length) && unit != length, "{per_time} is in {unit}");
    }
    assert_ne!(unit(SPEED), unit(MOVE_ACCELERATION));
    assert_eq!(part_described(&rig, POSITION).limits_of(Quantity::Value), Some(TRAVEL_MM));
}

#[test]
fn a_move_reports_its_state_and_its_end_as_events_and_its_position_in_the_state_only() {
    let mut rig = homed();
    let (events, positions) = (rig.changes.len(), rig.changes(&format!("Slide.{POSITION}")).len());
    assert_eq!(command(&mut rig, move_to(120, 100)), Some(Outcome::Applied));
    rig.step_until("the slide is on its way", 50, |rig| part(rig, POSITION).value != Value::Decimal(Some(0.0)));
    let started: Vec<_> = rig.changes[events..].to_vec();
    rig.step_until("the move ends", 500, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(rig.changes(&format!("Slide.{POSITION}")).len(), positions);
    assert_eq!(part(&rig, POSITION).value, Value::Decimal(Some(120.0)));
    let description = &rig.port.description;
    let of = |name: &str| description.target(name).unwrap();
    assert!(started.contains(&(of("Slide"), Value::Axis(AxisState::Moving))), "{started:?}");
    let end = (of(&format!("Slide.{MOVE_END}")), Value::Decimal(Some(120.0)));
    assert!(started.contains(&end), "{started:?}");
}

#[test]
fn a_fault_reports_the_state_the_code_and_the_condition_each_as_one_event() {
    let mut rig = started(|_| ());
    let events = rig.changes.len();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.step();
    let description = &rig.port.description;
    let of = |name: &str| description.target(name).unwrap();
    let mut reported: Vec<_> = rig.changes[events..].to_vec();
    reported.sort_by_key(|(target, _)| *target);
    let mut expected = vec![
        (of("Slide"), Value::Axis(AxisState::Error)),
        (of(&format!("Slide.{FAULT_CODE}")), Value::Number(0x51)),
        (of(&format!("Slide.{}", axis_condition::DRIVE_FAULT)), Value::Digital(true)),
    ];
    expected.sort_by_key(|(target, _)| *target);
    assert_eq!(reported, expected);
}

#[test]
fn after_a_failed_exchange_an_axis_parts_keep_their_values_and_are_as_stale_as_the_axis() {
    let mut rig = homed();
    let (whole, position) = (rig.reading("Slide"), part(&rig, POSITION));
    assert_eq!(position.fresh_at, whole.fresh_at);
    rig.sim.set_failing(true);
    rig.steps(2);
    assert_eq!(rig.reading("Slide").fresh_at, whole.fresh_at);
    assert_eq!(part(&rig, POSITION), position);
}

#[test]
fn a_function_reads_a_part_of_an_axis_as_the_whole_axis_reads_in_the_same_period() {
    let mut config = devices(SLIDE);
    let slide = config.axis("Slide");
    let position = config.decimal_input(&format!("Slide.{POSITION}"));
    let differed = config.virtual_signal("PartDiffered", false).read_only();
    config.on_cycle("Compare", move |io| {
        // The whole axis reads its position with the decimals the part has.
        let whole = io.read(slide).map(|axis| axis.position);
        if io.read(position) != whole {
            io.set(differed, true);
        }
    });
    let mut rig = started_with(config, |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, move_to(120, 100)), Some(Outcome::Applied));
    rig.step_until("the move ends", 500, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(axis(&rig).position, 120);
    assert_eq!(rig.reading("PartDiffered").value, Value::Digital(false));
}

#[test]
fn the_parts_of_a_scaled_axis_read_as_decimals_where_the_whole_axis_reads_whole_numbers() {
    let mut rig = homed();
    // Half a millimetre and a little more, in the drive's units.
    let at = TRAVEL_MM.min.unwrap() as i32 * UU_PER_MM + 3 * UU_PER_MM / 5;
    drive(&rig, |sim| sim.set_position_uu(at));
    rig.step();
    let position = part(&rig, POSITION).value;
    assert_eq!(position, Value::Decimal(Some(f64::from(at) / f64::from(UU_PER_MM))));
    assert_eq!(axis(&rig).position, TRAVEL_MM.min.unwrap() as i32 + 1);
}

/// The slide's table of a machine file that states what `devices` states in code.
fn slide_stated_in_the_file(machine: &str) -> String {
    let table = "[signal.Slide]\ndevice = 2\nkind = \"axis\"\n";
    assert!(machine.contains(table));
    let (low, high) = (TRAVEL_MM.min.unwrap(), TRAVEL_MM.max.unwrap());
    let homing = homing(INTO_THE_NEGATIVE_STOP, 1);
    let keys = format!(
        "unit = \"mm\"\n\
         scale = {{ device = {UU_PER_MM} }}\n\
         limits.position = {{ min = {low}, max = {high} }}\n\
         limits.speed.max = {SPEED_MAX_MM}\n\
         limits.acceleration.max = {ACCELERATION_MAX_MM}\n\
         position_window = 1\n\
         homing = {{ method = {{ stop = {{ at = \"negative\", at_index_pulse = false }} }}, \
         switch_speed = {}, zero_speed = {} }}\n",
        homing.switch_speed,
        homing.zero_speed.unwrap(),
    );
    machine.replace(table, &format!("{table}{keys}"))
}

#[test]
fn an_axis_whose_mechanics_its_file_states_is_described_as_one_whose_code_states_them() {
    let from_the_file = started_with(file(&slide_stated_in_the_file(SLIDE)), |_| ());
    let from_code = started_with(devices(SLIDE), |_| ());
    assert_eq!(from_the_file.port.description.targets, from_code.port.description.targets);
}

#[test]
fn an_axis_whose_mechanics_its_file_states_moves_in_the_files_unit() {
    let mut rig = started_with(file(&slide_stated_in_the_file(SLIDE)), |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, move_to(120, 100)), Some(Outcome::Applied));
    rig.step_until("the move ends", 500, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(drive(&rig, |sim| sim.position_uu()), 120 * UU_PER_MM);
    let beyond = TRAVEL_MM.max.unwrap() as i32 + 1;
    assert_eq!(
        command(&mut rig, move_to(beyond, 100)),
        Some(Outcome::Rejected(Reason::OutOfRange))
    );
}

// -- a move during a move --

/// The slowest the axis goes while it moves and is more than 10 mm from where its move ends,
/// and the fastest it goes, from now until the move ends.
fn slowest_and_fastest_to_the_end(rig: &mut Rig) -> (i32, i32) {
    let (mut slowest, mut fastest) = (i32::MAX, 0);
    rig.step_until("the move ends", 3000, |rig| {
        let reading = axis(rig);
        let speed = reading.speed.abs();
        let end = reading.target.unwrap_or(reading.position);
        if reading.state == AxisState::Moving && (reading.position - end).abs() > 10 {
            slowest = slowest.min(speed);
        }
        fastest = fastest.max(speed);
        reading.state != AxisState::Moving
    });
    (slowest, fastest)
}

// -- a move during a move: the rules every axis driver keeps --

#[test]
fn moves_given_at_any_time_during_a_move_end_where_the_last_one_taken_ends() {
    let per_mm = i64::from(UU_PER_MM);
    let slide = axis_rules::MovedAxis {
        name: "Slide",
        positions: TRAVEL_MM.min.unwrap() as i32..=TRAVEL_MM.max.unwrap() as i32,
        speeds: 20..=SPEED_MAX_MM as i32,
        set_point_speed: &|rig| {
            let in_uu = drive(rig, |drive| drive.setpoint_speed_uu())?;
            i32::try_from(i64::from(in_uu) / per_mm).ok()
        },
    };
    axis_rules::moves_given_at_any_time_during_a_move(&homed, &slide);
}

#[test]
fn a_move_given_before_the_drive_took_the_move_before_is_refused_as_busy() {
    let mut rig = homed();
    axis_rules::a_move_given_before_the_drive_took_the_move_before_is_refused_as_busy(
        &mut rig,
        "Slide",
        (300, 200),
        100,
    );
}

// -- the speed and the acceleration of a move, as parts of the axis --

/// A number a client reads: a whole one, or a value with decimals rounded to one.
fn number(rig: &Rig, name: &str) -> i32 {
    match rig.reading(name).value {
        Value::Number(number) => number,
        Value::Decimal(Some(decimal)) => decimal.round() as i32,
        other => panic!("{name} reads {other:?}"),
    }
}

fn set(rig: &mut Rig, name: &str, number: i32) -> Option<Outcome> {
    rig.command(name, rig.number_for(name, number))
}

/// A move by itself, made at what the settings hold.
fn at_the_settings(position_mm: i32) -> AxisCommand {
    AxisCommand::MoveTo {
        position: position_mm.into(),
        direction: None,
    }
}

#[test]
fn an_axis_has_the_speed_and_acceleration_of_its_moves_as_parts_that_start_at_the_highest_stated() {
    let rig = homed();
    let description = &rig.port.description;
    let slide = description.target("Slide").unwrap();
    for (part, highest) in [(MOVE_SPEED, SPEED_MAX_MM), (MOVE_ACCELERATION, ACCELERATION_MAX_MM)] {
        let target = description.target(&setting(part)).expect("named after the axis");
        let info = &description.targets[usize::from(target)];
        assert_eq!(info.part_of, Some(slide), "{part}");
        assert_eq!(info.limits_of(Quantity::Value).and_then(|limits| limits.max), Some(highest as f64));
        assert_eq!(i64::from(number(&rig, &setting(part))), highest, "{part}");
    }
}

#[test]
fn a_move_is_made_at_the_speed_last_written_to_the_axis() {
    let mut rig = homed();
    assert_eq!(set(&mut rig, &setting(MOVE_SPEED), 100), Some(Outcome::Applied));
    assert_eq!(command(&mut rig, at_the_settings(300)), Some(Outcome::Applied));
    let (_, fastest) = slowest_and_fastest_to_the_end(&mut rig);
    assert_eq!(axis(&rig).position, 300);
    assert!((90..=100).contains(&fastest), "{fastest}");
}

#[test]
fn a_setting_above_the_axis_limit_or_below_one_is_rejected_as_out_of_range() {
    let mut rig = homed();
    for (part, highest) in [(MOVE_SPEED, SPEED_MAX_MM), (MOVE_ACCELERATION, ACCELERATION_MAX_MM)] {
        let beyond = i32::try_from(highest).unwrap() + 1;
        for refused in [beyond, 0, -5] {
            assert_eq!(
                set(&mut rig, &setting(part), refused),
                Some(Outcome::Rejected(Reason::OutOfRange)),
                "{part} {refused}"
            );
        }
        assert_eq!(i64::from(number(&rig, &setting(part))), highest, "{part}");
    }
}

#[test]
fn a_speed_written_during_a_move_is_for_the_next_move() {
    let mut rig = homed();
    assert_eq!(set(&mut rig, &setting(MOVE_SPEED), 100), Some(Outcome::Applied));
    assert_eq!(command(&mut rig, at_the_settings(300)), Some(Outcome::Applied));
    rig.step_until("the axis is at its speed", 200, |rig| axis(rig).speed >= 95);
    assert_eq!(set(&mut rig, &setting(MOVE_SPEED), 300), Some(Outcome::Applied));
    let (_, fastest) = slowest_and_fastest_to_the_end(&mut rig);
    assert!(fastest <= 100, "{fastest}");

    assert_eq!(command(&mut rig, at_the_settings(20)), Some(Outcome::Applied));
    let (_, fastest) = slowest_and_fastest_to_the_end(&mut rig);
    assert!(fastest > 250, "{fastest}");
}

// -- speed changes of one move: a function block the machine adds --

const CHANGES: &str = "SlideSpeedChanges";

fn of_the_changes(part: &str) -> String {
    format!("{CHANGES}.{part}")
}

/// Homed, with the function block for speed changes on the slide.
fn with_speed_changes() -> Rig {
    with_speed_changes_on(config(SLIDE))
}

fn with_speed_changes_on(mut config: Config) -> Rig {
    move_profile(&mut config, CHANGES, "Slide");
    let mut rig = started_with(config, |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    rig
}

/// Gives a move with speed changes as a client does: the changes, how many of them count, and
/// the move, queued together so that one cycle takes them. The outcome of the move.
fn move_with_changes(rig: &mut Rig, to: Given, changes: &[(i32, i32)]) -> Option<Outcome> {
    for (change, (at, speed)) in changes.iter().enumerate() {
        rig.send(&of_the_changes(&format!("at_{}", change + 1)), rig.number_for(&of_the_changes(&format!("at_{}", change + 1)), *at));
        rig.send(&of_the_changes(&format!("speed_{}", change + 1)), rig.number_for(&of_the_changes(&format!("speed_{}", change + 1)), *speed));
    }
    rig.send(&of_the_changes("count"), Value::Number(changes.len() as i32));
    command(rig, to)
}

/// The fastest the axis goes before 100 mm and from there on, until its move ends.
fn fastest_around_100(rig: &mut Rig) -> (i32, i32) {
    let (mut before, mut after) = (0, 0);
    rig.step_until("the move ends", 2000, |rig| {
        let reading = axis(rig);
        let fastest = if reading.position < 100 { &mut before } else { &mut after };
        *fastest = reading.speed.max(*fastest);
        reading.state != AxisState::Moving
    });
    (before, after)
}

#[test]
fn a_move_with_a_speed_change_changes_speed_at_its_position_and_reaches_the_target() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    let (before, after) = fastest_around_100(&mut rig);
    assert_eq!(axis(&rig).position, 300);
    assert!(before <= 50, "{before}");
    assert!(after > 150, "{after}");
    assert_eq!(rig.reading(&of_the_changes("failed")).value, Value::Digital(false));
}

#[test]
fn a_move_by_a_distance_with_speed_changes_is_judged_by_where_it_would_end() {
    let mut rig = with_speed_changes();
    let short = move_with_changes(&mut rig, move_by(50, 50), &[(100, 200)]);
    assert!(matches!(short, Some(Outcome::Rejected(Reason::Refused { .. }))), "{short:?}");
    // With its changes on the way the block lets it through to the axis, which has no such
    // command.
    assert_eq!(move_with_changes(&mut rig, move_by(300, 50), &[(100, 200)]), LACKED);
}

#[test]
fn a_move_goes_fast_then_slow_then_fast_again_through_two_changes_without_stopping() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(400, 300), &[(100, 50), (200, 300)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    let (mut fastest_slowed, mut fastest_after) = (0, 0);
    let mut slowest = i32::MAX;
    rig.step_until("the move ends", 3000, |rig| {
        let reading = axis(rig);
        match reading.position {
            // By 190 mm the axis has braked from 300 mm/s to 50 mm/s, at the move's 500 mm/s².
            190..200 => fastest_slowed = fastest_slowed.max(reading.speed),
            200.. => fastest_after = fastest_after.max(reading.speed),
            _ => {}
        }
        if (20..390).contains(&reading.position) {
            slowest = slowest.min(reading.speed);
        }
        reading.state != AxisState::Moving
    });
    assert_eq!(axis(&rig).position, 400);
    assert!(fastest_slowed <= 50, "{fastest_slowed}");
    assert!(fastest_after > 250, "{fastest_after}");
    assert!(slowest >= 49, "{slowest}");
}

#[test]
fn a_change_is_latched_by_the_drive_two_periods_after_the_reading_shows_the_axis_past_it() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    let position = format!("Slide.{POSITION}");
    rig.step_until("the axis is past the change", 5000, |rig| {
        matches!(rig.reading(&position).value, Value::Decimal(Some(at)) if at >= 100.0)
    });
    let changed_uu = (200 * UU_PER_MM).unsigned_abs();
    let mut periods = 0;
    while drive(&rig, |drive| drive.setpoint_speed_uu()) != Some(changed_uu) {
        rig.step();
        periods += 1;
        assert!(periods < 50, "the drive never got the change's speed");
    }
    assert_eq!(periods, 2);
}

#[test]
fn speed_changes_are_for_one_move_and_the_next_move_keeps_its_speed() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the move ends", 2000, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(number(&rig, &of_the_changes("count")), 0);

    assert_eq!(command(&mut rig, move_to(20, 50)), Some(Outcome::Applied));
    rig.step_until("the axis is under way", 200, |rig| axis(rig).position < 290);
    let (_, fastest) = slowest_and_fastest_to_the_end(&mut rig);
    assert_eq!(axis(&rig).position, 20);
    assert!(fastest <= 50, "{fastest}");
}

#[test]
fn a_stop_drops_the_changes_the_move_had_left() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the move is under way", 1000, |rig| axis(rig).position >= 20);
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(number(&rig, &of_the_changes("count")), 0);

    assert_eq!(command(&mut rig, move_to(300, 50)), Some(Outcome::Applied));
    let (_, after) = fastest_around_100(&mut rig);
    assert_eq!(axis(&rig).position, 300);
    assert!(after <= 50, "{after}");
}

#[test]
fn a_loss_of_control_drops_the_changes_the_move_had_left_and_gives_the_axis_its_speed_back() {
    // Without the door function, which stops the axis itself while the door is not known.
    let mut rig = with_speed_changes_on(devices(SLIDE));
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(20, 100), (100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the first change is made", 1000, |rig| axis(rig).speed >= 90);
    rig.stall(OUTPUTS_LET_GO_AFTER);
    rig.step_until("the axis is switched off", 200, |rig| axis(rig).state == AxisState::Disabled);
    assert!(axis(&rig).position < 100);
    assert_eq!(number(&rig, &of_the_changes("count")), 0);
    assert_eq!(number(&rig, &setting(MOVE_SPEED)), 50);
    let stands_at = axis(&rig).position;
    rig.steps(500);
    assert_eq!((axis(&rig).position, axis(&rig).state), (stands_at, AxisState::Disabled));
    assert_eq!(rig.reading(&of_the_changes("failed")).value, Value::Digital(false));
}

#[test]
fn changes_given_without_a_move_in_the_same_period_are_dropped() {
    let mut rig = with_speed_changes();
    assert_eq!(set(&mut rig, &of_the_changes("at_1"), 100), Some(Outcome::Applied));
    assert_eq!(set(&mut rig, &of_the_changes("speed_1"), 200), Some(Outcome::Applied));
    assert_eq!(set(&mut rig, &of_the_changes("count"), 1), Some(Outcome::Applied));
    rig.step();
    assert_eq!(number(&rig, &of_the_changes("count")), 0);
}

/// Holds the move, waits until the axis stands, and resumes it.
fn held_and_resumed(rig: &mut Rig) {
    assert_eq!(command(rig, AxisCommand::Hold), Some(Outcome::Applied));
    rig.step_until("the axis stands held", 500, |rig| {
        let reading = axis(rig);
        reading.held && reading.speed == 0
    });
    rig.steps(5);
    assert_eq!(command(rig, AxisCommand::Resume), Some(Outcome::Applied));
}

#[test]
fn a_held_move_makes_the_speed_changes_still_ahead_of_it_after_the_resume() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the move is under way", 1000, |rig| axis(rig).position >= 20);
    held_and_resumed(&mut rig);
    assert_eq!(number(&rig, &of_the_changes("count")), 1);
    let (before, after) = fastest_around_100(&mut rig);
    assert_eq!(axis(&rig).position, 300);
    assert!(before <= 50, "{before}");
    assert!(after > 150, "{after}");
    assert_eq!(rig.reading(&of_the_changes("failed")).value, Value::Digital(false));
}

#[test]
fn a_held_move_goes_on_at_the_speed_of_the_last_change_it_braked_past() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(400, 300), &[(100, 50)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    // At 300 mm/s the axis needs 90 mm to stand, so it stands past the change.
    rig.step_until("the axis is just before the change", 1000, |rig| axis(rig).position >= 80);
    held_and_resumed(&mut rig);
    assert!(axis(&rig).position > 100, "{}", axis(&rig).position);
    rig.steps(20);
    let (_, fastest) = slowest_and_fastest_to_the_end(&mut rig);
    assert_eq!(axis(&rig).position, 400);
    assert!(fastest <= 50, "{fastest}");
    assert_eq!(rig.reading(&of_the_changes("failed")).value, Value::Digital(false));
}

#[test]
fn a_speed_change_no_client_gave_a_speed_fits_no_move() {
    let mut rig = with_speed_changes();
    rig.send(&of_the_changes("at_1"), rig.number_for(&of_the_changes("at_1"), 100));
    rig.send(&of_the_changes("count"), Value::Number(1));
    let outcome = command(&mut rig, move_to(300, 50));
    assert!(matches!(outcome, Some(Outcome::Rejected(Reason::Refused { .. }))), "{outcome:?}");
    rig.steps(5);
    assert_eq!(axis(&rig).state, AxisState::Idle);
}

#[test]
fn the_speed_changes_start_without_values_also_where_the_travel_does_not_hold_zero() {
    let mut config = without_travel(SLIDE);
    let slide = config.axis("Slide");
    let above_zero = Limits::between(5 * UU_PER_MM, travel_uu().max.unwrap());
    config.limit(slide, Quantity::Position, above_zero);
    move_profile(&mut config, CHANGES, "Slide");
    let rig = started_with(config, |_| ());
    for part in ["at_1", "speed_1", "at_2", "speed_2", "count"] {
        assert_eq!(number(&rig, &of_the_changes(part)), 0, "{part}");
    }
}

#[test]
fn while_a_move_with_speed_changes_is_under_way_another_move_and_a_write_to_the_speed_are_refused() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the move is under way", 1000, |rig| axis(rig).position >= 20);
    let another = command(&mut rig, at_the_settings(250));
    assert!(matches!(another, Some(Outcome::Rejected(Reason::Refused { .. }))), "{another:?}");
    let written = set(&mut rig, &setting(MOVE_SPEED), 10);
    assert!(matches!(written, Some(Outcome::Rejected(Reason::Refused { .. }))), "{written:?}");
    let (_, after) = fastest_around_100(&mut rig);
    assert_eq!(axis(&rig).position, 300);
    assert!(after > 150, "{after}");
}

#[test]
fn when_a_move_with_speed_changes_ends_the_speed_setting_holds_what_it_held_when_it_was_given() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the change is made", 5000, |rig| number(rig, &setting(MOVE_SPEED)) == 200);
    rig.step_until("the move ends", 2000, |rig| axis(rig).state == AxisState::Idle);
    rig.step();
    assert_eq!(number(&rig, &setting(MOVE_SPEED)), 50);
}

#[test]
fn a_move_whose_change_is_not_on_its_way_is_refused_and_the_change_is_dropped() {
    for not_on_the_way in [350, 300, 0] {
        let mut rig = with_speed_changes();
        let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(not_on_the_way, 100)]);
        assert!(
            matches!(outcome, Some(Outcome::Rejected(Reason::Refused { .. }))),
            "{not_on_the_way}: {outcome:?}"
        );
        assert_eq!(axis(&rig).state, AxisState::Idle);
        assert_eq!(number(&rig, &of_the_changes("count")), 0, "{not_on_the_way}");
    }
}

#[test]
fn more_changes_than_a_move_can_have_are_refused() {
    let mut rig = with_speed_changes();
    let outcome = set(&mut rig, &of_the_changes("count"), 3);
    assert_eq!(outcome, Some(Outcome::Rejected(Reason::OutOfRange)));
}

#[test]
fn an_axis_that_passes_two_changes_in_one_period_is_stopped_and_takes_no_move_until_it_is_homed() {
    let mut rig = with_speed_changes();
    let failed = of_the_changes("failed");
    let outcome = move_with_changes(&mut rig, move_to(300, 400), &[(100, 50), (101, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the move ends", 1000, |rig| axis(rig).state != AxisState::Moving);
    rig.step();
    assert!(axis(&rig).position < 300);
    assert_eq!(rig.edges(&failed), (1, 0));
    // The axis is not in a fault: the block has no way to put it in one.
    assert_eq!(axis(&rig).state, AxisState::Idle);
    let moved = command(&mut rig, move_to(300, 50));
    assert!(matches!(moved, Some(Outcome::Rejected(Reason::Refused { .. }))), "{moved:?}");

    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(rig.edges(&failed), (1, 1));
    assert_eq!(command(&mut rig, move_to(300, 50)), Some(Outcome::Applied));
}

#[test]
fn a_write_to_the_changes_of_a_move_under_way_is_refused_also_while_the_exchange_fails() {
    // Without the door function, which stops the axis itself once the door's reading is not
    // known.
    let mut rig = with_speed_changes_on(devices(SLIDE));
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the move is under way", 1000, |rig| axis(rig).position >= 20);
    rig.sim.set_failing(true);
    rig.step();
    for part in ["count", "at_1", "speed_1"] {
        let written = set(&mut rig, &of_the_changes(part), 0);
        assert!(matches!(written, Some(Outcome::Rejected(Reason::Refused { .. }))), "{part}: {written:?}");
    }
    let written = set(&mut rig, &setting(MOVE_SPEED), 10);
    assert!(matches!(written, Some(Outcome::Rejected(Reason::Refused { .. }))), "{written:?}");
    rig.sim.set_failing(false);
    let (_, after) = fastest_around_100(&mut rig);
    assert!(after > 150, "{after}");
}

/// Stopped by the block for a change that could not be made, and still braking.
fn braking_for_a_change_that_could_not_be_made() -> Rig {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 400), &[(100, 50), (101, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    let failed = of_the_changes("failed");
    rig.step_until("a change could not be made", 1000, |rig| rig.edges(&failed) == (1, 0));
    rig
}

#[test]
fn a_rejected_home_does_not_allow_moves_after_a_change_that_could_not_be_made() {
    let mut rig = braking_for_a_change_that_could_not_be_made();
    let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(busy));
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(rig.edges(&of_the_changes("failed")), (1, 0));
    let moved = command(&mut rig, move_to(300, 50));
    assert!(matches!(moved, Some(Outcome::Rejected(Reason::Refused { .. }))), "{moved:?}");
}

#[test]
fn a_homing_that_is_stopped_does_not_take_back_that_a_change_could_not_be_made() {
    let mut rig = braking_for_a_change_that_could_not_be_made();
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.steps(5);
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the homing ended", 200, |rig| axis(rig).state == AxisState::NotHomed);
    rig.steps(2);
    assert_eq!(rig.edges(&of_the_changes("failed")), (1, 0));
}

#[test]
fn a_change_beyond_the_axis_limits_is_rejected_and_the_move_it_came_with_is_refused() {
    let beyond_the_speed = i32::try_from(SPEED_MAX_MM).unwrap() + 1;
    let beyond_the_travel = TRAVEL_MM.max.unwrap() as i32 + 1;
    for (signal, beyond) in [("speed_1", beyond_the_speed), ("at_1", beyond_the_travel)] {
        let mut rig = with_speed_changes();
        let written = rig.send(&of_the_changes(signal), rig.number_for(&of_the_changes(signal), beyond));
        rig.send(&of_the_changes("count"), Value::Number(1));
        let moved = command(&mut rig, move_to(300, 50));
        assert_eq!(rig.outcome(written), Some(Outcome::Rejected(Reason::OutOfRange)), "{signal}");
        assert!(matches!(moved, Some(Outcome::Rejected(Reason::Refused { .. }))), "{moved:?}");
        rig.step();
        assert_eq!(axis(&rig).state, AxisState::Idle, "{signal}");
        assert_eq!(number(&rig, &of_the_changes("count")), 0, "{signal}");
    }
}

#[test]
fn a_fault_drops_the_changes_the_move_had_left() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the move is under way", 1000, |rig| axis(rig).position >= 20);
    drive(&rig, |drive| drive.inject_fault(0x21));
    rig.steps(2);
    assert_eq!(axis(&rig).state, AxisState::Error);
    assert_eq!(number(&rig, &of_the_changes("count")), 0);
}

#[test]
fn a_power_stage_that_goes_off_drops_the_changes_the_move_had_left() {
    let mut rig = with_speed_changes();
    let outcome = move_with_changes(&mut rig, move_to(300, 50), &[(100, 200)]);
    assert_eq!(outcome, Some(Outcome::Applied));
    rig.step_until("the move is under way", 1000, |rig| axis(rig).position >= 20);
    drive(&rig, |drive| drive.drop_power());
    rig.steps(2);
    assert_ne!(axis(&rig).state, AxisState::Moving);
    assert_eq!(number(&rig, &of_the_changes("count")), 0);
}

#[test]
fn changes_written_while_the_axis_moves_are_refused() {
    let mut rig = moving_with_the_block();
    let outcome = set(&mut rig, &of_the_changes("count"), 1);
    assert!(matches!(outcome, Some(Outcome::Rejected(Reason::Refused { .. }))), "{outcome:?}");
}

/// With the function block for speed changes, moving towards 300 mm without changes.
fn moving_with_the_block() -> Rig {
    let mut rig = with_speed_changes();
    assert_eq!(command(&mut rig, move_to(300, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    rig
}

#[test]
fn periods_of_a_move_with_two_speed_changes_dont_allocate() {
    let mut rig = with_speed_changes();
    for (change, (at, speed)) in [(100, 50), (200, 300)].into_iter().enumerate() {
        rig.send(&of_the_changes(&format!("at_{}", change + 1)), rig.number_for(&of_the_changes(&format!("at_{}", change + 1)), at));
        rig.send(&of_the_changes(&format!("speed_{}", change + 1)), rig.number_for(&of_the_changes(&format!("speed_{}", change + 1)), speed));
    }
    rig.send(&of_the_changes("count"), Value::Number(2));
    send(&mut rig, move_to(400, 300));
    let allocations: u64 = (0..600).map(|_| rig.step_counting_allocations()).sum();
    assert_eq!(axis(&rig).position, 400);
    assert_eq!(allocations, 0);
}

#[test]
fn a_stopped_move_doesnt_resume() {
    let mut rig = moving();
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    let stopped_at = drive(&rig, |drive| drive.position_uu());
    assert!(stopped_at < 300 * UU_PER_MM);
    rig.steps(200);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), stopped_at);
}

/// Steps through many periods, in which the axis is to stay exactly where it stands.
fn stays_where_it_stands(rig: &mut Rig, after: &str) {
    let stands_at = drive(rig, |drive| drive.position_uu());
    for _ in 0..200 {
        rig.step();
        assert_eq!(drive(rig, |drive| drive.position_uu()), stands_at, "{after}");
    }
}

fn enable(rig: &mut Rig) {
    assert_eq!(command(rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| axis(rig).state != AxisState::Disabled);
}

#[test]
fn a_move_cut_off_by_a_lost_power_stage_a_fault_or_a_disable_does_not_go_on_after_an_enable() {
    type CutOff = (&'static str, fn(&mut Rig));
    let cut_offs: [CutOff; 3] = [
        ("a lost power stage", |rig| drive(rig, |drive| drive.drop_power())),
        ("a fault", |rig| {
            drive(rig, |drive| drive.inject_fault(0x21));
            rig.steps(2);
            assert_eq!(command(rig, AxisCommand::ResetFault), Some(Outcome::Applied));
        }),
        ("a disable", |rig| {
            assert_eq!(command(rig, AxisCommand::Disable), Some(Outcome::Applied));
        }),
    ];
    for keeps_reference in [false, true] {
        for (what, cut_off) in cut_offs {
            let setup = slide_setup(1)
                .disable_while_moving(DisableWhileMoving::AtOnce)
                .keeps_reference(keeps_reference);
            let mut rig = started_with(config_set_up(SLIDE, setup), |_| ());
            assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
            rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
            assert_eq!(command(&mut rig, move_to(300, 100)), Some(Outcome::Applied));
            rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
            cut_off(&mut rig);
            rig.step_until("the stage is off", 20, |rig| axis(rig).state == AxisState::Disabled);
            assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
            stays_where_it_stands(&mut rig, what);
            assert!(drive(&rig, |drive| drive.powered()), "{what}");
        }
    }
}

#[test]
fn a_kept_reference_takes_the_next_move_after_a_move_was_cut_off() {
    let mut rig = started_with(config_set_up(SLIDE, slide_setup(1).keeps_reference(true)), |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, move_to(300, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    drive(&rig, |drive| drive.drop_power());
    rig.steps(2);
    enable(&mut rig);
    stand_at(&mut rig, 20);
}

#[test]
fn a_stopped_move_does_not_go_on_after_a_homing() {
    let mut rig = moving();
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    stays_where_it_stands(&mut rig, "homing");
    stand_at(&mut rig, 20);
}

#[test]
fn a_set_point_an_earlier_program_left_in_the_drive_is_never_gone_to() {
    let far = 300 * UU_PER_MM;
    let mut rig = started(|drive| drive.leave_setpoint(far, 100_000, 500_000));
    stays_where_it_stands(&mut rig, "the start");
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    stays_where_it_stands(&mut rig, "homing");
}

#[test]
fn a_disable_and_an_enable_in_one_period_end_the_move_and_switch_the_stage_off_and_on() {
    let setup = slide_setup(1).disable_while_moving(DisableWhileMoving::AtOnce);
    let mut rig = started_with(config_set_up(SLIDE, setup), |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, move_to(300, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    axis_rules::a_disable_and_an_enable_in_one_period_end_the_move(&mut rig, "Slide");
}

#[test]
fn a_move_after_a_stop_goes_to_the_new_target() {
    let mut rig = moving();
    command(&mut rig, AxisCommand::Stop);
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, move_to(20, 100)), Some(Outcome::Applied));
    rig.step_until("the move ends", 500, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(axis(&rig).position, 20);
}

#[test]
fn a_held_move_stands_until_resumed_and_then_reaches_its_target() {
    let mut rig = moving();
    assert_eq!(command(&mut rig, AxisCommand::Hold), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig).speed == 0);
    rig.steps(50);
    assert!(axis(&rig).held);
    assert!(axis(&rig).position < 300);
    assert_eq!(command(&mut rig, AxisCommand::Resume), Some(Outcome::Applied));
    rig.step_until("the move ends", 500, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(axis(&rig).position, 300);
    assert!(!axis(&rig).held);
}

#[test]
fn a_hold_without_a_move_is_refused() {
    let mut rig = homed();
    assert_eq!(
        command(&mut rig, AxisCommand::Hold),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NoMove)))
    );
}

#[test]
fn a_resume_without_a_held_move_is_refused() {
    let mut rig = homed();
    assert_eq!(
        command(&mut rig, AxisCommand::Resume),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotHeld)))
    );
}

/// More periods than a drive gets to take a command, and than it gets to switch on.
const LONGER_THAN_THE_DEADLINE: usize = 150;
const LONGER_THAN_AN_ENABLE: usize = 1_100;

#[test]
fn a_command_the_drive_does_not_take_in_time_is_given_up_until_the_axis_is_homed() {
    let raised = format!("Slide.{}", axis_condition::COMMAND_NOT_TAKEN);
    let follow = AxisCommand::Speed { speed: 50.0 };
    for not_taken in [AxisCommand::Home.into(), move_to(300, 100), follow.into()] {
        let mut rig = homed();
        drive(&rig, |drive| drive.set_answering(false));
        assert_eq!(command(&mut rig, not_taken), Some(Outcome::Applied));
        rig.step_until("the command is given up", LONGER_THAN_THE_DEADLINE, |rig| {
            axis(rig).state == AxisState::Error
        });
        assert_eq!(rig.edges(&raised), (1, 0), "{not_taken:?}");

        drive(&rig, |drive| drive.set_answering(true));
        rig.steps(LONGER_THAN_THE_DEADLINE);
        assert_eq!(axis(&rig).speed, 0, "{not_taken:?}");
        assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
        rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
        assert_eq!(rig.edges(&raised), (1, 1), "{not_taken:?}");
    }
}

#[test]
fn an_enable_the_drive_does_not_take_in_time_is_given_up_until_the_next_one() {
    let raised = format!("Slide.{}", axis_condition::COMMAND_NOT_TAKEN);
    let mut rig = switched_off(config(SLIDE), |drive| drive.set_answering(false));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the enable is given up", LONGER_THAN_AN_ENABLE, |rig| {
        rig.edges(&raised) == (1, 0)
    });
    assert_eq!(axis(&rig).state, AxisState::Disabled);

    drive(&rig, |drive| drive.set_answering(true));
    rig.steps(LONGER_THAN_AN_ENABLE);
    assert!(!drive(&rig, |drive| drive.powered()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    assert_eq!(rig.edges(&raised), (1, 1));
}

// -- function blocks --

#[test]
fn a_function_stops_the_axis_in_the_period_its_input_arrives_and_keeps_it_stopped_against_a_move() {
    let mut rig = moving();
    set_door(&rig, false);
    // This period's exchange carries the open door in and the function's stop out in its image;
    // the next exchange delivers that image.
    rig.step();
    rig.step();
    assert_ne!(controlword(&rig.sim.outputs(DRIVE)) & HALT, 0);
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    let stopped_at = drive(&rig, |drive| drive.position_uu());

    // The drive takes the move, and the function stops the axis again in the same period.
    assert_eq!(command(&mut rig, move_to(20, 100)), Some(Outcome::Applied));
    set_door(&rig, true);
    rig.steps(100);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), stopped_at);
}

// -- faults --

#[test]
fn a_drive_fault_is_raised_once_and_its_reset_is_cleared_once_the_drive_has_left_the_fault() {
    let mut rig = moving();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(10);
    assert_eq!(axis(&rig).state, AxisState::Error);
    assert_eq!(rig.edges("Slide.drive_fault"), (1, 0));
    assert_eq!(
        command(&mut rig, move_to(20, 100)),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Faulted)))
    );

    rig.sim.record();
    assert_eq!(
        command(&mut rig, AxisCommand::ResetFault),
        Some(Outcome::Applied)
    );
    rig.steps(20);
    // The simulated drive leaves its fault in the exchange that first carries the reset.
    let with_the_reset = rig
        .sim
        .recorded()
        .iter()
        .filter(|images| controlword(&images[usize::from(DRIVE)]) & FAULT_RESET != 0)
        .count();
    assert_eq!(with_the_reset, 1);
    assert_eq!(rig.edges("Slide.drive_fault"), (1, 1));
    assert_eq!(axis(&rig).state, AxisState::Disabled);
}

#[test]
fn a_fault_reset_under_way_stays_set_over_a_failed_exchange() {
    let mut rig = homed();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(5);
    // The reset is taken and goes into the outputs, which the next exchange does not deliver.
    let reset = rig.send("Slide", Value::AxisCommand(AxisCommand::ResetFault));
    rig.step();
    rig.sim.set_failing(true);
    rig.step();
    rig.sim.set_failing(false);
    rig.sim.record();
    rig.step();
    let after_the_failure = controlword(&rig.sim.recorded()[0][usize::from(DRIVE)]);
    assert_ne!(after_the_failure & FAULT_RESET, 0);
    rig.steps(3);
    assert_eq!(rig.outcome(reset), Some(Outcome::Applied));
    assert_eq!(axis(&rig).state, AxisState::Disabled);
}

#[test]
fn a_reset_without_a_fault_is_refused() {
    let mut rig = homed();
    assert_eq!(
        command(&mut rig, AxisCommand::ResetFault),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotFaulted)))
    );
}

#[test]
fn an_opened_safety_circuit_stops_a_move_for_good_and_refuses_motion() {
    let mut rig = moving();
    drive(&rig, |drive| drive.set_sto_open(true));
    rig.steps(5);
    assert_eq!(axis(&rig).safe_torque_off, Some(true));
    assert_eq!(rig.edges("Slide.safe_torque_off"), (1, 0));
    assert_eq!(
        command(&mut rig, move_to(20, 100)),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SafeTorqueOff)))
    );
    let stopped_at = drive(&rig, |drive| drive.position_uu());

    drive(&rig, |drive| drive.set_sto_open(false));
    rig.steps(200);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), stopped_at);
    assert_eq!(rig.edges("Slide.safe_torque_off"), (1, 1));
}

#[test]
fn a_reset_during_the_fault_reaction_is_sent_once_the_drive_is_in_the_fault_state() {
    let mut rig = started(|_| ());
    drive(&rig, |drive| drive.react_to_fault(0x21));
    rig.step();
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.sim.record();
    rig.steps(5);
    let resets = |rig: &Rig| {
        let images = rig.sim.recorded();
        let sent = images.iter().map(|images| controlword(&images[usize::from(DRIVE)]));
        sent.filter(|word| word & FAULT_RESET != 0).count()
    };
    assert_eq!(resets(&rig), 0);
    drive(&rig, |drive| drive.inject_fault(0x21));
    rig.steps(5);
    assert_eq!(resets(&rig), 1);
    assert_ne!(axis(&rig).state, AxisState::Error);
}

// -- bus failure --

#[test]
fn a_stop_during_a_bus_failure_is_taken_and_the_first_resumed_exchange_carries_it() {
    // Without the door function, which stops the axis itself once the door's reading is not
    // known.
    let mut rig = started_with(devices(SLIDE), |_| ());
    command(&mut rig, AxisCommand::Home);
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    command(&mut rig, move_to(300, 100));
    rig.step_until("the axis picks up speed", 200, |rig| {
        axis(rig).speed >= 50
    });
    rig.sim.set_failing(true);
    rig.step();
    let refused = command(&mut rig, move_to(20, 100));
    assert_eq!(refused, Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::NoFrame))));
    let stop = rig.send("Slide", Value::AxisCommand(AxisCommand::Stop));
    rig.steps(3);
    assert_ne!(
        rig.outcome(stop),
        Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::NoFrame)))
    );

    rig.sim.set_failing(false);
    rig.step();
    assert_ne!(controlword(&rig.sim.outputs(DRIVE)) & HALT, 0);
    assert_eq!(rig.outcome(stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig).speed == 0);
    let stopped_at = drive(&rig, |drive| drive.position_uu());
    rig.steps(100);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), stopped_at);
}

#[test]
fn a_fault_reset_whose_first_exchange_failed_still_clears_the_fault() {
    let mut rig = started(|_| ());
    drive(&rig, |drive| drive.inject_fault(0x21));
    rig.step();
    let reset = rig.send("Slide", Value::AxisCommand(AxisCommand::ResetFault));
    rig.step();
    rig.sim.set_failing(true);
    rig.steps(3);
    rig.sim.set_failing(false);
    rig.steps(3);
    assert_eq!(rig.outcome(reset), Some(Outcome::Applied));
    assert_ne!(axis(&rig).state, AxisState::Error);
}

#[test]
fn a_function_blocks_command_that_would_move_the_axis_is_refused_while_the_exchange_fails() {
    let mut config = devices(SLIDE);
    let slide = config.axis("Slide");
    let goes = config.virtual_signal("Goes", false).client_writable();
    let answers = Arc::new(Mutex::new(Vec::new()));
    let given = answers.clone();
    config.on_cycle("Mover", move |io| {
        if io.read(goes) {
            let to = AxisCommand::MoveTo { position: 100.0, direction: None };
            given.lock().unwrap().push(io.set(slide, to));
        }
    });
    let mut rig = started_with(config, |_| ());
    command(&mut rig, AxisCommand::Home);
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    rig.sim.set_failing(true);
    rig.step();
    rig.send("Goes", Value::Digital(true));
    rig.step();
    assert_eq!(*answers.lock().unwrap(), [Err(Reason::DevicesNotReached(NotReached::NoFrame))]);
}

#[test]
fn a_disable_during_a_bus_failure_is_taken_and_switches_the_stage_off_once_the_drive_reports() {
    let mut rig = started_with(devices(SLIDE), |_| ());
    rig.sim.set_failing(true);
    rig.step();
    let disable = rig.send("Slide", Value::AxisCommand(AxisCommand::Disable));
    rig.steps(3);
    rig.sim.set_failing(false);
    rig.steps(3);
    assert_eq!(rig.outcome(disable), Some(Outcome::Applied));
    assert!(!drive(&rig, |drive| drive.powered()));
}

/// Moving, on a machine without a function block, that states what a `Disable` in motion does.
fn moving_with_no_block(does: DisableWhileMoving) -> Rig {
    let setup = slide_setup(1).disable_while_moving(does);
    let mut rig = started_with(devices_set_up(SLIDE, setup), |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, move_to(300, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    rig
}

#[test]
fn a_loss_of_control_in_a_move_brakes_the_axis_and_switches_it_off_whatever_a_disable_in_motion_does() {
    use DisableWhileMoving::{AtOnce, Refuse, StopFirst};
    let seen = axis_rules::DriveSeen {
        position: DRIVE,
        another: DOOR,
        powered: &|rig| drive(rig, |drive| drive.powered()),
        started_by: &|images| controlword(&images[usize::from(DRIVE)]) & START != 0,
    };
    for stated in [StopFirst, Refuse, AtOnce] {
        axis_rules::a_loss_of_control_ends_a_move(&|| moving_with_no_block(stated), "Slide", &seen);
    }
}

#[test]
fn an_axis_whose_drive_does_not_take_a_stop_takes_a_disable_also_where_one_in_motion_is_refused() {
    let mut rig = moving_with_no_block(DisableWhileMoving::Refuse);
    // Halt is not defined for this option: the drive goes on.
    drive(&rig, |drive| drive.store(0x605D, 0, &0i16.to_le_bytes()));
    axis_rules::an_axis_that_does_not_slow_down_for_a_stop_takes_a_disable(&mut rig, "Slide");
    rig.steps(2);
    assert!(!drive(&rig, |drive| drive.powered()));
}

// -- a disable while the axis moves --

#[test]
fn an_axis_that_does_not_slow_down_for_the_stop_before_a_disable_is_switched_off_all_the_same() {
    let mut rig = moving();
    // Halt is not defined for this option: the drive goes on.
    drive(&rig, |drive| drive.store(0x605D, 0, &0i16.to_le_bytes()));
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.step_until("the stage is off", 150, |rig| !drive(rig, |drive| drive.powered()));
    assert!(axis(&rig).position < 300);
}

#[test]
fn an_axis_that_slows_down_for_the_stop_before_a_disable_stays_powered_until_it_stands() {
    let mut rig = homed();
    let gentle = Given { rates: Some((100, 50)), ..move_to(400, 100) };
    assert_eq!(command(&mut rig, gentle), Some(Outcome::Applied));
    rig.step_until("the axis is at speed", 1000, |rig| axis(rig).speed == 100);
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    let mut braked = 0;
    while axis(&rig).speed != 0 {
        assert!(drive(&rig, |drive| drive.powered()), "switched off at {}", axis(&rig).speed);
        rig.step();
        braked += 1;
    }
    assert!(braked > 150, "it braked for {braked} periods only");
    rig.step_until("the stage is off", 20, |rig| !drive(rig, |drive| drive.powered()));
}

// -- invariant, not a behaviour: the device's period code doesn't allocate --

#[test]
fn periods_with_homing_a_move_a_stop_and_a_fault_dont_allocate() {
    let mut rig = started(|_| ());
    rig.outcomes.clear();
    let mut allocations = 0;
    let script = [
        (0, AxisCommand::Home.into()),
        (100, move_to(300, 100)),
        (160, AxisCommand::Stop.into()),
        (260, move_to(40, 100)),
        (400, AxisCommand::ResetFault.into()),
    ];
    let mut sent = Vec::new();
    for period in 0..450 {
        for (at, command) in script {
            if at == period {
                let (written, id) = send(&mut rig, command);
                sent.extend(written);
                sent.push(id);
            }
        }
        if period == 380 {
            drive(&rig, |drive| drive.inject_fault(0x21));
        }
        rig.sim.set_failing(period % 97 == 96);
        allocations += rig.step_counting_allocations();
    }
    assert_eq!(allocations, 0);
    for id in sent {
        assert_eq!(rig.outcome(id), Some(Outcome::Applied), "{:?}", rig.outcomes);
    }
}

#[test]
fn a_function_that_reads_an_input_stops_the_axis_when_the_exchange_fails() {
    let mut rig = moving();
    rig.sim.set_failing(true);
    rig.steps(2);
    rig.sim.set_failing(false);
    rig.step();
    assert_ne!(controlword(&rig.sim.outputs(DRIVE)) & HALT, 0);
}

/// The slide's limits of a quantity, as the description gives them.
fn limits(rig: &Rig, quantity: Quantity) -> Limits {
    let description = &rig.port.description;
    let slide = &description.targets[usize::from(description.target("Slide").unwrap())];
    slide.limits_of(quantity).expect("the slide has limits")
}

#[test]
fn without_a_conversion_the_axis_is_described_commanded_and_read_in_the_drives_units() {
    let mut rig = started_with(in_device_values(SLIDE), |_| ());
    let description = &rig.port.description;
    let slide = &description.targets[usize::from(description.target("Slide").unwrap())];
    assert_eq!(slide.unit, None);
    assert_eq!(limits(&rig, Quantity::Position), travel_uu());
    let per_mm = i64::from(UU_PER_MM);
    assert_eq!(limits(&rig, Quantity::Speed).max, Some((SPEED_MAX_MM * per_mm) as f64));
    assert_eq!(limits(&rig, Quantity::Acceleration).max, Some((ACCELERATION_MAX_MM * per_mm) as f64));

    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    let target = 120 * UU_PER_MM;
    assert_eq!(command(&mut rig, to_uu(target)), Some(Outcome::Applied));
    rig.step_until("the move ends", 500, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(axis(&rig).position, target);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), target);
}

#[test]
fn with_a_conversion_the_axis_is_described_with_its_unit_and_the_limits_as_the_machine_states_them() {
    let rig = started(|_| {});
    let description = &rig.port.description;
    let slide = &description.targets[usize::from(description.target("Slide").unwrap())];
    assert_eq!(slide.unit.as_deref(), Some("mm"));
    assert_eq!(limits(&rig, Quantity::Position), TRAVEL_MM);
    assert_eq!(limits(&rig, Quantity::Speed).max, Some(SPEED_MAX_MM as f64));
    assert_eq!(limits(&rig, Quantity::Acceleration).max, Some(ACCELERATION_MAX_MM as f64));
}

#[test]
fn an_axis_whose_highest_acceleration_is_not_stated_is_refused_before_the_bus_is_touched() {
    let mut config = file(SLIDE);
    let slide = config.axis("Slide");
    config.configure(slide, slide_setup(UU_PER_MM.unsigned_abs()));
    refused_before_the_bus(config);
}

#[test]
fn a_stop_before_the_first_move_brakes_at_the_highest_acceleration_the_machine_states() {
    let mut rig = started(|_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, AxisCommand::Speed { speed: 100.0 }), Some(Outcome::Applied));
    rig.step_until("the slide follows", 200, |rig| axis(rig).speed != 0);
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step();
    let image = rig.sim.outputs(DRIVE);
    let deceleration = u32::from_le_bytes(image[14..18].try_into().unwrap());
    assert_eq!(i64::from(deceleration), ACCELERATION_MAX_MM * i64::from(UU_PER_MM));
}

#[test]
fn a_homing_run_that_is_stopped_brakes_in_homing_mode() {
    let mut rig = started_with(config(SLIDE), |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the axis homes", 20, |rig| axis(rig).speed != 0);
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    const HOMING: u8 = 6;
    let mode = rig.sim.outputs(DRIVE)[18];
    assert_eq!((drive(&rig, |drive| drive.halt_asked()), mode), (true, HOMING));
}

#[test]
fn a_stop_during_homing_brakes_at_the_highest_acceleration_however_gentle_the_last_move_was() {
    let mut rig = homed();
    let gentle = Given { rates: Some((100, 10)), ..move_to(20, 100) };
    assert_eq!(command(&mut rig, gentle), Some(Outcome::Applied));
    rig.step_until("the gentle move ends", 1000, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the axis searches", 20, |rig| axis(rig).speed != 0);
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    let image = rig.sim.outputs(DRIVE);
    let deceleration = u32::from_le_bytes(image[14..18].try_into().unwrap());
    assert_eq!(i64::from(deceleration), ACCELERATION_MAX_MM * i64::from(UU_PER_MM));
}

// -- where a move ends --

/// The slide homed, commanded in the drive's units.
fn homed_in_device_values() -> Rig {
    let mut rig = started_with(in_device_values(SLIDE), |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    rig
}

const UU: u32 = UU_PER_MM.unsigned_abs();

/// A move in the drive's units, at 100 mm/s.
fn in_uu(command: AxisCommand) -> Given {
    Given {
        command,
        rates: Some((100 * i64::from(UU), 500 * i64::from(UU))),
    }
}

fn to_uu(position: i32) -> Given {
    in_uu(AxisCommand::MoveTo {
        position: position.into(),
        direction: None,
    })
}

fn move_by(distance: i32, speed: u32) -> Given {
    Given {
        command: AxisCommand::MoveBy { distance: distance.into() },
        rates: Some((speed.into(), 500)),
    }
}

/// Commands the slide and steps until the move has ended.
fn moved(rig: &mut Rig, to: impl Into<Given>) {
    assert_eq!(command(rig, to), Some(Outcome::Applied));
    rig.step_until("the move ends", 1000, |rig| axis(rig).state == AxisState::Idle);
}

#[test]
fn a_guard_that_holds_the_axis_to_positions_sees_where_a_move_ends_however_it_is_given() {
    const REACH_MM: i32 = 150;
    const STANDS_AT_MM: i32 = 100;
    let mut config = devices(SLIDE);
    let slide = config.axis("Slide");
    config.on_command("Reach", move |io, command| {
        let Value::AxisCommand(given) = command.value else {
            return Ok(());
        };
        match io.move_end(slide, given) {
            Some(end) if command.target == slide.id() && end > REACH_MM.into() => {
                Err(Refusal("beyond the reach"))
            }
            _ => Ok(()),
        }
    });
    let mut rig = started_with(config, |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    moved(&mut rig, move_to(STANDS_AT_MM, 100));
    let refused = |outcome| matches!(outcome, Some(Outcome::Rejected(Reason::Refused { .. })));
    assert!(refused(command(&mut rig, move_to(REACH_MM + 1, 100))));
    assert!(refused(command(&mut rig, move_by(REACH_MM - STANDS_AT_MM + 1, 100))));
    // Within the reach the guard lets it through to the axis, which has no such command.
    assert_eq!(command(&mut rig, move_by(REACH_MM - STANDS_AT_MM, 100)), LACKED);
}

const LACKED: Option<Outcome> = Some(Outcome::Rejected(Reason::NoSuchCommand));

#[test]
fn a_move_by_a_distance_is_rejected_as_no_command_of_the_axis_and_the_axis_stays_where_it_is() {
    let mut rig = homed();
    moved(&mut rig, move_to(120, 100));
    assert!(!features(&rig).contains(&move_by(30, 100).command.feature().unwrap()));
    assert_eq!(command(&mut rig, move_by(30, 100)), LACKED);
    rig.steps(20);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), 120 * UU_PER_MM);
    assert_eq!((axis(&rig).state, axis(&rig).target), (AxisState::Idle, Some(120)));
}

#[test]
fn a_fault_forgets_where_the_last_move_ended() {
    let mut rig = homed_in_device_values();
    moved(&mut rig, to_uu(120 * UU_PER_MM));
    drive(&rig, |drive| drive.inject_fault(0x21));
    rig.step();
    assert_eq!(axis(&rig).target, None);
}

// -- a rotary axis --

const TURN: u32 = 360;

/// The slide's configuration as a rotary table: positions in degrees, at the slide's scale, a
/// turn of 360.
fn table() -> Config {
    let mut config = file(SLIDE);
    let table = config.axis("Slide");
    config.convert(table, Scale::new(NonZeroI32::new(UU_PER_MM).unwrap(), "deg"));
    let turn = NonZeroU32::new(TURN).unwrap();
    config.configure(table, slide_setup(1).mode(AxisMode::Rotary { turn }));
    state_speeds(&mut config, 1);
    config
}

/// Modulo Mode 4, the move to the absolute position, and the Modulo Factor of one turn of the
/// table, as the drive stores them.
fn store_modulo(drive: &mut SimIx7nh) {
    drive.store(0x240B, 0, &4u16.to_le_bytes());
    drive.store(0x240C, 0, &((TURN * UU) as i32).to_le_bytes());
}

/// The table homed, on a drive that has the modulo of one turn stored and active.
fn rotary() -> Rig {
    let mut rig = started_with(table(), |drive| {
        store_modulo(drive);
        drive.power_cycle();
    });
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    rig
}

/// A move to a position, the stated way round.
fn round(direction: Direction, to: Given) -> Given {
    let command = match to.command {
        AxisCommand::MoveTo { position, .. } => AxisCommand::MoveTo {
            position,
            direction: Some(direction),
        },
        other => other,
    };
    Given { command, ..to }
}

/// Makes a move and gives how far the drive turned for it, in degrees.
fn turned(rig: &mut Rig, to: Given) -> i64 {
    let before = drive(rig, |drive| drive.travelled_uu());
    moved(rig, to);
    (drive(rig, |drive| drive.travelled_uu()) - before) / i64::from(UU)
}

#[test]
fn on_a_rotary_axis_a_move_to_a_position_goes_round_the_way_it_says_and_the_position_starts_over() {
    let mut rig = rotary();
    assert_eq!(turned(&mut rig, round(Direction::Positive, move_to(300, 300))), 300);
    assert_eq!(turned(&mut rig, round(Direction::Positive, move_to(30, 300))), 90);
    assert_eq!((axis(&rig).position, axis(&rig).target), (30, Some(30)));
    assert_eq!(turned(&mut rig, round(Direction::Negative, move_to(300, 300))), -90);
    assert_eq!((axis(&rig).position, axis(&rig).target), (300, Some(300)));
}

/// The table on its way round the positive way to 300 degrees, with less than half a turn
/// behind it. How far the drive had turned before the move.
fn turning_towards_300(rig: &mut Rig) -> i64 {
    let before = drive(rig, |drive| drive.travelled_uu());
    let on = round(Direction::Positive, move_to(300, 100));
    assert_eq!(command(rig, on), Some(Outcome::Applied));
    rig.step_until("the table is on its way", 400, |rig| (60..150).contains(&axis(rig).position));
    before
}

/// Steps until the table stands, and gives how far the drive turned since `before`, in degrees.
fn turned_since(rig: &mut Rig, before: i64) -> i64 {
    rig.step_until("the table stands", 2000, |rig| axis(rig).state == AxisState::Idle);
    (drive(rig, |drive| drive.travelled_uu()) - before) / i64::from(UU)
}

#[test]
fn on_a_rotary_axis_a_move_given_during_a_move_goes_round_the_way_it_says_from_where_the_table_is()
{
    let mut rig = rotary();
    let before = turning_towards_300(&mut rig);
    // 30 lies behind the table: the positive way there is on past 300 and zero.
    let on = round(Direction::Positive, move_to(30, 100));
    assert_eq!(command(&mut rig, on), Some(Outcome::Applied));
    assert_eq!(turned_since(&mut rig, before), 360 + 30);
    assert_eq!(axis(&rig).position, 30);
}

#[test]
fn on_a_rotary_axis_a_move_without_a_direction_given_during_a_move_goes_the_shorter_way_from_where_the_table_is()
{
    let mut rig = rotary();
    let before = turning_towards_300(&mut rig);
    // 30 lies less than half a turn behind the table: the shorter way turns it round.
    assert_eq!(command(&mut rig, move_to(30, 100)), Some(Outcome::Applied));
    assert_eq!(turned_since(&mut rig, before), 30);
    assert_eq!(axis(&rig).position, 30);
}

#[test]
fn on_a_rotary_axis_a_guard_sees_a_move_by_a_distance_end_at_a_place_of_the_turn() {
    let seen = Arc::new(Mutex::new(None));
    let told = seen.clone();
    let mut config = table();
    let turned = config.axis("Slide");
    config.on_command("Watcher", move |io, command| {
        if let Value::AxisCommand(given) = command.value
            && command.target == turned.id()
        {
            *told.lock().unwrap() = io.move_end(turned, given);
        }
        Ok(())
    });
    let mut rig = started_with(config, |drive| {
        store_modulo(drive);
        drive.power_cycle();
    });
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    // The guard is asked before the axis, which takes no move by a distance.
    assert_eq!(command(&mut rig, move_by(360 + 30, 300)), LACKED);
    assert_eq!(*seen.lock().unwrap(), Some(30.0));
    moved(&mut rig, round(Direction::Positive, move_to(30, 300)));
    assert_eq!(command(&mut rig, move_by(-40, 300)), LACKED);
    assert_eq!(*seen.lock().unwrap(), Some(350.0));
}

#[test]
fn on_a_rotary_axis_the_shorter_way_back_crosses_zero_after_more_than_a_turn() {
    let mut rig = rotary();
    let on = |to| round(Direction::Positive, move_to(to, 300));
    assert_eq!(turned(&mut rig, on(300)) + turned(&mut rig, on(30)), 360 + 30);
    assert_eq!(axis(&rig).position, 30);
    assert_eq!(turned(&mut rig, move_to(350, 300)), -40);
    assert_eq!(axis(&rig).position, 350);
}

#[test]
fn the_position_of_a_drive_that_starts_over_stays_within_one_turn_however_far_the_axis_turns() {
    let mut rig = rotary();
    for step in 1..=8 {
        moved(&mut rig, round(Direction::Positive, move_to(step * 100 % 360, 300)));
        let position = drive(&rig, |drive| drive.position_uu());
        assert!((0..(TURN * UU) as i32).contains(&position), "{position}");
    }
    assert_eq!(axis(&rig).position, 8 * 100 % 360);
}

#[test]
fn a_rotary_axis_is_described_with_one_turn_as_its_positions_and_a_position_beyond_it_is_rejected()
{
    let mut rig = rotary();
    // The whole turn is the place 0 again; every place before it can be named with decimals.
    let one_turn = Limits::between(0, TURN);
    assert_eq!(limits(&rig, Quantity::Position), one_turn);
    assert_eq!(
        command(&mut rig, move_to(i32::try_from(TURN).unwrap() + 1, 300)),
        Some(Outcome::Rejected(Reason::OutOfRange))
    );
}

#[test]
fn a_rotary_axis_on_a_drive_without_its_modulo_stored_restarts_the_drive_and_stops_the_start() {
    let (started, sim) = start_attempt_on(table(), |_| ());
    assert!(matches!(started, Err(StartError::Bus(_))), "{started:?}");
    assert_eq!(sim.with_device::<SimIx7nh, _>(DRIVE, |drive| drive.restarts()), 1);
}

#[test]
fn a_linear_axis_on_a_drive_with_a_modulo_stored_restarts_the_drive_and_stops_the_start() {
    let (started, sim) = start_attempt(SLIDE, store_modulo);
    assert!(matches!(started, Err(StartError::Bus(_))), "{started:?}");
    assert_eq!(sim.with_device::<SimIx7nh, _>(DRIVE, |drive| drive.restarts()), 1);
}

#[test]
fn a_move_is_refused_once_a_rotary_axis_reads_a_position_outside_one_turn() {
    // Stored, and not active: the drive was not switched off and on since.
    let mut rig = started_with(table(), store_modulo);
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    // Without its modulo the drive counts on past one turn.
    moved(&mut rig, round(Direction::Positive, move_to(300, 300)));
    moved(&mut rig, round(Direction::Positive, move_to(30, 300)));
    assert_eq!(
        command(&mut rig, move_to(40, 300)),
        Some(Outcome::Rejected(Reason::Device("modulo_inactive")))
    );
}

// -- a speed or a torque to follow --

fn speed(mm_s: i32) -> AxisCommand {
    AxisCommand::Speed { speed: mm_s.into() }
}

fn torque(torque: i32) -> AxisCommand {
    AxisCommand::Torque { torque: torque.into() }
}

/// Homed, and following 50 mm/s.
fn following() -> Rig {
    let mut rig = homed();
    assert_eq!(command(&mut rig, speed(50)), Some(Outcome::Applied));
    rig.step_until("the axis goes at the speed", 20, |rig| axis(rig).speed == 50);
    rig
}

fn stopped(rig: &mut Rig) {
    assert_eq!(command(rig, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
}

/// Whether the drive stands where it is over the next periods.
fn stays(rig: &mut Rig) -> bool {
    let at = drive(rig, |drive| drive.position_uu());
    rig.steps(200);
    drive(rig, |drive| drive.position_uu()) == at
}

#[test]
fn a_speed_is_followed_in_the_drives_units_until_another_is_given() {
    let mut rig = following();
    assert_eq!(axis(&rig).state, AxisState::Moving);
    assert_eq!(drive(&rig, |drive| drive.velocity_uu()), 50 * UU_PER_MM);
    assert_eq!(axis(&rig).target, None);
    rig.steps(50);
    assert_eq!(axis(&rig).speed, 50);
    assert_eq!(command(&mut rig, speed(-20)), Some(Outcome::Applied));
    rig.step_until("the axis goes the other way", 20, |rig| axis(rig).speed == -20);
}

#[test]
fn a_speed_of_zero_stands_still_and_the_axis_keeps_following() {
    let mut rig = following();
    assert_eq!(command(&mut rig, speed(0)), Some(Outcome::Applied));
    rig.step_until("the axis stands", 20, |rig| axis(rig).speed == 0);
    assert_eq!(axis(&rig).state, AxisState::Moving);
    assert_eq!(command(&mut rig, speed(30)), Some(Outcome::Applied));
    rig.step_until("the axis goes again", 20, |rig| axis(rig).speed == 30);
}

#[test]
fn a_stop_ends_a_followed_speed_and_the_axis_stays_where_it_stopped() {
    let mut rig = following();
    stopped(&mut rig);
    assert!(stays(&mut rig));
}

#[test]
fn a_move_is_refused_while_a_speed_is_followed_and_reaches_its_target_after_a_stop() {
    let mut rig = following();
    assert_eq!(
        command(&mut rig, move_to(20, 100)),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Busy)))
    );
    stopped(&mut rig);
    moved(&mut rig, move_to(20, 100));
    assert_eq!(drive(&rig, |drive| drive.position_uu()), 20 * UU_PER_MM);
}

#[test]
fn a_move_that_was_stopped_does_not_resume_once_a_speed_followed_after_it_is_stopped() {
    let mut rig = moving();
    stopped(&mut rig);
    assert_eq!(command(&mut rig, speed(-10)), Some(Outcome::Applied));
    rig.step_until("the axis goes back", 20, |rig| axis(rig).speed == -10);
    stopped(&mut rig);
    assert!(stays(&mut rig));
}

#[test]
fn a_torque_accelerates_the_axis_is_read_back_and_a_stop_brakes_it() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, torque(50)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 100, |rig| axis(rig).speed > 0);
    let slower = drive(&rig, |drive| drive.velocity_uu());
    rig.steps(10);
    assert!(drive(&rig, |drive| drive.velocity_uu()) > slower);
    assert_eq!(axis(&rig).torque, Some(50));
    stopped(&mut rig);
    assert!(stays(&mut rig));
}

#[test]
fn a_speed_given_while_a_torque_is_followed_is_taken_without_braking_first() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, torque(5)), Some(Outcome::Applied));
    rig.step_until("the axis is up to speed", 500, |rig| axis(rig).speed >= 50);
    assert_eq!(command(&mut rig, speed(60)), Some(Outcome::Applied));
    for _ in 0..5 {
        assert!(axis(&rig).speed >= 50, "{}", axis(&rig).speed);
        rig.step();
    }
}

#[test]
fn a_speed_or_a_torque_before_homing_is_refused() {
    let mut rig = started(|_| ());
    for setpoint in [speed(10), torque(10)] {
        assert_eq!(
            command(&mut rig, setpoint),
            Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotHomed)))
        );
    }
}

#[test]
fn a_speed_beyond_the_speed_limit_is_rejected_as_out_of_range_either_way_round() {
    let mut rig = homed();
    let limit = limits(&rig, Quantity::Speed).max.unwrap() as i32;
    for beyond in [limit + 1, -limit - 1] {
        assert_eq!(
            command(&mut rig, speed(beyond)),
            Some(Outcome::Rejected(Reason::OutOfRange))
        );
    }
    assert_eq!(command(&mut rig, speed(-limit)), Some(Outcome::Applied));
}

#[test]
fn a_torque_beyond_the_limit_the_machine_states_is_rejected_as_out_of_range() {
    let mut config = devices(SLIDE);
    let slide = config.axis("Slide");
    let stated = Limits::between(-200, 200);
    config.limit(slide, Quantity::Torque, stated);
    let mut rig = started_with(config, |_| ());
    assert_eq!(limits(&rig, Quantity::Torque), stated);
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(
        command(&mut rig, torque(201)),
        Some(Outcome::Rejected(Reason::OutOfRange))
    );
    assert_eq!(command(&mut rig, torque(-200)), Some(Outcome::Applied));
}

/// The drive's steps of a torque in one percent of rated torque.
const TORQUE_STEPS_PER_PERCENT: i64 = 10;

/// What the drive's Maximum Torque holds, in its steps.
fn maximum_torque(rig: &Rig) -> i64 {
    drive(rig, |drive| drive.u32_object(0x6072, 0)).into()
}

#[test]
fn without_a_stated_torque_limit_the_axis_has_the_drives_maximum_torque_at_power_on_either_way() {
    let at_power_on = i64::from(SimIx7nh::new().u32_object(0x6072, 0));
    let mut rig = homed();
    let most = at_power_on / TORQUE_STEPS_PER_PERCENT;
    assert_eq!(limits(&rig, Quantity::Torque), Limits::between(-most as f64, most as f64));
    assert_eq!(maximum_torque(&rig), at_power_on);
    let most = i32::try_from(most).unwrap();
    for beyond in [most + 1, -most - 1] {
        assert_eq!(command(&mut rig, torque(beyond)), Some(Outcome::Rejected(Reason::OutOfRange)));
    }
    assert_eq!(command(&mut rig, torque(-most)), Some(Outcome::Applied));
}

#[test]
fn a_stated_torque_limit_reaches_the_drive_as_its_maximum_torque_by_its_larger_side() {
    let mut config = devices(SLIDE);
    let slide = config.axis("Slide");
    // With a decimal, which the drive resolves.
    let (push, pull) = (120.5, -50.0);
    config.limit(slide, Quantity::Torque, Limits::between(pull, push));
    let rig = started_with(config, |_| ());
    assert_eq!(maximum_torque(&rig) as f64, push * TORQUE_STEPS_PER_PERCENT as f64);
}

#[test]
fn a_drive_that_refuses_its_maximum_torque_stops_the_start() {
    let (started, _) = start_attempt(SLIDE, |drive| drive.refuse_write(0x6072, 0));
    assert!(matches!(started, Err(StartError::Bus(_))), "{started:?}");
}

#[test]
fn a_torque_is_commanded_in_percent_and_read_with_the_drives_decimals() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, torque(50)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 100, |rig| axis(rig).speed > 0);
    let steps = drive(&rig, |drive| drive.torque_steps());
    assert_eq!(steps, 50 * TORQUE_STEPS_PER_PERCENT);
    let read = rig.reading(&setting(TORQUE)).value;
    assert_eq!(read, Value::Decimal(Some(steps as f64 / TORQUE_STEPS_PER_PERCENT as f64)));
    let description = &rig.port.description;
    let part = &description.targets[usize::from(description.target(&setting(TORQUE)).unwrap())];
    assert!(part.unit.as_deref().is_some_and(|unit| unit.starts_with('%')), "{:?}", part.unit);
}

#[test]
fn a_fault_ends_a_followed_speed_for_good() {
    let mut rig = following();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(10);
    assert_eq!(axis(&rig).state, AxisState::Error);
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.steps(20);
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert!(stays(&mut rig));
}

// -- a function block that drives the axis --

const WANTED: &str = "SlideWanted";
const POSITION_LOOP: &str = "SlideToWanted";

/// The slide under a function block that, in every period, gives it a speed in proportion to
/// how far it is from the position a client wrote to a number.
fn position_loop() -> Rig {
    let mut config = devices(SLIDE);
    let slide = config.axis("Slide");
    let wanted = config.virtual_signal(WANTED, 0).client_writable();
    config.on_cycle(POSITION_LOOP, move |io| {
        let Some(now) = io.read(slide) else {
            return;
        };
        let speed = ((f64::from(io.read(wanted)) - now.position) * 4.0).clamp(-100.0, 100.0);
        // Refused until the axis is homed.
        let _ = io.set(slide, AxisCommand::Speed { speed });
    });
    let mut rig = started_with(config, |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the loop has the axis", 300, |rig| axis(rig).state == AxisState::Moving);
    rig
}

fn at(rig: &Rig, position_mm: i32) -> bool {
    (axis(rig).position, axis(rig).speed) == (position_mm, 0)
}

#[test]
fn a_function_block_brings_the_axis_to_a_number_a_client_gives_with_a_speed_in_every_period() {
    let mut rig = position_loop();
    for wanted in [200, 60] {
        assert_eq!(rig.command(WANTED, Value::Number(wanted)), Some(Outcome::Applied));
        rig.step_until("the axis is where it is wanted", 1000, |rig| at(rig, wanted));
    }
}

#[test]
fn a_function_blocks_command_to_an_axis_is_held_to_the_axis_limits() {
    let mut config = devices(SLIDE);
    let slide = config.axis("Slide");
    let refused = config.virtual_signal("Refused", false).read_only();
    config.on_cycle("TooFast", move |io| {
        let too_fast = AxisCommand::Speed { speed: i32::MAX.into() };
        io.set(refused, io.set(slide, too_fast) == Err(Reason::OutOfRange));
    });
    let mut rig = started_with(config, |_| ());
    rig.step();
    assert_eq!(rig.reading("Refused").value, Value::Digital(true));
}

#[test]
fn periods_in_which_a_function_block_gives_the_axis_a_speed_dont_allocate() {
    let mut rig = position_loop();
    assert_eq!(rig.command(WANTED, Value::Number(200)), Some(Outcome::Applied));
    let allocations: u64 = (0..50).map(|_| rig.step_counting_allocations()).sum();
    assert_eq!(allocations, 0);
}

// -- what a fault code means --

#[test]
fn a_fault_code_the_axis_reports_is_explained_in_its_description_and_an_unknown_one_is_not() {
    let mut rig = started(|_| ());
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.step();
    let code = axis(&rig).fault_code.expect("the fault has a code");
    let description = &rig.port.description;
    let reports = description.target(&format!("Slide.{FAULT_CODE}")).unwrap();
    let reports = &description.targets[usize::from(reports)];
    assert!(reports.fault(code).is_some_and(|text| !text.is_empty()));
    assert_eq!(reports.fault(u32::MAX), None);
}

// -- the power stage on request --

#[test]
fn the_power_stage_is_off_from_the_start_until_an_enable() {
    let mut rig = switched_off(config(SLIDE), |_| ());
    rig.steps(50);
    assert!(!drive(&rig, |drive| drive.powered()));
    assert_eq!(axis(&rig).state, AxisState::Disabled);
    assert_eq!(
        command(&mut rig, AxisCommand::Home),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)))
    );
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
}

#[test]
fn an_axis_reads_as_disabled_until_its_power_stage_is_on() {
    let mut rig = switched_off(config(SLIDE), |_| ());
    rig.send("Slide", Value::AxisCommand(AxisCommand::Enable));
    rig.step_until("the power stage is on", 20, |rig| {
        let powered = drive(rig, |drive| drive.powered());
        assert_eq!(axis(rig).state == AxisState::Disabled, !powered);
        powered
    });
}

#[test]
fn a_home_while_the_power_stage_is_still_coming_on_is_refused() {
    let mut rig = switched_off(config(SLIDE), |_| ());
    rig.send("Slide", Value::AxisCommand(AxisCommand::Enable));
    let home = rig.send("Slide", Value::AxisCommand(AxisCommand::Home));
    rig.steps(2);
    assert_eq!(
        rig.outcome(home),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)))
    );
}

#[test]
fn a_power_stage_lost_unasked_stays_off_until_an_enable() {
    let mut rig = homed();
    drive(&rig, |drive| drive.drop_power());
    rig.steps(50);
    assert!(!drive(&rig, |drive| drive.powered()), "the stage came back on by itself");
    assert_eq!(axis(&rig).state, AxisState::Disabled);
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    rig.step();
    assert_eq!(axis(&rig).state, AxisState::NotHomed);
}

#[test]
fn a_power_stage_lost_unasked_is_raised_until_the_axis_is_enabled_again() {
    let mut rig = homed();
    drive(&rig, |drive| drive.drop_power());
    rig.steps(5);
    assert_eq!(rig.edges("Slide.power_lost"), (1, 0));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step();
    assert_eq!(rig.edges("Slide.power_lost"), (1, 1));
}

/// The slide stopped on its way and standing, which the driver keeps halted until the next home
/// or move.
fn stopped_on_its_way() -> Rig {
    let mut rig = moving();
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 500, |rig| axis(rig).state == AxisState::Idle);
    rig
}

#[test]
fn an_enable_after_a_stop_and_a_lost_power_stage_switches_the_power_stage_on() {
    let mut rig = stopped_on_its_way();
    drive(&rig, |drive| drive.drop_power());
    rig.steps(5);
    assert!(!drive(&rig, |drive| drive.powered()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
}

#[test]
fn an_enable_after_a_stop_and_a_disable_switches_the_power_stage_on() {
    let mut rig = stopped_on_its_way();
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.steps(5);
    assert!(!drive(&rig, |drive| drive.powered()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
}

#[test]
fn a_stopped_axis_is_halted_again_once_its_power_stage_is_back_on() {
    let mut rig = stopped_on_its_way();
    assert!(drive(&rig, |drive| drive.halt_asked()));
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.steps(5);
    assert!(!drive(&rig, |drive| drive.halt_asked()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    rig.steps(2);
    assert!(drive(&rig, |drive| drive.halt_asked()));
}

#[test]
fn an_enable_after_a_fault_and_its_reset_switches_the_power_stage_on() {
    let mut rig = homed();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(10);
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.steps(20);
    assert!(!drive(&rig, |drive| drive.powered()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
}

// -- the safety circuit and the power stage --

const SHUTDOWN: u16 = 0x0006;
const DISABLE_VOLTAGE: u16 = 0x0000;

/// Opens the safety circuit for a few periods and closes it again.
fn open_and_close_the_safety_circuit(rig: &mut Rig) {
    drive(rig, |drive| drive.set_sto_open(true));
    rig.steps(5);
    drive(rig, |drive| drive.set_sto_open(false));
    rig.steps(5);
}

/// Switches the power stage on and homes the axis, as a client does after the safety circuit
/// was open.
fn enable_and_home(rig: &mut Rig) {
    assert_eq!(command(rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    assert_eq!(command(rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
}

/// The controlwords the drive is sent in the next periods of an open safety circuit, from the
/// first one the driver made knowing of it.
fn sent_while_the_safety_circuit_is_open(rig: &mut Rig) -> Vec<u16> {
    drive(rig, |drive| drive.set_sto_open(true));
    // The driver learns of the open circuit from this exchange's inputs.
    rig.step();
    rig.sim.record();
    rig.steps(10);
    let images = rig.sim.recorded();
    images.iter().map(|images| controlword(&images[usize::from(DRIVE)])).collect()
}

#[test]
fn while_the_safety_circuit_is_open_the_drive_gets_no_enable_operation_and_no_motion_bit() {
    for mut rig in [homed(), stopped_on_its_way()] {
        let sent = sent_while_the_safety_circuit_is_open(&mut rig);
        assert!(sent.iter().all(|word| [SHUTDOWN, DISABLE_VOLTAGE].contains(word)), "{sent:#06x?}");
        assert!(!drive(&rig, |drive| drive.powered()));
    }
}

#[test]
fn a_drive_that_halt_holds_enabled_through_an_open_safety_circuit_is_sent_shutdown() {
    // Halted, so the word the circuit opens under carries Halt and the drive stays enabled.
    let mut rig = stopped_on_its_way();
    assert!(drive(&rig, |drive| drive.halt_asked()));
    let sent = sent_while_the_safety_circuit_is_open(&mut rig);
    assert_eq!(sent[0], SHUTDOWN, "{sent:#06x?}");
}

#[test]
fn a_fault_is_still_reset_while_the_safety_circuit_is_open() {
    let mut rig = homed();
    drive(&rig, |drive| drive.set_sto_open(true));
    rig.steps(5);
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(5);
    assert_eq!(axis(&rig).state, AxisState::Error);
    rig.sim.record();
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.steps(10);
    let images = rig.sim.recorded();
    let pulses = images.iter().filter(|images| controlword(&images[usize::from(DRIVE)]) & FAULT_RESET != 0);
    assert_eq!(pulses.count(), 1);
    assert_ne!(axis(&rig).state, AxisState::Error);
}

#[test]
fn after_a_stop_in_homing_and_an_opened_and_closed_safety_circuit_the_axis_is_enabled_and_homed() {
    let mut rig = started(|_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the homing run moves", 50, |rig| axis(rig).speed != 0);
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 500, |rig| axis(rig).state == AxisState::NotHomed);

    open_and_close_the_safety_circuit(&mut rig);
    enable_and_home(&mut rig);
}

#[test]
fn an_enable_after_the_safety_circuit_was_open_over_a_latched_stop_switches_the_power_stage_on() {
    let mut rig = stopped_on_its_way();
    drive(&rig, |drive| drive.set_sto_open(true));
    rig.steps(5);
    // The stage is off before the circuit closes.
    assert!(!drive(&rig, |drive| drive.powered()));
    drive(&rig, |drive| drive.set_sto_open(false));
    rig.steps(5);

    enable_and_home(&mut rig);
}

#[test]
fn an_enable_after_the_safety_circuit_was_open_over_a_reset_fault_switches_the_power_stage_on() {
    let mut rig = homed();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(10);
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.steps(20);
    // Enabled again after the reset, the drive is under the Halt the reset latched.
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    rig.steps(2);
    assert!(drive(&rig, |drive| drive.halt_asked()));

    open_and_close_the_safety_circuit(&mut rig);
    enable_and_home(&mut rig);
}

#[test]
fn a_stop_latched_before_the_safety_circuit_opened_halts_the_axis_again_once_it_is_enabled() {
    let mut rig = stopped_on_its_way();
    open_and_close_the_safety_circuit(&mut rig);
    assert!(!drive(&rig, |drive| drive.halt_asked()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    rig.steps(2);
    assert!(drive(&rig, |drive| drive.halt_asked()));
}

#[test]
fn an_enable_is_refused_naming_the_safety_circuit_while_it_is_open() {
    let mut rig = homed();
    drive(&rig, |drive| drive.set_sto_open(true));
    rig.steps(5);
    assert_eq!(
        command(&mut rig, AxisCommand::Enable),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SafeTorqueOff)))
    );
    drive(&rig, |drive| drive.set_sto_open(false));
    rig.steps(5);
    assert!(!drive(&rig, |drive| drive.powered()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
}

/// The slide's drive with its inputs arriving one exchange after it made them.
struct AnsweringLate {
    drive: SimIx7nh,
    made: Vec<u8>,
}

impl SimDevice for AnsweringLate {
    fn identity(&self) -> Identity {
        self.drive.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.drive.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.drive.sdo_read(index, sub)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        self.drive.sdo_write(index, sub, data)
    }

    fn register_write(&mut self, address: u16, data: &[u8]) {
        self.drive.register_write(address, data)
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        self.drive.enter_safe_op()
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        let mut now = vec![0; inputs.len()];
        self.drive.exchange(outputs, &mut now, period);
        let before = std::mem::replace(&mut self.made, now);
        if before.len() == inputs.len() {
            inputs.copy_from_slice(&before);
        }
    }
}

#[test]
fn a_disable_is_no_lost_power_on_a_drive_whose_answer_comes_an_exchange_late() {
    let late = AnsweringLate {
        drive: SimIx7nh::new(),
        made: Vec::new(),
    };
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL1008"), late];
    let mut rig = Rig::start(config(SLIDE), ring).expect("the machine starts");
    set_door(&rig, true);
    rig.steps(2);
    let powered = |rig: &Rig| rig.sim.with_device::<AnsweringLate, _>(DRIVE, |late| late.drive.powered());
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, powered);
    rig.steps(3);
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.steps(10);
    assert!(!powered(&rig));
    assert_eq!(rig.edges("Slide.power_lost"), (0, 0));
}

#[test]
fn an_axis_whose_power_stage_is_still_coming_on_answers_not_enabled_before_not_homed() {
    let not_enabled = Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)));
    for moving in [move_to(100, 100), AxisCommand::Speed { speed: 10.0 }.into()] {
        let mut rig = switched_off(config(SLIDE), |_| ());
        rig.send("Slide", Value::AxisCommand(AxisCommand::Enable));
        rig.step();
        assert_eq!(command(&mut rig, moving), not_enabled, "{moving:?}");
        assert!(!drive(&rig, |drive| drive.powered()), "the stage was on already");
    }
}

#[test]
fn a_power_stage_a_fault_takes_is_a_drive_fault_and_no_lost_power() {
    let mut rig = homed();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(5);
    assert_eq!(rig.edges("Slide.drive_fault"), (1, 0));
    assert_eq!(rig.edges("Slide.power_lost"), (0, 0));
}

#[test]
fn a_fault_while_the_power_stage_comes_on_leaves_it_off_until_an_enable() {
    let mut rig = switched_off(config(SLIDE), |_| ());
    rig.send("Slide", Value::AxisCommand(AxisCommand::Enable));
    rig.step();
    assert!(!drive(&rig, |drive| drive.powered()), "the stage is on within one period");
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(5);
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.steps(50);
    assert!(!drive(&rig, |drive| drive.powered()), "the stage came on without an enable");
    assert_eq!(axis(&rig).state, AxisState::Disabled);
}

/// The slide homed, then switched off by a `Disable` the drive has acted on.
fn disabled() -> Rig {
    let mut rig = homed();
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.steps(5);
    rig
}

#[test]
fn a_disable_switches_the_power_stage_off_until_an_enable_and_the_axis_is_homed_again() {
    let mut rig = disabled();
    assert_eq!(axis(&rig).state, AxisState::Disabled);
    rig.steps(50);
    assert!(!drive(&rig, |drive| drive.powered()), "the stage came back on by itself");
    assert_eq!(rig.edges("Slide.power_lost"), (0, 0));

    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    assert_eq!(axis(&rig).state, AxisState::NotHomed);
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
}

#[test]
fn a_disable_during_a_move_ends_the_move_for_good() {
    let mut rig = moving();
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.step_until("the power stage is off", 200, |rig| !drive(rig, |drive| drive.powered()));
    let stopped_at = drive(&rig, |drive| drive.position_uu());
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.steps(100);
    assert!(drive(&rig, |drive| drive.powered()));
    assert_eq!(drive(&rig, |drive| drive.position_uu()), stopped_at);
}

// -- a disable given while the axis moves --

/// Homed and moving towards 300 mm at 100 mm/s, on a machine that states what a `Disable` in
/// motion does.
fn moving_where_a_disable_in_motion(does: DisableWhileMoving) -> Rig {
    let setup = slide_setup(1).disable_while_moving(does);
    let mut rig = started_with(config_set_up(SLIDE, setup), |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(command(&mut rig, move_to(300, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    rig
}

#[test]
fn a_disable_in_motion_stops_the_axis_and_switches_it_off_once_it_stands_where_nothing_is_stated() {
    let mut rig = moving();
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    let mut braked_under_power = false;
    rig.step_until("the power stage is off", 200, |rig| {
        let (powered, speed) = drive(rig, |drive| (drive.powered(), drive.velocity_uu()));
        // Off only once the drive stands.
        assert!(powered || speed == 0, "switched off at {speed}");
        braked_under_power |= powered && speed != 0;
        !powered
    });
    assert!(braked_under_power);
    assert_eq!(axis(&rig).state, AxisState::Disabled);

    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
}

#[test]
fn where_a_disable_in_motion_is_refused_it_is_rejected_as_busy_and_the_move_goes_on() {
    let mut rig = moving_where_a_disable_in_motion(DisableWhileMoving::Refuse);
    assert_eq!(
        command(&mut rig, AxisCommand::Disable),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Busy)))
    );
    rig.step_until("the move ends", 600, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(axis(&rig).position, 300);
    assert!(drive(&rig, |drive| drive.powered()));
}

#[test]
fn where_a_disable_in_motion_switches_off_at_once_the_power_stage_goes_off_without_a_stop() {
    let mut rig = moving_where_a_disable_in_motion(DisableWhileMoving::AtOnce);
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    // Sooner than the axis could have braked to a stand.
    rig.steps(3);
    assert!(!drive(&rig, |drive| drive.powered()));
}

#[test]
fn an_axis_being_stopped_for_a_disable_takes_a_stop_and_a_disable_and_rejects_every_other_command() {
    let mut rig = moving();
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    let change_nothing = [AxisCommand::Stop, AxisCommand::Disable];
    let other: [Given; 6] = [
        AxisCommand::Enable.into(),
        AxisCommand::Home.into(),
        move_to(100, 100),
        AxisCommand::Hold.into(),
        AxisCommand::Resume.into(),
        AxisCommand::ResetFault.into(),
    ];
    let taken = change_nothing.map(|given| send(&mut rig, given).1);
    let rejected = other.map(|given| send(&mut rig, given).1);
    rig.steps(2);
    assert!(drive(&rig, |drive| drive.powered()), "the axis stood before the commands were given");
    for id in taken {
        assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    }
    for id in rejected {
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Busy))));
    }
    rig.step_until("the power stage is off", 200, |rig| !drive(rig, |drive| drive.powered()));
    assert_eq!(drive(&rig, |drive| drive.velocity_uu()), 0);
}

#[test]
fn a_disable_of_a_standing_axis_switches_it_off_whatever_is_stated_for_one_in_motion() {
    use DisableWhileMoving::{AtOnce, Refuse, StopFirst};
    for stated in [Refuse, StopFirst, AtOnce] {
        let setup = slide_setup(1).disable_while_moving(stated);
        let mut rig = started_with(config_set_up(SLIDE, setup), |_| ());
        assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied), "{stated:?}");
        rig.steps(5);
        assert!(!drive(&rig, |drive| drive.powered()), "{stated:?}");
    }
}

#[test]
fn what_a_disable_in_motion_does_is_a_key_of_the_axis_s_signal_and_a_word_that_is_none_is_refused() {
    let window = "position_window = 1\n";
    let stating = |word: &str| {
        let key = format!("{window}disable_while_moving = \"{word}\"\n");
        with_setup().replace(window, &key)
    };
    let machine = Machine::parse(&stating("refuse")).unwrap();
    let slide = machine.signals.iter().find(|signal| signal.name == "Slide").unwrap();
    let stated = slide_setup(1).disable_while_moving(DisableWhileMoving::Refuse);
    assert_eq!(slide.setup, Some(stated));

    let LoadError(problems) = Machine::parse(&stating("coast")).unwrap_err();
    let names_both = |problem: &String| problem.contains("Slide") && problem.contains("coast");
    assert!(problems.iter().any(names_both), "{problems:?}");
}

#[test]
fn a_disabled_axis_refuses_every_command_that_would_move_it_and_takes_a_stop() {
    let mut rig = disabled();
    let would_move: [Given; 6] = [
        AxisCommand::Home.into(),
        move_to(100, 100),
        AxisCommand::Speed { speed: 10.0 }.into(),
        AxisCommand::Torque { torque: 10.0 }.into(),
        AxisCommand::Hold.into(),
        AxisCommand::Resume.into(),
    ];
    for refused in would_move {
        assert_eq!(
            command(&mut rig, refused),
            Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled))),
            "{refused:?}"
        );
    }
    assert_eq!(command(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    assert!(!drive(&rig, |drive| drive.powered()));
}

#[test]
fn an_enable_without_a_disable_before_it_changes_nothing() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.steps(5);
    assert_eq!(axis(&rig).state, AxisState::Idle);
    assert!(drive(&rig, |drive| drive.powered()));
}

#[test]
fn an_enable_is_refused_while_the_drive_is_faulted_and_a_reset_leaves_a_disabled_axis_off() {
    let mut rig = disabled();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(2);
    assert_eq!(
        command(&mut rig, AxisCommand::Enable),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Faulted)))
    );
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.steps(20);
    assert_eq!(axis(&rig).state, AxisState::Disabled);
    assert!(!drive(&rig, |drive| drive.powered()));
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
}

// -- a reference the machine states as kept --

/// The slide homed, on a machine that states its reference to hold while the power stage is
/// off.
fn keeping_its_reference() -> Rig {
    let kept = slide_setup(1).keeps_reference(true);
    let mut rig = started_with(config_set_up(SLIDE, kept), |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    rig
}

/// The same, then switched off by a `Disable` the drive has acted on.
fn disabled_keeping_its_reference() -> Rig {
    let mut rig = keeping_its_reference();
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.steps(5);
    rig
}

#[test]
fn a_homing_run_cut_off_by_a_disable_leaves_no_reference_also_where_it_is_stated_as_kept() {
    let mut rig = keeping_its_reference();
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the drive is homing", 50, |rig| drive(rig, |drive| drive.velocity_uu()) != 0);
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.steps(5);
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    assert_eq!(axis(&rig).state, AxisState::NotHomed);
}

#[test]
fn a_reference_the_machine_states_as_kept_outlasts_a_disable() {
    let mut rig = disabled_keeping_its_reference();
    assert_eq!(axis(&rig).state, AxisState::Disabled);
    rig.send("Slide", Value::AxisCommand(AxisCommand::Enable));
    rig.step_until("the power stage is on", 20, |rig| {
        assert_ne!(axis(rig).state, AxisState::NotHomed);
        drive(rig, |drive| drive.powered())
    });
    rig.step();
    assert_eq!(axis(&rig).state, AxisState::Idle);
    assert_eq!(rig.edges("Slide.power_lost"), (0, 0));
    assert_eq!(command(&mut rig, move_to(100, 100)), Some(Outcome::Applied));
}

#[test]
fn a_reference_the_machine_states_as_kept_outlasts_a_power_stage_lost_unasked() {
    let mut rig = keeping_its_reference();
    drive(&rig, |drive| drive.drop_power());
    rig.steps(5);
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    rig.step();
    assert_eq!(axis(&rig).state, AxisState::Idle);
}

#[test]
fn a_fault_takes_a_reference_also_where_it_is_stated_as_kept() {
    let mut rig = keeping_its_reference();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(10);
    assert_eq!(axis(&rig).state, AxisState::Error);
    assert!(!axis(&rig).referenced);
    assert_eq!(command(&mut rig, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.steps(20);
    assert_eq!(command(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    assert_eq!(axis(&rig).state, AxisState::NotHomed);
}

#[test]
fn an_axis_tells_whether_it_has_its_reference_also_while_it_is_switched_off() {
    let before_homing = started(|_| ());
    assert!(!axis(&before_homing).referenced);
    assert!(axis(&homed()).referenced);

    // Switched off, the state is the same with and without the reference.
    let (lost, kept) = (disabled(), disabled_keeping_its_reference());
    assert_eq!(axis(&lost).state, axis(&kept).state);
    assert!(!axis(&lost).referenced);
    assert!(axis(&kept).referenced);
}

#[test]
fn behind_a_kept_reference_nothing_is_queued_before_the_power_stage_is_back_on() {
    let mut rig = disabled_keeping_its_reference();
    rig.send("Slide", Value::AxisCommand(AxisCommand::Enable));
    let follow = AxisCommand::Speed { speed: 10.0 };
    let queued = [AxisCommand::Home.into(), move_to(100, 100), follow.into()]
        .map(|given: Given| send(&mut rig, given).1);
    rig.steps(2);
    for id in queued {
        assert_eq!(
            rig.outcome(id),
            Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)))
        );
    }
}

// -- what the settings hold before anything is written --

const UNNAMED: AxisCommand = AxisCommand::MoveTo {
    position: 300.0,
    direction: None,
};

#[test]
fn before_a_setting_is_written_a_move_is_made_at_the_highest_the_machine_states() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, UNNAMED), Some(Outcome::Applied));
    let mut fastest = 0;
    rig.step_until("the move ends", 1000, |rig| {
        fastest = fastest.max(axis(rig).speed);
        axis(rig).state == AxisState::Idle
    });
    assert_eq!(i64::from(fastest), SPEED_MAX_MM);
    let image = rig.sim.outputs(DRIVE);
    let acceleration = u32::from_le_bytes(image[10..14].try_into().unwrap());
    assert_eq!(i64::from(acceleration), ACCELERATION_MAX_MM * i64::from(UU_PER_MM));
}

#[test]
fn a_move_is_refused_where_the_machine_states_no_highest_speed_and_none_was_written() {
    let mut config = file(SLIDE);
    let slide = config.axis("Slide");
    config.configure(slide, slide_setup(UU_PER_MM.unsigned_abs()));
    let highest = Limits {
        min: None,
        max: Some((ACCELERATION_MAX_MM * i64::from(UU_PER_MM)) as f64),
    };
    config.limit(slide, Quantity::Acceleration, highest);
    let mut rig = started_with(config, |_| ());
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(
        command(&mut rig, UNNAMED),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SpeedNotStated)))
    );
    let speed = (100 * UU).try_into().unwrap();
    assert_eq!(set(&mut rig, &setting(MOVE_SPEED), speed), Some(Outcome::Applied));
    let to = AxisCommand::MoveTo {
        position: 1000.0,
        direction: None,
    };
    moved(&mut rig, to);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), 1000);
}

// -- clients that go quiet --

/// The fallback block of these tests, and its two signals.
const CLIENTS: &str = "Clients";
const HEARTBEAT: &str = "Clients.heartbeat";
const ALIVE: &str = "Clients.alive";
/// Ten of the slide's periods.
const QUIET: Duration = Duration::from_millis(100);

/// A client's sign of life: the heartbeat at the other level.
fn beat(rig: &mut Rig) {
    let level = rig.reading(HEARTBEAT).value == Value::Digital(false);
    rig.send(HEARTBEAT, Value::Digital(level));
}

/// Steps with a heartbeat in every period, until `done`.
fn alive_until(rig: &mut Rig, what: &str, limit: usize, done: impl Fn(&Rig) -> bool) {
    for _ in 0..limit {
        beat(rig);
        rig.step();
        if done(rig) {
            return;
        }
    }
    panic!("{what}: not within {limit} periods");
}

/// Homed and moving towards 300 mm, with a fallback block that lists `axes` and clients that
/// were alive until now.
fn moving_with_a_fallback(axes: &[&str]) -> Rig {
    let mut config = config(SLIDE);
    fallback(&mut config, CLIENTS, QUIET, &[], axes);
    let mut rig = switched_off(config, |_| ());
    send(&mut rig, AxisCommand::Enable);
    alive_until(&mut rig, "the power stage is on", 20, |rig| drive(rig, |drive| drive.powered()));
    send(&mut rig, AxisCommand::Home);
    alive_until(&mut rig, "homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    send(&mut rig, move_to(300, 100));
    alive_until(&mut rig, "the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    rig
}

#[test]
fn an_axis_a_fallback_block_lists_is_stopped_when_the_clients_go_quiet() {
    let mut rig = moving_with_a_fallback(&["Slide"]);
    rig.step_until("the clients are quiet", 20, |rig| rig.reading(ALIVE).value == Value::Digital(false));
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    assert!(axis(&rig).position < 300, "{}", axis(&rig).position);
    assert_eq!(axis(&rig).target, None);
}

#[test]
fn an_axis_a_fallback_block_does_not_list_finishes_its_move() {
    let mut rig = moving_with_a_fallback(&[]);
    rig.step_until("the move ends", 1000, |rig| axis(rig).state == AxisState::Idle);
    assert_eq!(rig.reading(ALIVE).value, Value::Digital(false));
    assert_eq!(axis(&rig).position, 300);
}

#[test]
fn a_clients_command_to_a_listed_axis_is_refused_while_the_clients_are_quiet() {
    let mut rig = moving_with_a_fallback(&["Slide"]);
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    let (_, id) = send(&mut rig, move_to(300, 100));
    rig.step();
    let block = rig.function(CLIENTS);
    assert!(matches!(
        rig.outcome(id),
        Some(Outcome::Rejected(Reason::Refused { function, .. })) if function == block
    ));
}

#[test]
fn after_a_toggle_an_axis_the_block_stopped_takes_a_move_again() {
    let mut rig = moving_with_a_fallback(&["Slide"]);
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    beat(&mut rig);
    send(&mut rig, move_to(300, 100));
    alive_until(&mut rig, "the move ends", 1000, |rig| {
        let axis = axis(rig);
        axis.state == AxisState::Idle && axis.position == 300
    });
}


// -- an axis under an actuator that lowers into its path --

const PROTECTION: &str = "SlideUnderPress";
const BYPASS: &str = "SlideUnderPress.bypass";
/// The press above the slide's path: the input that is on while it is up, on the slide's input
/// terminal, and the level that lowers it.
const PRESS_UP: &str = "PressUp";
const PRESS_UP_CHANNEL: u8 = 1;
const PRESS_DOWN: &str = "PressDown";
/// Where the slide is partly under the press, in millimetres.
const PARTLY_UNDER_MM: RangeInclusive<i32> = 200..=300;

/// The keys of the protection's block in a machine file.
fn protection_keys(partly_under: RangeInclusive<i32>, confirms_clear: &str) -> String {
    let (from, to) = (partly_under.start(), partly_under.end());
    format!(
        "axis = \"Slide\"\npartly_under = {{ from = {from}, to = {to} }}\nlowers = \"{PRESS_DOWN}\"\nconfirms_clear = \"{confirms_clear}\"\n"
    )
}

/// The slide's configuration with the press, and the protection of the two against each other
/// as a function block of the machine file, with these keys.
fn under_a_press_with(keys: &str) -> Config {
    under_a_press_set_up(slide_setup(1), keys)
}

/// The same, with what the machine states about the slide given.
fn under_a_press_set_up(setup: AxisSetup, keys: &str) -> Config {
    let wired = format!("{SLIDE}\n[signal.{PRESS_UP}]\ndevice = {DOOR}\nchannel = {PRESS_UP_CHANNEL}\n");
    let mut config = config_set_up(&wired, setup);
    let _lowers = config.virtual_signal(PRESS_DOWN, false).client_writable();
    let with_the_block = format!("{wired}\n[function.{PROTECTION}]\ntype = \"collision_protection\"\n{keys}");
    let file = Machine::parse(&with_the_block).expect("the file reads");
    file.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
    config
}

fn under_a_press(partly_under: RangeInclusive<i32>, confirms_clear: &str) -> Config {
    under_a_press_with(&protection_keys(partly_under, confirms_clear))
}

fn set_press_up(rig: &mut Rig, up: bool) {
    rig.sim.with_device::<SimTerminal, _>(DOOR, |terminal| terminal.set_input(PRESS_UP_CHANNEL, up));
    rig.steps(2);
}

/// Powered and not homed, under the press, which is not confirmed up.
fn under_the_press() -> Rig {
    started_with(under_a_press(PARTLY_UNDER_MM, PRESS_UP), |_| ())
}

/// Homed, with the press confirmed up.
fn homed_under_the_press() -> Rig {
    let mut rig = under_the_press();
    set_press_up(&mut rig, true);
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    rig
}

/// Sends the slide to a position and waits until it stands there.
fn stand_at(rig: &mut Rig, position_mm: i32) {
    assert_eq!(command(rig, move_to(position_mm, 100)), Some(Outcome::Applied));
    rig.step_until("the slide stands there", 2000, |rig| {
        axis(rig).state == AxisState::Idle && axis(rig).position == position_mm
    });
}

fn lower_the_press(rig: &mut Rig) -> Option<Outcome> {
    rig.command(PRESS_DOWN, Value::Digital(true))
}

fn refused_by_the_protection(rig: &Rig, outcome: Option<Outcome>) -> bool {
    let block = rig.function(PROTECTION);
    matches!(outcome, Some(Outcome::Rejected(Reason::Refused { function, .. })) if function == block)
}

#[test]
fn an_actuator_is_lowered_while_the_axis_stands_clear_of_it() {
    let mut rig = homed_under_the_press();
    stand_at(&mut rig, PARTLY_UNDER_MM.start() - 1);
    assert_eq!(lower_the_press(&mut rig), Some(Outcome::Applied));
}

#[test]
fn an_actuator_is_not_lowered_while_the_axis_stands_partly_under_it() {
    for partly_under in [*PARTLY_UNDER_MM.start(), *PARTLY_UNDER_MM.end()] {
        let mut rig = homed_under_the_press();
        stand_at(&mut rig, partly_under);
        let lowered = lower_the_press(&mut rig);
        assert!(refused_by_the_protection(&rig, lowered), "at {partly_under}: {lowered:?}");
        assert_eq!(rig.reading(PRESS_DOWN).value, Value::Digital(false));
    }
}

#[test]
fn an_actuator_is_not_lowered_while_the_axis_moves() {
    let mut rig = homed_under_the_press();
    // A move that ends before the slide is under the press.
    assert_eq!(command(&mut rig, move_to(PARTLY_UNDER_MM.start() - 1, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    let lowered = lower_the_press(&mut rig);
    assert!(refused_by_the_protection(&rig, lowered), "{lowered:?}");
}

#[test]
fn an_actuator_is_not_lowered_while_the_position_of_the_axis_is_not_known() {
    let mut rig = under_the_press();
    assert_eq!(axis(&rig).state, AxisState::NotHomed);
    let lowered = lower_the_press(&mut rig);
    assert!(refused_by_the_protection(&rig, lowered), "{lowered:?}");
}

/// Homed under the press, standing at a position, then switched off, on a machine that states
/// whether the slide's reference holds while its power stage is off.
fn switched_off_under_the_press(at_mm: i32, keeps_reference: bool) -> Rig {
    let setup = slide_setup(1).keeps_reference(keeps_reference);
    let keys = protection_keys(PARTLY_UNDER_MM, PRESS_UP);
    let mut rig = started_with(under_a_press_set_up(setup, &keys), |_| ());
    set_press_up(&mut rig, true);
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    stand_at(&mut rig, at_mm);
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
    rig.step_until("the power stage is off", 20, |rig| axis(rig).state == AxisState::Disabled);
    rig
}

#[test]
fn a_switched_off_axis_that_kept_its_reference_counts_by_where_it_stands() {
    let clear = PARTLY_UNDER_MM.start() - 1;
    let mut rig = switched_off_under_the_press(clear, true);
    assert_eq!(lower_the_press(&mut rig), Some(Outcome::Applied));

    let mut rig = switched_off_under_the_press(*PARTLY_UNDER_MM.start(), true);
    let lowered = lower_the_press(&mut rig);
    assert!(refused_by_the_protection(&rig, lowered), "{lowered:?}");
}

#[test]
fn a_switched_off_axis_that_lost_its_reference_is_at_no_known_position() {
    let mut rig = switched_off_under_the_press(PARTLY_UNDER_MM.start() - 1, false);
    let lowered = lower_the_press(&mut rig);
    assert!(refused_by_the_protection(&rig, lowered), "{lowered:?}");
}

/// The words of a refusal by a function block.
fn why(outcome: Option<Outcome>) -> &'static str {
    match outcome {
        Some(Outcome::Rejected(Reason::Refused { why, .. })) => why,
        other => panic!("not refused by a function block: {other:?}"),
    }
}

#[test]
fn every_refusal_of_the_protection_names_its_bypass_and_a_refused_move_the_input_that_confirms() {
    let mut rig = under_the_press();
    // Not homed: the position is not known.
    assert!(why(lower_the_press(&mut rig)).contains(BYPASS));
    let moved = why(command(&mut rig, AxisCommand::Home));
    assert!(moved.contains(BYPASS) && moved.contains(PRESS_UP), "{moved}");

    let mut rig = homed_under_the_press();
    stand_at(&mut rig, *PARTLY_UNDER_MM.start());
    assert!(why(lower_the_press(&mut rig)).contains(BYPASS));
    assert_eq!(command(&mut rig, move_to(100, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed <= -50);
    assert!(why(lower_the_press(&mut rig)).contains(BYPASS));
}

#[test]
fn a_command_that_makes_the_axis_move_is_refused_while_the_actuator_is_not_confirmed_clear() {
    let mut rig = homed_under_the_press();
    set_press_up(&mut rig, false);
    for moving in [move_to(100, 100), AxisCommand::Home.into()] {
        let moved = command(&mut rig, moving);
        assert!(refused_by_the_protection(&rig, moved), "{moving:?}: {moved:?}");
    }
    assert_eq!(command(&mut rig, AxisCommand::Disable), Some(Outcome::Applied));
}

#[test]
fn a_command_that_makes_the_axis_move_is_refused_while_the_actuator_is_told_to_lower() {
    let mut rig = homed_under_the_press();
    assert_eq!(lower_the_press(&mut rig), Some(Outcome::Applied));
    // The press has not left its switch yet.
    assert_eq!(rig.reading(PRESS_UP).value, Value::Digital(true));
    for moving in [move_to(100, 100), AxisCommand::Home.into()] {
        let moved = command(&mut rig, moving);
        assert!(refused_by_the_protection(&rig, moved), "{moving:?}: {moved:?}");
        assert!(why(moved).contains(PRESS_DOWN));
    }
    assert_eq!(rig.command(PRESS_DOWN, Value::Digital(false)), Some(Outcome::Applied));
    stand_at(&mut rig, 100);
}

#[test]
fn an_axis_that_moves_while_the_actuator_is_told_to_lower_is_stopped() {
    let mut rig = homed_under_the_press();
    assert_eq!(rig.command(BYPASS, Value::Digital(true)), Some(Outcome::Applied));
    let far = PARTLY_UNDER_MM.start() - 1;
    assert_eq!(command(&mut rig, move_to(far, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    assert_eq!(lower_the_press(&mut rig), Some(Outcome::Applied));
    assert_eq!(rig.command(BYPASS, Value::Digital(false)), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    assert!(axis(&rig).position < far, "{}", axis(&rig).position);
}

#[test]
fn an_axis_that_moves_is_stopped_when_the_actuator_is_no_longer_confirmed_clear() {
    let mut rig = homed_under_the_press();
    let far = PARTLY_UNDER_MM.start() - 1;
    assert_eq!(command(&mut rig, move_to(far, 100)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig).speed >= 50);
    set_press_up(&mut rig, false);
    rig.step_until("the axis stands", 200, |rig| axis(rig).state == AxisState::Idle);
    assert!(axis(&rig).position < far, "{}", axis(&rig).position);
    assert_eq!(axis(&rig).target, None);
}

#[test]
fn while_the_bypass_is_on_the_axis_moves_and_the_actuator_is_lowered_whatever_the_two_read() {
    let mut rig = under_the_press();
    assert_eq!(rig.command(BYPASS, Value::Digital(true)), Some(Outcome::Applied));
    // The press is not confirmed up: the slide is homed and moved all the same.
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig).state == AxisState::Idle);
    stand_at(&mut rig, *PARTLY_UNDER_MM.start());
    assert_eq!(lower_the_press(&mut rig), Some(Outcome::Applied));
}

#[test]
fn a_bypass_that_is_on_shows_as_a_condition_of_the_axis() {
    let mut rig = under_the_press();
    let condition = format!("Slide.{PROTECTION_BYPASSED}");
    let description = &rig.port.description;
    let slide = &description.targets[usize::from(description.target("Slide").unwrap())];
    let described = &description.targets[usize::from(description.target(&condition).unwrap())];
    // As a condition the slide's own driver declares.
    let of_the_driver = format!("Slide.{}", axis_condition::DRIVE_FAULT);
    let of_the_driver = &description.targets[usize::from(description.target(&of_the_driver).unwrap())];
    let tied = |target: &TargetInfo| (target.kind, target.origin, target.device, target.part_of);
    assert_eq!(tied(described), tied(of_the_driver));
    assert_eq!(described.device, slide.device);

    assert_eq!(rig.reading(&condition).value, Value::Digital(false));
    assert_eq!(rig.command(BYPASS, Value::Digital(true)), Some(Outcome::Applied));
    assert_eq!(rig.reading(&condition).value, Value::Digital(true));
    assert_eq!(rig.command(BYPASS, Value::Digital(false)), Some(Outcome::Applied));
    assert_eq!(rig.reading(&condition).value, Value::Digital(false));
}

#[test]
fn a_protection_whose_stretch_ends_before_it_starts_stops_the_start() {
    #[allow(clippy::reversed_empty_ranges)]
    let backwards = *PARTLY_UNDER_MM.end()..=*PARTLY_UNDER_MM.start();
    let error = start_on(under_a_press(backwards, PRESS_UP), |_| ()).err().expect("the start refuses");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}

#[test]
fn a_protection_without_its_stretch_stops_the_start() {
    let keys = protection_keys(PARTLY_UNDER_MM, PRESS_UP);
    let without: String = keys.lines().filter(|key| !key.starts_with("partly_under")).map(|key| format!("{key}\n")).collect();
    assert_ne!(without, keys);
    let error = start_on(under_a_press_with(&without), |_| ()).err().expect("the start refuses");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}

#[test]
fn a_protection_that_names_an_input_the_machine_lacks_stops_the_start() {
    let unwired = under_a_press(PARTLY_UNDER_MM, "PressUpp");
    let error = start_on(unwired, |_| ()).err().expect("the start refuses");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}
