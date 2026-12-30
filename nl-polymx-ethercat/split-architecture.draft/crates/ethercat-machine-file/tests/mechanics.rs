//! What a signal's table states of the machine's mechanics: a unit with its scale, and limits.
//! On the clamp's light, a number the terminal takes as counts.

mod common;

use common::{CLAMP, EL4002, Rig, devices};
use ethercat_machine_file::{Machine, StatedScale};
use ethercat_port::{Limits, Outcome, Quantity, Reason, TargetInfo, TargetKind, Value};
use ethercat_realtime::{Config, Conversion, Scale, StartError, build, SimBus};
use std::num::{NonZeroI32, NonZeroU32};

/// The light's table in the clamp's file.
const LIGHT: &str = "[signal.Light]\ndevice = 3\nkind = \"number\"\nchannel = 1\n";
/// The terminal's counts per volt, as this test's machine has it.
const COUNTS_PER_VOLT: i32 = 3000;

/// The clamp's file with more keys in the light's table.
fn with_light(keys: &str) -> String {
    assert!(CLAMP.contains(LIGHT));
    CLAMP.replace(LIGHT, &format!("{LIGHT}{keys}"))
}

fn in_volts() -> String {
    with_light(&format!("unit = \"V\"\nscale = {{ device = {COUNTS_PER_VOLT} }}\n"))
}

fn per_volt() -> Scale {
    Scale::new(NonZeroI32::new(COUNTS_PER_VOLT).unwrap(), "V")
}

fn light(rig: &Rig) -> TargetInfo {
    let description = &rig.port.description;
    description.targets[usize::from(description.target("Light").unwrap())].clone()
}

/// The counts the terminal's second channel carries.
fn counts(rig: &Rig) -> i32 {
    let outputs = rig.sim.outputs(EL4002);
    i16::from_le_bytes([outputs[2], outputs[3]]).into()
}

/// Writes the light and gives it the periods to reach its terminal.
fn set(rig: &mut Rig, value: f64) -> Option<Outcome> {
    let id = rig.send("Light", Value::Number(Some(value)));
    rig.steps(2);
    rig.outcome(id)
}

fn problems(config: Config) -> Vec<String> {
    let (bus, _sim) = SimBus::with_ring(common::clamp_ring(), config.period());
    match build(config, bus, &Default::default()) {
        Err(StartError::Config(problems)) => problems,
        Err(other) => panic!("{other}"),
        Ok(_) => Vec::new(),
    }
}

#[test]
fn a_number_with_a_scale_takes_decimals_in_its_unit_and_reaches_the_device_scaled() {
    let mut rig = Rig::new(devices(&in_volts()));
    rig.step();
    let id = rig.send("Light", Value::Number(Some(7.5)));
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(f64::from(counts(&rig)), 7.5 * f64::from(COUNTS_PER_VOLT));
    assert_eq!((light(&rig).kind, light(&rig).writable), (TargetKind::Number, true));
    assert_eq!(rig.reading("Light").value, Value::Number(Some(7.5)));
    assert_eq!(light(&rig).unit.as_deref(), Some("V"));
}

#[test]
fn every_change_of_a_number_written_through_a_scale_is_an_event() {
    let mut rig = Rig::new(devices(&in_volts()));
    rig.step();
    let written = [7.5, 7.4].map(|volts| Value::Number(Some(volts)));
    for volts in written {
        rig.send("Light", volts);
        rig.steps(2);
    }
    assert_eq!(rig.changes("Light"), written);
}

#[test]
fn the_devices_range_is_described_in_the_scales_unit_and_a_value_beyond_it_is_rejected() {
    let in_counts = light(&Rig::new(devices(CLAMP))).limits_of(Quantity::Value).unwrap();
    let mut rig = Rig::new(devices(&in_volts()));
    let highest = in_counts.max.unwrap() / f64::from(COUNTS_PER_VOLT);
    let shown = Limits::between(in_counts.min.unwrap(), highest);
    assert_eq!(light(&rig).limits_of(Quantity::Value), Some(shown));
    rig.step();
    let beyond = rig.send("Light", Value::Number(Some(highest + 0.01)));
    rig.steps(2);
    assert_eq!(rig.outcome(beyond), Some(Outcome::Rejected(Reason::OutOfRange)));
}

#[test]
fn a_scale_with_a_negative_device_turns_a_number_and_its_range_round() {
    let reversed = format!("unit = \"V\"\nscale = {{ device = -{COUNTS_PER_VOLT} }}\n");
    let mut rig = Rig::new(devices(&with_light(&reversed)));
    let range = light(&rig).limits_of(Quantity::Value).unwrap();
    assert_eq!(range.max, Some(0.0));
    assert!(range.min.unwrap() < 0.0, "{range:?}");
    rig.step();
    let id = rig.send("Light", Value::Number(Some(-7.0)));
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(counts(&rig), 7 * COUNTS_PER_VOLT);
}

#[test]
fn limits_in_a_signals_table_are_in_the_signals_unit() {
    let keys = format!("unit = \"V\"\nscale = {{ device = {COUNTS_PER_VOLT} }}\nlimits.value = {{ max = 5 }}\n");
    let mut rig = Rig::new(devices(&with_light(&keys)));
    assert_eq!(light(&rig).limits_of(Quantity::Value).and_then(|limits| limits.max), Some(5.0));
    rig.step();
    let (at, above) = (rig.send("Light", Value::Number(Some(5.0))), rig.send("Light", Value::Number(Some(5.01))));
    rig.steps(2);
    assert_eq!(rig.outcome(at), Some(Outcome::Applied));
    assert_eq!(rig.outcome(above), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(counts(&rig), 5 * COUNTS_PER_VOLT);
}

#[test]
fn limits_in_the_file_are_in_the_unit_of_a_scale_given_in_code_after_the_load() {
    let mut config = devices(&with_light("limits.value = { max = 5 }\n"));
    let output = config.number_output("Light");
    config.convert(output, per_volt());
    let mut rig = Rig::new(config);
    assert_eq!(light(&rig).limits_of(Quantity::Value).and_then(|limits| limits.max), Some(5.0));
    assert_eq!(light(&rig).unit.as_deref(), Some("V"));
    rig.step();
    let (at, above) = (rig.send("Light", Value::Number(Some(5.0))), rig.send("Light", Value::Number(Some(5.01))));
    rig.steps(2);
    assert_eq!(rig.outcome(at), Some(Outcome::Applied));
    assert_eq!(rig.outcome(above), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(counts(&rig), 5 * COUNTS_PER_VOLT);
}

#[test]
fn a_scale_reads_into_the_signal_with_its_unit_its_ratio_and_its_direction() {
    let keys = "unit = \"deg\"\nscale = { device = -7, units = 3 }\n";
    let machine = Machine::parse(&with_light(keys)).unwrap();
    let light = machine.signals.iter().find(|signal| signal.name == "Light").unwrap();
    let counting_down = Scale::ratio(NonZeroI32::new(-7).unwrap(), NonZeroU32::new(3).unwrap(), "deg");
    assert_eq!(light.scale, Some(StatedScale::Ratio(counting_down)));
}

#[test]
fn a_unit_without_a_scale_and_a_scale_without_a_unit_are_refused() {
    assert!(Machine::parse(&with_light("unit = \"V\"\n")).is_err());
    assert!(Machine::parse(&with_light("scale = { device = 3000 }\n")).is_err());
}

#[test]
fn a_key_a_scale_or_a_limit_does_not_have_is_refused() {
    for keys in [
        "unit = \"V\"\nscale = { device = 3000, offset = 1 }\n",
        "unit = \"V\"\nscale = { device = 3000, reversed = true }\n",
        "limits.value = { most = 5 }\n",
        "limits.brightness = { max = 5 }\n",
    ] {
        assert!(Machine::parse(&with_light(keys)).is_err(), "{keys}");
    }
}

/// What the load reports of the light's table with this scale.
fn problems_of_scale(scale: &str) -> Vec<String> {
    let keys = format!("unit = \"V\"\nscale = {scale}\n");
    let ethercat_machine_file::LoadError(problems) = Machine::parse(&with_light(&keys)).err().expect("refused");
    problems
}

#[test]
fn a_scale_whose_device_is_zero_is_refused_naming_the_signal_and_the_key() {
    let problems = problems_of_scale("{ device = 0 }");
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Light") && problems[0].contains("scale.device"), "{problems:?}");
}

#[test]
fn a_scale_whose_units_are_zero_or_negative_is_refused_naming_the_signal_and_the_key() {
    for units in [0, -3] {
        let problems = problems_of_scale(&format!("{{ device = 3000, units = {units} }}"));
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("Light") && problems[0].contains("scale.units"), "{problems:?}");
    }
}

#[test]
fn a_scale_whose_numbers_32_bits_do_not_hold_is_refused() {
    assert_eq!(problems_of_scale("{ device = 3000000000 }").len(), 1);
    assert_eq!(problems_of_scale("{ device = 3000, units = 5000000000 }").len(), 1);
}

#[test]
fn a_scale_on_a_level_is_a_configuration_problem() {
    let lamp = "[signal.Lamp]\ndevice = 2\nchannel = 7\n";
    assert!(CLAMP.contains(lamp));
    let scaled = CLAMP.replace(lamp, &format!("{lamp}unit = \"V\"\nscale = {{ device = 2 }}\n"));
    let problems = problems(devices(&scaled));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Lamp"), "{problems:?}");
}

#[test]
fn limits_of_a_quantity_the_signal_does_not_have_are_a_configuration_problem() {
    let problems = problems(devices(&with_light("limits.position = { max = 5 }\n")));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Light"), "{problems:?}");
}

#[test]
fn a_scale_or_limits_stated_in_the_file_and_in_code_stop_the_start() {
    let mut config = devices(&in_volts());
    let light = config.number_output("Light");
    config.convert(light, per_volt());
    let twice = problems(config);
    assert_eq!(twice.len(), 1, "{twice:?}");

    let mut config = devices(&with_light("limits.value = { max = 5 }\n"));
    let light = config.number_output("Light");
    config.limit(light, Quantity::Value, Limits::between(0, 4));
    let twice = problems(config);
    assert_eq!(twice.len(), 1, "{twice:?}");
}

#[test]
fn a_function_that_took_a_number_before_it_got_its_scale_sets_and_reads_it_in_the_scales_unit() {
    let mut config = devices(CLAMP);
    let light = config.number_output("Light");
    let seen = config.virtual_signal("Seen", 0.0).read_only();
    config.on_cycle("Dims", move |io| {
        io.set(light, 7.5).unwrap();
        io.set(seen, io.read(light)).unwrap();
    });
    config.convert(light, per_volt());
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert_eq!(f64::from(counts(&rig)), 7.5 * f64::from(COUNTS_PER_VOLT));
    assert_eq!(rig.reading("Seen").value, Value::Number(Some(7.5)));
}

#[test]
fn a_limit_in_the_file_may_have_decimals() {
    let keys = format!("unit = \"V\"\nscale = {{ device = {COUNTS_PER_VOLT} }}\nlimits.value = {{ max = 4.5 }}\n");
    let mut rig = Rig::new(devices(&with_light(&keys)));
    rig.step();
    let (at, above) = (rig.send("Light", Value::Number(Some(4.5))), rig.send("Light", Value::Number(Some(4.6))));
    rig.steps(2);
    assert_eq!(rig.outcome(at), Some(Outcome::Applied));
    assert_eq!(rig.outcome(above), Some(Outcome::Rejected(Reason::OutOfRange)));
}

// -- conversions that are no ratio --

#[test]
fn a_scale_of_points_gives_a_number_the_values_and_the_limits_between_them() {
    let table = "unit = \"%\"\nscale = { points = [[0, 100], [16000, 80], [32767, 35]] }\n";
    let mut rig = Rig::new(devices(&with_light(table)));
    rig.step();
    assert_eq!(rig.reading("Light").value, Value::Number(Some(100.0)));
    assert_eq!(light(&rig).unit.as_deref(), Some("%"));
    assert_eq!(light(&rig).limits_of(Quantity::Value), Some(Limits::between(35, 100)));
    for (value, device) in [(35.0, 32767), (90.0, 8000)] {
        assert_eq!(set(&mut rig, value), Some(Outcome::Applied));
        assert_eq!(counts(&rig), device, "{value}");
    }
}

#[test]
fn a_scale_that_is_no_one_conversion_stops_the_loading() {
    let refused = [
        "{ }",
        "{ units = 2 }",
        "{ device = 2, points = [[0, 0], [1, 1]] }",
        "{ units = 2, points = [[0, 0], [1, 1]] }",
        "{ points = [[0, 0]] }",
        "{ points = [[0, 0], [1, 1], [2, 0]] }",
    ];
    for scale in refused {
        let text = with_light(&format!("unit = \"%\"\nscale = {scale}\n"));
        let problems = Machine::parse(&text).err().unwrap_or_else(|| panic!("{scale} loads")).0;
        assert!(problems.iter().any(|problem| problem.contains("Light")), "{scale}: {problems:?}");
    }
}

/// A machine's own conversion: the light's power, which is the square of its share of the range.
struct Power;

impl Conversion<f64> for Power {
    fn from_device(&self, device: f64) -> f64 {
        (device / 1000.0) * (device / 1000.0).abs()
    }

    fn to_device(&self, value: f64) -> f64 {
        value.signum() * value.abs().sqrt() * 1000.0
    }

    fn unit(&self) -> Option<&str> {
        Some("W")
    }
}

#[test]
fn a_number_takes_a_conversion_the_machine_writes_itself() {
    let mut config = devices(&with_light(""));
    let output = config.number_output("Light");
    config.convert(output, Power);
    config.limit(output, Quantity::Value, Limits::between(0, 25));
    let mut rig = Rig::new(config);
    rig.step();
    assert_eq!(set(&mut rig, 6.25), Some(Outcome::Applied));
    assert_eq!(counts(&rig), 2500);
    assert_eq!(rig.reading("Light").value, Value::Number(Some(6.25)));
    assert_eq!(light(&rig).unit.as_deref(), Some("W"));
    let beyond = set(&mut rig, 25.1);
    assert_eq!(beyond, Some(Outcome::Rejected(Reason::OutOfRange)));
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

#[test]
fn a_conversion_that_makes_no_number_of_a_limit_is_a_configuration_problem() {
    let mut config = devices(&with_light(""));
    let output = config.number_output("Light");
    config.convert(output, Undefined);
    let problems = problems(config);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Light"), "{problems:?}");
}
