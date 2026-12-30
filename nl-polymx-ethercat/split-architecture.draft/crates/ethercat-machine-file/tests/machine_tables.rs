//! What a machine file states beside its devices, signals and function blocks: the sizes of the
//! realtime part's queues, when control of the machine is lost, how long clients may keep things waiting, the groups its signals and
//! its devices are shown in, and the tables of the machine's own abstractions.

mod common;

use common::{CLAMP, EL2008, Rig, families};
use ethercat_machine_file::Machine;
use ethercat_port::Value;
use ethercat_port::bus_target::IN_CONTROL;
use ethercat_realtime::{RealtimeConfig, check};
use std::time::Duration;

fn clamp_with(tables: &str) -> String {
    format!("{CLAMP}\n{tables}")
}

#[test]
fn a_queue_size_the_file_states_replaces_the_given_one_and_the_others_stay() {
    let machine = Machine::parse(&clamp_with("[realtime]\nmax_commands_per_period = 40\n")).unwrap();
    let given = RealtimeConfig {
        priority: Some(7),
        ..RealtimeConfig::default()
    };
    let realtime = machine.realtime(given.clone());
    assert_eq!(realtime.max_commands_per_period, 40);
    assert_eq!(realtime.max_unprocessed_periods, given.max_unprocessed_periods);
    assert_eq!(realtime.mailbox_requests, given.mailbox_requests);
    assert_eq!(realtime.priority, given.priority);
}

#[test]
fn a_file_without_the_two_tables_states_no_size_and_no_limit() {
    let machine = Machine::parse(CLAMP).unwrap();
    let given = RealtimeConfig::default();
    let realtime = machine.realtime(given.clone());
    assert_eq!(realtime.max_commands_per_period, given.max_commands_per_period);
    assert_eq!((machine.client_limits.unread, machine.client_limits.queue_wait), (None, None));
}

#[test]
fn the_time_after_which_control_is_lost_is_the_files_where_it_states_one() {
    // Within the time a machine that states none has.
    let stated = Duration::from_millis(40);
    let in_control_after_a_stall = |text: &str| {
        let mut rig = Rig::new(Machine::parse(text).unwrap().config(&families()));
        rig.steps(2);
        rig.stall(stated);
        rig.step();
        rig.reading(IN_CONTROL).value == Value::Digital(true)
    };
    assert!(in_control_after_a_stall(CLAMP));
    let stating = format!("[realtime]\ncontrol_lost_after_ms = {}\n", stated.as_millis());
    assert!(!in_control_after_a_stall(&clamp_with(&stating)));
}

#[test]
fn the_clients_limits_are_read_where_the_file_states_them() {
    let machine = Machine::parse(&clamp_with("[clients]\nqueue_wait_ms = 250\n")).unwrap();
    assert_eq!(machine.client_limits.queue_wait, Some(Duration::from_millis(250)));
    assert_eq!(machine.client_limits.unread, None);
}

#[test]
fn a_key_neither_table_has_is_a_problem_of_the_file() {
    for tables in ["[realtime]\npriority = 80\n", "[clients]\nqueue_wait = 250\n"] {
        assert!(Machine::parse(&clamp_with(tables)).is_err(), "{tables}");
    }
}

#[test]
fn the_display_groups_are_those_of_the_signals_the_file_gives_one() {
    // What the file's text says, read without the loader.
    let text: toml::Table = CLAMP.parse().unwrap();
    let mut written = Vec::new();
    for (name, signal) in text["signal"].as_table().unwrap() {
        if let Some(group) = signal.get("group") {
            written.push((name.clone(), group.as_str().unwrap().to_owned()));
        }
    }
    assert!(!written.is_empty(), "the clamp's file groups some of its signals");
    assert_eq!(Machine::parse(CLAMP).unwrap().display_groups(), written);
}

/// The clamp's file with this line in the table of its output terminal.
fn clamp_with_on_its_outputs(line: &str) -> String {
    let outputs = format!("position = {EL2008}\n");
    assert!(CLAMP.contains(&outputs));
    CLAMP.replace(&outputs, &format!("{outputs}{line}\n"))
}

#[test]
fn a_devices_group_is_the_files_and_not_a_key_of_the_devices_own_table() {
    let machine = Machine::parse(&clamp_with_on_its_outputs("group = \"Pneumatics\"")).unwrap();
    assert_eq!(machine.device_display_groups(), [(EL2008, "Pneumatics".to_owned())]);
    // The terminal's own table refuses keys it does not know: the group did not reach it.
    assert!(check(machine.config(&families())).is_ok());
    assert!(Machine::parse(CLAMP).unwrap().device_display_groups().is_empty());
}

#[test]
fn a_devices_group_that_is_no_text_is_a_problem_of_the_file() {
    assert!(Machine::parse(&clamp_with_on_its_outputs("group = 3")).is_err());
}

/// The keys of a machine's own abstraction, as the machine's code would read them.
#[derive(Debug, Default, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GripKeys {
    #[serde(default)]
    force: i64,
}

#[test]
fn an_abstractions_table_is_handed_to_the_machines_code_as_it_is_written() {
    let machine = Machine::parse(&clamp_with("[abstraction.Grip]\nforce = 40\n")).unwrap();
    assert_eq!(machine.abstraction::<GripKeys>("Grip"), Ok(GripKeys { force: 40 }));
}

#[test]
fn an_abstraction_the_file_has_no_table_for_gets_its_keys_defaults() {
    let machine = Machine::parse(CLAMP).unwrap();
    assert_eq!(machine.abstraction::<GripKeys>("Grip"), Ok(GripKeys::default()));
}

#[test]
fn a_key_an_abstraction_does_not_have_is_a_problem_that_names_the_abstraction() {
    let machine = Machine::parse(&clamp_with("[abstraction.Grip]\nforse = 40\n")).unwrap();
    let problem = machine.abstraction::<GripKeys>("Grip").unwrap_err();
    assert!(problem.contains("Grip"), "{problem}");
}

#[test]
fn the_tables_of_abstractions_the_machine_does_not_have_are_told_by_name() {
    let machine = Machine::parse(&clamp_with("[abstraction.Grip]\n[abstraction.Gripp]\n")).unwrap();
    assert_eq!(machine.abstractions_other_than(&["Grip"]), ["Gripp"]);
    assert!(machine.abstractions_other_than(&["Grip", "Gripp"]).is_empty());
}
