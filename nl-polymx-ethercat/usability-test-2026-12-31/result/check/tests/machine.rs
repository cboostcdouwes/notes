//! `machine.toml` on the framework's simulated devices, stepped cycle by cycle. The wiring that is
//! expected comes from the tables of MACHINE.md.

use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_devices_axis::ix7nh::{Ix7nhFactory, SimIx7nh};
use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, SimEk1960, SimTerminal, Terminals};
use ethercat_devices_iolink::ILR1040;
use ethercat_machine_file::{Families, FunctionBlockTypes, Machine};
use ethercat_port::{AxisCommand, AxisRefusal, AxisState, Outcome, Reason, Value};
use ethercat_testkit::Rig;

const DESCRIBED: &str = include_str!("../../../MACHINE.md");
const FILE: &str = include_str!("../../machine.toml");
const PER_MM: f64 = 40330.0;
const SLED: u16 = 11;
const LIGHTS: u16 = 10;
const SAFETY: u16 = 9;

/// A row of MACHINE.md's wiring table: ring position, channel, name, heading, what it is.
fn wiring() -> Vec<(u16, u8, String, String, String)> {
    let rows = DESCRIBED.lines().filter_map(|line| {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        let [_, place, point, name, heading, what, _] = cells[..] else { return None };
        let place: u16 = place.trim_end_matches(char::is_alphabetic).parse().ok()?;
        let point: u8 = point.parse().ok()?;
        Some((place - 1, point - 1, name.into(), heading.into(), what.into()))
    });
    rows.collect()
}

/// Two periods after the start, with the heartbeat toggling from then on in [`Cell::steps`].
struct Cell {
    rig: Rig,
    beat: bool,
    present: bool,
}

impl Cell {
    fn new() -> Cell {
        let families = Families::new()
            .family(Terminals)
            .family(Ek1960Factory)
            .family(El6224Factory::new().with_sensor(ILR1040))
            .family(EcomodulFactory)
            .family(Ix7nhFactory);
        let file = Machine::parse(FILE).unwrap();
        let mut config = file.config(&families);
        file.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
        let rig = Rig::new(config, families.simulated_ring(&file).unwrap());
        let mut cell = Cell { rig, beat: false, present: true };
        cell.steps(3);
        cell
    }

    fn step(&mut self) {
        if self.present {
            self.beat = !self.beat;
            self.rig.send("Supervision.heartbeat", Value::Boolean(self.beat));
        }
        self.rig.step();
    }

    fn steps(&mut self, count: usize) {
        (0..count).for_each(|_| self.step());
    }

    fn send(&mut self, name: &str, value: Value) -> Outcome {
        let id = self.rig.send(name, value);
        self.steps(2);
        self.rig.outcome(id).expect("an outcome within two periods")
    }

    fn applies(&mut self, name: &str, value: Value) {
        assert_eq!(self.send(name, value), Outcome::Applied, "{name} {value:?}");
    }

    fn set(&mut self, name: &str, level: bool) -> Outcome {
        self.send(name, Value::Boolean(level))
    }

    /// The function block that refuses it.
    fn refused_by(&mut self, name: &str, value: Value) -> String {
        match self.send(name, value) {
            Outcome::Rejected(Reason::Refused { function, .. }) => {
                self.rig.port.description.functions[usize::from(function)].name.clone()
            }
            other => panic!("{name} {value:?}: {other:?}"),
        }
    }

    fn input(&mut self, name: &str, wire: bool) {
        let (at, channel, ..) = wiring().into_iter().find(|row| row.2 == name).unwrap();
        self.rig.sim.with_device::<SimTerminal, _>(at, |terminal| terminal.set_input(channel, wire));
        self.step();
    }

    fn level(&self, name: &str) -> bool {
        self.rig.reading(name).value == Value::Boolean(true)
    }

    fn number(&self, name: &str) -> f64 {
        match self.rig.reading(name).value {
            Value::Float(Some(number)) => number,
            Value::Integer(number) => number as f64,
            other => panic!("{name} reads {other:?}"),
        }
    }

    fn state(&self, axis: &str) -> AxisState {
        self.rig.axis(axis).state
    }

    /// Steps until the axis neither moves nor homes.
    fn until_it_stands(&mut self, axis: &str) {
        for _ in 0..20_000 {
            if !matches!(self.state(axis), AxisState::Moving | AxisState::Homing) {
                return;
            }
            self.step();
        }
        panic!("{axis} never stands");
    }

    fn home(&mut self, axis: &str) {
        self.applies(axis, command(AxisCommand::Enable));
        self.steps(20);
        self.applies(axis, command(AxisCommand::Home));
        self.until_it_stands(axis);
        assert_eq!(self.state(axis), AxisState::Idle, "{axis}");
    }

    fn sled_homed() -> Cell {
        let mut cell = Cell::new();
        cell.input("FlipperAtUp", true);
        cell.home("Sled");
        cell
    }

    fn sled_at(&mut self, position: f64) {
        self.applies("Sled", to(position));
        self.until_it_stands("Sled");
        assert!((self.number("Sled.position") - position).abs() <= 0.248, "{}", self.number("Sled.position"));
    }
}

fn command(command: AxisCommand) -> Value {
    Value::AxisCommand(command)
}

fn to(position: f64) -> Value {
    command(AxisCommand::MoveTo { position, direction: None })
}

fn float(number: f64) -> Value {
    Value::Float(Some(number))
}

#[test]
fn every_wired_point_is_the_signal_of_its_row_and_no_other() {
    let rows = wiring();
    assert!(rows.len() > 30);
    for (at, channel, name, heading, what) in &rows {
        // The flipper may go down only from a sled that has its reference.
        let mut cell = if name == "FlipperDown" { Cell::sled_homed() } else { Cell::new() };
        let file = Machine::parse(FILE).unwrap();
        assert!(file.display_groups().contains(&(name.clone(), heading.clone())), "{name}");
        let levels = |cell: &Cell| rows.iter().map(|row| cell.rig.reading(&row.2).value).collect::<Vec<_>>();
        let before = levels(&cell);
        let place = rows.iter().position(|row| row.2 == *name).unwrap();
        match cell.rig.port.description.targets[usize::from(cell.rig.port.description.target(name).unwrap())].writable {
            true if what.contains("0-10 V") => {
                // 35 % is 10 V.
                cell.applies(name, float(35.0));
                let expected = [0, i16::MAX].map(i16::to_le_bytes);
                let bytes = if *channel == 0 { [expected[1], expected[0]] } else { expected };
                assert_eq!(cell.rig.sim.outputs(*at), bytes.concat(), "{name}");
            }
            true => {
                cell.applies(name, Value::Boolean(true));
                for output in 3..=5 {
                    let expected = if output == *at { 1 << channel } else { 0 };
                    assert_eq!(cell.rig.sim.outputs(output), [expected], "{name} at {output}");
                }
            }
            false => {
                cell.input(name, true);
                let after = levels(&cell);
                let changed: Vec<usize> = (0..rows.len()).filter(|row| before[*row] != after[*row]).collect();
                assert_eq!(changed, [place], "{name}");
                assert_eq!(cell.level(name), !what.contains("normally closed"), "{name}");
            }
        }
    }
}

#[test]
fn the_brightness_is_in_percent_on_a_straight_line() {
    let mut cell = Cell::new();
    assert_eq!(cell.number("VisionLightTop"), 100.0);
    cell.applies("VisionLightTop", float(67.5));
    let counts = cell.rig.sim.outputs(6);
    assert!((i32::from(i16::from_le_bytes([counts[0], counts[1]])) - 16384).abs() <= 1);
    for outside in [34.9, 100.1] {
        assert_eq!(cell.send("VisionLightTop", float(outside)), Outcome::Rejected(Reason::OutOfRange));
    }
}

#[test]
fn the_distance_sensors_are_in_operation() {
    let cell = Cell::new();
    for sensor in 0..3 {
        assert!(!cell.level(&format!("Distance{sensor}.out_of_operation")));
        assert!(matches!(cell.rig.reading(&format!("Distance{sensor}")).value, Value::Float(_)));
    }
}

/// The names in a list `0 First, 1 Second` of MACHINE.md, by their number.
fn bits(from: &str) -> Vec<(u8, String)> {
    let section = DESCRIBED.split_once(from).unwrap().1;
    let section = section.split("\n\n").find(|part| part.contains("0 Safety")).unwrap();
    let mut words = section.split_whitespace().peekable();
    let mut found = Vec::new();
    while let Some(word) = words.next() {
        if let (Ok(bit), Some(name)) = (word.parse(), words.peek())
            && name.starts_with("Safety")
        {
            found.push((bit, name.trim_end_matches([',', '.']).to_owned()));
        }
    }
    found
}

#[test]
fn every_safety_bit_is_the_signal_of_its_number() {
    let to_the_server = bits("Bits to the server");
    let from_the_server = bits("Bits from the server");
    assert_eq!((to_the_server.len(), from_the_server.len()), (33, 3));
    let mut cell = Cell::new();
    for (bit, name) in &to_the_server {
        cell.rig.sim.with_device::<SimEk1960, _>(SAFETY, |safety| safety.set_input(*bit, true));
        cell.step();
        let on: Vec<&String> = to_the_server.iter().map(|(_, name)| name).filter(|name| cell.level(name)).collect();
        assert_eq!(on, [name]);
        cell.rig.sim.with_device::<SimEk1960, _>(SAFETY, |safety| safety.set_input(*bit, false));
    }
    for (bit, name) in &from_the_server {
        cell.applies(name, Value::Boolean(true));
        for (other, _) in &from_the_server {
            let on = cell.rig.sim.with_device::<SimEk1960, _>(SAFETY, |safety| safety.output(*other));
            assert_eq!(on, other == bit, "{name}");
        }
        cell.applies(name, Value::Boolean(false));
    }
}

#[test]
fn the_function_that_was_tripped_when_safety_active_fell_can_be_read_afterwards() {
    let functions: Vec<(String, u8)> = DESCRIBED
        .lines()
        .filter(|line| line.starts_with("| FB_"))
        .map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            (cells[1].to_owned(), u8::from_str_radix(cells[2].split_once(':').unwrap().1, 16).unwrap())
        })
        .collect();
    assert_eq!(functions.len(), 7);
    for (tripped, subindex) in &functions {
        let mut cell = Cell::new();
        let logic = |cell: &mut Cell, active, state, diagnosis| {
            cell.rig.sim.with_device::<SimEk1960, _>(SAFETY, |safety| {
                functions.iter().for_each(|(_, subindex)| safety.set_block(*subindex, 1, 0));
                safety.set_block(*subindex, state, diagnosis);
                safety.set_input(0, active);
            });
            cell.step();
        };
        logic(&mut cell, true, 1, 0);
        logic(&mut cell, false, 4, 0x1234);
        // It keeps nothing by itself, and the cell runs again.
        logic(&mut cell, false, 1, 0);
        logic(&mut cell, true, 1, 0);
        for (name, _) in &functions {
            let expected = if name == tripped { (4.0, 0x1234 as f64) } else { (1.0, 0.0) };
            let kept = (cell.number(&format!("{name}.at_stop")), cell.number(&format!("{name}.diag.at_stop")));
            assert_eq!(kept, expected, "{name} with {tripped} tripped");
            assert_eq!(cell.number(name), 1.0);
        }
    }
}

#[test]
fn of_two_opposite_valves_the_second_is_refused_until_the_first_is_off() {
    let pairs = [
        ("Interlock1", "FlipperUp", "FlipperDown"),
        ("Interlock2", "FlipperVacuum", "FlipperRelease"),
        ("Interlock3", "RobotVacuum", "RobotRelease"),
        ("SledVacuumInterlock", "SledVacuum", "SledRelease"),
    ];
    for (rule, one, other) in pairs {
        // The flipper may go down only from a sled that has its reference.
        let mut cell = Cell::sled_homed();
        for (first, second) in [(one, other), (other, one)] {
            assert_eq!(cell.set(first, true), Outcome::Applied);
            assert_eq!(cell.refused_by(second, Value::Boolean(true)), rule);
            assert!(!cell.level(second));
            assert_eq!(cell.set(first, false), Outcome::Applied);
            assert_eq!(cell.set(second, true), Outcome::Applied);
            assert_eq!(cell.set(second, false), Outcome::Applied);
        }
    }
}

#[test]
fn the_sled_drive_is_set_up_as_described() {
    let cell = Cell::new();
    let object = |index, sub| cell.rig.sim.with_device::<SimIx7nh, _>(SLED, |sled| sled.u32_object(index, sub));
    let counts = |mm: f64| (mm * PER_MM).round() as u32;
    // Homing onto the negative stop without the index pulse, manual 5.6.1.
    assert_eq!(object(0x6098, 0) as u8 as i8, -3);
    assert_eq!((object(0x6099, 1), object(0x6099, 2)), (counts(12.398), counts(0.124)));
    assert_eq!((object(0x2409, 0), object(0x240A, 0)), (1000, 1000));
    assert_eq!((object(0x607D, 1), object(0x607D, 2)), (counts(5.0), counts(1206.0)));
    assert_eq!(object(0x6067, 0), counts(0.248));
    assert_eq!(object(0x2422, 0), 1024);
}

#[test]
fn the_sled_goes_to_positions_within_its_travel_and_pauses_and_follows_nothing() {
    let mut cell = Cell::new();
    cell.input("FlipperAtUp", true);
    cell.applies("Sled", command(AxisCommand::Enable));
    cell.steps(20);
    assert_eq!(cell.send("Sled", to(100.0)), Outcome::Rejected(Reason::Axis(AxisRefusal::NotHomed)));
    cell.home("Sled");
    assert_eq!(cell.number("Sled.position").round(), 0.0);
    cell.sled_at(5.0);
    cell.sled_at(1206.0);
    let at = cell.rig.sim.with_device::<SimIx7nh, _>(SLED, |sled| sled.position_uu());
    assert_eq!(f64::from(at), 1206.0 * PER_MM);
    for outside in [0.0, 4.9, 1206.1, 1207.0] {
        assert_eq!(cell.send("Sled", to(outside)), Outcome::Rejected(Reason::OutOfRange), "{outside}");
    }
    for follow in [AxisCommand::Speed { speed: 10.0 }, AxisCommand::Torque { torque: 5.0 }] {
        assert_eq!(cell.send("Sled", command(follow)), Outcome::Rejected(Reason::NoSuchCommand));
    }
    assert_eq!(cell.send("Sled.move_speed", float(1000.1)), Outcome::Rejected(Reason::OutOfRange));
    assert_eq!(cell.send("Sled.move_acceleration", float(6000.1)), Outcome::Rejected(Reason::OutOfRange));

    cell.applies("Sled", to(100.0));
    cell.steps(30);
    cell.applies("Sled", command(AxisCommand::Hold));
    cell.steps(100);
    let paused = cell.number("Sled.position");
    assert!(cell.level("Sled.held") && paused > 100.3 && paused < 1206.0, "{paused}");
    cell.applies("Sled", command(AxisCommand::Resume));
    cell.until_it_stands("Sled");
    assert_eq!(cell.number("Sled.position").round(), 100.0);
}

#[test]
fn a_move_with_speed_changes_goes_at_each_speed_from_its_position_on() {
    let mut cell = Cell::sled_homed();
    cell.sled_at(5.0);
    let group = [
        ("Sled.move_speed", float(200.0)),
        ("SledProfile.at_1", float(300.0)),
        ("SledProfile.speed_1", float(50.0)),
        ("SledProfile.at_2", float(400.0)),
        ("SledProfile.speed_2", float(400.0)),
        ("SledProfile.count", Value::Integer(2)),
        ("Sled", to(1000.0)),
    ];
    let sent = group.map(|(name, value)| cell.rig.send(name, value));
    cell.steps(2);
    assert!(sent.iter().all(|id| cell.rig.outcome(*id) == Some(Outcome::Applied)));
    let mut seen = 0;
    while cell.state("Sled") == AxisState::Moving {
        let (at, speed) = (cell.number("Sled.position"), cell.number("Sled.speed").round());
        for (from, until, expected) in [(50.0, 290.0, 200.0), (320.0, 395.0, 50.0), (450.0, 900.0, 400.0)] {
            if (from..until).contains(&at) {
                assert_eq!(speed, expected, "at {at}");
                seen += 1;
            }
        }
        cell.step();
    }
    assert!(seen > 100);
    assert!(!cell.level("SledProfile.failed"));
    assert_eq!(cell.number("Sled.position").round(), 1000.0);
    assert_eq!(cell.number("Sled.move_speed"), 200.0);
}

#[test]
fn the_flipper_is_lowered_only_where_the_sled_is_not_under_its_edge() {
    let rule = "SledFlipperProtection";
    let mut cell = Cell::new();
    cell.input("FlipperAtUp", true);
    // Nobody knows where the sled is.
    assert_eq!(cell.refused_by("FlipperDown", Value::Boolean(true)), rule);
    cell.home("Sled");
    for (position, allowed) in [(5.0, true), (505.0, true), (506.5, false), (900.0, false), (1203.5, false), (1205.0, true)] {
        cell.sled_at(position);
        match allowed {
            true => {
                assert_eq!(cell.set("FlipperDown", true), Outcome::Applied, "{position}");
                assert_eq!(cell.set("FlipperDown", false), Outcome::Applied);
            }
            false => assert_eq!(cell.refused_by("FlipperDown", Value::Boolean(true)), rule, "{position}"),
        }
    }
    cell.applies("Sled", to(5.0));
    assert_eq!(cell.refused_by("FlipperDown", Value::Boolean(true)), rule);
}

#[test]
fn the_sled_moves_only_while_the_flipper_is_confirmed_up() {
    let rule = "SledFlipperProtection";
    let mut cell = Cell::new();
    cell.applies("Sled", command(AxisCommand::Enable));
    cell.steps(20);
    assert_eq!(cell.refused_by("Sled", command(AxisCommand::Home)), rule);
    let mut cell = Cell::sled_homed();
    cell.sled_at(100.0);
    assert_eq!(cell.set("FlipperDown", true), Outcome::Applied);
    assert_eq!(cell.refused_by("Sled", to(200.0)), rule);
    assert_eq!(cell.set("FlipperDown", false), Outcome::Applied);
    cell.applies("Sled", to(1206.0));
    cell.steps(20);
    cell.input("FlipperAtUp", false);
    cell.until_it_stands("Sled");
    assert!(cell.number("Sled.position") < 1000.0);
    assert_eq!(cell.refused_by("Sled", to(200.0)), rule);
}

#[test]
fn a_program_can_lift_the_protection_and_it_shows_and_ends_with_the_programs() {
    let mut cell = Cell::new();
    cell.applies("SledFlipperProtection.bypass", Value::Boolean(true));
    assert!(cell.level("Sled.protection_bypassed"));
    assert_eq!(cell.set("FlipperDown", true), Outcome::Applied);
    cell.present = false;
    cell.steps(30);
    assert!(!cell.level("SledFlipperProtection.bypass") && !cell.level("FlipperDown"));
}

#[test]
fn a_light_goes_up_against_the_drives_count_and_keeps_its_reference() {
    for (light, axis) in [("Light1", 1), ("Light2", 2)] {
        let mut cell = Cell::new();
        let drive = |cell: &Cell| {
            cell.rig.sim.with_device::<SimEcomodul, _>(LIGHTS, |drive| {
                (drive.position(axis), drive.switched(axis, 0x2169, 1), drive.switched(axis, 0x2170, 1))
            })
        };
        // The positive limit switch, function 3, at input 1 or 2, normally open.
        assert_eq!((drive(&cell).1, drive(&cell).2), (3 << (4 * (axis - 1)), 0));
        let written = |index: u16, sub| {
            let index = index + 0x800 * (axis as u16 - 1);
            let writes = cell.rig.sim.sdo_writes();
            let last = writes.iter().rev().find(|(at, i, s, ..)| (*at, *i, *s) == (LIGHTS, index, sub));
            let mut data = last.expect("written").3.clone();
            data.resize(4, 0);
            u32::from_le_bytes(data.try_into().unwrap())
        };
        assert_eq!(written(0x608F, 1), 8000);
        // Onto the positive limit switch, without the index pulse; 1/64 and 16 increments.
        assert_eq!(written(0x6098, 0), 18);
        assert_eq!((written(0x6099, 1), written(0x6099, 2)), (5 * 8000 * 64, 800 * 64));
        assert_eq!(written(0x609A, 0), 50 * 8000 / 16);
        assert_eq!((written(0x607D, 1) as i32, written(0x607D, 2)), (-78 * 8000, 0));

        cell.home(light);
        cell.applies(light, to(1500.0));
        assert_eq!(cell.send(light, command(AxisCommand::Disable)), Outcome::Rejected(Reason::Axis(AxisRefusal::Busy)));
        cell.until_it_stands(light);
        assert_eq!((cell.number(&format!("{light}.position")), drive(&cell).0), (1500.0, -12000));
        for outside in [-1.0, 78001.0] {
            assert_eq!(cell.send(light, to(outside)), Outcome::Rejected(Reason::OutOfRange));
        }
        for setting in ["move_speed", "move_acceleration"] {
            assert_eq!(cell.send(&format!("{light}.{setting}"), float(5001.0)), Outcome::Rejected(Reason::OutOfRange));
        }
        let never = [AxisCommand::Hold, AxisCommand::Speed { speed: 1.0 }, AxisCommand::Torque { torque: 1.0 }];
        for command in never.map(command) {
            assert_eq!(cell.send(light, command), Outcome::Rejected(Reason::NoSuchCommand));
        }
        cell.applies(light, command(AxisCommand::Disable));
        cell.steps(20);
        cell.applies(light, command(AxisCommand::Enable));
        cell.steps(20);
        cell.applies(light, to(500.0));
        cell.until_it_stands(light);
        assert_eq!(cell.number(&format!("{light}.position")), 500.0);
    }
}

#[test]
#[ignore = "fails: the framework keeps the reference (REPORT.md, section 4)"]
fn a_light_whose_power_went_off_in_motion_has_to_find_its_reference_again() {
    let mut cell = Cell::new();
    cell.home("Light1");
    cell.applies("Light1", to(20000.0));
    cell.steps(100);
    cell.rig.sim.with_device::<SimEcomodul, _>(LIGHTS, |drive| drive.drop_power(1));
    cell.steps(10);
    assert_eq!(cell.state("Light1"), AxisState::Disabled);
    assert!(!cell.level("Light1.referenced"));
}

#[test]
fn without_a_program_the_machine_goes_quiet_and_takes_no_command_to_what_is_in_it() {
    let holds = ["FlipperVacuum", "SledVacuum", "RobotVacuum"];
    let off = ["FlipperUp", "BarcodeLaser", "SafetyErrorAcknowledge", "SafetyEthercatSafe", "SafetyDumpValveTest"];
    let refused_too = ["FlipperDown", "FlipperRelease", "RobotRelease", "SledRelease"];
    let stays = ["Red", "Yellow", "Green", "StartButtonLight", "ResetButtonLight", "VisionLightTopEnable", "VisionLightSideEnable"];
    let mut cell = Cell::sled_homed();
    cell.home("Light1");
    cell.home("Light2");
    for output in holds.iter().chain(&off).chain(&stays) {
        cell.applies(output, Value::Boolean(true));
    }
    cell.applies("VisionLightTop", float(50.0));
    let bright = cell.number("VisionLightTop");
    cell.applies("Sled.move_speed", float(100.0));
    for (axis, position) in [("Sled", 1206.0), ("Light1", 78000.0), ("Light2", 78000.0)] {
        cell.applies(axis, to(position));
    }
    cell.steps(50);
    cell.present = false;
    cell.steps(19);
    assert!(cell.level("Supervision.alive") && cell.level("BarcodeLaser"), "not before 200 ms");
    cell.steps(3);
    assert!(!cell.level("Supervision.alive"));
    assert!(holds.iter().chain(&stays).all(|output| cell.level(output)));
    assert!(!off.iter().any(|output| cell.level(output)));
    assert_eq!(cell.number("VisionLightTop"), bright);
    for axis in ["Sled", "Light1", "Light2"] {
        cell.until_it_stands(axis);
        assert_eq!(cell.state(axis), AxisState::Idle, "{axis}");
    }
    assert!(cell.number("Sled.position") < 1000.0 && cell.number("Light1.position") < 20000.0);
    for output in holds.iter().chain(&off).chain(&refused_too) {
        assert_eq!(cell.refused_by(output, Value::Boolean(false)), "Supervision", "{output}");
    }
    for axis in ["Sled", "Light1", "Light2"] {
        assert_eq!(cell.refused_by(axis, to(50.0)), "Supervision");
    }
    for output in stays {
        cell.applies(output, Value::Boolean(false));
    }
    cell.applies("VisionLightTop", float(90.0));
    cell.present = true;
    cell.steps(2);
    cell.applies("BarcodeLaser", Value::Boolean(true));
    cell.applies("Sled", to(50.0));
}

#[test]
#[ignore = "fails: the framework looks at the heartbeat once per cycle (REPORT.md, section 4)"]
fn two_programs_that_toggle_in_the_same_cycle_keep_the_machine_alive() {
    let mut cell = Cell::new();
    cell.present = false;
    for _ in 0..100 {
        cell.rig.send("Supervision.heartbeat", Value::Boolean(true));
        cell.rig.send("Supervision.heartbeat", Value::Boolean(false));
        cell.step();
        assert!(cell.level("Supervision.alive"));
    }
}
