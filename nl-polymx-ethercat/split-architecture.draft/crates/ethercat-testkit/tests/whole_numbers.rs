//! Integers from a client to a device and back: of 32 bits, with a sign and without one, and of
//! 64 bits. The device exists only in this test: it sends back what it was sent.

use ethercat_port::{Limits, Outcome, Quantity, Reason, TargetKind, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, Binder, Config, Device, DeviceIo, Factory, Identity, Local, Scale, Signal, SimDevice, StartError,
    check,
};
use ethercat_testkit::{Rig, ring};
use std::num::NonZeroI32;
use std::time::Duration;

const MODEL: &str = "ECHO";

/// The signals, in the order the device declares them.
const NAMES: [&str; 6] = ["Signed", "Unsigned", "Long", "SignedBack", "UnsignedBack", "LongBack"];
const SIGNED: Local = 0;
const UNSIGNED: Local = 1;
const LONG: Local = 2;
const SIGNED_BACK: Local = 3;
const UNSIGNED_BACK: Local = 4;
const LONG_BACK: Local = 5;
/// The bytes of the three, one behind the other.
const IMAGE: usize = 16;

#[derive(Clone)]
struct EchoFactory;
#[derive(Clone, Default)]
struct Echo {
    signed: i32,
    unsigned: u32,
    long: i64,
}

impl Factory for EchoFactory {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn is(&self, model: &str, found: &Identity) -> bool {
        found.name == model
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        let zero = Value::Integer(0);
        for (local, entry) in (0..).zip(binder.entries()) {
            match local {
                SIGNED | UNSIGNED | LONG => binder.output(entry, zero)?,
                _ => binder.input(entry, zero)?,
            };
        }
        Ok(Box::new(Echo::default()))
    }
}

impl Device for Echo {
    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        let (signed, rest) = inputs.split_at(4);
        let (unsigned, long) = rest.split_at(4);
        io.set(SIGNED_BACK, Value::Integer(i32::from_le_bytes(signed.try_into().unwrap()).into()));
        io.set(UNSIGNED_BACK, Value::Integer(u32::from_le_bytes(unsigned.try_into().unwrap()).into()));
        io.set(LONG_BACK, Value::Integer(i64::from_le_bytes(long.try_into().unwrap())));
        for output in [SIGNED, UNSIGNED, LONG] {
            io.touch(output);
        }
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let number = value.integer()?;
        match target {
            SIGNED => self.signed = number.try_into().map_err(|_| Reason::OutOfRange)?,
            UNSIGNED => self.unsigned = number.try_into().map_err(|_| Reason::OutOfRange)?,
            _ => self.long = number,
        }
        io.set(target, value);
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        outputs[..4].copy_from_slice(&self.signed.to_le_bytes());
        outputs[4..8].copy_from_slice(&self.unsigned.to_le_bytes());
        outputs[8..].copy_from_slice(&self.long.to_le_bytes());
    }
}

/// Holds the bytes it was sent last.
struct SimEcho([u8; IMAGE]);

impl SimDevice for SimEcho {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.to_owned(), vendor: 0, product: 0, revision: 0 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (IMAGE, IMAGE)
    }

    fn sdo_read(&mut self, _: u16, _: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], _: Duration) {
        self.0.copy_from_slice(outputs);
        inputs.copy_from_slice(outputs);
    }
}

fn config() -> Config {
    let mut config = Config::new("echo", Duration::from_millis(1));
    config.device(0, MODEL, EchoFactory, (), NAMES.map(|name| Signal::new(name, ())).to_vec());
    config
}

fn started(config: Config) -> Rig {
    let mut rig = Rig::new(config, ring![SimEcho([0; IMAGE])]);
    rig.step();
    rig
}

fn name(local: Local) -> &'static str {
    NAMES[usize::from(local)]
}

/// The bytes the device was sent for its numbers: with a sign, without one, and of 64 bits.
fn sent(rig: &Rig) -> ([u8; 4], [u8; 4], [u8; 8]) {
    let bytes = rig.sim.with_device::<SimEcho, _>(0, |echo| echo.0);
    let (signed, rest) = bytes.split_at(4);
    let (unsigned, long) = rest.split_at(4);
    (signed.try_into().unwrap(), unsigned.try_into().unwrap(), long.try_into().unwrap())
}

fn command(rig: &mut Rig, local: Local, value: Value) -> Option<Outcome> {
    let outcome = rig.command(name(local), value);
    rig.step();
    outcome
}

fn reads(rig: &Rig, locals: [Local; 2]) -> [Value; 2] {
    locals.map(|local| rig.reading(name(local)).value)
}

#[test]
fn every_integer_a_device_holds_reaches_it_and_comes_back_as_it_is() {
    let mut rig = started(config());
    for number in [i32::MIN, i32::MIN + 1, -1, 0, i32::MAX - 1, i32::MAX] {
        let value = Value::Integer(number.into());
        assert_eq!(command(&mut rig, SIGNED, value), Some(Outcome::Applied), "{number}");
        assert_eq!(sent(&rig).0, number.to_le_bytes());
        assert_eq!(reads(&rig, [SIGNED, SIGNED_BACK]), [value; 2]);
    }
    for number in [0, i32::MAX as u32, 1 << 31, u32::MAX - 1, u32::MAX] {
        let value = Value::Integer(number.into());
        assert_eq!(command(&mut rig, UNSIGNED, value), Some(Outcome::Applied), "{number}");
        assert_eq!(sent(&rig).1, number.to_le_bytes());
        assert_eq!(reads(&rig, [UNSIGNED, UNSIGNED_BACK]), [value; 2]);
    }
    // Between the ends a number an `f64` does not hold.
    for number in [i64::MIN, i64::MIN + 1, (1 << 53) + 1, i64::MAX - 1, i64::MAX] {
        let value = Value::Integer(number);
        assert_eq!(command(&mut rig, LONG, value), Some(Outcome::Applied), "{number}");
        assert_eq!(sent(&rig).2, number.to_le_bytes());
        assert_eq!(reads(&rig, [LONG, LONG_BACK]), [value; 2]);
    }
}

#[test]
fn an_integer_the_devices_own_does_not_hold_is_out_of_range_and_changes_nothing() {
    let mut rig = started(config());
    command(&mut rig, SIGNED, Value::Integer(7));
    command(&mut rig, UNSIGNED, Value::Integer(8));
    let held = sent(&rig);
    for (local, beyond) in [
        (SIGNED, i64::from(i32::MAX) + 1),
        (SIGNED, i64::from(i32::MIN) - 1),
        // Its low 32 bits alone are 0.
        (SIGNED, 1 << 32),
        (UNSIGNED, -1),
        (UNSIGNED, i64::from(u32::MAX) + 1),
        (UNSIGNED, i64::MAX),
    ] {
        let outcome = command(&mut rig, local, Value::Integer(beyond));
        assert_eq!(outcome, Some(Outcome::Rejected(Reason::OutOfRange)), "{beyond}");
        assert_eq!(sent(&rig), held, "{beyond}");
    }
}

#[test]
fn an_integer_beyond_a_devices_limits_is_out_of_range_also_where_its_limit_as_a_float_is_the_next_number() {
    let mut config = config();
    let long = config.integer_output(name(LONG));
    let highest = 9_223_372_036_854_774_784;
    config.limit(long, Quantity::Value, Limits { min: None, max: Some(highest as f64) });
    let mut rig = started(config);
    let beyond = command(&mut rig, LONG, Value::Integer(i64::MAX));
    assert_eq!(beyond, Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(command(&mut rig, LONG, Value::Integer(highest)), Some(Outcome::Applied));
}

#[test]
fn a_value_of_another_kind_is_refused_and_no_number_is_made_one_of_the_targets_kind() {
    let mut config = config();
    let scaled = config.float_output(name(UNSIGNED));
    config.convert(scaled, per_metre());
    config.virtual_signal("Count", 0).client_writable();
    config.virtual_signal("Level", 0.0).client_writable();
    config.virtual_signal("Lamp", false).client_writable();
    let mut rig = started(config);
    let (level, integer, float) = (Value::Boolean(true), Value::Integer(40), Value::Float(Some(40.0)));
    for (target, taken) in
        [(name(SIGNED), integer), (name(UNSIGNED), float), ("Count", integer), ("Level", float), ("Lamp", level)]
    {
        for value in [level, integer, float, Value::Float(None)] {
            let expected = match value == taken {
                true => Outcome::Applied,
                false => Outcome::Rejected(Reason::WrongValueKind),
            };
            assert_eq!(rig.command(target, value), Some(expected), "{value:?} for {target}");
        }
    }
}

const PER_METRE: i32 = 1000;

fn per_metre() -> Scale {
    Scale::new(NonZeroI32::new(PER_METRE).unwrap(), "m")
}

#[test]
fn a_float_through_a_scale_reaches_the_whole_range_of_the_devices_own_and_nothing_beyond_it() {
    let mut config = config();
    for local in [SIGNED, UNSIGNED] {
        let output = config.float_output(name(local));
        config.convert(output, per_metre());
    }
    let mut rig = started(config);
    let metres = |counts: f64| Value::Float(Some(counts / f64::from(PER_METRE)));
    let (highest, highest_unsigned) = (f64::from(i32::MAX), f64::from(u32::MAX));
    assert_eq!(command(&mut rig, SIGNED, metres(highest)), Some(Outcome::Applied));
    assert_eq!(command(&mut rig, UNSIGNED, metres(highest_unsigned)), Some(Outcome::Applied));
    let ends = (i32::MAX.to_le_bytes(), u32::MAX.to_le_bytes(), [0; 8]);
    assert_eq!(sent(&rig), ends);
    for (local, beyond) in [
        (SIGNED, metres(highest + 1.0)),
        (UNSIGNED, metres(highest_unsigned + 1.0)),
        (UNSIGNED, metres(-1.0)),
        (SIGNED, Value::Float(Some(f64::MAX))),
    ] {
        let outcome = command(&mut rig, local, beyond);
        assert_eq!(outcome, Some(Outcome::Rejected(Reason::OutOfRange)), "{beyond:?}");
        assert_eq!(sent(&rig), ends, "{beyond:?}");
    }
}

#[test]
fn a_float_handle_sets_and_reads_a_signal_with_a_conversion_whichever_of_the_two_came_first() {
    let mut config = config();
    let before = config.float_output(name(SIGNED));
    let converted = config.float_output(name(SIGNED));
    config.convert(converted, per_metre());
    let after = config.float_output(name(SIGNED));
    let back = config.float_input(name(SIGNED_BACK));
    config.convert(back, per_metre());
    let seen = config.virtual_signal("Seen", 0.0).read_only();
    config.on_cycle("Both", move |io| {
        io.set(before, 1.5).unwrap();
        assert_eq!(io.read(after), 1.5);
        io.set(seen, io.read(back).unwrap_or_default()).unwrap();
    });
    let mut rig = started(config);
    rig.steps(2);
    assert_eq!(sent(&rig).0, 1500_i32.to_le_bytes());
    assert_eq!(rig.reading("Seen").value, Value::Float(Some(1.5)));
    let described = &rig.port.description.targets[usize::from(rig.port.description.target(name(SIGNED)).unwrap())];
    assert_eq!(described.kind, TargetKind::Float);
}

/// The problems of a configuration, which the start reports before it touches the bus.
fn problems(config: Config) -> Vec<String> {
    match check(config) {
        Err(StartError::Config(problems)) => problems,
        other => panic!("not refused for its configuration: {other:?}"),
    }
}

#[test]
fn an_integer_handle_of_a_signal_with_a_conversion_stops_the_start_whichever_of_the_two_came_first() {
    let attach = |config: &mut Config| {
        let converted = config.float_output(name(SIGNED));
        config.convert(converted, per_metre());
    };
    let mut handle_first = config();
    handle_first.integer_output(name(SIGNED));
    attach(&mut handle_first);
    let mut conversion_first = config();
    attach(&mut conversion_first);
    conversion_first.integer_output(name(SIGNED));
    for config in [handle_first, conversion_first] {
        let problems = problems(config);
        assert!(problems.len() == 1 && problems[0].contains(name(SIGNED)), "{problems:?}");
    }
}

#[test]
fn a_float_handle_of_an_integer_without_a_conversion_stops_the_start() {
    let mut config = config();
    config.float_output(name(SIGNED));
    config.float_input(name(LONG_BACK));
    let problems = problems(config);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].contains(name(SIGNED)) && problems[1].contains(name(LONG_BACK)), "{problems:?}");
}
