//! What a machine cannot be started with, stated in its file or in its code. The start reports
//! every problem at once and names what each is about, before it touches the ring.

mod common;

use common::{CLAMP, Rig, clamp_ring, families};
use ethercat_machine_file::{FunctionBlockTypes, LoadError, Machine};
use ethercat_port::{Limits, Quantity};
use ethercat_realtime::{Config, Conversion, Inverted, RealtimeConfig, Scale, StartError};
use rstest::rstest;
use std::num::NonZeroI32;

/// The clamp's file with `stated` stated as well, or in place of what the file has there.
fn clamp_stating(stated: &str) -> String {
    fn state(table: &mut toml::Table, stated: toml::Table) {
        for (key, value) in stated {
            match (table.get_mut(&key), value) {
                (Some(toml::Value::Table(table)), toml::Value::Table(stated)) => state(table, stated),
                (_, value) => drop(table.insert(key, value)),
            }
        }
    }
    let mut file: toml::Table = CLAMP.parse().unwrap();
    state(&mut file, stated.parse().expect("a row states TOML"));
    file.to_string()
}

/// The problems the clamp has with `stated` in its file and `code` in its code; none where it
/// starts.
fn problems(stated: &str, code: fn(&mut Config)) -> Vec<String> {
    let machine = match Machine::parse(&clamp_stating(stated)) {
        Ok(machine) => machine,
        Err(LoadError(problems)) => return problems,
    };
    let mut config = machine.config(&families());
    machine.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
    code(&mut config);
    match Rig::start(config, clamp_ring(), &RealtimeConfig::default()) {
        Ok(_) => Vec::new(),
        Err(StartError::Config(problems)) => problems,
        Err(other) => panic!("the start got as far as the ring: {other}"),
    }
}

/// Each of `named` holds the words that one of the problems names, and there is no other one.
fn assert_each_is_named(problems: &[String], named: &[&str]) {
    assert_eq!(problems.len(), named.len(), "{problems:#?}");
    for words in named {
        let names_them = |problem: &&String| words.split(' ').all(|word| problem.contains(word));
        assert!(problems.iter().any(|problem| names_them(&problem)), "{words}: {problems:#?}");
    }
}

/// Each row adds to the clamp's file, or changes what it states.
#[rustfmt::skip]
#[rstest]
// The machine's own keys.
#[case::no_period(              "period_us = 0",                                                         &["period_us"])]
#[case::unknown_key(            "fallback = false",                                                      &["fallback"])]
#[case::unknown_table(          "rule.ClampValves = { kind = 'mutually_exclusive' }",                    &["rule"])]
#[case::unknown_realtime_key(   "realtime.priority = 80",                                                &["priority"])]
#[case::unknown_clients_key(    "clients.queue_wait = 250",                                              &["queue_wait"])]
#[case::unknown_model(          "device = [{ position = 0, model = 'EK1100' }, { position = 1, model = 'EL1009' }, { position = 2, model = 'EL2008' }, { position = 3, model = 'EL4002' }]", &["EL1009"])]
// What a signal is wired to.
#[case::signal_unknown_key(     "signal.Lamp.fallback = false",                                          &["Lamp fallback"])]
#[case::name_of_another(        "signal.'bus.exchange_failed' = { device = 1, channel = 3 }",            &["bus.exchange_failed"])]
#[case::kind_not_offered(       "signal.Light.kind = 'float'",                                           &["Light float"])]
#[case::kind_of_a_level(        "signal.Light.kind = 'boolean'",                                         &["Light boolean"])]
#[case::two_the_file_shows(     "period_us = 0\nsignal.Opened.device = 9",                               &["period_us", "Opened 9"])]
#[case::two_the_devices_refuse( "signal = { Lamp.channel = 8, Closed.device = 0 }",                      &["Lamp 8", "Closed"])]
// Nothing is said of the signals that such a problem takes along.
#[case::block_on_a_device_with_a_wrong_signal("signal.Lamp.sticky = true\nfunction.Valves = { type = 'mutually_exclusive', members = ['Close', 'Open'] }", &["Lamp sticky"])]
#[case::block_on_a_device_that_refuses("signal.Lamp.channel = 8\nfunction.Valves = { type = 'mutually_exclusive', members = ['Close', 'Open'] }", &["Lamp 8"])]
#[case::block_on_an_unknown_model("device = [{ position = 0, model = 'EK1100' }, { position = 1, model = 'EL1008' }, { position = 2, model = 'EL2009' }, { position = 3, model = 'EL4002' }]\nfunction.Valves = { type = 'mutually_exclusive', members = ['Close', 'Open'] }", &["EL2009"])]
// How a signal is shown.
#[case::active_low_number(      "signal.Light.active_low = true",                                        &["Light active_low"])]
#[case::active_low_no_level(    "signal.Opened.active_low = 1",                                          &["Opened active_low"])]
#[case::scale_of_a_level(       "signal.Lamp.scale = { unit = 'V', device = 2 }",                        &["Lamp scale"])]
#[case::scale_unknown_key(      "signal.Light.scale = { unit = 'V', device = 3000, offset = 1 }",        &["Light offset"])]
#[case::scale_reversed(         "signal.Light.scale = { unit = 'V', device = 3000, reversed = true }",   &["Light reversed"])]
#[case::scale_device_zero(      "signal.Light.scale = { unit = 'V', device = 0 }",                       &["Light scale.device"])]
#[case::scale_device_too_large( "signal.Light.scale = { unit = 'V', device = 3000000000 }",              &["Light scale.device"])]
#[case::scale_units_zero(       "signal.Light.scale = { unit = 'V', device = 3000, units = 0 }",         &["Light scale.units"])]
#[case::scale_units_negative(   "signal.Light.scale = { unit = 'V', device = 3000, units = -3 }",        &["Light scale.units"])]
#[case::scale_units_too_large(  "signal.Light.scale = { unit = 'V', device = 3000, units = 5000000000 }", &["Light scale.units"])]
#[case::scale_without_unit(     "signal.Light.scale = { device = 2 }",                                   &["Light unit"])]
#[case::scale_of_nothing(       "signal.Light.scale = { unit = '%' }",                                   &["Light scale"])]
#[case::scale_only_units(       "signal.Light.scale = { unit = '%', units = 2 }",                        &["Light scale"])]
#[case::scale_ratio_and_points( "signal.Light.scale = { unit = '%', device = 2, points = [[0, 0], [1, 1]] }", &["Light scale"])]
#[case::scale_units_and_points( "signal.Light.scale = { unit = '%', units = 2, points = [[0, 0], [1, 1]] }", &["Light scale"])]
#[case::scale_one_point(        "signal.Light.scale = { unit = '%', points = [[0, 0]] }",                &["Light points"])]
#[case::scale_points_turn_back( "signal.Light.scale = { unit = '%', points = [[0, 0], [1, 1], [2, 0]] }", &["Light points"])]
#[case::limits_unknown_key(     "signal.Light.limits.value = { most = 5 }",                              &["Light most"])]
#[case::limits_of_no_quantity(  "signal.Light.limits.brightness = { max = 5 }",                          &["Light brightness"])]
#[case::limits_of_an_axis(      "signal.Light.limits.position = { max = 5 }",                            &["Light Position"])]
// The server's own tables.
#[case::no_room_for_a_command(  "realtime.max_commands_per_period = 0",                                  &["nonzero"])]
#[case::no_period_to_fall_behind("realtime.max_unprocessed_periods = 0",                                 &["nonzero"])]
#[case::no_room_for_a_request(  "realtime.mailbox_requests = 0",                                         &["nonzero"])]
// The function blocks.
#[case::block_without_type(     "function.Valves.members = ['Close', 'Open']",                           &["Valves type"])]
#[case::block_of_unknown_type(  "function.LampLatch = { type = 'latch', output = 'Lamp' }",              &["LampLatch latch"])]
#[case::block_unknown_key(      "function.Valves = { type = 'mutually_exclusive', members = ['Close', 'Open'], sticky = true }", &["Valves sticky"])]
#[case::block_unknown_signal(   "function.Valves = { type = 'mutually_exclusive', members = ['Close', 'Opne'] }", &["Valves Opne"])]
#[case::fallback_level_number(  "function.Quiet = { type = 'fallback', quiet_ms = 5, set.Close = 5 }",   &["Quiet Close"])]
#[case::fallback_level_word(    "function.Quiet = { type = 'fallback', quiet_ms = 5, set.Close = 'release' }", &["Quiet"])]
#[case::fallback_number_level(  "function.Quiet = { type = 'fallback', quiet_ms = 5, set.Light = true }", &["Quiet Light"])]
#[case::fallback_count_float(   "function.Quiet = { type = 'fallback', quiet_ms = 5, set.Light = 0.5 }", &["Quiet Light"])]
#[case::fallback_whole_float(   "function.Quiet = { type = 'fallback', quiet_ms = 5, set.Light = 40.0 }", &["Quiet Light"])]
#[case::fallback_set_input(     "function.Quiet = { type = 'fallback', quiet_ms = 5, set.Closed = false }", &["Quiet Closed"])]
#[case::fallback_hold_input(    "function.Quiet = { type = 'fallback', quiet_ms = 5, hold = ['Closed'] }", &["Quiet Closed"])]
#[case::fallback_set_unknown(   "function.Quiet = { type = 'fallback', quiet_ms = 5, set.Clsoe = false }", &["Quiet Clsoe"])]
#[case::fallback_hold_unknown(  "function.Quiet = { type = 'fallback', quiet_ms = 5, hold = ['Clsoe'] }", &["Quiet Clsoe"])]
#[case::fallback_set_and_held(  "function.Quiet = { type = 'fallback', quiet_ms = 5, set.Close = false, hold = ['Close'] }", &["Quiet Close"])]
#[case::fallback_stops_a_level( "function.Quiet = { type = 'fallback', quiet_ms = 5, stop = ['Close'] }", &["Close"])]
fn a_file_with_a_problem_does_not_start_and_the_problem_names_what_it_is_about(
    #[case] stated: &str,
    #[case] named: &[&str],
) {
    assert_each_is_named(&problems(stated, |_| ()), named);
}

/// Makes no number of anything.
struct Undefined;

impl Conversion<f64> for Undefined {
    fn from_device(&self, _: f64) -> f64 {
        f64::NAN
    }

    fn to_device(&self, _: f64) -> f64 {
        f64::NAN
    }
}

fn per_volt() -> Scale {
    Scale::new(NonZeroI32::new(3000).unwrap(), "V")
}

/// States these limits of the light's counts.
fn limit_the_light(config: &mut Config, limits: Limits) {
    let light = config.integer_output("Light");
    config.limit(light, Quantity::Value, limits);
}

/// Has the light's counts in volts.
fn convert_the_light(config: &mut Config) {
    let light = config.float_output("Light");
    config.convert(light, per_volt());
}

/// Each row states something in the clamp's file, and then something in its code.
#[rstest]
#[case::nothing_wrong("", |_: &mut Config| (), &[])]
#[case::names_and_kinds_of_handles(
    "",
    |config: &mut Config| {
        config.output("Nope");
        config.output("Closed");
        config.integer_output("Lamp");
    },
    &["Nope", "Closed", "Lamp"],
)]
#[case::float_handle_of_counts("", |config: &mut Config| _ = config.float_output("Light"), &["Light"])]
#[case::integer_handle_before_a_conversion(
    "",
    |config: &mut Config| {
        config.integer_output("Light");
        convert_the_light(config);
    },
    &["Light"],
)]
#[case::integer_handle_after_a_conversion(
    "",
    |config: &mut Config| {
        convert_the_light(config);
        config.integer_output("Light");
    },
    &["Light"],
)]
#[case::second_conversion(
    "",
    |config: &mut Config| {
        let opened = config.input("Opened");
        config.convert(opened, Inverted);
    },
    &["Opened"],
)]
#[case::scale_in_file_and_code("signal.Light.scale = { unit = 'V', device = 3000 }", convert_the_light, &["Light"])]
#[case::conversion_of_a_virtual_signal(
    "",
    |config: &mut Config| {
        config.virtual_signal("Busy", false).read_only();
        let busy = config.input("Busy");
        config.convert(busy, Inverted);
    },
    &["Busy"],
)]
#[case::conversion_without_a_number(
    "",
    |config: &mut Config| {
        let light = config.float_output("Light");
        config.convert(light, Undefined);
    },
    &["Light"],
)]
#[case::limits_stated_twice(
    "",
    |config: &mut Config| {
        limit_the_light(config, Limits::between(0, 10));
        limit_the_light(config, Limits::between(0, 5));
    },
    &["Light"],
)]
#[case::limits_in_file_and_code(
    "signal.Light.limits.value = { max = 5 }",
    |config: &mut Config| limit_the_light(config, Limits::between(0, 4)),
    &["Light"],
)]
#[case::limits_beyond_the_devices(
    "",
    |config: &mut Config| limit_the_light(config, Limits { min: Some(f64::from(i16::MAX) + 1.0), max: None }),
    &["Light"],
)]
#[case::first_value_outside_its_limits(
    "",
    |config: &mut Config| {
        let number = config.virtual_signal("Number", 11).read_only();
        config.limit(number, Quantity::Value, Limits::between(0, 10));
    },
    &["Number"],
)]
#[case::limits_of_a_quantity_it_has_not(
    "",
    |config: &mut Config| {
        let number = config.virtual_signal("Number", 0).read_only();
        config.limit(number, Quantity::Speed, Limits::between(0, 10));
    },
    &["Number Speed"],
)]
#[case::limit_that_is_no_number(
    "",
    |config: &mut Config| {
        let number = config.virtual_signal("Number", 0.0).client_writable();
        config.limit(number, Quantity::Value, Limits::between(0, f64::NAN));
    },
    &["Number"],
)]
fn a_configuration_with_a_problem_does_not_start_and_the_problem_names_what_it_is_about(
    #[case] stated: &str,
    #[case] code: fn(&mut Config),
    #[case] named: &[&str],
) {
    assert_each_is_named(&problems(stated, code), named);
}
