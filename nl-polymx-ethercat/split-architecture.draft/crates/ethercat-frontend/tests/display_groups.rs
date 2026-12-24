//! The groups targets are shown in, which the front end keeps for its transports.

use ethercat_frontend::{ClientLimits, Clients, start};
use ethercat_port::{
    BusState, Capacities, Description, Origin, Reading, State, TargetId, TargetInfo, TargetKind, Value,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const VALVE: TargetId = 0;
/// A part of the valve.
const VALVE_FAULT: TargetId = 1;
const LAMP: TargetId = 2;

fn target(name: &str, part_of: Option<TargetId>) -> TargetInfo {
    TargetInfo {
        name: name.into(),
        kind: TargetKind::DigitalIn,
        origin: Origin::Wired,
        device: None,
        features: vec![],
        limits: vec![],
        unit: None,
        fault_codes: &[],
        part_of,
    }
}

/// The clients of a machine with a valve, a part of the valve, and a lamp.
fn clients() -> Clients {
    let targets = vec![target("Valve", None), target("Valve.fault", Some(VALVE)), target("Lamp", None)];
    let reading = Reading { value: Value::Digital(false), fresh_at: None };
    let initial = State {
        period: 0,
        at: Instant::now(),
        bus: BusState::default(),
        readings: vec![reading; targets.len()].into(),
    };
    let description = Description {
        machine: "valve and lamp".into(),
        boot_id: 1,
        fingerprint: 0,
        period: Duration::from_millis(1),
        targets,
        devices: vec![],
        functions: vec![],
        ring_mismatches: vec![],
    };
    let (port, _cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
    start(port, Vec::new(), ClientLimits::default()).unwrap()
}

fn grouped(groups: &[(&str, &str)]) -> Clients {
    let groups: Vec<(String, String)> =
        groups.iter().map(|(target, group)| ((*target).to_owned(), (*group).to_owned())).collect();
    clients().with_display_groups(&groups)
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
fn clients_that_were_given_no_groups_show_every_target_in_none() {
    let clients = clients();
    for target in [VALVE, VALVE_FAULT, LAMP] {
        assert_eq!(clients.display_group(target), None);
    }
}
