//! What a machine cannot be started with, stated in its file or in its code. The start reports
//! every problem at once and names what each is about, before it touches the ring.

mod common;

use common::{Rig, assert_each_is_named, clamp_ring, clamp_stating, families};
use ethercat_machine_file::{FunctionBlockTypes, LoadError, Machine};
use ethercat_port::axis_part::MOVE_SPEED;
use ethercat_port::{AxisFeature, AxisState, Limits, Quantity, TargetId, Value};
use ethercat_realtime::{
    AxisSetup, AxisTargetSetup, Binder, Capabilities, Config, Conversion, Device, DeviceIo, Factory, Inverted, Local,
    RealtimeConfig, Scale, Signal, SimDevice, SimulatedFamily, StartError, TargetSetup, described,
};
use rstest::rstest;
use serde::Deserialize;
use std::num::NonZeroI32;
use std::time::Duration;

/// Drivers that do something with their signals that no terminal of the clamp does, each named
/// after it.
#[derive(Clone)]
struct Drivers;

const IGNORES: &str = "IGNORES";
const DECLARES_TWICE: &str = "DECLARES_TWICE";
const REFUSES: &str = "REFUSES";
const MEASURES: &str = "MEASURES";
const MOVES_AN_AXIS: &str = "MOVES_AN_AXIS";

#[derive(Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoKeys {}

/// The driver of one of those models.
#[derive(Clone)]
struct Driver(String);

impl Factory for Drivers {
    type Config = NoKeys;
    type Wiring = NoKeys;

    fn models(&self) -> Vec<&'static str> {
        vec![IGNORES, DECLARES_TWICE, REFUSES, MEASURES, MOVES_AN_AXIS]
    }

    fn bind(&self, model: &str, _: NoKeys, binder: &mut Binder<NoKeys>) -> Result<Box<dyn Device>, String> {
        let off = Value::Boolean(false);
        for entry in binder.entries() {
            match model {
                IGNORES => {}
                DECLARES_TWICE => _ = (binder.output(entry, off)?, binder.output(entry, off)?),
                MEASURES => _ = binder.input(entry, Value::Integer(0))?,
                MOVES_AN_AXIS => _ = binder.output(entry, Value::Axis(AxisState::NotHomed))?,
                _ => _ = binder.output(entry, off)?,
            }
        }
        Ok(Box::new(Driver(model.to_owned())))
    }
}

impl Device for Driver {
    fn configure(&mut self, _: Local, _: &TargetSetup) -> Result<(), String> {
        if self.0 == REFUSES { Err("refused".to_owned()) } else { Ok(()) }
    }

    fn configure_axis(&mut self, _: Local, _: &AxisTargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = &[AxisFeature::Positioning];
        Ok(capabilities)
    }

    fn decode(&mut self, _: &[u8], _: &mut DeviceIo) {}
}

/// No start of these tests gets as far as a ring with one of them.
impl SimulatedFamily for Drivers {
    fn simulated(&self, model: &str, _: &NoKeys) -> Result<Box<dyn SimDevice>, String> {
        Err(format!("{model} is not simulated"))
    }
}

/// Adds a device behind those of the clamp, with one signal, `Added`.
fn add(config: &mut Config, model: &str) -> TargetId {
    config.device(4, model, Drivers, NoKeys {}, vec![Signal::new("Added", NoKeys {})]);
    config.target("Added")
}

/// The problems the clamp has with `stated` in its file and `code` in its code; none where it
/// starts.
fn problems(stated: &str, code: fn(&mut Config)) -> Vec<String> {
    let machine = match Machine::parse(&clamp_stating(stated)) {
        Ok(machine) => machine,
        Err(LoadError(problems)) => return problems,
    };
    let configuration = || {
        let mut config = machine.config(&families().family(Drivers));
        machine.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
        code(&mut config);
        config
    };
    let problems = match Rig::start(configuration(), clamp_ring(), &RealtimeConfig::default()) {
        Ok(_) => Vec::new(),
        Err(StartError::Config(problems)) => problems,
        Err(other) => panic!("the start got as far as the ring: {other}"),
    };
    assert_eq!(
        described(configuration()).is_err(),
        !problems.is_empty(),
        "a machine with a problem has no description"
    );
    problems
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
#[case::position_left_out(      "device = [{ position = 1, model = 'EL1008' }, { position = 2, model = 'EL2008' }, { position = 3, model = 'EL4002' }]", &["positions"])]
#[case::position_twice(         "device = [{ position = 0, model = 'EK1100' }, { position = 1, model = 'EL1008' }, { position = 2, model = 'EL2008' }, { position = 3, model = 'EL4002' }, { position = 3, model = 'EL4002' }]", &["position 3 once", "positions count"])]
#[case::device_unknown_key(     "device = [{ position = 0, model = 'EK1100', length = 2 }, { position = 1, model = 'EL1008' }, { position = 2, model = 'EL2008' }, { position = 3, model = 'EL4002' }]", &["EK1100 length"])]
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
#[case::scale_point_infinite(   "signal.Light.scale = { unit = '%', points = [[0, 0], [1, inf]] }",      &["Light points"])]
#[case::scale_points_of_an_axis("device = [{ position = 0, model = 'MOVES_AN_AXIS' }, { position = 1, model = 'EL1008' }, { position = 2, model = 'EL2008' }, { position = 3, model = 'EL4002' }]\nsignal.Sled = { device = 0, scale = { unit = 'mm', points = [[0, 0], [1, 1]] } }", &["Sled scale"])]
#[case::setup_of_a_level(       "signal.Lamp.position_window = 5",                                       &["Lamp setup"])]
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
#[case::block_of_one_member(    "function.Valves = { type = 'mutually_exclusive', members = ['Close'] }",   &["Valves"])]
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
#[case::reading_handle_of_an_output("", |config: &mut Config| _ = config.input("Lamp"), &["Lamp"])]
#[case::no_period("", |config: &mut Config| *config = Config::new("clamp", Duration::ZERO), &["period"])]
#[case::device_out_of_ring_order(
    "",
    |config: &mut Config| config.device(1, IGNORES, Drivers, NoKeys {}, Vec::new()),
    &["IGNORES 1"],
)]
#[case::model_of_another_factory(
    "",
    |config: &mut Config| config.device(4, "EL1008", Drivers, NoKeys {}, Vec::new()),
    &["EL1008 4"],
)]
#[case::signal_without_use(
    "",
    |config: &mut Config| config.device(4, IGNORES, Drivers, NoKeys {}, vec![Signal::new("Added", NoKeys {})]),
    &["IGNORES Added"],
)]
#[case::signal_declared_twice(
    "",
    |config: &mut Config| config.device(4, DECLARES_TWICE, Drivers, NoKeys {}, vec![Signal::new("Added", NoKeys {})]),
    &["DECLARES_TWICE Added"],
)]
#[case::signal_its_driver_refuses("", |config: &mut Config| _ = add(config, REFUSES), &["Added refused"])]
#[case::setup_of_no_axis(
    "",
    |config: &mut Config| {
        let lamp = config.axis("Lamp");
        config.configure(lamp, AxisSetup::default());
    },
    // The handle is of another kind too.
    &["Lamp", "Lamp"],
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
#[case::limits_of_a_measurement(
    "",
    |config: &mut Config| {
        let measured = add(config, MEASURES);
        config.limit(measured, Quantity::Value, Limits::between(0, 5));
    },
    &["Added"],
)]
#[case::limits_of_a_move_setting_beyond_the_axis(
    "",
    |config: &mut Config| {
        add(config, MOVES_AN_AXIS);
        let (axis, setting) = (config.axis("Added"), config.float_output(&format!("Added.{MOVE_SPEED}")));
        config.limit(axis, Quantity::Speed, Limits::between(1, 10));
        config.limit(setting, Quantity::Value, Limits::between(20, 30));
    },
    &["Added.move_speed"],
)]
#[case::limits_that_leave_no_number(
    "",
    |config: &mut Config| {
        let number = config.virtual_signal("Number", 0).read_only();
        config.limit(number, Quantity::Value, Limits::between(10, 0));
    },
    &["Number"],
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
#[case::limit_without_end(
    "",
    |config: &mut Config| {
        let number = config.virtual_signal("Number", 0.0).client_writable();
        config.limit(number, Quantity::Value, Limits::between(0, f64::INFINITY));
    },
    &["Number"],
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
