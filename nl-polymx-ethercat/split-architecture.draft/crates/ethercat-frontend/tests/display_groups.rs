//! The groups targets are shown in, which the front end keeps for its transports.

use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{CYCLE_DISPLAY_GROUP, ClientLimits, Clients, start};
use ethercat_port::{
    Capacities, Description, FunctionInfo, Origin, Reading, Reason, State, TargetId, TargetInfo, TargetKind,
    Value, bus_target,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const VALVE: TargetId = 0;
/// A part of the valve.
const VALVE_FAULT: TargetId = 1;
const LAMP: TargetId = 2;
/// A part of the valve's part.
const VALVE_FAULT_CODE: TargetId = 3;
/// How many targets the machine has: the place of the first abstraction.
const ABSTRACTIONS: TargetId = 4;

fn target(name: &str, part_of: Option<TargetId>) -> TargetInfo {
    TargetInfo {
        name: name.into(),
        kind: TargetKind::Digital,
        writable: false,
        origin: Origin::Wired,
        device: None,
        features: vec![],
        limits: vec![],
        unit: None,
        fault_codes: &[],
        part_of,
    }
}

/// An abstraction that is made of targets and shown in a group, where it states one.
struct Station {
    name: &'static str,
    made_of: Vec<TargetId>,
    display_group: Option<&'static str>,
}

impl FrontTarget for Station {
    fn info(&self, _: &Description) -> TargetInfo {
        target(self.name, None)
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

/// The clients of a machine with these targets, and these abstractions after them.
fn clients_of(targets: Vec<TargetInfo>, abstractions: Vec<Station>) -> Clients {
    clients_with_blocks(targets, &[], abstractions)
}

/// As [`clients_of`], for a machine that runs function blocks of these names.
fn clients_with_blocks(targets: Vec<TargetInfo>, blocks: &[&str], abstractions: Vec<Station>) -> Clients {
    let reading = Reading { value: Value::Digital(false), fresh_at: None };
    let initial = State {
        period: 0,
        at: Instant::now(),
        control_loss: None,
        readings: vec![reading; targets.len()].into(),
    };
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
    let (port, _cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
    let abstractions = abstractions.into_iter().map(|one| Box::new(one) as Box<dyn FrontTarget>).collect();
    start(port, abstractions, ClientLimits::default()).unwrap()
}

/// A valve, a part of the valve, a lamp, and a part of the valve's part.
fn valve_and_lamp() -> Vec<TargetInfo> {
    vec![
        target("Valve", None),
        target("Valve.fault", Some(VALVE)),
        target("Lamp", None),
        target("Valve.fault.code", Some(VALVE_FAULT)),
    ]
}

fn clients() -> Clients {
    clients_of(valve_and_lamp(), Vec::new())
}

/// The clients of the valve and the lamp with one abstraction, `Station`, after them.
fn with_station(made_of: &[TargetId], display_group: Option<&'static str>) -> Clients {
    let station = Station { name: "Station", made_of: made_of.into(), display_group };
    clients_of(valve_and_lamp(), vec![station])
}

fn named(groups: &[(&str, &str)]) -> Vec<(String, String)> {
    groups.iter().map(|(target, group)| ((*target).to_owned(), (*group).to_owned())).collect()
}

fn grouped(groups: &[(&str, &str)]) -> Clients {
    clients().with_display_groups(&named(groups))
}

#[test]
fn a_target_is_shown_in_the_group_given_for_its_name_and_in_none_without_one() {
    let clients = grouped(&[("Valve", "Pneumatics")]);
    assert_eq!(clients.display_group(VALVE), Some("Pneumatics"));
    assert_eq!(clients.display_group(LAMP), None);
}

#[test]
fn a_part_without_a_group_of_its_own_is_shown_with_the_target_it_belongs_to() {
    let clients = grouped(&[("Valve", "Pneumatics")]);
    assert_eq!(clients.display_group(VALVE_FAULT), Some("Pneumatics"));
}

#[test]
fn a_part_with_a_group_of_its_own_is_shown_in_that() {
    let clients = grouped(&[("Valve", "Pneumatics"), ("Valve.fault", "Faults")]);
    assert_eq!(clients.display_group(VALVE_FAULT), Some("Faults"));
}

#[test]
fn a_part_of_a_part_is_shown_with_the_nearest_target_above_it_that_has_a_group() {
    let whole_only = grouped(&[("Valve", "Pneumatics")]);
    assert_eq!(whole_only.display_group(VALVE_FAULT_CODE), Some("Pneumatics"));
    let nearer = grouped(&[("Valve", "Pneumatics"), ("Valve.fault", "Faults")]);
    assert_eq!(nearer.display_group(VALVE_FAULT_CODE), Some("Faults"));
}

#[test]
fn clients_that_were_given_no_groups_show_every_target_in_none() {
    let clients = clients();
    for target in [VALVE, VALVE_FAULT, LAMP, VALVE_FAULT_CODE] {
        assert_eq!(clients.display_group(target), None);
    }
}

#[test]
fn the_cycles_own_targets_are_shown_in_the_cycles_group_and_no_other_target_is() {
    let mut targets: Vec<TargetInfo> = bus_target::ALL.iter().map(|name| target(name, None)).collect();
    let own = targets.len() as TargetId;
    targets.push(target("Lamp", None));
    let clients = clients_of(targets, Vec::new());
    for target in 0..own {
        assert_eq!(clients.display_group(target), Some(CYCLE_DISPLAY_GROUP));
    }
    assert_eq!(clients.display_group(own), None);
}

#[test]
fn an_abstraction_is_shown_in_the_group_it_states_and_in_none_when_it_states_none() {
    assert_eq!(with_station(&[], Some("Stations")).display_group(ABSTRACTIONS), Some("Stations"));
    assert_eq!(with_station(&[], None).display_group(ABSTRACTIONS), None);
}

#[test]
fn what_an_abstraction_is_made_of_is_shown_with_it_down_to_the_parts() {
    let clients = with_station(&[VALVE], Some("Stations"));
    for target in [VALVE, VALVE_FAULT, VALVE_FAULT_CODE] {
        assert_eq!(clients.display_group(target), Some("Stations"));
    }
    assert_eq!(clients.display_group(LAMP), None);
}

#[test]
fn what_an_abstraction_is_made_of_keeps_a_group_of_its_own() {
    let clients = with_station(&[VALVE], Some("Stations")).with_display_groups(&named(&[("Valve", "Pneumatics")]));
    assert_eq!(clients.display_group(VALVE), Some("Pneumatics"));
    assert_eq!(clients.display_group(ABSTRACTIONS), Some("Stations"));
}

#[test]
fn a_group_given_for_an_abstractions_name_replaces_the_one_it_states() {
    let clients = with_station(&[], Some("Stations")).with_display_groups(&named(&[("Station", "Cells")]));
    assert_eq!(clients.display_group(ABSTRACTIONS), Some("Cells"));
}

#[test]
fn targets_that_are_each_others_whole_are_shown_in_no_group() {
    let first = Station { name: "First", made_of: vec![ABSTRACTIONS + 1], display_group: None };
    let second = Station { name: "Second", made_of: vec![ABSTRACTIONS], display_group: None };
    let clients = clients_of(valve_and_lamp(), vec![first, second]);
    for target in [ABSTRACTIONS, ABSTRACTIONS + 1] {
        assert_eq!(clients.display_group(target), None);
    }
}

#[test]
fn a_target_the_description_lacks_is_shown_in_no_group() {
    assert_eq!(grouped(&[("Valve", "Pneumatics")]).display_group(ABSTRACTIONS), None);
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
    let clients = clients_with_blocks(targets, &["Guard"], Vec::new());
    assert_eq!(clients.display_group(0), Some("Guard"));
    for elsewhere in [1, 2, 3] {
        assert_eq!(clients.display_group(elsewhere), None, "{elsewhere}");
    }
}

/// The valve and its parts on the device at `VALVES`, the lamp on the one after it.
const VALVES: u16 = 3;

fn on_devices() -> Vec<TargetInfo> {
    let mut targets = valve_and_lamp();
    for (target, device) in targets.iter_mut().zip([VALVES, VALVES, VALVES + 1, VALVES]) {
        target.device = Some(device);
    }
    targets
}

fn of_devices(groups: &[(u16, &str)]) -> Vec<(u16, String)> {
    groups.iter().map(|(device, group)| (*device, (*group).to_owned())).collect()
}

#[test]
fn a_target_without_a_nearer_group_is_shown_in_the_group_given_for_its_device() {
    let clients = clients_of(on_devices(), Vec::new()).with_device_display_groups(&of_devices(&[(VALVES, "Pneumatics")]));
    for of_the_device in [VALVE, VALVE_FAULT, VALVE_FAULT_CODE] {
        assert_eq!(clients.display_group(of_the_device), Some("Pneumatics"), "{of_the_device}");
    }
    assert_eq!(clients.display_group(LAMP), None);
}

#[test]
fn a_group_of_the_target_or_of_a_target_above_it_goes_before_its_devices() {
    let devices = of_devices(&[(VALVES, "Terminal")]);
    let own = clients_of(on_devices(), Vec::new())
        .with_display_groups(&named(&[("Valve.fault", "Faults")]))
        .with_device_display_groups(&devices);
    assert_eq!(own.display_group(VALVE_FAULT), Some("Faults"));
    assert_eq!(own.display_group(VALVE_FAULT_CODE), Some("Faults"));
    assert_eq!(own.display_group(VALVE), Some("Terminal"));

    // The station is on no device; the valve it is made of is.
    let station = Station { name: "Station", made_of: vec![VALVE], display_group: Some("Stations") };
    let whole = clients_of(on_devices(), vec![station]).with_device_display_groups(&devices);
    assert_eq!(whole.display_group(VALVE), Some("Stations"));
    assert_eq!(whole.display_group(VALVE_FAULT_CODE), Some("Stations"));
}
