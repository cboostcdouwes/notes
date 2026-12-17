//! The iX7NH driver on a simulated ring, through the cycle: startup, homing, moves, stops,
//! faults and a bus failure.

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_devices_ls::{Ix7nhFactory, SimIx7nh};
use ethercat_port::{
    AxisCommand, AxisReading, AxisState, Limits, Outcome, Quantity, Reason, SpeedChange, Value,
};
use ethercat_machine_file::Families;
use ethercat_realtime::{Config, StartError};
use ethercat_testkit::{CountingAllocator, Rig, ring};
use serde::Deserialize;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const SLIDE: &str = include_str!("machines/slide.toml");
const DOOR: u16 = 1;
const DRIVE: u16 = 2;
/// The machine file's `uu_per_mm`.
const UU_PER_MM: i32 = 1000;

fn families() -> Families {
    Families::new().family(Terminals).family(Ix7nhFactory)
}

const DOOR_STOPS_SLIDE: &str = "DoorStopsSlide";

/// The configuration a machine file gives with the test's device models.
fn devices(machine: &str) -> Config {
    ethercat_machine_file::config(machine, &families()).expect("the machine file loads")
}

/// A machine file's configuration with a function that stops the slide in every period that
/// doesn't read the door closed.
fn config(machine: &str) -> Config {
    let mut config = devices(machine);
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

fn started_with(config: Config, prepare: impl FnOnce(&mut SimIx7nh)) -> Rig {
    let mut rig = start_on(config, prepare).expect("the machine starts");
    set_door(&rig, true);
    rig.steps(2);
    rig
}

fn axis(rig: &Rig) -> AxisReading {
    match rig.reading("Slide").value {
        Value::Axis(reading) => reading,
        other => panic!("the axis reads {other:?}"),
    }
}

fn command(rig: &mut Rig, command: AxisCommand) -> Option<Outcome> {
    rig.command("Slide", Value::AxisCommand(command))
}

fn move_to(position_mm: i32, speed_mm_s: u32) -> AxisCommand {
    AxisCommand::MoveTo {
        position: position_mm,
        speed: Some(speed_mm_s),
        acceleration: Some(500),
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
        Some(Outcome::Rejected(Reason::Device("stop_unverified")))
    );
}

#[test]
fn a_changed_persistent_profile_row_is_saved_individually_and_saving_is_switched_off_again() {
    #[derive(Deserialize)]
    struct Profile {
        init_sdo: Vec<Row>,
    }
    #[derive(Deserialize)]
    struct Row {
        index: u16,
        subindex: u8,
        #[serde(default)]
        persist: bool,
    }
    let profile: Profile = toml::from_str(include_str!(
        "/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/ix7nh.toml"
    ))
    .unwrap();
    let persistent: Vec<(u16, u8)> = profile
        .init_sdo
        .iter()
        .filter(|row| row.persist)
        .map(|row| (row.index, row.subindex))
        .collect();
    assert!(!persistent.is_empty());

    let rig = started(|_| ());
    assert_eq!(drive(&rig, |drive| drive.saved().to_vec()), persistent);
    let saving = rig
        .sim
        .sdo_writes()
        .into_iter()
        .rev()
        .find(|(_, index, ..)| *index == 0x240E)
        .expect("individual saving was switched");
    assert_eq!(saving.3, 0u16.to_le_bytes());
}

#[test]
fn an_axis_table_with_travel_bounds_outside_the_axis_is_refused_before_the_bus_is_touched() {
    let text = SLIDE.replace("max_travel_mm = 500", "max_travel_mm = 700");
    let error = start(&text, |_| ())
        .err()
        .expect("the start fails");
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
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
fn a_move_before_homing_is_refused() {
    let mut rig = started(|_| ());
    assert_eq!(
        command(&mut rig, move_to(100, 100)),
        Some(Outcome::Rejected(Reason::Device("not_homed")))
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
            Value::Axis(reading) => reading.state,
            other => panic!("the axis reported {other:?}"),
        })
        .collect();
    assert_eq!(states, [AxisState::Moving, AxisState::Idle]);
}

#[test]
fn a_move_during_a_move_is_refused() {
    let mut rig = moving();
    assert_eq!(
        command(&mut rig, move_to(50, 100)),
        Some(Outcome::Rejected(Reason::Device("busy")))
    );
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
fn a_profile_move_changes_speed_at_its_threshold_and_reaches_the_target() {
    let mut rig = homed();
    let mut changes = [SpeedChange::default(); 2];
    changes[0] = SpeedChange {
        position: 100,
        speed: 200,
    };
    let outcome = command(
        &mut rig,
        AxisCommand::MoveProfile {
            position: 300,
            speed: 50,
            acceleration: 500,
            changes,
            changes_len: 1,
        },
    );
    assert_eq!(outcome, Some(Outcome::Applied));
    let (mut fastest_before, mut fastest_after) = (0, 0);
    rig.step_until("the move ends", 1000, |rig| {
        let reading = axis(rig);
        let fastest = if reading.position < 100 {
            &mut fastest_before
        } else {
            &mut fastest_after
        };
        *fastest = reading.speed.max(*fastest);
        reading.state == AxisState::Idle
    });
    assert_eq!(axis(&rig).position, 300);
    assert!(fastest_before <= 50, "{fastest_before}");
    assert!(fastest_after > 150, "{fastest_after}");
}

#[test]
fn a_profile_move_with_a_threshold_behind_the_target_is_refused() {
    let mut rig = homed();
    let mut changes = [SpeedChange::default(); 2];
    changes[0] = SpeedChange {
        position: 350,
        speed: 100,
    };
    let outcome = command(
        &mut rig,
        AxisCommand::MoveProfile {
            position: 300,
            speed: 50,
            acceleration: 500,
            changes,
            changes_len: 1,
        },
    );
    assert_eq!(
        outcome,
        Some(Outcome::Rejected(Reason::Device("invalid_profile")))
    );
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
fn a_drive_fault_is_raised_once_and_cleared_by_one_reset_pulse() {
    let mut rig = moving();
    drive(&rig, |drive| drive.inject_fault(0x51));
    rig.steps(10);
    assert_eq!(axis(&rig).state, AxisState::Error);
    assert_eq!(rig.edges("Slide.drive_fault"), (1, 0));
    assert_eq!(
        command(&mut rig, move_to(20, 100)),
        Some(Outcome::Rejected(Reason::Device("faulted")))
    );

    rig.sim.record();
    assert_eq!(
        command(&mut rig, AxisCommand::ResetFault),
        Some(Outcome::Applied)
    );
    rig.steps(20);
    let pulses = rig
        .sim
        .recorded()
        .iter()
        .filter(|images| controlword(&images[usize::from(DRIVE)]) & FAULT_RESET != 0)
        .count();
    assert_eq!(pulses, 1);
    assert_eq!(rig.edges("Slide.drive_fault"), (1, 1));
    assert_eq!(axis(&rig).state, AxisState::NotHomed);
}

#[test]
fn a_reset_without_a_fault_is_refused() {
    let mut rig = homed();
    assert_eq!(
        command(&mut rig, AxisCommand::ResetFault),
        Some(Outcome::Rejected(Reason::Device("not_faulted")))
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
        Some(Outcome::Rejected(Reason::Device("safe_torque_off")))
    );
    let stopped_at = drive(&rig, |drive| drive.position_uu());

    drive(&rig, |drive| drive.set_sto_open(false));
    rig.steps(200);
    assert_eq!(drive(&rig, |drive| drive.position_uu()), stopped_at);
    assert_eq!(rig.edges("Slide.safe_torque_off"), (1, 1));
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
    assert_eq!(refused, Some(Outcome::Rejected(Reason::NotExchanging)));
    let stop = rig.send("Slide", Value::AxisCommand(AxisCommand::Stop));
    rig.steps(3);
    assert_ne!(
        rig.outcome(stop),
        Some(Outcome::Rejected(Reason::NotExchanging))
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

// -- invariant, not a behaviour: the device's period code doesn't allocate --

#[test]
fn periods_with_homing_a_move_a_stop_and_a_fault_dont_allocate() {
    let mut rig = started(|_| ());
    let mut allocations = 0;
    let script = [
        (0, AxisCommand::Home),
        (100, move_to(300, 100)),
        (160, AxisCommand::Stop),
        (260, move_to(40, 100)),
        (400, AxisCommand::ResetFault),
    ];
    for period in 0..450 {
        for (at, command) in script {
            if at == period {
                rig.send("Slide", Value::AxisCommand(command));
            }
        }
        if period == 380 {
            drive(&rig, |drive| drive.inject_fault(0x21));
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
fn a_function_that_reads_an_input_stops_the_axis_when_the_exchange_fails() {
    let mut rig = moving();
    rig.sim.set_failing(true);
    rig.steps(2);
    rig.sim.set_failing(false);
    rig.step();
    assert_ne!(controlword(&rig.sim.outputs(DRIVE)) & HALT, 0);
}

#[test]
fn the_axis_is_described_with_the_travel_limits_of_its_configuration() {
    let rig = started(|_| {});
    let file: toml::Table = SLIDE.parse().unwrap();
    let drive = &file["device"].as_array().unwrap()[usize::from(DRIVE)];
    let limit = |key: &str| drive[key].as_integer().unwrap();

    let description = &rig.port.description;
    let slide = &description.targets[usize::from(description.target("Slide").unwrap())];
    assert_eq!(
        slide.limits_of(Quantity::Position),
        Some(Limits::between(limit("safety_margin_mm"), limit("max_travel_mm")))
    );
}

/// The slide's limits of a quantity, as the description gives them.
fn limits(rig: &Rig, quantity: Quantity) -> Limits {
    let description = &rig.port.description;
    let slide = &description.targets[usize::from(description.target("Slide").unwrap())];
    slide.limits_of(quantity).expect("the slide has limits")
}

#[test]
fn the_axis_is_described_with_the_speed_and_acceleration_caps_of_its_configuration_in_mm() {
    let rig = started(|_| {});
    let file: toml::Table = SLIDE.parse().unwrap();
    let drive = &file["device"].as_array().unwrap()[usize::from(DRIVE)];
    let per_mm = |key: &str| {
        drive[key].as_integer().unwrap() / drive["uu_per_mm"].as_integer().unwrap()
    };
    assert_eq!(limits(&rig, Quantity::Speed).max, Some(per_mm("speed_max_uu")));
    assert_eq!(limits(&rig, Quantity::Acceleration).max, Some(per_mm("accel_max_uu")));
}

fn move_at(speed: i64, acceleration: i64) -> AxisCommand {
    AxisCommand::MoveTo {
        position: 20,
        speed: Some(speed.try_into().unwrap()),
        acceleration: Some(acceleration.try_into().unwrap()),
    }
}

#[test]
fn a_move_above_the_speed_or_the_acceleration_limit_is_rejected_as_out_of_range() {
    let mut rig = homed();
    let speed = limits(&rig, Quantity::Speed).max.unwrap();
    let acceleration = limits(&rig, Quantity::Acceleration).max.unwrap();
    for beyond in [move_at(speed + 1, acceleration), move_at(speed, acceleration + 1)] {
        assert_eq!(
            command(&mut rig, beyond),
            Some(Outcome::Rejected(Reason::OutOfRange))
        );
    }
    assert_eq!(command(&mut rig, move_at(speed, acceleration)), Some(Outcome::Applied));
}

#[test]
fn a_move_at_zero_speed_or_acceleration_is_rejected_as_out_of_range() {
    let mut rig = homed();
    for zero in [move_at(0, 100), move_at(100, 0)] {
        assert_eq!(
            command(&mut rig, zero),
            Some(Outcome::Rejected(Reason::OutOfRange))
        );
    }
}
