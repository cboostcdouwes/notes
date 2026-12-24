//! What a machine file states beside its devices, signals and function blocks: the sizes of the
//! realtime part's queues, how long clients may keep things waiting, and the signals' groups.

mod common;

use common::CLAMP;
use ethercat_machine_file::Machine;
use ethercat_realtime::RealtimeConfig;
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
