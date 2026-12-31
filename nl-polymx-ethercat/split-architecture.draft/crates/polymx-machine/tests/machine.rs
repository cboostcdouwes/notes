//! The whole machine on a simulated ring: every device model behind the device interface, and the
//! machine file.

use ethercat_devices_axis::ecomodul::SimEcomodul;
use ethercat_devices_axis::ix7nh::SimIx7nh;
use ethercat_devices_beckhoff::{SimEk1960, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_iolink::smart_sensor::{Measured, SimProfileSensor};
use ethercat_frontend::ClientLimits;
use ethercat_machine_file::{Machine, Signal};
use ethercat_port::axis_condition::DRIVE_FAULT;
use ethercat_port::axis_part::{MOVE_ACCELERATION, MOVE_SPEED, POSITION, SAFE_TORQUE_OFF};
use ethercat_port::{
    AxisCommand, AxisRefusal, AxisState, Limits, Outcome, Quantity, Reading, Reason, TargetId, TargetKind, Value,
};
use ethercat_realtime::{AxisReading, Config, OUTPUTS_LET_GO_AFTER, RealtimeConfig, SimBus, SimDevice};
use ethercat_testkit::{CountingAllocator, Rig};
use polymx_machine::{
    LIGHT_LIFT, LIGHTS, MACHINE_FILE, PROTECTION_BYPASSED, SLED, SLED_PROFILE, add_function_blocks, at_stop, distance,
    distance_quality, families, light_lift,
};
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// The machine file's function blocks that these tests look at by name.
const SUPERVISION: &str = "Supervision";
const SLED_FLIPPER_PROTECTION: &str = "SledFlipperProtection";

/// The simulated ring of a machine file.
fn ring(machine: &str) -> Vec<Box<dyn SimDevice>> {
    families().simulated_ring(&Machine::parse(machine).unwrap()).unwrap()
}

/// The name of the safety controller's stop condition.
fn stop(rig: &Rig) -> String {
    let safety = position(rig, "SafetyActive");
    let targets = &rig.port.description.targets;
    let stop = targets.iter().find(|target| target.device == Some(safety) && target.name.ends_with(".stop"));
    stop.expect("the safety controller declares a stop condition").name.clone()
}

fn machine_file() -> String {
    std::fs::read_to_string(MACHINE_FILE).unwrap()
}

/// A signal as the machine file states it.
fn stated(name: &str) -> Signal {
    let machine = Machine::parse(&machine_file()).unwrap();
    machine.signals.into_iter().find(|signal| signal.name == name).unwrap_or_else(|| panic!("no signal {name}"))
}

/// The configuration of a machine file, with the function blocks the file names.
fn without_a_client(machine: &str) -> Config {
    let file = Machine::parse(machine).expect("the machine file loads");
    let mut config = file.config(&polymx_machine::families());
    add_function_blocks(&file, &mut config);
    config
}

/// The level a client toggles for the machine's fallback block, and the block's own level.
fn heartbeat() -> String {
    format!("{SUPERVISION}.heartbeat")
}

fn alive() -> String {
    format!("{SUPERVISION}.alive")
}

const CLIENT_THAT_IS_THERE: &str = "ClientThatIsThere";

/// The same, with a client that is there for as long as the test runs: the heartbeat toggles in
/// every period.
fn config(machine: &str) -> Config {
    let mut config = without_a_client(machine);
    let heartbeat = config.output(&heartbeat());
    config.on_cycle(CLIENT_THAT_IS_THERE, move |io| io.set(heartbeat, !io.read(heartbeat)));
    config
}

/// The machine, as its file describes it.
fn machine() -> Config {
    config(&machine_file())
}

const GREEN: &str = "Green";

/// The ring position of the device carrying `signal`.
fn position(rig: &Rig, signal: &str) -> u16 {
    let target = rig.port.description.target(signal).unwrap();
    rig.port.description.targets[usize::from(target)].device.unwrap()
}

/// Sets the input that confirms the flipper is up, on its simulated terminal. Nothing in the
/// simulated ring ties it to the flipper's valves.
fn set_flipper_up(rig: &Rig, up: bool) {
    let block = &blocks_of_type("collision_protection")[0].1;
    let confirms = block["confirms_clear"].as_str().unwrap();
    let channel = u8::try_from(stated(confirms).config["channel"].as_integer().unwrap()).unwrap();
    rig.sim.with_device::<SimTerminal, _>(position(rig, confirms), |terminal| terminal.set_input(channel, up));
}

/// Started, with the safety controller's run input on and the flipper confirmed up.
fn started(config: Config) -> Rig {
    let mut rig = Rig::new(config, ring(&machine_file()));
    let safety = position(&rig, "SafetyActive");
    rig.sim.with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true));
    set_flipper_up(&rig, true);
    rig.steps(3);
    rig
}

fn axis(rig: &Rig, name: &str) -> AxisReading {
    rig.axis(name)
}

fn command(rig: &mut Rig, name: &str, command: AxisCommand) -> Option<Outcome> {
    rig.command(name, Value::AxisCommand(command))
}

fn home_sled(rig: &mut Rig) {
    assert_eq!(command(rig, SLED, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the sled is powered", 50, |rig| axis(rig, SLED).state != AxisState::Disabled);
    assert_eq!(command(rig, SLED, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the sled is homed", 300, |rig| axis(rig, SLED).state == AxisState::Idle);
    // The sled's moves in these tests: 200 mm/s, 1000 mm/s².
    for (part, rate) in [(MOVE_SPEED, 200.0), (MOVE_ACCELERATION, 1000.0)] {
        let written = rig.command(&format!("{SLED}.{part}"), Value::Float(Some(rate)));
        assert_eq!(written, Some(Outcome::Applied), "{part}");
    }
}

/// A move of the sled to a position in millimetres.
fn sled_to(position_mm: i32) -> AxisCommand {
    AxisCommand::MoveTo { position: position_mm.into(), direction: None }
}

/// A height the lights are sent to, in micrometres above their homing reference.
const LIGHT_HEIGHT_UM: i32 = 10_000;

/// A move of a light to a height in micrometres above its homing reference.
fn light_to(height_um: i32) -> AxisCommand {
    AxisCommand::MoveTo { position: height_um.into(), direction: None }
}

/// A short way into the travel of an axis, in its unit, and the move there.
fn short_way(axis: &str) -> (i32, AxisCommand) {
    match axis {
        SLED => (10, sled_to(10)),
        _ => (LIGHT_HEIGHT_UM, light_to(LIGHT_HEIGHT_UM)),
    }
}

/// The working counter the 0.0.5 server learned on the machine's ring as that of a whole
/// exchange (its log of 2026-12-29: "process-data working counter 21 learned as the complete
/// value").
const WORKING_COUNTER_ON_THE_MACHINE: u16 = 21;

#[test]
fn the_rings_expected_working_counter_is_the_one_seen_on_the_machine() {
    let rig = started(machine());
    assert_eq!(rig.sim.expected_working_counter(), WORKING_COUNTER_ON_THE_MACHINE);
}

/// The sled's axis from stopper to stopper, in millimetres, measured on the machine.
const SLED_AXIS_MM: i32 = 1207;

#[test]
fn the_sled_is_not_moved_onto_the_stoppers_its_travel_ends_on_and_leaves_the_one_it_homes_on() {
    let stoppers = [0, SLED_AXIS_MM];
    let limits = stated(SLED).limits[&Quantity::Position];
    let [start, end] = [limits.min, limits.max].map(|end| end.unwrap() as i32);
    assert!(stoppers[0] < start && end < stoppers[1]);
    let mut rig = started(machine());
    home_sled(&mut rig);
    assert_eq!(axis(&rig, SLED).position, stoppers[0]);
    for stopper in stoppers {
        let onto_it = command(&mut rig, SLED, sled_to(stopper));
        assert_eq!(onto_it, Some(Outcome::Rejected(Reason::OutOfRange)), "{stopper}");
    }
    for clear in [start, end] {
        assert_eq!(command(&mut rig, SLED, sled_to(clear)), Some(Outcome::Applied), "{clear}");
        rig.step_until("the sled is there", 4000, |rig| {
            axis(rig, SLED).state == AxisState::Idle && axis(rig, SLED).position == clear
        });
    }
}

#[test]
fn every_device_of_the_machine_starts_and_every_live_reading_is_carried_by_the_exchange() {
    let rig = started(machine());
    let description = &rig.port.description;
    assert!(description.ring_mismatches.is_empty());
    let period = rig.state.as_ref().unwrap().period;
    // No reading: a block's copy from the last stop before any stop, and whether the torque is
    // kept off on the lights' drive, which does not tell.
    let not_told = LIGHTS.map(|light| format!("{light}.{SAFE_TORQUE_OFF}"));
    for target in &description.targets {
        let no_reading = target.name.ends_with(&at_stop("")) || not_told.contains(&target.name);
        if target.device.is_none() || no_reading {
            continue;
        }
        assert_eq!(rig.reading(&target.name).fresh_at, Some(period), "{}", target.name);
    }
    for kind in [
        (TargetKind::Boolean, false),
        (TargetKind::Boolean, true),
        (TargetKind::Integer, false),
        (TargetKind::Integer, true),
        (TargetKind::Float, false),
        (TargetKind::Float, true),
        (TargetKind::Axis, true),
    ] {
        assert!(description.targets.iter().any(|target| (target.kind, target.writable) == kind), "{kind:?}");
    }
}

#[test]
fn a_light_is_not_switched_off_in_a_move() {
    let mut rig = started(machine());
    for light in LIGHTS {
        enable_and_home(&mut rig, light);
        assert_eq!(command(&mut rig, light, light_to(LIGHT_HEIGHT_UM)), Some(Outcome::Applied), "{light}");
        rig.step_until("the light moves", 50, |rig| axis(rig, light).state == AxisState::Moving);
        let refused = Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Busy)));
        assert_eq!(command(&mut rig, light, AxisCommand::Disable), refused, "{light}");
    }
}

// -- the machine at work, and after a device lost its supply --

/// What the sensor sends as its grade of the distance.
const QUALITY: u8 = 2;

#[test]
fn the_sled_the_lights_the_sensors_and_the_outputs_work_in_one_ring() {
    let mut rig = started(machine());
    home_sled(&mut rig);
    LIGHTS.iter().for_each(|light| enable_and_home(&mut rig, light));
    let axes = || [SLED].into_iter().chain(LIGHTS);
    for name in axes() {
        assert_eq!(command(&mut rig, name, short_way(name).1), Some(Outcome::Applied), "{name}");
    }
    let master = position(&rig, &distance(1));
    rig.sim.with_device::<SimEl6224, _>(master, |master| {
        let sensor = master.sensor::<SimProfileSensor>(1);
        sensor.channels[0].measured = Measured::Value(-4.321);
        sensor.own_numbers = vec![QUALITY.into()];
    });
    assert_eq!(rig.command(GREEN, Value::Boolean(true)), Some(Outcome::Applied));

    rig.step_until("every move ends", 2000, |rig| axes().all(|name| axis(rig, name).state == AxisState::Idle));
    for name in axes() {
        assert_eq!(axis(&rig, name).position, short_way(name).0, "{name}");
    }
    // From its reference the sled's drive counts upwards, and the lights' drive downwards.
    let of_the_sled = rig.sim.with_device::<SimIx7nh, _>(position(&rig, SLED), |drive| drive.position_uu());
    let of_the_lights = rig
        .sim
        .with_device::<SimEcomodul, _>(position(&rig, LIGHTS[0]), |drive| [1, 2].map(|axis| drive.position(axis)));
    assert!(of_the_sled > 0, "{of_the_sled}");
    assert!(of_the_lights.iter().all(|position| *position < 0), "{of_the_lights:?}");
    assert_eq!(rig.reading(&distance(1)).value, Value::Float(Some(-4321.0)));
    assert_eq!(rig.reading(&distance_quality(1)).value, Value::Integer(QUALITY.into()));
    assert_eq!(rig.reading(GREEN).value, Value::Boolean(true));
}

/// These devices are without their supply for longer than an output terminal keeps its outputs,
/// and the ring is set up again once they are back.
fn lose_their_supply(rig: &mut Rig, positions: &[u16]) {
    let set_ups = rig.sim.set_ups();
    let period = rig.port.description.period;
    positions.iter().for_each(|position| rig.sim.lose_supply(*position));
    rig.steps(2 * (OUTPUTS_LET_GO_AFTER.as_micros() / period.as_micros()) as usize);
    assert!(!rig.in_control());
    positions.iter().for_each(|position| rig.sim.return_supply(*position));
    rig.step_until("the machine is in control again", 1000, Rig::in_control);
    assert_eq!(rig.sim.set_ups(), set_ups + 1);
}

fn enable_and_home(rig: &mut Rig, name: &str) {
    assert_eq!(command(rig, name, AxisCommand::Enable), Some(Outcome::Applied), "{name}");
    rig.step_until("the axis is powered", 50, |rig| axis(rig, name).state != AxisState::Disabled);
    assert_eq!(command(rig, name, AxisCommand::Home), Some(Outcome::Applied), "{name}");
    rig.step_until("the axis is homed", 1000, |rig| axis(rig, name).state == AxisState::Idle);
}

/// The value of everything the devices report, in the description's order.
fn read_of_the_devices(rig: &Rig) -> Vec<(&str, Value)> {
    let readings = &rig.state.as_ref().unwrap().readings;
    let all = rig.port.description.targets.iter().zip(readings);
    all.filter(|(target, _)| target.device.is_some())
        .map(|(target, reading)| (target.name.as_str(), reading.value))
        .collect()
}

/// The machine's devices without function blocks, which do keep what they know through a
/// set-up.
fn drivers_alone() -> Config {
    Machine::parse(&machine_file()).unwrap().config(&families())
}

/// `used`, whose devices all lose their supply now, goes on as a machine that was just started.
/// PolyMX's ring has a device of every driver.
fn goes_on_as_after_a_start(mut used: Rig) {
    let everything: Vec<u16> = (0..ring(&machine_file()).len() as u16).collect();
    lose_their_supply(&mut used, &everything);
    let mut fresh = Rig::new(drivers_alone(), ring(&machine_file()));
    let safety = position(&fresh, "SafetyActive");
    fresh.sim.with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true));
    set_flipper_up(&fresh, true);
    fresh.step_until("the machine is in control", 5, Rig::in_control);

    let mut both = [used, fresh];
    both.iter().for_each(|rig| rig.sim.record());
    for period in 0..1000 {
        for (used, fresh) in read_of_the_devices(&both[0]).into_iter().zip(read_of_the_devices(&both[1])) {
            assert_eq!(used, fresh, "period {period}");
        }
        for rig in &mut both {
            for name in [SLED].into_iter().chain(LIGHTS) {
                match period {
                    50 => rig.send(name, Value::AxisCommand(AxisCommand::Enable)),
                    100 => rig.send(name, Value::AxisCommand(AxisCommand::Home)),
                    500 => rig.send(name, Value::AxisCommand(short_way(name).1)),
                    _ => continue,
                };
            }
            rig.step();
        }
    }
    let [used, fresh] = both.each_ref().map(|rig| rig.sim.recorded());
    assert!(used == fresh, "the devices got other outputs");
    assert_eq!(axis(&both[0], SLED).position, short_way(SLED).0);
}

/// Every output on that is allowed on, every axis homed and on its way.
fn drivers_at_work() -> Rig {
    let mut rig = started(drivers_alone());
    let targets = &rig.port.description.targets;
    let outputs = targets.iter().filter(|target| target.kind == TargetKind::Boolean && target.writable);
    let outputs: Vec<String> = outputs.map(|target| target.name.clone()).collect();
    for output in outputs {
        rig.command(&output, Value::Boolean(true));
    }
    assert_eq!(rig.reading(GREEN).value, Value::Boolean(true));
    for name in [SLED].into_iter().chain(LIGHTS) {
        enable_and_home(&mut rig, name);
    }
    for name in [SLED].into_iter().chain(LIGHTS) {
        assert_eq!(command(&mut rig, name, short_way(name).1), Some(Outcome::Applied));
    }
    rig
}

#[test]
fn every_driver_begins_anew_after_a_set_up_in_the_middle_of_its_work() {
    goes_on_as_after_a_start(drivers_at_work());
}

#[test]
fn every_driver_begins_anew_after_a_set_up_of_drives_that_had_a_fault() {
    let mut used = drivers_at_work();
    used.sim.with_device::<SimIx7nh, _>(position(&used, SLED), |drive| drive.inject_fault(0x210));
    let module = position(&used, LIGHTS[0]);
    used.sim.with_device::<SimEcomodul, _>(module, |module| module.inject_fault(1, 0x7500));
    used.steps(5);
    for name in [SLED, LIGHTS[0]] {
        assert_eq!(axis(&used, name).state, AxisState::Error, "{name}");
    }
    goes_on_as_after_a_start(used);
}

// -- invariant, not a behaviour: a period of the whole ring doesn't allocate --

#[test]
fn periods_of_the_whole_ring_at_work_dont_allocate() {
    let mut rig = started(machine());
    let safety = position(&rig, "SafetyActive");
    let mut allocations = 0;
    let started_at = std::time::Instant::now();
    let periods = 900;
    for period in 0..periods {
        match period {
            0 => {
                rig.send(SLED, Value::AxisCommand(AxisCommand::Home));
                for light in LIGHTS {
                    rig.send(light, Value::AxisCommand(AxisCommand::Enable));
                }
            }
            60 => {
                for light in LIGHTS {
                    rig.send(light, Value::AxisCommand(AxisCommand::Home));
                }
            }
            300 => {
                rig.send(SLED, Value::AxisCommand(sled_to(400)));
                for light in LIGHTS {
                    rig.send(light, Value::AxisCommand(light_to(LIGHT_HEIGHT_UM / 2)));
                }
            }
            500 => rig.sim.with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, false)),
            600 => rig.sim.with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true)),
            // The server is late: control of the machine is lost.
            320 | 700 => rig.stall(OUTPUTS_LET_GO_AFTER),
            _ => {}
        }
        rig.send(GREEN, Value::Boolean(period % 2 == 0));
        rig.send("FlipperUp", Value::Boolean(period % 3 == 0));
        rig.sim.set_failing(period % 211 == 210);
        allocations += rig.step_counting_allocations();
    }
    eprintln!("mean period of the whole ring, simulated bus included: {:?}", started_at.elapsed() / periods);
    assert_eq!(allocations, 0);
    assert_eq!(rig.edges(&stop(&rig)), (1, 1));
    let applied = rig.outcomes.values().filter(|(outcome, _)| *outcome == Outcome::Applied).count();
    assert!(applied > 800, "{applied}");
}

// -- the function blocks of the file --

/// The file's blocks of one type, each with its name.
fn blocks_of_type(block_type: &str) -> Vec<(String, toml::Table)> {
    let file: toml::Table = machine_file().parse().unwrap();
    let blocks = file["function"].as_table().unwrap().iter();
    let of_type = blocks.filter(|(_, block)| block["type"].as_str() == Some(block_type));
    of_type.map(|(name, block)| (name.clone(), block.as_table().unwrap().clone())).collect()
}

/// What must never be on together: both solenoids of the flipper's cylinder, and the suction and
/// the release of one vacuum circuit. The sled's two valves sit on two terminals.
const NEVER_ON_TOGETHER: [[&str; 2]; 4] = [
    ["FlipperUp", "FlipperDown"],
    ["FlipperVacuum", "FlipperRelease"],
    ["RobotVacuum", "RobotRelease"],
    ["SledVacuum", "SledRelease"],
];

#[test]
fn of_two_outputs_that_must_never_be_on_together_the_second_is_refused_naming_the_files_block() {
    let interlocks = blocks_of_type("mutually_exclusive");
    for [one, other] in NEVER_ON_TOGETHER {
        for (first, second) in [(one, other), (other, one)] {
            let mut rig = started(machine());
            let bypass = format!("{SLED_FLIPPER_PROTECTION}.bypass");
            assert_eq!(rig.command(&bypass, Value::Boolean(true)), Some(Outcome::Applied));
            assert_eq!(rig.command(first, Value::Boolean(true)), Some(Outcome::Applied), "{first}");
            let refused = rig.command(second, Value::Boolean(true));
            let Some(Outcome::Rejected(Reason::Refused { function, .. })) = refused else {
                panic!("{second} with {first} on: {refused:?}");
            };
            assert!(interlocks.iter().any(|(name, _)| rig.function(name) == function), "{second}");
        }
    }
}

#[test]
fn the_sleds_move_profile_is_a_function_block_of_the_file_under_the_name_the_code_gives() {
    let profiles = blocks_of_type("move_profile");
    let names: Vec<&str> = profiles.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, [SLED_PROFILE]);
    assert_eq!(profiles[0].1["axis"].as_str(), Some(SLED));
}

// -- the sled and the flipper --

/// Where the sled is partly under the flipper, both ends included, as the file states it.
fn partly_under() -> [i32; 2] {
    let block = &blocks_of_type("collision_protection")[0].1;
    ["from", "to"].map(|end| block["partly_under"][end].as_integer().unwrap() as i32)
}

const LOWERS: &str = "FlipperDown";
const CONFIRMS_CLEAR: &str = "FlipperAtUp";

fn bypass() -> String {
    format!("{SLED_FLIPPER_PROTECTION}.bypass")
}

/// The machine with a sled of which the file states whether its reference holds without power.
fn with_a_sled_that_keeps_its_reference(keeps: bool) -> Config {
    let mut file: toml::Table = machine_file().parse().unwrap();
    file["signal"][SLED].as_table_mut().unwrap().insert("keeps_reference".into(), keeps.into());
    config(&file.to_string())
}

/// What a refusal by the protection says; `None` where the command was applied.
fn refused_with(rig: &Rig, outcome: Option<Outcome>) -> Option<&'static str> {
    match outcome {
        Some(Outcome::Applied) => None,
        Some(Outcome::Rejected(Reason::Refused { function, why }))
            if function == rig.function(SLED_FLIPPER_PROTECTION) =>
        {
            Some(why)
        }
        other => panic!("neither applied nor refused by the protection: {other:?}"),
    }
}

/// What the sled does when the flipper is told to go down.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SledWhen {
    NotHomed,
    StandsAt(i32),
    /// Sent off and not moving yet.
    SentOff,
    Moves,
    SwitchedOffAt(i32, KeepsReference),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum KeepsReference {
    Yes,
    No,
}

fn stand_at(rig: &mut Rig, position: i32) {
    assert_eq!(command(rig, SLED, sled_to(position)), Some(Outcome::Applied));
    rig.step_until("the sled stands there", 2000, |rig| {
        axis(rig, SLED).state == AxisState::Idle && axis(rig, SLED).position == position
    });
}

fn with_the_sled(when: SledWhen) -> Rig {
    let keeps = matches!(when, SledWhen::SwitchedOffAt(_, KeepsReference::Yes));
    let mut rig = started(with_a_sled_that_keeps_its_reference(keeps));
    if when == SledWhen::NotHomed {
        return rig;
    }
    home_sled(&mut rig);
    match when {
        SledWhen::NotHomed => {}
        SledWhen::StandsAt(position) => stand_at(&mut rig, position),
        SledWhen::SentOff | SledWhen::Moves => {
            // It ends before the sled is under the flipper.
            assert_eq!(command(&mut rig, SLED, sled_to(partly_under()[0] - 1)), Some(Outcome::Applied));
            rig.step_until("the sled is on its way", 200, |rig| axis(rig, SLED).state == AxisState::Moving);
            assert_eq!(axis(&rig, SLED).speed, 0);
            if when == SledWhen::Moves {
                rig.step_until("the sled picks up speed", 200, |rig| axis(rig, SLED).speed >= 50);
            }
        }
        SledWhen::SwitchedOffAt(position, _) => {
            stand_at(&mut rig, position);
            assert_eq!(command(&mut rig, SLED, AxisCommand::Disable), Some(Outcome::Applied));
            rig.step_until("the sled is off", 20, |rig| axis(rig, SLED).state == AxisState::Disabled);
        }
    }
    rig
}

#[test]
fn the_flipper_is_lowered_only_where_the_sled_is_known_to_stand_clear_of_it_or_the_protection_is_bypassed() {
    let [from, to] = partly_under();
    for (when, lowers) in [
        (SledWhen::NotHomed, false),
        (SledWhen::StandsAt(from - 1), true),
        (SledWhen::StandsAt(from), false),
        (SledWhen::StandsAt(to), false),
        (SledWhen::StandsAt(to + 1), true),
        (SledWhen::SentOff, false),
        (SledWhen::Moves, false),
        (SledWhen::SwitchedOffAt(from - 1, KeepsReference::Yes), true),
        (SledWhen::SwitchedOffAt(from, KeepsReference::Yes), false),
        (SledWhen::SwitchedOffAt(from - 1, KeepsReference::No), false),
    ] {
        let mut rig = with_the_sled(when);
        let lowered = rig.command(LOWERS, Value::Boolean(true));
        let refused = refused_with(&rig, lowered);
        assert_eq!(refused.is_none(), lowers, "{when:?}: {refused:?}");
        assert_eq!(rig.reading(LOWERS).value, Value::Boolean(lowers), "{when:?}");
        if let Some(why) = refused {
            assert!(why.contains(&bypass()), "{when:?}: {why}");
            assert_eq!(rig.command(&bypass(), Value::Boolean(true)), Some(Outcome::Applied));
            assert_eq!(rig.command(LOWERS, Value::Boolean(true)), Some(Outcome::Applied), "{when:?}");
        }
    }
}

#[test]
fn the_sled_is_sent_off_only_while_the_flipper_is_confirmed_up_and_not_told_to_go_down_or_the_protection_is_bypassed() {
    for (confirmed_up, told_down, names) in [
        (true, false, None),
        (false, false, Some(CONFIRMS_CLEAR)),
        (true, true, Some(LOWERS)),
        (false, true, Some(LOWERS)),
    ] {
        for moving in [sled_to(partly_under()[0] - 1), AxisCommand::Home] {
            let mut rig = started(machine());
            home_sled(&mut rig);
            assert_eq!(rig.command(LOWERS, Value::Boolean(told_down)), Some(Outcome::Applied));
            set_flipper_up(&rig, confirmed_up);
            rig.steps(2);
            let sent = command(&mut rig, SLED, moving);
            let refused = refused_with(&rig, sent);
            assert_eq!(refused.is_some(), names.is_some(), "{confirmed_up} {told_down} {moving:?}: {refused:?}");
            if let (Some(why), Some(name)) = (refused, names) {
                assert!(why.contains(name) && why.contains(&bypass()), "{why}");
                assert_eq!(rig.command(&bypass(), Value::Boolean(true)), Some(Outcome::Applied));
                assert_eq!(command(&mut rig, SLED, moving), Some(Outcome::Applied), "{moving:?}");
            }
        }
    }
    let mut rig = with_the_sled(SledWhen::StandsAt(partly_under()[0] - 1));
    set_flipper_up(&rig, false);
    rig.steps(2);
    assert_eq!(command(&mut rig, SLED, AxisCommand::Disable), Some(Outcome::Applied));
}

#[test]
fn a_moving_sled_is_stopped_once_the_flipper_is_not_confirmed_up_or_is_told_to_go_down() {
    let far = partly_under()[0] - 1;
    let loses_its_switch: fn(&mut Rig) = |rig| set_flipper_up(rig, false);
    let is_told_to_go_down: fn(&mut Rig) = |rig| {
        for (signal, level) in [(bypass(), true), (LOWERS.to_owned(), true), (bypass(), false)] {
            assert_eq!(rig.command(&signal, Value::Boolean(level)), Some(Outcome::Applied), "{signal}");
        }
    };
    for flipper in [loses_its_switch, is_told_to_go_down] {
        let mut rig = with_the_sled(SledWhen::Moves);
        flipper(&mut rig);
        rig.step_until("the sled stands", 200, |rig| axis(rig, SLED).state == AxisState::Idle);
        assert!(axis(&rig, SLED).position < far, "{}", axis(&rig, SLED).position);
        assert_eq!(axis(&rig, SLED).target, None);
    }
}

#[test]
fn a_bypassed_protection_shows_as_a_condition_of_the_sled() {
    let mut rig = started(machine());
    let condition = format!("{SLED}.{PROTECTION_BYPASSED}");
    let described = |name: &str| {
        let description = &rig.port.description;
        let target = &description.targets[usize::from(description.target(name).unwrap())];
        (target.kind, target.origin, target.device, target.part_of)
    };
    // As a condition the sled's own driver declares.
    assert_eq!(described(&condition), described(&format!("{SLED}.{DRIVE_FAULT}")));
    for level in [false, true, false] {
        assert_eq!(rig.command(&bypass(), Value::Boolean(level)), Some(Outcome::Applied));
        assert_eq!(rig.reading(&condition).value, Value::Boolean(level));
    }
}

/// What stops the start of the machine with its file changed so.
fn problems_with(change: impl FnOnce(&mut toml::Table)) -> String {
    let mut file: toml::Table = machine_file().parse().unwrap();
    change(&mut file);
    let problems = ethercat_realtime::check(without_a_client(&file.to_string())).err();
    problems.map(|error| error.to_string()).unwrap_or_default()
}

#[test]
fn a_protection_that_would_not_protect_stops_the_start() {
    assert_eq!(problems_with(|_| ()), "");
    let changed = |key: &'static str, value: &'static str| {
        problems_with(move |file| {
            let value: toml::Table = format!("value = {value}").parse().unwrap();
            file["function"][SLED_FLIPPER_PROTECTION][key] = value["value"].clone();
        })
    };
    let without_a_stretch = problems_with(|file| {
        file["function"][SLED_FLIPPER_PROTECTION].as_table_mut().unwrap().remove("partly_under");
    });
    // The profile's moves would then have the last word over the protection's stop.
    let before_the_profile = problems_with(|file| {
        let blocks = file["function"].as_table_mut().unwrap();
        let profile = blocks.remove(SLED_PROFILE).unwrap();
        blocks.insert(SLED_PROFILE.into(), profile);
    });
    for (told, named) in [
        (changed("partly_under", "{ from = 2, to = 1 }"), SLED_FLIPPER_PROTECTION),
        (changed("confirms_clear", "\"FlipperAtUpp\""), "FlipperAtUpp"),
        (without_a_stretch, "partly_under"),
        (before_the_profile, SLED_PROFILE),
    ] {
        assert!(told.contains(named), "{named}: {told:?}");
    }
}

// -- clients that go quiet --

/// The periods the heartbeat may keep one level.
fn quiet_periods() -> usize {
    let (_, block) = blocks_of_type("fallback").remove(0);
    let quiet = Duration::from_millis(block["quiet_ms"].as_integer().unwrap() as u64);
    quiet.as_nanos().div_ceil(Machine::parse(&machine_file()).unwrap().period.as_nanos()) as usize
}

/// What only shows or lights something: one that a quiet client left on harms nothing.
const LAMPS: [&str; 7] =
    ["Red", "Yellow", "Green", "StartButtonLight", "ResetButtonLight", "VisionLightTopEnable", "VisionLightSideEnable"];
/// What holds a plate, which falls when it is switched off.
const HOLD_A_PLATE: [&str; 3] = ["FlipperVacuum", "SledVacuum", "RobotVacuum"];

/// The levels a client writes that are wired to a device.
fn outputs() -> Vec<String> {
    let rig = started(drivers_alone());
    let targets = rig.port.description.targets.iter();
    let outputs = targets.filter(|target| target.kind == TargetKind::Boolean && target.writable);
    outputs.map(|target| target.name.clone()).collect()
}

fn refused_by_supervision(rig: &Rig, outcome: Option<Outcome>) -> bool {
    let block = rig.function(SUPERVISION);
    matches!(outcome, Some(Outcome::Rejected(Reason::Refused { function, .. })) if function == block)
}

#[test]
fn every_output_keeps_its_level_while_the_heartbeat_toggles_and_then_all_but_the_lamps_are_refused_and_off_unless_they_hold_a_plate()
 {
    for output in outputs() {
        let mut rig = started(without_a_client(&machine_file()));
        let bypass = format!("{SLED_FLIPPER_PROTECTION}.bypass");
        assert_eq!(rig.command(&bypass, Value::Boolean(true)), Some(Outcome::Applied));
        assert_eq!(rig.command(&output, Value::Boolean(true)), Some(Outcome::Applied), "{output}");
        for _ in 0..3 * quiet_periods() {
            beat(&mut rig);
            rig.step();
        }
        assert_eq!(rig.reading(&output).value, Value::Boolean(true), "{output}");

        rig.steps(quiet_periods());
        assert_eq!(rig.reading(&alive()).value, Value::Boolean(false));

        let (lamp, holds) = (LAMPS.contains(&output.as_str()), HOLD_A_PLATE.contains(&output.as_str()));
        assert_eq!(rig.reading(&output).value, Value::Boolean(lamp || holds), "{output}");
        let commanded = rig.command(&output, Value::Boolean(true));
        assert_eq!(refused_by_supervision(&rig, commanded), !lamp, "{output}: {commanded:?}");
    }
}

#[test]
fn once_the_clients_are_quiet_a_command_to_any_axis_is_refused() {
    let mut rig = started(without_a_client(&machine_file()));
    rig.steps(quiet_periods());
    for name in [SLED].into_iter().chain(LIGHTS) {
        let enabled = command(&mut rig, name, AxisCommand::Enable);
        assert!(refused_by_supervision(&rig, enabled), "{name}: {enabled:?}");
    }
}

/// A client's sign of life: the heartbeat at the other level.
fn beat(rig: &mut Rig) {
    let level = rig.reading(&heartbeat()).value == Value::Boolean(false);
    rig.send(&heartbeat(), Value::Boolean(level));
}

/// A light bar's brightness in percent at 0 V and at 10 V, the ends of its terminal's range, as the
/// machine's owner states it.
const BRIGHTNESS_AT_0_V: f64 = 100.0;
const BRIGHTNESS_AT_10_V: f64 = 35.0;

/// The brightness of a light bar at a share of its terminal's range.
fn brightness_at(share: f64) -> f64 {
    BRIGHTNESS_AT_0_V + share * (BRIGHTNESS_AT_10_V - BRIGHTNESS_AT_0_V)
}

#[test]
fn a_light_bar_is_commanded_as_a_brightness_which_falls_with_its_voltage() {
    let mut rig = started(machine());
    let file = Machine::parse(&machine_file()).unwrap();
    for name in ["VisionLightTop", "VisionLightSide"] {
        let light = stated(name);
        let channel = usize::try_from(light.config["channel"].as_integer().unwrap()).unwrap();
        let model = &file.device(light.device).unwrap().model;
        let (_, highest) = Terminals::count_range(model).expect("an analog output terminal");
        let counts = |rig: &Rig| {
            let image = rig.sim.outputs(light.device);
            i16::from_le_bytes([image[2 * channel], image[2 * channel + 1]])
        };
        let described = &rig.port.description.targets[usize::from(rig.port.description.target(name).unwrap())];
        assert_eq!((described.kind, described.writable), (TargetKind::Float, true), "{name}");
        assert_eq!(
            described.limits_of(Quantity::Value),
            Some(Limits::between(BRIGHTNESS_AT_10_V, BRIGHTNESS_AT_0_V)),
            "{name}"
        );
        assert!(described.unit.is_some(), "{name}");

        // A quarter of the voltage, and its two ends.
        for (brightness, share) in [(BRIGHTNESS_AT_10_V, 1.0), (brightness_at(0.25), 0.25), (BRIGHTNESS_AT_0_V, 0.0)] {
            assert_eq!(rig.command(name, Value::Float(Some(brightness))), Some(Outcome::Applied), "{name}");
            rig.steps(2);
            assert_eq!(f64::from(counts(&rig)), (share * f64::from(highest)).round(), "{name}");
            // It reads back within half a count of what was set.
            let read_back = rig.reading(name).value.float().expect("it reads as a float");
            let half_a_count = (BRIGHTNESS_AT_0_V - BRIGHTNESS_AT_10_V) / f64::from(highest) / 2.0;
            assert!((read_back - brightness).abs() <= half_a_count, "{name} reads back {read_back}");
        }
        for beyond in [BRIGHTNESS_AT_0_V + 0.4, BRIGHTNESS_AT_10_V - 0.4] {
            let refused = rig.command(name, Value::Float(Some(beyond)));
            assert_eq!(refused, Some(Outcome::Rejected(Reason::OutOfRange)), "{name}: {beyond}");
        }
        assert_eq!(rig.command(name, Value::Boolean(true)), Some(Outcome::Rejected(Reason::WrongValueKind)), "{name}");
    }
}

/// How much higher the second light goes than the first, as the file states it.
fn second_light_higher_by() -> f64 {
    polymx_machine::second_light_higher_by(&Machine::parse(&machine_file()).unwrap()).unwrap()
}

/// Its height, its settings and the units come from the lights' own targets.
#[test]
fn the_light_lift_is_the_two_lights_of_the_file_with_the_second_as_much_higher_as_the_file_states() {
    let mut config = machine();
    let lift = light_lift(&mut config, second_light_higher_by());
    let machine = ethercat_realtime::described(config).unwrap();
    let id = |name: &str| machine.target(name).unwrap();
    // Every target of the machine reads its own number.
    let readings: Vec<Reading> = (0..machine.targets.len())
        .map(|number| Reading { value: Value::Float(Some(number as f64)), fresh_at: Some(1) })
        .collect();
    let of = |name: &str| lift.iter().find(|target| target.info(&machine).name == name).unwrap();

    let of_first = &machine.targets[usize::from(id(LIGHTS[0]))];
    let described = of(LIGHT_LIFT).info(&machine);
    assert_eq!((described.kind, &described.unit), (TargetKind::Axis, &of_first.unit));
    assert_eq!(of(LIGHT_LIFT).made_of(), LIGHTS.map(id));
    assert!(of(LIGHT_LIFT).display_group().is_some());
    let to = |position| Value::AxisCommand(AxisCommand::MoveTo { position, direction: None });
    let height = f64::from(LIGHT_HEIGHT_UM);
    let sent = of(LIGHT_LIFT).commands(to(height), &readings, &machine);
    assert_eq!(sent, Ok(vec![(id(LIGHTS[0]), to(height)), (id(LIGHTS[1]), to(height + second_light_higher_by()))]));

    for part in [POSITION, MOVE_SPEED, MOVE_ACCELERATION] {
        let of_lift = of(&format!("{LIGHT_LIFT}.{part}"));
        let of_lights = LIGHTS.map(|light| id(&format!("{light}.{part}")));
        assert_eq!(of_lift.reading(&readings), readings[usize::from(of_lights[0])], "{part}");
        let described = of_lift.info(&machine);
        assert_eq!(described.part_of, Some(machine.targets.len() as TargetId), "{part}");
        assert_eq!(described.unit, machine.targets[usize::from(of_lights[0])].unit, "{part}");
        assert!(described.unit.is_some(), "{part}");
        if part != POSITION {
            let highest = described.limits_of(Quantity::Value).unwrap().max;
            let written = Value::Float(highest);
            assert_eq!(of_lift.commands(written, &readings, &machine), Ok(of_lights.map(|of| (of, written)).to_vec()));
        }
    }
}

#[test]
fn the_machines_drawing_names_only_targets_the_machine_describes() {
    let mut config = machine();
    let lift = light_lift(&mut config, second_light_higher_by());
    let (bus, _) = SimBus::with_ring(ring(&machine_file()), config.period());
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    let clients = ethercat_frontend::start(port, lift, ClientLimits::default()).unwrap();

    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("polymx-schematic.svg");
    let drawing = ethercat_debug_panel::Schematic::of_file(&file).unwrap();
    assert!(!drawing.targets().is_empty());
    for name in drawing.targets() {
        assert!(clients.description().target(name).is_some(), "{name}");
    }
    cycle.stop();
    cycle.join();
}
