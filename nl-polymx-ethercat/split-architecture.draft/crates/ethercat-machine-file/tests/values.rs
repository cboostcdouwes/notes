//! A value on its way between the wire and whoever reads or sets it: with the polarity, the scale and the limits its machine states for it.

mod common;

use common::{EL2008, EL4002, Rig, clamp, clamp_stating, devices, set_input};
use ethercat_port::{Limits, Outcome, Quantity, Reason, Value};
use ethercat_realtime::{Config, Conversion, Scale};
use rstest::rstest;
use std::num::NonZeroI32;

/// Sets the signal as a client, and gives the next exchange the time to carry it.
fn set(rig: &mut Rig, name: &str, value: Value) -> Result<(), Reason> {
    let id = rig.send(name, value);
    rig.steps(2);
    match rig.outcome(id).expect("an exchange carried it") {
        Outcome::Applied => Ok(()),
        Outcome::Rejected(why) => Err(why),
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

fn in_volts(config: &mut Config) {
    let light = config.float_output("Light");
    config.convert(light, Scale::new(NonZeroI32::new(3000).unwrap(), "V"));
}

fn in_watts(config: &mut Config) {
    let light = config.float_output("Light");
    config.convert(light, Power);
}

const HIGHEST: f64 = i16::MAX as f64;

/// The clamp's light, whose terminal takes 0 to 32767 counts. Each row is what the file and the
/// code state of it, its unit and limits as described, and values with the counts that reach the
/// terminal.
#[rustfmt::skip]
#[rstest]
#[case::as_it_is(         "",                                                                       |_: &mut Config| (), None,        (0.0, HIGHEST),               &[(16384.0, 16384)])]
#[case::limits(           "limits.value = { min = -1, max = 1000 }",                                |_: &mut Config| (), None,        (0.0, 1000.0),                &[(1000.0, 1000)])]
#[case::scale(            "scale = { unit = 'V', device = 3000 }",                                  |_: &mut Config| (), Some("V"),   (0.0, HIGHEST / 3000.0),      &[(7.5, 22500), (7.4, 22200)])]
#[case::scale_reversed(   "scale = { unit = 'V', device = -3000 }",                                 |_: &mut Config| (), Some("V"),   (-HIGHEST / 3000.0, 0.0),     &[(-7.0, 21000)])]
#[case::scale_of_a_ratio( "scale = { unit = 'deg', device = -7, units = 3 }",                       |_: &mut Config| (), Some("deg"), (-HIGHEST * 3.0 / 7.0, 0.0),  &[(-3.0, 7)])]
#[case::scale_and_limits( "scale = { unit = 'V', device = 3000 }\nlimits.value = { max = 4.5 }",    |_: &mut Config| (), Some("V"),   (0.0, 4.5),                   &[(4.5, 13500)])]
#[case::points(           "scale = { unit = '%', points = [[0, 100], [16000, 80], [32767, 35]] }",  |_: &mut Config| (), Some("%"),   (35.0, 100.0),                &[(35.0, 32767), (90.0, 8000)])]
#[case::scale_in_code(    "limits.value = { max = 5 }",                                             in_volts,            Some("V"),   (0.0, 5.0),                   &[(5.0, 15000)])]
#[case::the_machines_own( "limits.value = { max = 25 }",                                            in_watts,            Some("W"),   (0.0, 25.0),                  &[(6.25, 2500)])]
fn a_number_reaches_its_terminal_as_stated_and_none_beyond_its_limits_does(
    #[case] light: &str,
    #[case] code: fn(&mut Config),
    #[case] unit: Option<&str>,
    #[case] (min, max): (f64, f64),
    #[case] values: &[(f64, i16)],
) {
    let mut config = devices(&clamp_stating(&format!("[signal.Light]\n{light}")));
    code(&mut config);
    let mut rig = common::started(config);
    let described = rig.described("Light");
    assert_eq!(described.unit.as_deref(), unit);
    assert_eq!(described.limits_of(Quantity::Value), Some(Limits { min: Some(min), max: Some(max) }));
    // A number with a unit has decimals.
    let (number, step): (fn(f64) -> Value, f64) = match unit {
        Some(_) => (|number| Value::Float(Some(number)), 0.01),
        None => (|number| Value::Integer(number as i64), 1.0),
    };
    let counts = |rig: &Rig| i16::from_le_bytes(rig.sim.outputs(EL4002)[2..].try_into().unwrap());

    rig.steps(2);
    for (value, expected) in values {
        assert_eq!(set(&mut rig, "Light", number(*value)), Ok(()), "{value}");
        assert_eq!((rig.reading("Light").value, counts(&rig)), (number(*value), *expected));
    }
    let changes: Vec<Value> = values.iter().map(|(value, _)| number(*value)).collect();
    assert_eq!(rig.changes("Light"), changes, "every change is an event");
    for (at, beyond) in [(min, min - step), (max, max + step)] {
        assert_eq!(set(&mut rig, "Light", number(at)), Ok(()), "{at}");
        let held = counts(&rig);
        assert_eq!(set(&mut rig, "Light", number(beyond)), Err(Reason::OutOfRange), "{beyond}");
        assert_eq!((rig.reading("Light").value, counts(&rig)), (number(at), held));
    }
}

const fn integer(number: i64) -> Value {
    Value::Integer(number)
}

const fn float(number: f64) -> Value {
    Value::Float(Some(number))
}

/// A number of a function block, with what it takes and what it refuses.
#[rstest]
#[case::integer(None, &[integer(i64::MIN), integer(i64::MAX)], &[])]
#[case::integer_with_limits(Some(Limits::between(0, 10)), &[integer(0), integer(10)], &[integer(-1), integer(11)])]
#[case::float(None, &[float(12.5), float(f64::MAX)], &[float(f64::NAN), float(f64::INFINITY)])]
#[case::float_with_limits(Some(Limits::between(0, 37.5)), &[float(37.5)], &[float(37.6), float(-0.1)])]
fn a_virtual_number_takes_every_value_of_its_kind_within_its_limits(
    #[case] limits: Option<Limits>,
    #[case] accepted: &[Value],
    #[case] refused: &[Value],
) {
    const NAME: &str = "Setpoint";
    let mut config = clamp();
    match accepted[0] {
        Value::Integer(_) => _ = config.virtual_signal(NAME, 5).client_writable(),
        _ => _ = config.virtual_signal(NAME, 1.5).client_writable(),
    }
    let target = config.target(NAME);
    limits.into_iter().for_each(|limits| config.limit(target, Quantity::Value, limits));
    let mut rig = common::started(config);
    assert_eq!(rig.described(NAME).limits_of(Quantity::Value), limits);
    rig.step();
    for value in accepted {
        assert_eq!(set(&mut rig, NAME, *value), Ok(()), "{value:?}");
        assert_eq!(rig.reading(NAME).value, *value);
    }
    let held = rig.reading(NAME).value;
    for value in refused {
        assert_eq!(set(&mut rig, NAME, *value), Err(Reason::OutOfRange), "{value:?}");
        assert_eq!(rig.reading(NAME).value, held, "{value:?}");
    }
}

#[rstest]
fn a_level_is_the_opposite_of_its_wire_where_it_is_active_low(#[values(false, true)] active_low: bool) {
    let shown = |wire: bool| Value::Boolean(wire != active_low);
    let mut rig = common::started(devices(&clamp_stating(&format!(
        "signal = {{ Opened.active_low = {active_low}, Lamp.active_low = {active_low} }}"
    ))));

    let mut changed = Vec::new();
    let mut before = false;
    for (period, wire) in (1..).zip([false, false, true, true, false]) {
        set_input(&rig, 1, 1, wire);
        rig.step();
        assert_eq!(rig.reading("Opened").value, shown(wire));
        if std::mem::replace(&mut before, wire) != wire {
            changed.push((shown(wire), period));
        }
    }
    let reported: Vec<_> = rig.changes("Opened").into_iter().zip(rig.change_periods("Opened")).collect();
    assert_eq!(reported, changed, "each change is one event, with its period");

    // Until it is set, an output's wire is low.
    let lamp = |rig: &Rig| (rig.sim.outputs(EL2008) != [0], rig.reading("Lamp").value);
    assert_eq!(lamp(&rig), (false, shown(false)));
    for wire in [true, false] {
        assert_eq!(set(&mut rig, "Lamp", shown(wire)), Ok(()));
        assert_eq!(lamp(&rig), (wire, shown(wire)));
    }
}
