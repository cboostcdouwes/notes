//! What a machine file states beside its devices, signals and function blocks: the sizes of the
//! realtime part's queues, when control of the machine is lost, how long clients may keep things waiting, the groups its signals and
//! its devices are shown in.

mod common;

use common::{CLAMP, EL2008, families};
use ethercat_machine_file::{Machine, StatedClientLimits};
use ethercat_realtime::{RealtimeConfig, check};
use rstest::rstest;
use std::time::Duration;

fn clamp_with(tables: &str) -> String {
    format!("{CLAMP}\n{tables}")
}

#[rstest]
#[case::none("", |_: &mut RealtimeConfig| ())]
#[case::commands("max_commands_per_period = 40", |of: &mut RealtimeConfig| of.max_commands_per_period = 40)]
#[case::periods("max_unprocessed_periods = 40", |of: &mut RealtimeConfig| of.max_unprocessed_periods = 40)]
#[case::requests("mailbox_requests = 40", |of: &mut RealtimeConfig| of.mailbox_requests = 40)]
fn a_queue_size_the_file_states_replaces_the_given_one_and_everything_else_stays(
    #[case] stated: &str,
    #[case] replaces: fn(&mut RealtimeConfig),
) {
    let mut given = RealtimeConfig { priority: Some(7), ..RealtimeConfig::default() };
    let realtime = Machine::parse(&clamp_with(&format!("[realtime]\n{stated}"))).unwrap().realtime(given.clone());
    replaces(&mut given);
    assert_eq!(format!("{realtime:?}"), format!("{given:?}"));
}

#[rstest]
#[case::none("", StatedClientLimits::default())]
#[case::unread("unread = 40", StatedClientLimits { unread: Some(40), ..Default::default() })]
#[case::wait("queue_wait_ms = 250", StatedClientLimits { queue_wait_ms: Some(250), ..Default::default() })]
fn the_clients_limits_are_those_the_file_states(#[case] stated: &str, #[case] limits: StatedClientLimits) {
    assert_eq!(Machine::parse(&clamp_with(&format!("[clients]\n{stated}"))).unwrap().client_limits, limits);
}

#[test]
fn the_time_after_which_control_is_lost_is_the_files_where_it_states_one() {
    // Within the time a machine that states none has.
    let stated = Duration::from_millis(40);
    let in_control_after_a_stall = |text: &str| {
        let mut rig = common::started(Machine::parse(text).unwrap().config(&families()));
        rig.steps(2);
        rig.stall(stated);
        rig.step();
        rig.in_control()
    };
    assert!(in_control_after_a_stall(CLAMP));
    let stating = format!("[realtime]\ncontrol_lost_after_ms = {}\n", stated.as_millis());
    assert!(!in_control_after_a_stall(&clamp_with(&stating)));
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
