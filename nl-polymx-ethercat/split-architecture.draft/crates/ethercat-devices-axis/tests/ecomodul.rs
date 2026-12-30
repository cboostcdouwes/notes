//! The ECOMODUL driver on a simulated ring, through the cycle: startup, both axes homing and
//! moving, stops, faults, machine file errors and a bus failure.

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_devices_axis::ecomodul::{EcomodulFactory, FAULT_RESET_HELD_FOR, SimEcomodul};
use ethercat_port::axis_part::{FAULT_CODE, MOVE_ACCELERATION, MOVE_SPEED, SAFE_TORQUE_OFF};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Limits, Outcome, Quantity, Reason, Value,
    axis_condition,
};
use ethercat_machine_file::Families;
use ethercat_realtime::{
    AxisReading, AxisSetup, Config, DisableWhileMoving, Homing, HomingMethod, Side, SimDevice,
    StartError,
};
use ethercat_realtime::functions::utility::move_profile;
use ethercat_testkit::{CountingAllocator, Rig, axis_rules, ring};
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const LIGHTS: &str = include_str!("machines/lights.toml");
const MODULE: u16 = 0;
const LIGHT: [&str; 2] = ["Light1", "Light2"];
/// The distance between one axis's objects and the next axis's copy of them.
const AXIS_OBJECT_OFFSET: u16 = 0x800;

const ENABLE_OPERATION: u16 = 0x0F;
const QUICK_STOP: u16 = 0x0B;
const FAULT_RESET: u16 = 0x80;

fn families() -> Families {
    Families::new().family(EcomodulFactory).family(Terminals)
}

/// The travel the test machine states for each of its lights, in increments.
const TRAVEL: Limits = Limits {
    min: Some(0.0),
    max: Some(600_000.0),
};

/// The speed and the acceleration the test machine states as the highest of each of its lights,
/// in increments per second and per second squared.
const SPEED: u32 = 40_000;
const ACCELERATION: u32 = 400_000;

/// How each light of the test machine finds its reference: on its positive limit switch, in
/// increments per second and per second squared.
fn light_setup() -> AxisSetup {
    let at_the_limit_switch = HomingMethod::LimitSwitch {
        at: Side::Positive,
        at_index_pulse: false,
    };
    let homing = Homing::new(at_the_limit_switch, 40_000).zero_speed(800).acceleration(400_000);
    AxisSetup::default().homing(homing)
}

/// The configuration a machine file gives with the test's device models: every signal in its
/// device's values, and nothing stated about the lights.
fn file(machine: &str) -> Config {
    ethercat_machine_file::config(machine, &families()).expect("the machine file loads")
}

/// A machine file's configuration with `setup` stated for every light it wires, and no limits.
fn set_up(machine: &str, setup: [AxisSetup; 2]) -> Config {
    let mut config = file(machine);
    for (light, setup) in LIGHT.into_iter().zip(setup) {
        if config.targets().iter().any(|target| target.name == light) {
            let axis = config.axis(light);
            config.configure(axis, setup);
        }
    }
    config
}

/// States the highest speed and acceleration of an axis, each `per_unit` to the increment.
fn state_speeds(config: &mut Config, axis: &str, per_unit: (i64, i64)) {
    let axis = config.axis(axis);
    let up_to = |max: u32| Limits {
        min: None,
        max: Some((i64::from(max) * per_unit.0 / per_unit.1) as f64),
    };
    config.limit(axis, Quantity::Speed, up_to(SPEED));
    config.limit(axis, Quantity::Acceleration, up_to(ACCELERATION));
}

/// A machine file's configuration with the speeds stated for every light it wires, and no
/// travel.
fn devices(machine: &str) -> Config {
    devices_set_up(machine, [light_setup(), light_setup()])
}

fn devices_set_up(machine: &str, setup: [AxisSetup; 2]) -> Config {
    let mut config = set_up(machine, setup);
    for light in LIGHT {
        if config.targets().iter().any(|target| target.name == light) {
            state_speeds(&mut config, light, (1, 1));
        }
    }
    config
}

/// A machine file's configuration with the travel and the speeds stated for every light it
/// wires.
fn config(machine: &str) -> Config {
    config_set_up(machine, [light_setup(), light_setup()])
}

fn config_set_up(machine: &str, setup: [AxisSetup; 2]) -> Config {
    let mut config = devices_set_up(machine, setup);
    for light in LIGHT {
        if config.targets().iter().any(|target| target.name == light) {
            let axis = config.axis(light);
            config.limit(axis, Quantity::Position, TRAVEL);
        }
    }
    config
}

/// The lights' ring, the module prepared by `prepare`, under any machine file.
fn start(machine: &str, prepare: impl FnOnce(&mut SimEcomodul)) -> Result<Rig, StartError> {
    let mut module = SimEcomodul::new();
    prepare(&mut module);
    Rig::start(config(machine), ring![module])
}

/// Axis `axis`'s (1 or 2) condition `code`, named after its signal.
fn condition(axis: usize, code: &str) -> String {
    format!("{}.{code}", LIGHT[axis - 1])
}

fn module<R>(rig: &Rig, f: impl FnOnce(&mut SimEcomodul) -> R) -> R {
    rig.sim.with_device::<SimEcomodul, _>(MODULE, f)
}

fn started_on(machine: &str, prepare: impl FnOnce(&mut SimEcomodul)) -> Rig {
    let mut rig = start(machine, prepare).expect("the machine starts");
    rig.steps(2);
    rig
}

fn started(prepare: impl FnOnce(&mut SimEcomodul)) -> Rig {
    started_on(LIGHTS, prepare)
}

fn start_error(machine: &str, prepare: impl FnOnce(&mut SimEcomodul)) -> StartError {
    start(machine, prepare).err().expect("the start fails")
}

/// Axis `axis` (1 or 2).
fn axis(rig: &Rig, axis: usize) -> AxisReading {
    rig.axis(LIGHT[axis - 1])
}

fn command(rig: &mut Rig, axis: usize, command: AxisCommand) -> Option<Outcome> {
    rig.command(LIGHT[axis - 1], Value::AxisCommand(command))
}

fn move_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo {
        position: position.into(),
        direction: None,
    }
}

/// Writes one of an axis's two settings.
fn set(rig: &mut Rig, axis: usize, part: &str, number: u32) -> Option<Outcome> {
    let setting = format!("{}.{part}", LIGHT[axis - 1]);
    rig.command(&setting, Value::Decimal(number.into()))
}

fn enable(rig: &mut Rig, number: usize) {
    assert_eq!(command(rig, number, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the power stage is on", 20, |rig| {
        axis(rig, number).state != AxisState::Disabled
    });
}

fn home(rig: &mut Rig, number: usize) {
    assert_eq!(command(rig, number, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig, number).state == AxisState::Idle);
}

/// Both axes enabled and homed, idle.
fn homed() -> Rig {
    let mut rig = started(|_| ());
    for number in [1, 2] {
        enable(&mut rig, number);
        home(&mut rig, number);
    }
    rig
}

/// Homed, with axis 1 on its way to 300 000 at full speed.
fn moving() -> Rig {
    let mut rig = homed();
    assert_eq!(command(&mut rig, 1, move_to(300_000)), Some(Outcome::Applied));
    rig.step_until("axis 1 picks up speed", 200, |rig| axis(rig, 1).speed >= 20_000);
    rig
}

/// An axis's controlword: the first object of its slice of the output image, which the axes
/// share evenly.
fn controlword(image: &[u8], axis: usize) -> u16 {
    let at = (axis - 1) * image.len() / LIGHT.len();
    u16::from_le_bytes([image[at], image[at + 1]])
}

/// What an object of axis 1 holds in the module.
fn object(rig: &Rig, index: u16) -> u32 {
    object_sub(rig, index, 0)
}

fn object_sub(rig: &Rig, index: u16, sub: u8) -> u32 {
    let bytes = module(rig, |m| m.sdo_read(index, sub)).expect("the module has the object");
    let mut word = [0; 4];
    word[..bytes.len()].copy_from_slice(&bytes);
    u32::from_le_bytes(word)
}

fn start_message(error: StartError) -> String {
    match error {
        StartError::Bus(message) => message,
        other => panic!("expected a bus error, got {other:?}"),
    }
}

fn assert_config_error(machine: &str) {
    let error = start_error(machine, |_| ());
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}

// -- startup --

#[test]
fn each_axis_gets_its_input_switch_behind_the_axis_switch() {
    let machine: toml::Table = toml::from_str(LIGHTS).unwrap();
    let rig = started(|_| ());
    for number in [1, 2] {
        let switch = &machine["signal"][format!("Light{number}").as_str()]["inputs"]
            ["positive_limit"];
        let input = switch["input"].as_integer().unwrap() as u32;
        let normally_closed = switch["normally_closed"].as_bool().unwrap();
        // Function 3 is the positive limit switch (manual 5.3.8), one nibble per input.
        assert_eq!(
            module(&rig, |m| m.switched(number, 0x2169, 1)),
            3 << ((input - 1) * 4)
        );
        assert_eq!(
            module(&rig, |m| m.switched(number, 0x2170, 1)),
            u32::from(normally_closed) << (input - 1)
        );
    }
}

#[test]
fn each_axis_gets_its_own_homing_on_a_module_that_was_left_on_its_second_axis() {
    let speeds = [40_000, 20_000];
    let setup = speeds.map(|speed| {
        let mut homing = light_setup().homing.unwrap();
        homing.switch_speed = speed;
        light_setup().homing(homing)
    });
    let mut module = SimEcomodul::new();
    let second = module.sdo_read(0x3000, 2).unwrap();
    module.sdo_write(0x3001, 0, &second[..1]).unwrap();
    let rig = Rig::start(config_set_up(LIGHTS, setup), ring![module]).expect("the machine starts");
    let of_axis = |axis: u16| object_sub(&rig, 0x6099 + axis * AXIS_OBJECT_OFFSET, 1);
    // In the drive's unit, increments per 64 s.
    assert_eq!([of_axis(0), of_axis(1)], speeds.map(|speed| speed * 64));
}

#[test]
fn a_module_with_another_axis_count_stops_the_start_naming_the_device() {
    let message = start_message(start_error(LIGHTS, |m| m.set_axis_count(4)));
    assert!(message.contains(&format!("position {MODULE}")), "{message}");
    assert!(message.contains("0x3000"), "{message}");
}

#[test]
fn an_unverified_quick_stop_option_starts_and_blocks_motion_on_that_axis_only() {
    let mut rig = started(|m| m.refuse_write(0x685A, 0));
    enable(&mut rig, 2);
    assert_eq!(
        command(&mut rig, 2, AxisCommand::Home),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SetupUnverified)))
    );
    enable(&mut rig, 1);
    home(&mut rig, 1);
}

#[test]
fn an_input_function_the_module_does_not_keep_starts_and_blocks_motion() {
    let mut rig = started(|m| m.forget(0x2169, 1));
    for number in [1, 2] {
        assert_eq!(
            command(&mut rig, number, AxisCommand::Home),
            Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SetupUnverified)))
        );
    }
}

#[test]
fn a_position_scale_the_module_does_not_keep_starts_and_blocks_motion() {
    let mut rig = started(|m| m.forget(0x608F, 1));
    assert_eq!(
        command(&mut rig, 1, AxisCommand::Home),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SetupUnverified)))
    );
}

#[test]
fn a_refused_homing_method_stops_the_start_naming_the_device() {
    let message = start_message(start_error(LIGHTS, |m| m.refuse_write(0x6898, 0)));
    assert!(message.contains(&format!("position {MODULE}")), "{message}");
    assert!(message.contains("0x6898"), "{message}");
}

#[test]
fn an_axis_reads_nothing_before_the_first_exchange() {
    let mut rig = Rig::new(config(LIGHTS), ring![SimEcomodul::new()]);
    rig.sim.set_failing(true);
    rig.step();
    assert_eq!(rig.reading(LIGHT[0]).fresh_at, None);
}

#[test]
fn an_axis_without_a_signal_is_never_powered_and_still_reports_its_fault() {
    let (with_axis_1, _) = LIGHTS.split_once("[device.axis.2]").unwrap();
    let (signals_1, _) = LIGHTS
        .split_once("[signal.Light1]")
        .map(|(_, rest)| (rest, ()))
        .unwrap();
    let (light_1, _) = signals_1.split_once("[signal.Light2]").unwrap();
    let machine = format!("{with_axis_1}\n[signal.Light1]{light_1}");
    let mut rig = started_on(&machine, |_| ());
    assert!(rig.port.description.target(LIGHT[1]).is_none());
    enable(&mut rig, 1);
    rig.steps(10);
    assert_eq!(controlword(&rig.sim.outputs(MODULE), 2), 0);
    assert!(!module(&rig, |m| m.powered(2)));
    module(&rig, |m| m.inject_fault(2, 0x2320));
    rig.steps(2);
    let fault = format!("ECOMODUL@{MODULE}.axis_2.drive_fault");
    assert_eq!(rig.edges(&fault), (1, 0));
}

// -- machine file --

/// What the start wrote last to one of a drive's software position limits.
fn software_limit_written(rig: &Rig, index: u16, sub: u8) -> i64 {
    let writes = rig.sim.sdo_writes();
    let write = writes.iter().rev().find(|(_, at, of, ..)| (*at, *of) == (index, sub));
    let bytes = &write.expect("the limit was written").3;
    i64::from(i32::from_le_bytes(bytes[..].try_into().unwrap()))
}

#[test]
fn axes_whose_travel_is_not_stated_start_with_both_software_limits_at_zero_which_switches_them_off()
{
    let rig = Rig::start(devices(LIGHTS), ring![SimEcomodul::new()]).expect("the machine starts");
    for limits_object in [0x607D, 0x607D + AXIS_OBJECT_OFFSET] {
        for sub in [1, 2] {
            assert_eq!(software_limit_written(&rig, limits_object, sub), 0);
        }
    }
}

#[test]
fn the_travel_the_machine_states_is_written_to_each_axis_as_its_backstop() {
    let rig = started(|_| {});
    for limits_object in [0x607D, 0x607D + AXIS_OBJECT_OFFSET] {
        assert_eq!(Some(software_limit_written(&rig, limits_object, 1) as f64), TRAVEL.min);
        assert_eq!(Some(software_limit_written(&rig, limits_object, 2) as f64), TRAVEL.max);
    }
}

#[test]
fn a_signal_on_an_axis_the_module_does_not_have_is_refused_before_the_bus_is_touched() {
    assert_config_error(&LIGHTS.replace("axis = 2", "axis = 3"));
}

#[test]
fn an_axis_table_for_an_axis_the_module_does_not_have_is_refused() {
    assert_config_error(&LIGHTS.replace("[device.axis.2]", "[device.axis.3]"));
}

#[test]
fn two_signals_on_one_axis_are_refused() {
    assert_config_error(&LIGHTS.replace("axis = 2", "axis = 1"));
}

#[test]
fn an_axis_table_without_a_signal_is_refused() {
    let (without_light_2, _) = LIGHTS.split_once("[signal.Light2]").unwrap();
    assert_config_error(without_light_2);
}

#[test]
fn an_invalid_axis_table_is_refused() {
    assert_config_error(&LIGHTS.replacen("revolution = 8000", "revolution = 0", 1));
}

#[test]
fn an_unknown_key_in_an_axis_table_is_refused() {
    assert_config_error(&LIGHTS.replacen("increments_per_revolution", "increments", 1));
}

#[test]
fn what_is_wired_to_an_axis_and_its_motor_are_not_stated_in_the_modules_table() {
    let channel = "increments_per_revolution = 8000";
    let of_the_axis = [
        "inputs = { positive_limit = { input = 1, normally_closed = false } }",
        "rated_current = 2000",
    ];
    for key in of_the_axis {
        let machine = LIGHTS.replacen(channel, &format!("{channel}\n{key}"), 1);
        assert_ne!(machine, LIGHTS, "the machine file has no such line");
        assert_config_error(&machine);
    }
}

// -- the end stop current: a key of the axis's signal --

/// The current and the time at which light 1's drive counts an end stop as found, in the test.
const END_STOP: (u32, u32) = (2000, 100);

/// The lights' machine file with an end stop current in light 1's signal table.
fn with_an_end_stop(current: u32, time_ms: u32) -> String {
    let light_1 = "[signal.Light1]\n";
    assert!(LIGHTS.contains(light_1));
    let end_stop = format!("end_stop = {{ current = {current}, time_ms = {time_ms} }}\n");
    LIGHTS.replace(light_1, &format!("{light_1}{end_stop}"))
}

/// Homing into the negative end stop, which light 1's drive finds by its motor current.
fn into_the_end_stop() -> AxisSetup {
    let stop = HomingMethod::Stop {
        at: Side::Negative,
        at_index_pulse: false,
    };
    AxisSetup::default().homing(Homing::new(stop, 40_000).acceleration(400_000))
}

/// The start of a machine file whose light 1 homes as `light_1` states.
fn start_homing(machine: &str, light_1: AxisSetup) -> Result<Rig, StartError> {
    let config = config_set_up(machine, [light_1, light_setup()]);
    Rig::start(config, ring![SimEcomodul::new()])
}

#[test]
fn an_end_stop_current_in_an_axis_s_signal_table_reaches_that_axis_of_the_drive() {
    let (current, time_ms) = END_STOP;
    let rig = start_homing(&with_an_end_stop(current, time_ms), into_the_end_stop());
    let rig = rig.expect("the machine starts");
    assert_eq!(module(&rig, |m| m.switched(1, 0x2699, 1)), current);
    assert_eq!(module(&rig, |m| m.switched(1, 0x2699, 2)), time_ms);
}

#[test]
fn an_end_stop_current_is_required_by_the_end_stop_methods_and_refused_by_the_others() {
    let (current, time_ms) = END_STOP;
    let refused = |machine: &str, light_1: AxisSetup| {
        let error = start_homing(machine, light_1).err().expect("the start fails");
        assert!(matches!(error, StartError::Config(_)), "{error:?}");
    };
    refused(LIGHTS, into_the_end_stop());
    refused(&with_an_end_stop(current, time_ms), light_setup());
}

#[test]
fn an_end_stop_current_the_drives_object_does_not_hold_is_refused_before_the_bus_is_touched() {
    let (current, time_ms) = END_STOP;
    for beyond in [with_an_end_stop(16384, time_ms), with_an_end_stop(current, 1024)] {
        let error = start_homing(&beyond, into_the_end_stop()).err().expect("the start fails");
        assert!(matches!(error, StartError::Config(_)), "{error:?}");
    }
}

#[test]
fn an_end_stop_current_in_the_axis_s_device_table_is_refused_as_a_key_it_does_not_have() {
    let axis_1 = "[device.axis.1]\n";
    assert!(LIGHTS.contains(axis_1));
    let (current, time_ms) = END_STOP;
    let end_stop = format!("end_stop = {{ current = {current}, time_ms = {time_ms} }}\n");
    let misplaced = LIGHTS.replace(axis_1, &format!("{axis_1}{end_stop}"));
    // Light 1 homes on its limit switch, so that nothing but the key's place is amiss.
    let error = start_homing(&misplaced, light_setup()).err().expect("the start fails");
    let StartError::Config(problems) = error else {
        panic!("the start does not fail on its configuration: {error:?}")
    };
    assert!(problems.iter().any(|problem| problem.contains("end_stop")), "{problems:?}");
}

#[test]
fn a_homing_the_drive_cannot_take_and_an_axis_without_one_are_refused_before_the_bus_is_touched() {
    let mut too_slow = light_setup().homing.unwrap();
    too_slow.switch_speed = 0;
    for homing in [Some(too_slow), None] {
        let mut setup = light_setup();
        setup.homing = homing;
        let config = config_set_up(LIGHTS, [setup, light_setup()]);
        let error = Rig::start(config, ring![SimEcomodul::new()]).err().expect("the start fails");
        assert!(matches!(error, StartError::Config(_)), "{homing:?}: {error:?}");
    }
}

// -- motion --

#[test]
fn both_axes_home_and_move_independently() {
    let mut rig = homed();
    assert_eq!(axis(&rig, 1).position, 0);
    assert_eq!(command(&mut rig, 1, move_to(30_000)), Some(Outcome::Applied));
    assert_eq!(command(&mut rig, 2, move_to(50_000)), Some(Outcome::Applied));
    rig.step_until("both moves end", 500, |rig| {
        axis(rig, 1).state == AxisState::Idle && axis(rig, 2).state == AxisState::Idle
    });
    assert_eq!(axis(&rig, 1).position, 30_000);
    assert_eq!(axis(&rig, 2).position, 50_000);
    assert_eq!(module(&rig, |m| m.position(2)), 50_000);
}

#[test]
fn a_home_before_enable_is_refused() {
    let mut rig = started(|_| ());
    assert_eq!(
        command(&mut rig, 1, AxisCommand::Home),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)))
    );
}

#[test]
fn a_queued_command_shows_before_the_drive_takes_it() {
    let mut rig = started(|_| ());
    enable(&mut rig, 1);
    rig.send(LIGHT[0], Value::AxisCommand(AxisCommand::Home));
    rig.step();
    assert_eq!(axis(&rig, 1).state, AxisState::Homing);
}

#[test]
fn a_move_before_enable_is_refused() {
    let mut rig = started(|_| ());
    assert_eq!(
        command(&mut rig, 1, move_to(1000)),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)))
    );
}

#[test]
fn a_move_before_homing_is_refused() {
    let mut rig = started(|_| ());
    enable(&mut rig, 1);
    assert_eq!(axis(&rig, 1).state, AxisState::NotHomed);
    assert_eq!(
        command(&mut rig, 1, move_to(1000)),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotHomed)))
    );
}

#[test]
fn a_move_outside_the_travel_limits_is_refused() {
    let mut rig = homed();
    assert_eq!(
        command(&mut rig, 1, move_to(-1)),
        Some(Outcome::Rejected(Reason::OutOfRange))
    );
}

// -- a move during a move: the rules every axis driver keeps --

#[test]
fn moves_given_at_any_time_during_a_move_end_where_the_last_one_taken_ends() {
    let light = axis_rules::MovedAxis {
        name: LIGHT[0],
        positions: TRAVEL.min.unwrap() as i32..=TRAVEL.max.unwrap() as i32,
        speeds: 2_000..=SPEED as i32,
        set_point_speed: &|rig| {
            let latched = module(rig, |module| module.setpoint_speed(1))?;
            i32::try_from(latched).ok()
        },
    };
    axis_rules::moves_given_at_any_time_during_a_move(&homed, &light);
}

#[test]
fn a_move_given_before_the_drive_took_the_move_before_is_refused_as_busy() {
    let mut rig = homed();
    axis_rules::a_move_given_before_the_drive_took_the_move_before_is_refused_as_busy(
        &mut rig,
        LIGHT[0],
        (300_000, 200_000),
        SPEED.try_into().unwrap(),
    );
}

#[test]
fn moves_replaced_again_and_again_are_not_given_up() {
    let mut rig = homed();
    let not_taken = condition(1, axis_condition::COMMAND_NOT_TAKEN);
    let mut taken = 0;
    for period in 0..3 * periods_of(&rig, Duration::from_secs(1)) {
        let end = 500_000 + period as i32;
        let id = rig.send(LIGHT[0], Value::AxisCommand(move_to(end)));
        rig.step();
        taken += usize::from(rig.outcome(id).is_none());
    }
    assert!(taken > 50, "{taken}");
    assert_eq!(rig.edges(&not_taken), (0, 0));
    assert_eq!(axis(&rig, 1).state, AxisState::Moving);
}

// -- the speed and the acceleration of a move --

#[test]
fn a_move_is_made_at_the_speed_and_the_acceleration_the_axis_settings_hold() {
    let mut rig = homed();
    let (speed, acceleration) = (SPEED / 4, ACCELERATION / 2);
    assert_eq!(set(&mut rig, 1, MOVE_SPEED, speed), Some(Outcome::Applied));
    assert_eq!(set(&mut rig, 1, MOVE_ACCELERATION, acceleration), Some(Outcome::Applied));
    assert_eq!(command(&mut rig, 1, move_to(100_000)), Some(Outcome::Applied));
    let mut fastest = 0;
    rig.step_until("the move ends", 2000, |rig| {
        fastest = fastest.max(axis(rig, 1).speed);
        axis(rig, 1).state == AxisState::Idle
    });
    assert_eq!(fastest, i32::try_from(speed).unwrap());
    assert_eq!(module(&rig, |m| m.position(1)), 100_000);
    // The drive's units: increments per 64 s, and 16 increments per second squared.
    assert_eq!(object(&rig, 0x6081), speed * 64);
    assert_eq!(object(&rig, 0x6083), acceleration / 16);
    assert_eq!(object(&rig, 0x6084), acceleration / 16);
}

#[test]
fn before_a_setting_is_written_a_move_is_made_at_the_highest_the_machine_states() {
    let mut rig = homed();
    let mut fastest = 0;
    assert_eq!(command(&mut rig, 1, move_to(100_000)), Some(Outcome::Applied));
    rig.step_until("the move ends", 2000, |rig| {
        fastest = fastest.max(axis(rig, 1).speed);
        axis(rig, 1).state == AxisState::Idle
    });
    assert_eq!(fastest, i32::try_from(SPEED).unwrap());
    assert_eq!(object(&rig, 0x6083), ACCELERATION / 16);
    assert_eq!(object(&rig, 0x6084), ACCELERATION / 16);
}

#[test]
fn an_axis_whose_highest_acceleration_is_not_stated_is_refused_before_the_bus_is_touched() {
    let mut config = set_up(LIGHTS, [light_setup(), light_setup()]);
    for light in LIGHT {
        let axis = config.axis(light);
        config.limit(axis, Quantity::Speed, Limits::between(1, SPEED));
    }
    let error = Rig::start(config, ring![SimEcomodul::new()]).err().expect("the start fails");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}

#[test]
fn an_axis_whose_highest_speed_is_not_stated_starts_and_moves_once_a_speed_is_written() {
    let mut config = set_up(LIGHTS, [light_setup(), light_setup()]);
    for light in LIGHT {
        let axis = config.axis(light);
        config.limit(axis, Quantity::Acceleration, Limits::between(16, ACCELERATION));
    }
    let mut rig = Rig::start(config, ring![SimEcomodul::new()]).expect("the machine starts");
    rig.steps(2);
    enable(&mut rig, 1);
    home(&mut rig, 1);
    assert_eq!(
        command(&mut rig, 1, move_to(1000)),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SpeedNotStated)))
    );
    assert_eq!(set(&mut rig, 1, MOVE_SPEED, SPEED), Some(Outcome::Applied));
    moved(&mut rig, 1, move_to(1000));
    assert_eq!(module(&rig, |m| m.position(1)), 1000);
}

#[test]
fn a_highest_speed_above_what_the_drive_takes_is_refused_before_the_bus_is_touched() {
    let mut config = set_up(LIGHTS, [light_setup(), light_setup()]);
    for light in LIGHT {
        let axis = config.axis(light);
        config.limit(axis, Quantity::Speed, Limits::between(1, u32::MAX));
        config.limit(axis, Quantity::Acceleration, Limits::between(16, ACCELERATION));
    }
    let error = Rig::start(config, ring![SimEcomodul::new()]).err().expect("the start fails");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
}

#[test]
fn a_held_move_stands_powered_until_resumed_and_then_reaches_its_target() {
    let mut rig = moving();
    assert_eq!(command(&mut rig, 1, AxisCommand::Hold), Some(Outcome::Applied));
    rig.step_until("axis 1 stands", 200, |rig| axis(rig, 1).state == AxisState::Idle);
    assert!(axis(&rig, 1).held);
    let held_at = module(&rig, |m| m.position(1));
    rig.steps(50);
    assert_eq!(module(&rig, |m| m.position(1)), held_at);
    assert!(module(&rig, |m| m.powered(1)));
    moved(&mut rig, 1, AxisCommand::Resume);
    assert_eq!(module(&rig, |m| m.position(1)), 300_000);
    assert!(!axis(&rig, 1).held);
}

#[test]
fn a_stop_brakes_with_quick_stop_stays_powered_and_does_not_resume() {
    let mut rig = moving();
    rig.sim.record();
    assert_eq!(command(&mut rig, 1, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("axis 1 stands", 200, |rig| axis(rig, 1).state == AxisState::Idle);
    let quick_stops = rig
        .sim
        .recorded()
        .iter()
        .filter(|images| controlword(&images[usize::from(MODULE)], 1) == QUICK_STOP)
        .count();
    assert!(quick_stops > 0);
    assert_eq!(controlword(&rig.sim.outputs(MODULE), 1), ENABLE_OPERATION);
    assert!(module(&rig, |m| m.powered(1)));
    let stopped_at = module(&rig, |m| m.position(1));
    assert!(stopped_at < 300_000);
    rig.steps(200);
    assert_eq!(module(&rig, |m| m.position(1)), stopped_at);
    assert_eq!(command(&mut rig, 1, move_to(10_000)), Some(Outcome::Applied));
}

#[test]
fn a_stopped_homing_run_leaves_the_axis_unhomed() {
    let mut rig = started(|_| ());
    enable(&mut rig, 1);
    command(&mut rig, 1, AxisCommand::Home);
    rig.steps(5);
    assert_eq!(command(&mut rig, 1, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("homing stops", 100, |rig| axis(rig, 1).state != AxisState::Homing);
    rig.step_until("the axis stands", 100, |rig| axis(rig, 1).state != AxisState::Moving);
    assert_eq!(axis(&rig, 1).state, AxisState::NotHomed);
}

#[test]
fn a_stop_during_homing_brakes_at_the_highest_acceleration_however_gentle_the_last_move_was() {
    let mut rig = homed();
    assert_eq!(set(&mut rig, 1, MOVE_ACCELERATION, 160), Some(Outcome::Applied));
    assert_eq!(command(&mut rig, 1, move_to(5)), Some(Outcome::Applied));
    rig.step_until("the gentle move ends", 200, |rig| axis(rig, 1).state == AxisState::Idle);
    assert_eq!(command(&mut rig, 1, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the axis searches at its homing speed", 20, |rig| axis(rig, 1).speed > 0);
    let from = f64::from(axis(&rig, 1).speed) / f64::from(ACCELERATION);
    let braking = periods_of(&rig, Duration::from_secs_f64(from));
    assert_eq!(command(&mut rig, 1, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", braking + 2, |rig| axis(rig, 1).speed == 0);
}

/// Light 1 homed, on a machine that states that it is switched off at once also while it moves.
fn switched_off_at_once() -> Rig {
    let at_once = light_setup().disable_while_moving(DisableWhileMoving::AtOnce);
    let config = config_set_up(LIGHTS, [at_once, light_setup()]);
    let mut rig = Rig::new(config, ring![SimEcomodul::new()]);
    rig.steps(2);
    enable(&mut rig, 1);
    home(&mut rig, 1);
    rig
}

#[test]
fn a_disable_and_an_enable_in_one_period_end_the_move_and_switch_the_stage_off_and_on() {
    let mut rig = switched_off_at_once();
    assert_eq!(command(&mut rig, 1, move_to(300_000)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig, 1).speed >= 20_000);
    axis_rules::a_disable_and_an_enable_in_one_period_end_the_move(&mut rig, LIGHT[0]);
}

#[test]
fn an_axis_the_module_brakes_by_itself_moves_until_it_stands_and_does_not_go_on() {
    let mut rig = moving();
    module(&rig, |m| m.quick_stop(1));
    rig.step();
    while axis(&rig, 1).speed != 0 {
        assert_eq!(axis(&rig, 1).state, AxisState::Moving);
        rig.step();
    }
    rig.step_until("the axis is ready", 5, |rig| axis(rig, 1).state == AxisState::Idle);
    let stands_at = axis(&rig, 1).position;
    rig.steps(50);
    assert_eq!(axis(&rig, 1).position, stands_at);
}

#[test]
fn a_homing_the_module_brakes_by_itself_leaves_the_axis_unhomed() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, 1, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the axis searches", 20, |rig| axis(rig, 1).speed > 0);
    module(&rig, |m| m.quick_stop(1));
    rig.step_until("the axis stands", 100, |rig| axis(rig, 1).state == AxisState::NotHomed);
    assert!(!axis(&rig, 1).referenced);
}

#[test]
fn a_position_window_which_the_driver_does_not_give_the_module_stops_the_start() {
    let config = config_set_up(LIGHTS, [light_setup().position_window(10), light_setup()]);
    let started = Rig::start(config, ring![SimEcomodul::new()]);
    assert!(matches!(started.err(), Some(StartError::Config(_))));
}

#[test]
fn disable_drops_the_power_stage_and_the_axis_is_homed_again() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, 1, AxisCommand::Disable), Some(Outcome::Applied));
    rig.step();
    assert!(!module(&rig, |m| m.powered(1)));
    assert_eq!(axis(&rig, 1).state, AxisState::Disabled);
    assert!(module(&rig, |m| m.powered(2)));
    enable(&mut rig, 1);
    assert_eq!(axis(&rig, 1).state, AxisState::NotHomed);
}

#[test]
fn a_reference_the_machine_states_as_kept_outlasts_a_disable() {
    let kept = light_setup().keeps_reference(true);
    let config = config_set_up(LIGHTS, [kept, light_setup()]);
    let mut rig = Rig::start(config, ring![SimEcomodul::new()]).expect("the machine starts");
    rig.steps(2);
    enable(&mut rig, 1);
    home(&mut rig, 1);
    assert_eq!(command(&mut rig, 1, AxisCommand::Disable), Some(Outcome::Applied));
    rig.step();
    assert_eq!(axis(&rig, 1).state, AxisState::Disabled);
    enable(&mut rig, 1);
    assert_eq!(axis(&rig, 1).state, AxisState::Idle);
}

#[test]
fn a_power_stage_lost_unasked_is_raised_until_the_axis_is_enabled_again() {
    let mut rig = homed();
    module(&rig, |m| m.drop_power(1));
    rig.steps(5);
    assert_eq!(rig.edges(&condition(1, "power_lost")), (1, 0));
    assert_eq!(axis(&rig, 1).state, AxisState::Disabled);
    assert!(!module(&rig, |m| m.powered(1)));
    enable(&mut rig, 1);
    rig.step();
    assert_eq!(rig.edges(&condition(1, "power_lost")), (1, 1));
}

#[test]
fn a_homing_error_is_raised_leaves_the_axis_unhomed_and_clears_when_homing_starts_again() {
    let mut rig = started(|m| m.fail_next_homing(2));
    enable(&mut rig, 2);
    assert_eq!(command(&mut rig, 2, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("homing ends", 200, |rig| axis(rig, 2).state != AxisState::Homing);
    rig.step();
    assert_eq!(axis(&rig, 2).state, AxisState::NotHomed);
    assert_eq!(rig.edges(&condition(2, "homing_failed")), (1, 0));
    home(&mut rig, 2);
    assert_eq!(rig.edges(&condition(2, "homing_failed")), (1, 1));
}

// -- faults --

#[test]
fn a_fault_on_one_axis_leaves_the_other_moving_is_raised_once_with_its_code_and_is_reset() {
    let mut rig = homed();
    assert_eq!(command(&mut rig, 2, move_to(400_000)), Some(Outcome::Applied));
    rig.step_until("axis 2 picks up speed", 200, |rig| axis(rig, 2).speed > 0);
    module(&rig, |m| m.inject_fault(1, 0x7305));
    rig.steps(10);
    assert_eq!(axis(&rig, 1).state, AxisState::Error);
    assert_eq!(axis(&rig, 1).fault_code, Some(0x7305));
    assert_eq!(rig.edges(&condition(1, "drive_fault")), (1, 0));
    assert_eq!(rig.edges(&condition(2, "drive_fault")), (0, 0));
    assert_eq!(axis(&rig, 2).state, AxisState::Moving);
    assert_eq!(
        command(&mut rig, 1, AxisCommand::Enable),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Faulted)))
    );

    assert_eq!(command(&mut rig, 1, AxisCommand::ResetFault), Some(Outcome::Applied));
    let needed = periods_of(&rig, FAULT_RESET_HELD_FOR);
    rig.step_until("axis 1's fault is gone", 2 * needed, |rig| axis(rig, 1).state != AxisState::Error);
    assert_eq!(rig.edges(&condition(1, "drive_fault")), (1, 1));
    assert_eq!(axis(&rig, 1).fault_code, None);
    assert_eq!(axis(&rig, 1).state, AxisState::Disabled);
    rig.step_until("axis 2's move ends", 1000, |rig| axis(rig, 2).state == AxisState::Idle);
    assert_eq!(axis(&rig, 2).position, 400_000);
    enable(&mut rig, 1);
    assert_eq!(axis(&rig, 1).state, AxisState::NotHomed);
}

/// How many of the machine's periods a time takes, rounded up.
fn periods_of(rig: &Rig, time: Duration) -> usize {
    time.as_nanos().div_ceil(rig.port.description.period.as_nanos()) as usize
}

/// Whether each image the module got since the recording began carries the Fault Reset bit of
/// this axis.
fn fault_resets(rig: &Rig, axis: usize) -> Vec<bool> {
    let images = rig.sim.recorded();
    let sent = images.iter().map(|images| controlword(&images[usize::from(MODULE)], axis));
    sent.map(|word| word & FAULT_RESET != 0).collect()
}

#[test]
fn a_fault_reset_stays_set_until_the_module_has_left_its_fault_and_is_cleared_then() {
    let mut rig = homed();
    module(&rig, |m| m.inject_fault(1, 0x5442));
    rig.steps(5);
    rig.sim.record();
    assert_eq!(command(&mut rig, 1, AxisCommand::ResetFault), Some(Outcome::Applied));
    let needed = periods_of(&rig, FAULT_RESET_HELD_FOR);
    rig.step_until("the fault is gone", 2 * needed, |rig| axis(rig, 1).state != AxisState::Error);
    rig.steps(5);

    let sent = fault_resets(&rig, 1);
    let set = sent.iter().filter(|set| **set).count();
    let rises = sent.windows(2).filter(|pair| !pair[0] && pair[1]).count();
    assert!(!sent[0], "{sent:?}");
    assert_eq!(rises, 1, "{sent:?}");
    assert!(set >= needed, "{sent:?}");
    assert_eq!(sent.last(), Some(&false), "{sent:?}");
    assert_eq!(axis(&rig, 1).state, AxisState::Disabled);
    enable(&mut rig, 1);
}

#[test]
fn a_module_that_stays_in_its_fault_did_not_take_the_reset_until_the_next_one_clears_it() {
    let mut rig = homed();
    module(&rig, |m| {
        m.inject_fault(1, 0x5442);
        m.keep_fault(1, true);
    });
    rig.steps(5);
    let not_taken = condition(1, "command_not_taken");
    assert_eq!(command(&mut rig, 1, AxisCommand::ResetFault), Some(Outcome::Applied));
    assert_eq!(
        command(&mut rig, 1, AxisCommand::ResetFault),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Busy)))
    );
    let long = periods_of(&rig, Duration::from_secs(10));
    rig.step_until("the reset is given up", long, |rig| rig.edges(&not_taken) == (1, 0));
    assert_eq!(axis(&rig, 1).state, AxisState::Error);
    rig.sim.record();
    rig.steps(5);
    assert!(fault_resets(&rig, 1).iter().all(|set| !set));

    module(&rig, |m| m.keep_fault(1, false));
    assert_eq!(command(&mut rig, 1, AxisCommand::ResetFault), Some(Outcome::Applied));
    rig.step_until("the fault is gone", long, |rig| axis(rig, 1).state != AxisState::Error);
    assert_eq!(rig.edges(&not_taken), (1, 1));
}

#[test]
fn a_reset_without_a_fault_is_refused() {
    let mut rig = homed();
    assert_eq!(
        command(&mut rig, 1, AxisCommand::ResetFault),
        Some(Outcome::Rejected(Reason::Axis(AxisRefusal::NotFaulted)))
    );
}

// -- bus failure --

#[test]
fn failed_exchanges_keep_the_readings_and_the_outputs_as_they_were() {
    let mut rig = homed();
    let carried = rig.sim.outputs(MODULE);
    let fresh = rig.reading(LIGHT[0]).fresh_at;
    rig.sim.set_failing(true);
    rig.steps(4);
    assert_eq!(rig.reading(LIGHT[0]).fresh_at, fresh);
    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(rig.sim.outputs(MODULE), carried);
}

/// More periods than it takes from a command until the axis moves.
const STARTED_WITHIN: usize = 10;

/// What axis 1 of a homed rig is sent, from the first exchange that works on, after a command
/// that starts it (`starts`) was followed by failed exchanges from `later` periods on, and by
/// `ends` while they failed.
fn sent_after_failed_exchanges(mut rig: Rig, starts: AxisCommand, later: usize, ends: AxisCommand) -> (Rig, Vec<u16>) {
    rig.send(LIGHT[0], Value::AxisCommand(starts));
    rig.steps(later);
    rig.sim.set_failing(true);
    rig.step();
    let ended = rig.send(LIGHT[0], Value::AxisCommand(ends));
    rig.steps(3);
    assert_eq!(rig.outcome(ended), None);
    rig.sim.record();
    rig.sim.set_failing(false);
    rig.steps(STARTED_WITHIN);
    assert_eq!(rig.outcome(ended), Some(Outcome::Applied));
    let images = rig.sim.recorded();
    let sent = images.iter().map(|image| controlword(&image[usize::from(MODULE)], 1)).collect();
    (rig, sent)
}

const START: u16 = 1 << 4;

#[test]
fn after_a_stop_or_a_disable_given_while_exchanges_fail_no_start_reaches_the_drive() {
    for starts in [move_to(300_000), AxisCommand::Home] {
        for ends in [AxisCommand::Stop, AxisCommand::Disable] {
            for later in 1..STARTED_WITHIN {
                let (_, sent) = sent_after_failed_exchanges(homed(), starts, later, ends);
                assert!(sent.iter().all(|word| word & START == 0), "{starts:?}, {later}, {ends:?}: {sent:x?}");
            }
        }
    }
}

#[test]
fn a_disable_given_while_exchanges_fail_goes_out_in_the_first_exchange_that_works() {
    for later in 1..STARTED_WITHIN {
        let (rig, sent) = sent_after_failed_exchanges(switched_off_at_once(), move_to(300_000), later, AxisCommand::Disable);
        assert_eq!(sent[0], 0, "{later}");
        assert!(!module(&rig, |m| m.powered(1)), "{later}");
    }
}

#[test]
fn a_stop_given_while_exchanges_fail_goes_out_in_the_first_exchange_that_works() {
    let moving = STARTED_WITHIN - 1;
    let (rig, sent) = sent_after_failed_exchanges(homed(), move_to(300_000), moving, AxisCommand::Stop);
    assert_eq!(sent[0], QUICK_STOP);
    assert!(module(&rig, |m| m.powered(1)));
}

#[test]
fn a_command_that_would_move_the_axis_is_refused_while_the_exchange_fails() {
    let mut rig = homed();
    rig.sim.set_failing(true);
    rig.step();
    assert_eq!(
        command(&mut rig, 1, move_to(400_000)),
        Some(Outcome::Rejected(Reason::NotExchanging))
    );
}

#[test]
fn stops_given_again_and_again_while_exchanges_fail_keep_no_other_command_waiting() {
    let mut config = config(LIGHTS);
    let _seen = config.virtual_signal("Seen", false).client_writable();
    let mut rig = Rig::new(config, ring![SimEcomodul::new()]);
    rig.steps(2);
    rig.sim.set_failing(true);
    rig.step();
    let first = rig.send(LIGHT[0], Value::AxisCommand(AxisCommand::Stop));
    rig.step();
    let mut waiting = Vec::new();
    for _ in 0..5_000 {
        let again = rig.send(LIGHT[0], Value::AxisCommand(AxisCommand::Stop));
        rig.step();
        match rig.outcome(again) {
            None => waiting.push(again),
            refused => assert_eq!(refused, Some(Outcome::Rejected(Reason::NotExchanging))),
        }
    }
    assert_eq!(rig.command("Seen", Value::Digital(true)), Some(Outcome::Applied));
    // The first waited until control was lost, and the one given in that period since.
    assert_eq!(rig.outcome(first), Some(Outcome::Rejected(Reason::NotInControl)));
    let [last] = waiting[..] else { panic!("{} wait", waiting.len()) };
    rig.sim.set_failing(false);
    rig.steps(2);
    assert_eq!(rig.outcome(last), Some(Outcome::Applied));
}

/// Light 1 on its way, on a machine that refuses a disable in motion and has a terminal behind
/// the module.
fn moving_with_a_terminal() -> Rig {
    let machine = format!("{LIGHTS}\n[[device]]\nposition = {TERMINAL}\nmodel = \"EL1008\"\n");
    let refuses = light_setup().disable_while_moving(DisableWhileMoving::Refuse);
    let config = config_set_up(&machine, [refuses, light_setup()]);
    let mut rig = Rig::new(config, ring![SimEcomodul::new(), SimTerminal::new("EL1008")]);
    rig.steps(2);
    enable(&mut rig, 1);
    home(&mut rig, 1);
    assert_eq!(command(&mut rig, 1, move_to(600_000)), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig, 1).speed >= 20_000);
    rig
}
const TERMINAL: u16 = 1;

#[test]
fn a_loss_of_control_in_a_move_brakes_the_axis_and_switches_it_off_though_a_disable_in_motion_is_refused() {
    let seen = axis_rules::DriveSeen {
        position: MODULE,
        another: TERMINAL,
        powered: &|rig| module(rig, |m| m.powered(1)),
        started_by: &|images| controlword(&images[usize::from(MODULE)], 1) & START != 0,
    };
    axis_rules::a_loss_of_control_ends_a_move(&moving_with_a_terminal, LIGHT[0], &seen);
}

#[test]
fn an_axis_whose_drive_does_not_take_a_stop_takes_a_disable_also_where_one_in_motion_is_refused() {
    let mut rig = moving_with_a_terminal();
    module(&rig, |m| m.set_answering(false));
    axis_rules::an_axis_that_does_not_slow_down_for_a_stop_takes_a_disable(&mut rig, LIGHT[0]);
    module(&rig, |m| m.set_answering(true));
    rig.steps(2);
    assert!(!module(&rig, |m| m.powered(1)));
}

// -- invariant, not a behaviour: the device's period code doesn't allocate --

#[test]
fn periods_with_enable_homing_moves_a_stop_a_fault_and_a_reset_dont_allocate() {
    let mut rig = started(|_| ());
    let mut allocations = 0;
    let script = [
        (0, 1, AxisCommand::Enable),
        (0, 2, AxisCommand::Enable),
        (10, 1, AxisCommand::Home),
        (10, 2, AxisCommand::Home),
        (60, 1, move_to(100_000)),
        (60, 2, move_to(50_000)),
        (120, 1, AxisCommand::Stop),
        (250, 2, AxisCommand::ResetFault),
    ];
    for period in 0..300 {
        for (at, number, command) in script {
            if at == period {
                rig.send(LIGHT[number - 1], Value::AxisCommand(command));
            }
        }
        if period == 200 {
            module(&rig, |m| m.inject_fault(2, 0x2310));
        }
        rig.sim.set_failing(period % 97 == 96);
        allocations += rig.step_counting_allocations();
    }
    assert_eq!(allocations, 0);
    let applied = rig
        .outcomes
        .values()
        .filter(|(outcome, _)| *outcome == Outcome::Applied)
        .count();
    assert_eq!(applied, script.len(), "{:?}", rig.outcomes);
}

#[test]
fn each_axis_is_described_with_the_travel_and_the_highest_speeds_the_machine_states() {
    let rig = started(|_| {});
    let description = &rig.port.description;
    for name in LIGHT {
        let target = &description.targets[usize::from(description.target(name).unwrap())];
        assert_eq!(target.limits_of(Quantity::Position), Some(TRAVEL));
        let highest = |quantity| target.limits_of(quantity).and_then(|limits| limits.max);
        assert_eq!(highest(Quantity::Speed), Some(SPEED.into()));
        assert_eq!(highest(Quantity::Acceleration), Some(ACCELERATION.into()));
    }
}

// -- where a move ends --

/// Commands axis `number` and steps until the move has ended.
fn moved(rig: &mut Rig, number: usize, to: AxisCommand) {
    assert_eq!(command(rig, number, to), Some(Outcome::Applied));
    rig.step_until("the move ends", 1000, |rig| axis(rig, number).state == AxisState::Idle);
}

#[test]
fn a_move_by_a_distance_is_rejected_as_no_command_of_the_axis_and_the_axis_stays_where_it_is() {
    let mut rig = homed();
    moved(&mut rig, 1, move_to(30_000));
    let by = AxisCommand::MoveBy { distance: 20_000.0 };
    let description = &rig.port.description;
    let light = &description.targets[usize::from(description.target(LIGHT[0]).unwrap())];
    assert!(!light.features.contains(&by.feature().unwrap()));
    assert_eq!(command(&mut rig, 1, by), Some(Outcome::Rejected(Reason::NoSuchCommand)));
    rig.steps(20);
    assert_eq!(module(&rig, |m| m.position(1)), 30_000);
    assert_eq!(axis(&rig, 1).target, Some(30_000));
}

#[test]
fn a_stop_forgets_where_the_move_it_ended_was_going() {
    let mut rig = moving();
    assert_eq!(command(&mut rig, 1, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("axis 1 stands", 200, |rig| axis(rig, 1).state == AxisState::Idle);
    assert_eq!(axis(&rig, 1).target, None);
}

#[test]
fn switching_the_power_stage_off_forgets_where_the_last_move_ended() {
    let mut rig = homed();
    moved(&mut rig, 1, move_to(30_000));
    assert_eq!(command(&mut rig, 1, AxisCommand::Disable), Some(Outcome::Applied));
    rig.step();
    assert_eq!(axis(&rig, 1).target, None);
}

// -- a speed and a torque to follow --

#[test]
fn a_speed_is_followed_either_way_round_until_a_stop_ends_it() {
    let mut rig = homed();
    moved(&mut rig, 1, move_to(100_000));
    for speed in [5_000, -2_000] {
        let follow = AxisCommand::Speed { speed: speed.into() };
        assert_eq!(command(&mut rig, 1, follow), Some(Outcome::Applied));
        rig.step_until("the axis goes at the speed", 200, |rig| axis(rig, 1).speed == speed);
        assert_eq!(axis(&rig, 1).state, AxisState::Moving);
    }
    assert_eq!(command(&mut rig, 1, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig, 1).state == AxisState::Idle);
    let stopped_at = module(&rig, |m| m.position(1));
    rig.steps(50);
    assert_eq!(module(&rig, |m| m.position(1)), stopped_at);
    assert!(module(&rig, |m| m.powered(1)));
    moved(&mut rig, 1, move_to(10_000));
    assert_eq!(module(&rig, |m| m.position(1)), 10_000);
}

/// The lights' machine file with the rated current of the first axis's motor stated.
fn with_rated_current() -> String {
    let light_1 = "[signal.Light1]\n";
    let machine = LIGHTS.replacen(light_1, &format!("{light_1}rated_current = 2000\n"), 1);
    assert_ne!(machine, LIGHTS, "the machine file has no such line");
    machine
}

#[test]
fn a_torque_is_a_command_an_axis_lacks_where_its_rated_current_is_not_stated() {
    let mut rig = homed();
    assert_eq!(
        command(&mut rig, 1, AxisCommand::Torque { torque: 100.0 }),
        Some(Outcome::Rejected(Reason::NoSuchCommand))
    );
}

#[test]
fn a_machine_that_uses_an_axis_with_a_torque_starts_only_where_its_rated_current_is_stated() {
    let rated = with_rated_current();
    let uses_a_torque = |machine: &str| {
        let features = &[AxisFeature::Torque];
        let uses = light_setup().features(features);
        let config = config_set_up(machine, [uses, light_setup()]);
        Rig::start(config, ring![SimEcomodul::new()])
    };
    assert!(uses_a_torque(&rated).is_ok());
    let Some(StartError::Config(problems)) = uses_a_torque(LIGHTS).err() else {
        panic!("the start does not fail on the configuration");
    };
    assert!(problems.iter().any(|problem| problem.contains(LIGHT[0])));
}

// -- a move with speed changes: the function block, on this drive --

const PROFILE: &str = "Light1Profile";
/// Where the move of [`with_one_speed_change`] changes its speed, and the speeds before and
/// from there.
const CHANGE_AT: i32 = 20_000;
const SLOW: u32 = 10_000;
const FAST: u32 = 40_000;

/// Both axes homed, with the function block for speed changes on axis 1.
fn with_move_profile() -> Rig {
    let mut config = config(LIGHTS);
    move_profile(&mut config, PROFILE, LIGHT[0]);
    let mut rig = Rig::start(config, ring![SimEcomodul::new()]).expect("the machine starts");
    rig.steps(2);
    for number in [1, 2] {
        enable(&mut rig, number);
        home(&mut rig, number);
    }
    rig
}

/// Gives axis 1 a move to 60 000 at [`SLOW`] that goes on at [`FAST`] from [`CHANGE_AT`], as a
/// client does: in one group. Its ramp makes the axis brake over many periods, so a hold
/// shortly before the change stands past it.
fn with_one_speed_change(rig: &mut Rig) -> Option<Outcome> {
    let number = |number: u32| Value::Decimal(number.into());
    rig.send(&format!("{PROFILE}.at_1"), Value::Decimal(CHANGE_AT.into()));
    rig.send(&format!("{PROFILE}.speed_1"), number(FAST));
    rig.send(&format!("{PROFILE}.count"), Value::Number(1));
    rig.send(&format!("{}.{MOVE_SPEED}", LIGHT[0]), number(SLOW));
    rig.send(&format!("{}.{MOVE_ACCELERATION}", LIGHT[0]), number(20_000));
    command(rig, 1, move_to(60_000))
}

/// The fastest axis 1 went before and from [`CHANGE_AT`], until its move ends.
fn fastest_around_the_change(rig: &mut Rig) -> (i32, i32) {
    let (mut before, mut after) = (0, 0);
    rig.step_until("the move ends", 3000, |rig| {
        let reading = axis(rig, 1);
        let fastest = if reading.position < CHANGE_AT { &mut before } else { &mut after };
        *fastest = reading.speed.max(*fastest);
        reading.state == AxisState::Idle
    });
    (before, after)
}

#[test]
fn a_move_with_a_speed_change_changes_speed_as_it_passes_it_and_reaches_its_target() {
    let mut rig = with_move_profile();
    assert_eq!(with_one_speed_change(&mut rig), Some(Outcome::Applied));
    let (before, after) = fastest_around_the_change(&mut rig);
    assert_eq!(module(&rig, |m| m.position(1)), 60_000);
    assert!(before <= SLOW as i32, "{before}");
    assert!(after > 2 * SLOW as i32, "{after}");
}

#[test]
fn a_speed_change_the_axis_brakes_past_into_a_hold_is_made_after_the_resume() {
    let mut rig = with_move_profile();
    assert_eq!(with_one_speed_change(&mut rig), Some(Outcome::Applied));
    rig.step_until("axis 1 is about to pass the change", 2000, |rig| {
        axis(rig, 1).position > CHANGE_AT - 1_000
    });
    assert_eq!(command(&mut rig, 1, AxisCommand::Hold), Some(Outcome::Applied));
    assert!(axis(&rig, 1).position < CHANGE_AT, "the hold came after the change");
    rig.step_until("axis 1 stands", 500, |rig| axis(rig, 1).state == AxisState::Idle);
    assert!(axis(&rig, 1).position > CHANGE_AT, "it stood before the change");

    assert_eq!(command(&mut rig, 1, AxisCommand::Resume), Some(Outcome::Applied));
    let (_, after) = fastest_around_the_change(&mut rig);
    assert_eq!(module(&rig, |m| m.position(1)), 60_000);
    assert!(after > 2 * SLOW as i32, "{after}");
    assert_eq!(rig.reading(&format!("{PROFILE}.failed")).value, Value::Digital(false));
}

/// More periods than a drive gets to take a command, and than it gets to switch on.
const LONGER_THAN_THE_DEADLINE: usize = 150;
const LONGER_THAN_AN_ENABLE: usize = 1_100;

#[test]
fn a_command_the_drive_does_not_take_in_time_is_given_up_until_the_axis_is_homed() {
    let raised = condition(1, axis_condition::COMMAND_NOT_TAKEN);
    let follow = AxisCommand::Speed { speed: 10_000.0 };
    for not_taken in [AxisCommand::Home, move_to(300_000), follow] {
        let mut rig = homed();
        module(&rig, |m| m.set_answering(false));
        assert_eq!(command(&mut rig, 1, not_taken), Some(Outcome::Applied));
        rig.step_until("the command is given up", LONGER_THAN_THE_DEADLINE, |rig| {
            axis(rig, 1).state == AxisState::Error
        });
        rig.step();
        assert_eq!(rig.edges(&raised), (1, 0), "{not_taken:?}");

        module(&rig, |m| m.set_answering(true));
        rig.steps(LONGER_THAN_THE_DEADLINE);
        assert_eq!(axis(&rig, 1).speed, 0, "{not_taken:?}");
        home(&mut rig, 1);
        assert_eq!(rig.edges(&raised), (1, 1), "{not_taken:?}");
    }
}

#[test]
fn an_enable_the_drive_does_not_take_in_time_is_given_up_until_the_next_one() {
    let raised = condition(1, axis_condition::COMMAND_NOT_TAKEN);
    let mut rig = started(|m| m.set_answering(false));
    assert_eq!(command(&mut rig, 1, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the enable is given up", LONGER_THAN_AN_ENABLE, |rig| {
        rig.edges(&raised) == (1, 0)
    });
    assert_eq!(axis(&rig, 1).state, AxisState::Disabled);

    module(&rig, |m| m.set_answering(true));
    rig.steps(LONGER_THAN_AN_ENABLE);
    assert!(!module(&rig, |m| m.powered(1)));
    enable(&mut rig, 1);
    rig.step();
    assert_eq!(rig.edges(&raised), (1, 1));
}

#[test]
fn a_torque_accelerates_an_axis_whose_rated_current_is_stated_until_a_stop_brakes_it() {
    let mut rig = started_on(&with_rated_current(), |_| ());
    enable(&mut rig, 1);
    home(&mut rig, 1);
    assert_eq!(command(&mut rig, 1, AxisCommand::Torque { torque: 100.0 }), Some(Outcome::Applied));
    rig.step_until("the axis picks up speed", 200, |rig| axis(rig, 1).speed > 1_000);
    let before = axis(&rig, 1).speed;
    rig.step();
    assert!(axis(&rig, 1).speed > before, "the torque no longer accelerates the axis");
    assert_eq!(command(&mut rig, 1, AxisCommand::Stop), Some(Outcome::Applied));
    rig.step_until("the axis stands", 200, |rig| axis(rig, 1).state == AxisState::Idle);
    assert_eq!(axis(&rig, 1).speed, 0);
    assert!(module(&rig, |m| m.powered(1)));
}

// -- what this drive does not tell --

#[test]
fn whether_the_torque_is_kept_off_is_no_reading_on_a_drive_that_does_not_tell() {
    let rig = homed();
    for light in LIGHT {
        let part = rig.reading(&format!("{light}.{SAFE_TORQUE_OFF}"));
        assert_eq!(part.fresh_at, None, "{light}");
    }
}

// -- what a fault code means --

#[test]
fn a_fault_code_either_axis_reports_is_explained_in_that_axis_description() {
    let mut rig = homed();
    for number in [1, 2] {
        module(&rig, |m| m.inject_fault(number, 0x7305));
        rig.steps(2);
        let code = axis(&rig, number).fault_code.expect("the fault has a code");
        let description = &rig.port.description;
        let reports = description.target(&format!("{}.{FAULT_CODE}", LIGHT[number - 1])).unwrap();
        let explained = description.targets[usize::from(reports)].fault(code);
        assert!(explained.is_some_and(|text| !text.is_empty()), "axis {number}");
    }
}
