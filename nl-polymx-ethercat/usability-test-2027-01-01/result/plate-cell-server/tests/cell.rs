//! What MACHINE.md asks of the cell. The tables are those of that document, not of the machine file.

mod common;

use common::{Cell, PER_MM, PER_UM, SLED, file};
use ethercat_devices_beckhoff::SimEk1960;
use ethercat_port::{AxisCommand, AxisRefusal, AxisState, Outcome, Reason, Value};
use ethercat_realtime::SimDevice;
use proptest::prelude::*;

// -- the wiring --

/// Place on the cable, point, name, heading. The place and the point count from 1.
#[rustfmt::skip]
const INPUTS: [(u16, u8, &str, &str); 14] = [
    (2, 1, "Start", "Operator panel"), (2, 2, "Stop", "Operator panel"), (2, 3, "Reset", "Operator panel"),
    (2, 4, "RobotVacuumPresent", "Robot gripper"), (2, 5, "FlipperVacuumPresent", "Flipper"),
    (2, 6, "SledVacuumPresent", "Sled vacuum"), (2, 7, "FlipperAtUp", "Flipper"), (2, 8, "FlipperAtDown", "Flipper"),
    (3, 1, "RobotGripperPressed", "Robot gripper"), (3, 8, "UPSBatteryFail", "UPS"),
    (9, 1, "PalletAtA", "Pallet"), (9, 2, "PalletAtC", "Pallet"), (9, 3, "PalletAtD", "Pallet"),
    (9, 4, "PalletAtB", "Pallet"),
];
/// The one whose contact opens.
const NORMALLY_CLOSED: &str = "RobotGripperPressed";

#[rustfmt::skip]
const OUTPUTS: [(u16, u8, &str, &str); 16] = [
    (4, 1, "Red", "Operator panel"), (4, 2, "Yellow", "Operator panel"), (4, 3, "Green", "Operator panel"),
    (4, 4, "FlipperUp", "Flipper"), (4, 5, "FlipperDown", "Flipper"), (4, 6, "FlipperVacuum", "Flipper"),
    (4, 7, "FlipperRelease", "Flipper"), (4, 8, "SledVacuum", "Sled vacuum"),
    (5, 1, "RobotVacuum", "Robot gripper"), (5, 2, "RobotRelease", "Robot gripper"),
    (5, 3, "SledRelease", "Sled vacuum"), (5, 4, "StartButtonLight", "Operator panel"),
    (5, 5, "VisionLightTopEnable", "Vision"), (5, 6, "VisionLightSideEnable", "Vision"),
    (5, 7, "ResetButtonLight", "Operator panel"), (5, 8, "BarcodeLaser", "Barcode"),
];

const SAFETY_IN: [&str; 33] = [
    "SafetyActive",
    "SafetyRestartPossible",
    "SafetyEthercatSafeEcho",
    "SafetyEstop1Ok",
    "SafetyEstop2Ok",
    "SafetyEstop3Ok",
    "SafetyEstop4Ok",
    "SafetyRobotEstopOk",
    "SafetyLightCurtainClear",
    "SafetyDoorClosed",
    "SafetyEdmClosed",
    "SafetyDumpValveSensorE",
    "SafetyDumpValveSensor2",
    "SafetyReset1Pressed",
    "SafetyReset2Pressed",
    "SafetyEstop1Fault",
    "SafetyEstop2Fault",
    "SafetyEstop3Fault",
    "SafetyEstop4Fault",
    "SafetyRobotEstopFault",
    "SafetyLightCurtainFault",
    "SafetyDoorFault",
    "SafetyDumpValveFault",
    "SafetyResetStep1Done",
    "SafetyResetLightCurtainPassed",
    "SafetyResetWindowExpired",
    "SafetyDumpValveTestRunning",
    "SafetyDumpValveTestPassed",
    "SafetyDumpValveTestFailed",
    "SafetyDoorLocked",
    "SafetyDoorLockCommanded",
    "SafetyDoorUnlockDelayRunning",
    "SafetyDoorLockFault",
];
const SAFETY_OUT: [&str; 3] = ["SafetyErrorAcknowledge", "SafetyEthercatSafe", "SafetyDumpValveTest"];
const SAFETY_FUNCTIONS: [(&str, u8); 7] = [
    ("FB_EStop_S11", 0x0F),
    ("FB_EStop_S12", 0x10),
    ("FB_EStop_S15", 0x11),
    ("FB_EStop_S16", 0x12),
    ("FB_EStop_Robot", 0x13),
    ("FB_LightCurtain", 0x14),
    ("FB_Door", 0x15),
];
const SAFETY: u16 = 9;
const SUCTION: [&str; 3] = ["FlipperVacuum", "RobotVacuum", "SledVacuum"];
const PAIRS: [(&str, &str, &str); 4] = [
    ("Interlock1", "FlipperUp", "FlipperDown"),
    ("Interlock2", "FlipperVacuum", "FlipperRelease"),
    ("Interlock3", "RobotVacuum", "RobotRelease"),
    ("SledVacuumInterlock", "SledVacuum", "SledRelease"),
];

/// With the flipper up and the sled where the flipper may come down: nothing is in the way of an output.
fn nothing_in_the_way() -> Cell {
    let mut cell = Cell::with_inputs_of_the_test();
    cell.flipper_switches(true, false);
    cell.step();
    cell.homed("Sled");
    cell.goes_to("Sled", 100.0);
    cell
}

#[test]
fn each_input_reads_its_own_point() {
    let mut cell = Cell::with_inputs_of_the_test();
    let wire = |cell: &Cell, (place, point, name, _): (u16, u8, &str, &str), on: bool| {
        cell.input(place - 1, point - 1, on != (name == NORMALLY_CLOSED));
    };
    INPUTS.iter().for_each(|input| wire(&cell, *input, false));
    for one in INPUTS {
        wire(&cell, one, true);
        cell.step();
        for (_, _, name, _) in INPUTS {
            assert_eq!(cell.on_now(name), name == one.2, "{name} while {} is on", one.2);
        }
        wire(&cell, one, false);
    }
}

#[test]
fn each_output_switches_its_own_point() {
    let mut cell = nothing_in_the_way();
    for (place, point, name, _) in OUTPUTS {
        assert!(cell.set(name, true), "{name}");
        for at in [4, 5, 6] {
            let expected = if at == place { 1 << (point - 1) } else { 0 };
            assert_eq!(cell.rig.sim.outputs(at - 1), [expected], "{name} at place {at}");
        }
        assert!(cell.set(name, false), "{name}");
    }
}

#[test]
fn every_signal_is_under_its_heading() {
    let (file, families) = (file(), plate_cell_server::families());
    let (config, lift) = plate_cell_server::machine(&file, &families).unwrap();
    let described = ethercat_realtime::described(config).unwrap();
    let described = ethercat_frontend::described(&described, &lift).unwrap();
    let described =
        described.with_display_groups(&file.display_groups()).with_device_display_groups(&file.device_display_groups());
    let wired = INPUTS.iter().chain(&OUTPUTS).map(|(_, _, name, heading)| (*name, *heading));
    let safety = SAFETY_IN.iter().chain(&SAFETY_OUT).copied().chain(SAFETY_FUNCTIONS.map(|(name, _)| name));
    let rest = [
        ("VisionLightTop", "Vision"),
        ("VisionLightSide", "Vision"),
        ("Distance0", "Distance sensors"),
        ("Distance1", "Distance sensors"),
        ("Distance2", "Distance sensors"),
        ("Sled", "Sled"),
        ("LightLift", "Light lift"),
        ("LightLift.position", "Light lift"),
    ];
    for (name, heading) in wired.chain(safety.map(|name| (name, "Safety"))).chain(rest) {
        let target = described.description().target(name).expect(name);
        assert_eq!(described.display_group(target), Some(heading), "{name}");
    }
}

#[test]
fn a_light_bar_gets_the_voltage_for_its_brightness() {
    let mut cell = Cell::with_inputs_of_the_test();
    let volts = |cell: &Cell, channel: usize| {
        let sent = cell.rig.sim.outputs(6);
        f64::from(i16::from_le_bytes([sent[2 * channel], sent[2 * channel + 1]])) / 32767.0 * 10.0
    };
    for (channel, bar) in ["VisionLightTop", "VisionLightSide"].into_iter().enumerate() {
        for (percent, expected) in [(100.0, 0.0), (35.0, 10.0), (67.5, 5.0), (80.5, 3.0)] {
            assert!(cell.write(bar, percent));
            assert!((volts(&cell, channel) - expected).abs() < 0.001, "{percent} %");
            assert!((cell.amount(bar) - percent).abs() < 0.01);
        }
        assert!(!cell.write(bar, 34.9) && !cell.write(bar, 100.1));
    }
}

#[test]
fn the_three_distance_sensors_each_measure_their_own_distance() {
    use ethercat_devices_beckhoff::SimEl6224;
    use ethercat_devices_iolink::smart_sensor::{Measured, SimProfileSensor};
    let mut cell = Cell::with_inputs_of_the_test();
    for port in 0..3 {
        cell.rig.sim.with_device::<SimEl6224, _>(7, |master| {
            master.sensor::<SimProfileSensor>(port).channels[0].measured = Measured::Value(0.1 * (port as f64 + 1.0));
        });
    }
    cell.steps(3);
    let read = [0, 1, 2].map(|port| cell.amount(&format!("Distance{port}")));
    assert_eq!(read.map(f64::round), [100.0, 200.0, 300.0]);
}

// -- the safety controller --

#[test]
fn each_safety_bit_is_at_its_own_place() {
    let mut cell = Cell::with_inputs_of_the_test();
    for (bit, one) in SAFETY_IN.into_iter().enumerate() {
        cell.rig.sim.with_device::<SimEk1960, _>(SAFETY, |controller| controller.set_input(bit as u8, true));
        cell.step();
        for name in SAFETY_IN {
            assert_eq!(cell.on_now(name), name == one, "{name} while {one} is on");
        }
        cell.rig.sim.with_device::<SimEk1960, _>(SAFETY, |controller| controller.set_input(bit as u8, false));
    }
    for (bit, one) in SAFETY_OUT.into_iter().enumerate() {
        assert!(cell.set(one, true));
        let sent = |bit| cell.rig.sim.with_device::<SimEk1960, _>(SAFETY, |controller| controller.output(bit));
        assert_eq!([0, 1, 2].map(sent), [0, 1, 2].map(|at| at == bit));
        assert!(cell.set(one, false));
    }
}

#[test]
fn what_each_safety_function_was_when_the_safety_fell_can_be_read_afterwards() {
    let mut cell = Cell::with_inputs_of_the_test();
    let set = |cell: &Cell, active: bool, tripped: Option<u8>| {
        cell.rig.sim.with_device::<SimEk1960, _>(SAFETY, |controller| {
            controller.set_input(0, active);
            for (_, at) in SAFETY_FUNCTIONS {
                let (state, diagnosis) = if tripped == Some(at) { (4, 0x100 + u16::from(at)) } else { (1, 0) };
                controller.set_block(at, state, diagnosis);
            }
        });
    };
    let read = |cell: &Cell, name: String| cell.rig.reading(&name).value.integer().unwrap();
    for (_, tripped) in SAFETY_FUNCTIONS {
        set(&cell, true, None);
        cell.steps(5);
        // The one that trips and lets go again while the safety stays off.
        set(&cell, false, Some(tripped));
        cell.steps(1);
        set(&cell, false, None);
        cell.steps(20);
        for (name, at) in SAFETY_FUNCTIONS {
            let expected = if at == tripped { (4, 0x100 + i64::from(at)) } else { (1, 0) };
            let kept = (read(&cell, format!("{name}.at_stop")), read(&cell, format!("{name}.diag.at_stop")));
            assert_eq!(kept, expected, "{name}");
            assert_eq!(read(&cell, name.to_owned()), 1, "{name} now");
        }
    }
}

// -- rules 1 to 4 --

#[test]
fn of_two_valves_that_exclude_each_other_the_second_is_refused_until_the_first_is_off() {
    let mut cell = nothing_in_the_way();
    for (rule, one, other) in PAIRS {
        for (first, second) in [(one, other), (other, one)] {
            assert!(cell.set(first, true));
            let id = cell.rig.send(second, Value::Boolean(true));
            cell.step();
            assert!(cell.rig.refused_by(id, rule), "{rule}: {second} while {first} is on");
            assert!(cell.on_now(first) && !cell.on_now(second));
            // In one group too, in one period.
            let ids = cell.rig.send_group(&[(first, Value::Boolean(false)), (second, Value::Boolean(true))]);
            cell.steps(2);
            assert_eq!(cell.rig.outcome(ids[1]), Some(Outcome::Applied));
            assert!(cell.set(second, false));
        }
    }
}

// -- rule 5 --

const PROTECTION: &str = "SledFlipperProtection";
const BYPASS: &str = "SledFlipperProtection.bypass";

/// Where the flipper may be lowered, and where it may not.
const PLACES: [(f64, bool); 8] = [
    (5.0, true),
    (505.9, true),
    (506.0, false),
    (800.0, false),
    (1204.0, false),
    (1204.1, true),
    (1206.0, true),
    (100.0, true),
];

#[test]
fn the_flipper_is_lowered_only_where_it_does_not_land_on_the_edge_of_the_carriage() {
    let mut cell = nothing_in_the_way();
    for (place, may) in PLACES {
        cell.goes_to("Sled", place);
        let id = cell.rig.send("FlipperDown", Value::Boolean(true));
        cell.steps(2);
        assert_eq!(cell.on_now("FlipperDown"), may, "at {place}");
        assert_eq!(cell.rig.refused_by(id, PROTECTION), !may, "at {place}");
        assert!(cell.set("FlipperDown", false));
        assert!(cell.set("FlipperUp", true) && cell.set("FlipperUp", false), "raising is never refused");
    }
}

#[test]
fn the_flipper_is_not_lowered_while_the_sleds_position_is_not_known() {
    let mut cell = Cell::with_inputs_of_the_test();
    cell.flipper_switches(true, false);
    cell.step();
    assert!(!cell.set("FlipperDown", true));
}

#[test]
fn the_sled_moves_only_while_the_flipper_is_confirmed_up() {
    let mut cell = nothing_in_the_way();
    let to = |position| AxisCommand::MoveTo { position, direction: None };
    let refused = |cell: &mut Cell, command| {
        let id = cell.rig.send("Sled", Value::AxisCommand(command));
        cell.steps(5);
        assert_eq!(cell.sled(|sled| sled.velocity_uu()), 0);
        cell.rig.refused_by(id, PROTECTION)
    };
    for (up, down) in [(false, false), (false, true), (true, true)] {
        cell.flipper_switches(up, down);
        cell.step();
        assert!(refused(&mut cell, to(200.0)) && refused(&mut cell, AxisCommand::Home), "{up} {down}");
        assert!(cell.axis("Sled", AxisCommand::Enable) && cell.axis("Sled", AxisCommand::Stop));
    }
    // Still on its end switch, with its valve on.
    cell.flipper_switches(true, false);
    assert!(cell.set("FlipperDown", true));
    assert!(refused(&mut cell, to(200.0)));
    assert!(cell.set("FlipperDown", false));
    // Both in one period, either way round.
    let (lower, go) = (("FlipperDown", Value::Boolean(true)), ("Sled", Value::AxisCommand(to(300.0))));
    for group in [[lower, go], [go, lower]] {
        let ids = cell.rig.send_group(&group);
        cell.step();
        assert!(cell.rig.refused_by(ids[1], PROTECTION));
        cell.axis("Sled", AxisCommand::Stop);
        cell.stands("Sled");
        assert!(cell.set("FlipperDown", false));
    }
}

#[test]
fn a_held_sled_goes_on_only_while_the_flipper_is_up() {
    let mut cell = nothing_in_the_way();
    assert!(cell.to("Sled", 1000.0));
    cell.steps(20);
    assert!(cell.axis("Sled", AxisCommand::Hold));
    cell.until("it stands", 100, |cell| cell.state("Sled") == AxisState::Idle);
    assert!(cell.on_now("Sled.held"));
    cell.flipper_switches(false, false);
    cell.step();
    assert!(!cell.axis("Sled", AxisCommand::Resume));
    cell.flipper_switches(true, false);
    cell.step();
    assert!(cell.axis("Sled", AxisCommand::Resume));
    cell.stands("Sled");
    assert!((cell.amount("Sled.position") - 1000.0).abs() < 0.25);
}

#[test]
fn a_sled_that_moves_is_stopped_when_the_flipper_is_no_longer_confirmed_up() {
    for homing in [false, true] {
        let mut cell = nothing_in_the_way();
        assert!(if homing { cell.axis("Sled", AxisCommand::Home) } else { cell.to("Sled", 1200.0) });
        cell.steps(10);
        assert_ne!(cell.sled(|sled| sled.velocity_uu()), 0);
        cell.flipper_switches(false, false);
        // 1000 mm/s at 6000 mm/s² take 167 ms.
        cell.steps(25);
        assert_eq!(cell.sled(|sled| sled.velocity_uu()), 0);
    }
}

#[test]
fn a_person_switches_the_protection_off_and_nothing_but_a_person_on_again() {
    let mut cell = nothing_in_the_way();
    cell.goes_to("Sled", 800.0);
    assert!(!cell.on_now("Sled.flipper_protection_off"));
    assert!(cell.set(BYPASS, true));
    assert!(cell.on_now("Sled.flipper_protection_off"));
    assert!(cell.set("FlipperDown", true));
    cell.flipper_switches(false, true);
    cell.goes_to("Sled", 900.0);
    // Neither quiet programs, a failed ring nor a new homing switch it on.
    cell.goes_quiet();
    cell.steps(50);
    assert!(!cell.on_now("Supervision.alive") && cell.on_now(BYPASS));
    cell.beats_again();
    cell.rig.sim.set_failing(true);
    cell.steps(30);
    cell.rig.sim.set_failing(false);
    cell.steps(200);
    assert!(cell.rig.in_control() && cell.on_now(BYPASS) && cell.on_now("Sled.flipper_protection_off"));
    cell.homed("Sled");
    cell.goes_to("Sled", 800.0);
    assert!(cell.set("FlipperDown", true));
    // On again, it holds at once.
    assert!(cell.to("Sled", 900.0));
    assert!(cell.set(BYPASS, false));
    cell.steps(25);
    assert!(!cell.on_now("FlipperDown"));
    assert_eq!(cell.sled(|sled| sled.velocity_uu()), 0);
    assert!(!cell.to("Sled", 900.0));
}

/// What a program can send of what moves the sled or the flipper.
fn any_command() -> impl Strategy<Value = (&'static str, Value)> {
    let to = (5.0..1206.0f64).prop_map(|position| AxisCommand::MoveTo { position, direction: None });
    let near = prop::sample::select(vec![505.5, 506.5, 1203.5, 1204.5, 1206.0])
        .prop_map(|position| AxisCommand::MoveTo { position, direction: None });
    let other = prop::sample::select(vec![
        AxisCommand::Stop,
        AxisCommand::Hold,
        AxisCommand::Resume,
        AxisCommand::Home,
        AxisCommand::Enable,
        AxisCommand::Disable,
    ]);
    let valve = (prop::sample::select(vec!["FlipperUp", "FlipperDown"]), any::<bool>());
    prop_oneof![
        3 => prop_oneof![to, near, other].prop_map(|command| ("Sled", Value::AxisCommand(command))),
        3 => valve.prop_map(|(valve, on)| (valve, Value::Boolean(on))),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, failure_persistence: None, ..ProptestConfig::default() })]
    /// On a flipper that follows its valves. Groups and single commands, with pauses between them.
    #[test]
    fn whatever_programs_send_the_valves_exclude_each_other_and_the_sled_and_the_flipper_do_not_meet(
        history in prop::collection::vec((prop::collection::vec(any_command(), 1..4), 0..150usize), 1..30)
    ) {
        let mut cell = Cell::with_a_flipper();
        cell.homed("Sled");
        cell.goes_to("Sled", 1206.0);
        for (group, pause) in history {
            cell.rig.send_group(&group);
            for _ in 0..=pause {
                cell.step();
                let sent = cell.rig.sim.outputs(3)[0];
                prop_assert!(sent & 0b11000 != 0b11000, "both valves");
                let (at, speed) = cell.sled(|sled| (f64::from(sled.position_uu()) / PER_MM, sled.velocity_uu()));
                let referenced = cell.on_now("Sled.referenced");
                let lowers = sent & 0b10000 != 0;
                prop_assert!(!(lowers && referenced && (506.0..=1204.0).contains(&at)), "lowered at {at}");
                prop_assert!(!lowers || speed == 0, "lowered while the sled moves");
                prop_assert!(speed == 0 || cell.on_now("FlipperAtUp"), "the sled moves under a flipper that is not up");
            }
        }
    }
}

// -- rule 6 --

#[test]
fn when_no_program_was_heard_of_for_200_ms_the_machine_goes_quiet_and_refuses_until_one_is_back() {
    let mut cell = nothing_in_the_way();
    for light in ["Light1", "Light2"] {
        cell.homed(light);
        assert!(cell.to(light, 70_000.0));
    }
    assert!(cell.to("Sled", 500.0));
    let on = [
        "Red",
        "Yellow",
        "Green",
        "StartButtonLight",
        "ResetButtonLight",
        "VisionLightTopEnable",
        "VisionLightSideEnable",
        "BarcodeLaser",
    ];
    for output in on.into_iter().chain(SUCTION).chain(SAFETY_OUT).chain(["FlipperUp"]) {
        assert!(cell.set(output, true), "{output}");
    }
    assert!(cell.write("VisionLightTop", 50.0));
    cell.stands("Sled");
    assert!(cell.to("Sled", 1200.0));
    cell.steps(5);

    cell.goes_quiet();
    let last = *cell.rig.change_periods(common::BEAT).last().unwrap();
    cell.until("quiet", 100, |cell| !cell.on_now("Supervision.alive"));
    let quiet = cell.rig.state.as_ref().unwrap().period;
    assert_eq!(quiet - last, 20, "periods of 10 ms");
    cell.step();
    for output in ["FlipperUp", "FlipperDown", "FlipperRelease", "RobotRelease", "SledRelease", "BarcodeLaser"]
        .into_iter()
        .chain(SAFETY_OUT)
    {
        assert!(!cell.on_now(output), "{output}");
        assert!(!cell.set(output, true) && !cell.on_now(output), "{output}");
    }
    for output in SUCTION {
        assert!(cell.on_now(output));
        assert!(!cell.set(output, false) && cell.on_now(output), "{output}");
    }
    // 5 mm/s at 5 mm/s² take a second.
    cell.steps(110);
    assert_eq!(cell.sled(|sled| sled.velocity_uu()), 0);
    for axis in ["Sled", "Light1", "Light2"] {
        assert_eq!(cell.state(axis), AxisState::Idle);
        assert!(!cell.to(axis, 600.0), "{axis}");
    }
    assert!(cell.on_now("Red") && (cell.amount("VisionLightTop") - 50.0).abs() < 0.01);
    for lamp in &on[..7] {
        assert!(cell.on_now(lamp) && cell.set(lamp, false) && cell.set(lamp, true), "{lamp}");
    }
    assert!(cell.write("VisionLightTop", 60.0));

    cell.beats_again();
    cell.steps(6);
    assert!(!cell.on_now("FlipperUp") && cell.on_now("SledVacuum"), "nothing comes on by itself");
    assert!(cell.to("Sled", 600.0) && cell.set("FlipperUp", true) && cell.set("SledVacuum", false));
}

// -- the sled --

#[test]
fn the_sled_is_set_up_as_the_engineer_states() {
    let cell = Cell::with_inputs_of_the_test();
    let object = |index, sub| cell.sled(|sled| f64::from(sled.u32_object(index, sub)));
    // Torque limit at the stopper in 0.1 %, its time in ms, the two homing speeds, the window, the encoder output.
    assert_eq!((object(0x2409, 0), object(0x240A, 0)), (1000.0, 1000.0));
    assert!((object(0x6099, 1) / PER_MM - 12.398).abs() < 0.001 && (object(0x6099, 2) / PER_MM - 0.124).abs() < 0.001);
    assert!((object(0x6067, 0) / PER_MM - 0.248).abs() < 0.001);
    assert_eq!(object(0x2422, 0), 1024.0);
    // The drive's own number for the stop at the negative end, without an index pulse.
    assert_eq!(object(0x6098, 0) as u8 as i8, -3);
}

#[test]
fn the_sled_goes_in_millimeters_to_positions_off_its_stoppers_and_follows_no_speed_or_torque() {
    let mut cell = nothing_in_the_way();
    for (to, may) in [(5.0, true), (4.99, false), (1206.0, true), (1206.01, false), (0.0, false), (1207.0, false)] {
        assert_eq!(cell.to("Sled", to), may, "{to}");
        cell.stands("Sled");
        if may {
            let at = f64::from(cell.sled(|sled| sled.position_uu())) / PER_MM;
            assert!((at - to).abs() < 0.001, "{at}");
        }
    }
    for command in [
        AxisCommand::Speed { speed: 10.0 },
        AxisCommand::Torque { torque: 1.0 },
        AxisCommand::MoveBy { distance: -10.0 },
    ] {
        assert_eq!(cell.told("Sled", Value::AxisCommand(command)), Outcome::Rejected(Reason::NoSuchCommand));
    }
    assert!(!cell.write("Sled.move_speed", 1000.1) && !cell.write("Sled.move_acceleration", 6000.1));
    assert!(cell.to("Sled", 5.0));
    let (mut fastest, mut steepest, mut before) = (0.0f64, 0.0f64, 0.0f64);
    while cell.state("Sled") == AxisState::Moving {
        cell.step();
        let speed = f64::from(cell.sled(|sled| sled.velocity_uu())).abs() / PER_MM;
        (fastest, steepest, before) = (fastest.max(speed), steepest.max((speed - before) / 0.01), speed);
    }
    assert!((fastest - 1000.0).abs() < 1.0 && (steepest - 6000.0).abs() < 10.0, "{fastest} {steepest}");
    // The simulated drive ends its braking with a jump, so what it was told.
    let braking = cell.sled(|sled| f64::from(sled.u32_object(0x6084, 0))) / PER_MM;
    assert!((braking - 6000.0).abs() < 1.0, "{braking}");
}

/// The speeds and where they begin, either way along the travel.
#[test]
fn a_move_of_the_sled_changes_its_speed_where_the_program_says() {
    let mut cell = nothing_in_the_way();
    for (end, changes) in [(1200.0, [(400.0, 100.0), (600.0, 500.0)]), (50.0, [(900.0, 200.0), (700.0, 800.0)])] {
        let number = |amount| Value::Float(Some(amount));
        let to = Value::AxisCommand(AxisCommand::MoveTo { position: end, direction: None });
        let ids = cell.rig.send_group(&[
            ("SledProfile.at_1", number(changes[0].0)),
            ("SledProfile.speed_1", number(changes[0].1)),
            ("SledProfile.at_2", number(changes[1].0)),
            ("SledProfile.speed_2", number(changes[1].1)),
            ("SledProfile.count", Value::Integer(2)),
            ("Sled", to),
        ]);
        let mut seen = Vec::new();
        cell.steps(2);
        assert_eq!(cell.rig.outcome(ids[5]), Some(Outcome::Applied));
        while cell.state("Sled") == AxisState::Moving {
            seen.push((cell.amount("Sled.position"), cell.amount("Sled.speed").abs()));
            cell.step();
        }
        // Half way between the two changes, and well behind the second.
        let at = |place: f64| seen.iter().min_by(|a, b| (a.0 - place).abs().total_cmp(&(b.0 - place).abs())).unwrap().1;
        assert!((at((changes[0].0 + changes[1].0) / 2.0) - changes[0].1).abs() < 1.0, "{seen:?}");
        assert!((at(changes[1].0 + (end - changes[1].0) / 2.0) - changes[1].1).abs() < 1.0, "{seen:?}");
        assert!((cell.amount("Sled.position") - end).abs() < 0.25);
        assert!(!cell.on_now("SledProfile.failed"));
        cell.steps(3);
        assert_eq!(cell.amount("Sled.move_speed"), 1000.0);
    }
}

#[test]
fn a_profile_of_the_sled_is_held_to_the_flipper_too() {
    let mut cell = nothing_in_the_way();
    let number = |amount| Value::Float(Some(amount));
    let to = Value::AxisCommand(AxisCommand::MoveTo { position: 1200.0, direction: None });
    let group = [
        ("SledProfile.at_1", number(300.0)),
        ("SledProfile.speed_1", number(400.0)),
        ("SledProfile.count", Value::Integer(1)),
        ("Sled", to),
    ];
    cell.rig.send_group(&group);
    cell.steps(10);
    cell.flipper_switches(false, false);
    cell.steps(100);
    assert_eq!(cell.sled(|sled| sled.velocity_uu()), 0);
    let ids = cell.rig.send_group(&group);
    cell.steps(5);
    assert!(cell.rig.refused_by(ids[3], PROTECTION));
    cell.flipper_switches(true, false);
    cell.step();
    cell.goes_to("Sled", 50.0);
}

// -- the lights, each by itself --

#[test]
fn each_light_homes_down_onto_its_own_switch_and_counts_up_from_it() {
    let mut cell = Cell::with_inputs_of_the_test();
    for (number, light) in [(1, "Light1"), (2, "Light2")] {
        let offset = 0x800 * (number as u16 - 1);
        let object = |cell: &Cell, index: u16, sub| {
            let bytes = cell.lights(|drive| drive.sdo_read(index + offset, sub)).unwrap();
            bytes.iter().rev().fold(0u32, |all, byte| all << 8 | u32::from(*byte))
        };
        // CiA 402's 17 and 18 are the limit switches without an index pulse, 18 the positive one. Speeds
        // are in 1/64 and accelerations in 16 increments; 8000 increments are a millimeter.
        assert_eq!(object(&cell, 0x6098, 0), 18);
        assert_eq!([1, 2].map(|sub| object(&cell, 0x6099, sub)), [5 * 8000 * 64, 800 * 64]);
        assert_eq!(object(&cell, 0x609A, 0), 50 * 8000 / 16);
        assert_eq!(object(&cell, 0x608F, 1), 8000);
        // The positive limit is function 3: input 1 is the lowest nibble. Normally open is 0.
        let switched = |index| cell.lights(|drive| drive.switched(number, index, 1));
        assert_eq!((switched(0x2169), switched(0x2170)), (3 << (4 * (number - 1)), 0));
        cell.homed(light);
        assert_eq!(cell.amount(&format!("{light}.position")), 0.0);
        cell.goes_to(light, 10_000.0);
        assert_eq!(f64::from(cell.lights(|drive| drive.position(number))), -10_000.0 * PER_UM);
        for (to, may) in [(-0.2, false), (78_000.0, true), (78_000.2, false)] {
            assert_eq!(cell.to(light, to), may, "{to}");
        }
        let mut fastest = 0.0f64;
        while cell.state(light) == AxisState::Moving {
            cell.step();
            fastest = fastest.max(cell.amount(&format!("{light}.speed")).abs());
        }
        assert!((fastest - 5000.0).abs() < 1.0, "{fastest}");
        for command in [AxisCommand::Speed { speed: 10.0 }, AxisCommand::Torque { torque: 1.0 }, AxisCommand::Hold] {
            assert_eq!(cell.told(light, Value::AxisCommand(command)), Outcome::Rejected(Reason::NoSuchCommand));
        }
    }
}

#[test]
fn a_light_is_not_switched_off_while_it_moves_and_keeps_its_reference_when_it_stood() {
    let mut cell = Cell::with_inputs_of_the_test();
    for light in ["Light1", "Light2"] {
        cell.homed(light);
        assert!(cell.to(light, 20_000.0));
        cell.steps(50);
        let refused = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
        assert_eq!(cell.told(light, Value::AxisCommand(AxisCommand::Disable)), refused);
        cell.stands(light);
        assert!(cell.axis(light, AxisCommand::Disable));
        cell.steps(20);
        assert_eq!(cell.state(light), AxisState::Disabled);
        assert!(cell.axis(light, AxisCommand::Enable));
        cell.until("on", 100, |cell| cell.state(light) == AxisState::Idle);
        cell.goes_to(light, 1_000.0);
    }
}

#[test]
fn the_ring_is_the_cells() {
    let cell = Cell::with_inputs_of_the_test();
    assert_eq!(cell.rig.port.description.devices.len(), 12);
    assert_eq!(cell.rig.port.description.devices[usize::from(SLED)].name.split(' ').next(), Some("iX7NH"));
    assert!(cell.rig.port.description.ring_mismatches.is_empty());
}

/// Every signal and axis is on the drawing, and the drawing names nothing the machine does not have.
#[test]
fn the_drawing_shows_every_signal_of_the_cell() {
    let (file, families) = (file(), plate_cell_server::families());
    let (config, lift) = plate_cell_server::machine(&file, &families).unwrap();
    let described = ethercat_realtime::described(config).unwrap();
    let described = ethercat_frontend::described(&described, &lift).unwrap();
    let drawing = concat!(env!("CARGO_MANIFEST_DIR"), "/machine.svg");
    let drawing = ethercat_debug_panel::Schematic::of_file(std::path::Path::new(drawing)).unwrap();
    for name in drawing.targets() {
        assert!(described.description().target(name).is_some(), "{name}");
    }
    let drawn: Vec<&str> = drawing.targets().iter().map(|name| name.as_ref()).collect();
    for name in file.signals.iter().map(|signal| signal.name.as_str()).chain(["LightLift", BYPASS]) {
        assert!(drawn.contains(&name), "{name} is not drawn");
    }
}
