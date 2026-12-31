//! The machine as clients are told of it, made of a description alone: the abstractions among the
//! machine's targets, and the group each target is shown in.

use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{CYCLE_DISPLAY_GROUP, DescribedMachine, StartError, described};
use ethercat_port::{
    Description, FunctionInfo, Origin, Reading, Reason, TargetId, TargetInfo, TargetKind, Value, bus_target,
    device_condition,
};
use rstest::rstest;
use std::mem::discriminant;
use std::time::Duration;

const VALVE: TargetId = 0;
/// A part of the valve.
const VALVE_FAULT: TargetId = 1;
/// A part of the valve's part.
const VALVE_FAULT_CODE: TargetId = 2;
const LAMP: TargetId = 3;
/// How many targets the machine has: the place of the first abstraction.
const ABSTRACTIONS: TargetId = 4;
/// A place at which no machine of these tests has a target.
const NOBODYS: TargetId = 100;

/// The device of the valve and its parts; the lamp is on the one after it.
const VALVES: u16 = 3;

/// The unit of the valve.
const UNIT: &str = "bar";

fn target(name: &str, part_of: Option<TargetId>) -> TargetInfo {
    TargetInfo { origin: Origin::Wired, part_of, ..TargetInfo::new(name, TargetKind::Boolean) }
}

fn on_device(device: u16, target: TargetInfo) -> TargetInfo {
    TargetInfo { device: Some(device), ..target }
}

fn valve_and_lamp() -> Vec<TargetInfo> {
    vec![
        TargetInfo { unit: Some(UNIT.into()), ..on_device(VALVES, target("Valve", None)) },
        on_device(VALVES, target("Valve.fault", Some(VALVE))),
        on_device(VALVES, target("Valve.fault.code", Some(VALVE_FAULT))),
        on_device(VALVES + 1, target("Lamp", None)),
    ]
}

/// An abstraction that is made of targets, with the unit of the first of them. It is a part of a
/// target, or shown in a group, where it states one.
struct Station {
    name: &'static str,
    part_of: Option<TargetId>,
    made_of: Vec<TargetId>,
    display_group: Option<&'static str>,
}

impl FrontTarget for Station {
    fn info(&self, machine: &Description) -> TargetInfo {
        let of = self.made_of.first().and_then(|of| machine.targets.get(usize::from(*of)));
        TargetInfo { unit: of.and_then(|of| of.unit.clone()), ..target(self.name, self.part_of) }
    }

    fn made_of(&self) -> Vec<TargetId> {
        self.made_of.clone()
    }

    fn display_group(&self) -> Option<String> {
        self.display_group.map(str::to_owned)
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        readings[0]
    }
}

fn station(name: &'static str, made_of: &[TargetId]) -> Station {
    Station { name, part_of: None, made_of: made_of.into(), display_group: None }
}

/// A machine with these targets that runs function blocks of these names, with these abstractions.
fn machine(targets: Vec<TargetInfo>, blocks: &[&str], stations: Vec<Station>) -> Result<DescribedMachine, StartError> {
    let description = Description {
        machine: "valve and lamp".into(),
        simulated: true,
        boot_id: 1,
        fingerprint: 0,
        period: Duration::from_millis(1),
        targets,
        devices: vec![],
        functions: blocks.iter().map(|block| FunctionInfo { name: (*block).to_owned() }).collect(),
        ring_mismatches: vec![],
    };
    let stations: Vec<_> = stations.into_iter().map(|station| Box::new(station) as Box<dyn FrontTarget>).collect();
    described(&description, &stations)
}

// -- the groups --

/// The nearest group wins: the one configured for the target itself, which replaces the one it states,
/// else that of the nearest target above it that has one, else the one configured for its device.
/// The station is on no device and made of the valve; "-" is no group.
#[rstest]
#[rustfmt::skip]
//                             the station's own,   configured for targets,                                    for devices,                Valve,           its fault,      the fault's code, Lamp, Station
#[case::nothing(               None,                &[],                                                       &[],                        ["-",            "-",            "-",              "-",  "-"])]
#[case::a_target(              None,                &[("Valve", "ValveGroup")],                                &[],                        ["ValveGroup",   "ValveGroup",   "ValveGroup",     "-",  "-"])]
#[case::a_part(                None,                &[("Valve", "ValveGroup"), ("Valve.fault", "FaultGroup")], &[],                        ["ValveGroup",   "FaultGroup",   "FaultGroup",     "-",  "-"])]
#[case::an_abstraction(        Some("StationsOwn"), &[],                                                       &[],                        ["StationsOwn",  "StationsOwn",  "StationsOwn",    "-",  "StationsOwn"])]
#[case::stated_and_configured( Some("StationsOwn"), &[("Station", "StationGroup")],                            &[],                        ["StationGroup", "StationGroup", "StationGroup",   "-",  "StationGroup"])]
#[case::a_target_of_it(        Some("StationsOwn"), &[("Valve", "ValveGroup")],                                &[],                        ["ValveGroup",   "ValveGroup",   "ValveGroup",     "-",  "StationsOwn"])]
#[case::a_device(              None,                &[],                                                       &[(VALVES, "DeviceGroup")], ["DeviceGroup",  "DeviceGroup",  "DeviceGroup",    "-",  "-"])]
#[case::a_part_on_a_device(    None,                &[("Valve.fault", "FaultGroup")],                          &[(VALVES, "DeviceGroup")], ["DeviceGroup",  "FaultGroup",   "FaultGroup",     "-",  "-"])]
#[case::all_on_a_device(       Some("StationsOwn"), &[],                                                       &[(VALVES, "DeviceGroup")], ["StationsOwn",  "StationsOwn",  "StationsOwn",    "-",  "StationsOwn"])]
fn a_target_is_shown_in_the_nearest_group(
    #[case] stated: Option<&'static str>,
    #[case] of_targets: &[(&str, &str)],
    #[case] of_devices: &[(u16, &str)],
    #[case] shown_in: [&str; 5],
) {
    let station = Station { display_group: stated, ..station("Station", &[VALVE]) };
    let of_targets: Vec<_> = of_targets.iter().map(|(name, group)| ((*name).to_owned(), (*group).to_owned())).collect();
    let of_devices: Vec<_> = of_devices.iter().map(|(device, group)| (*device, (*group).to_owned())).collect();
    let machine = machine(valve_and_lamp(), &[], vec![station]).unwrap();
    let machine = machine.with_display_groups(&of_targets).with_device_display_groups(&of_devices);
    let targets = [VALVE, VALVE_FAULT, VALVE_FAULT_CODE, LAMP, ABSTRACTIONS];
    assert_eq!(targets.map(|target| machine.display_group(target).unwrap_or("-")), shown_in);
    assert_eq!(machine.display_group(NOBODYS), None);
}

#[test]
fn what_the_cycle_states_of_itself_and_of_a_device_is_shown_in_the_cycles_group_and_nothing_else_is() {
    let mut targets: Vec<TargetInfo> = bus_target::ALL.iter().map(|name| target(name, None)).collect();
    let not_answering = target(&format!("Valves.{}", device_condition::NOT_ANSWERING), None);
    targets.push(TargetInfo { origin: Origin::Virtual, ..on_device(VALVES, not_answering) });
    let own = targets.len() as TargetId;
    targets.push(target("Lamp", None));
    let machine = machine(targets, &[], Vec::new()).unwrap();
    for target in 0..own {
        assert_eq!(machine.display_group(target), Some(CYCLE_DISPLAY_GROUP), "{target}");
    }
    assert_eq!(machine.display_group(own), None);
}

#[test]
fn a_function_blocks_signals_are_shown_in_the_group_named_after_the_block() {
    let targets = vec![
        target("Guard.bypass", None),
        // A name that only starts like the block's is no signal of it.
        target("Guardrail", None),
        target("Valve", None),
        // A part belongs with its whole, whatever its name.
        target("Guard.of_the_valve", Some(2)),
    ];
    let machine = machine(targets, &["Guard"], Vec::new()).unwrap();
    assert_eq!([0, 1, 2, 3].map(|target| machine.display_group(target)), [Some("Guard"), None, None, None]);
}

#[test]
fn targets_that_are_each_others_whole_are_shown_in_no_group() {
    let first = station("First", &[ABSTRACTIONS + 1]);
    let second = station("Second", &[ABSTRACTIONS]);
    let machine = machine(valve_and_lamp(), &[], vec![first, second]).unwrap();
    for target in [ABSTRACTIONS, ABSTRACTIONS + 1] {
        assert_eq!(machine.display_group(target), None);
    }
}

// -- the abstractions --

#[test]
fn an_abstraction_is_described_after_the_machines_targets_and_what_it_is_made_of_as_its_parts() {
    let height = Station { part_of: Some(ABSTRACTIONS), ..station("Station.height", &[]) };
    let machine = machine(valve_and_lamp(), &[], vec![station("Station", &[VALVE, LAMP]), height]).unwrap();
    let described: Vec<_> =
        machine.description().targets.iter().map(|target| (target.name.as_str(), target.part_of)).collect();
    let expected = [
        ("Valve", Some(ABSTRACTIONS)),
        ("Valve.fault", Some(VALVE)),
        ("Valve.fault.code", Some(VALVE_FAULT)),
        ("Lamp", Some(ABSTRACTIONS)),
        ("Station", None),
        ("Station.height", Some(ABSTRACTIONS)),
    ];
    assert_eq!(described, expected);
    // It is described by itself, from the machine's description.
    assert_eq!(machine.description().targets[usize::from(ABSTRACTIONS)].unit.as_deref(), Some(UNIT));
}

/// The mistakes a machine's crate can make in its abstractions, and the error for each.
#[rstest]
#[case::nobodys_target(vec![station("Station", &[NOBODYS])], StartError::MadeOf(vec![]))]
#[case::a_part_of_another_target(vec![station("Station", &[VALVE_FAULT])], StartError::MadeOf(vec![]))]
#[case::a_target_of_another(vec![station("Station", &[VALVE]), station("Other", &[VALVE])], StartError::MadeOf(vec![]))]
#[case::itself(vec![station("Station", &[ABSTRACTIONS])], StartError::MadeOf(vec![]))]
#[case::the_name_of_a_target(vec![station("Lamp", &[])], StartError::NameInUse(vec![]))]
#[case::the_name_of_another(vec![station("Station", &[]), station("Station", &[])], StartError::NameInUse(vec![]))]
fn an_abstraction_that_does_not_fit_the_machine_is_reported(
    #[case] stations: Vec<Station>,
    #[case] expected: StartError,
) {
    let error = machine(valve_and_lamp(), &[], stations).err().expect("an error");
    assert_eq!(discriminant(&error), discriminant(&expected), "{error}");
}
