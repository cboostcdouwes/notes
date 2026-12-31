//! An analog input through the cycle: its counts are an integer, and a float with a conversion.
//! Its device exists only in this test: no terminal driver declares one yet.

use ethercat_port::{Limits, Outcome, Quantity, Reason, TargetKind, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, Binder, Config, Device, DeviceIo, Factory, Identity, Scale, Signal, SimDevice,
};
use ethercat_testkit::{Rig, ring};
use std::num::NonZeroI32;
use std::time::Duration;

const MODEL: &str = "GAUGE";
/// What the gauge can measure, in counts.
const RANGE: Limits = Limits { min: Some(0.0), max: Some(10_000.0) };

/// One analog input, as two bytes of process data.
#[derive(Clone)]
struct GaugeFactory;
#[derive(Clone)]
struct Gauge;

impl Factory for GaugeFactory {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn is(&self, model: &str, found: &Identity) -> bool {
        found.name == model
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            let counts = binder.input(entry, Value::Integer(0))?;
            binder.limit(counts, Quantity::Value, RANGE);
        }
        Ok(Box::new(Gauge))
    }
}

impl Device for Gauge {
    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        io.set(0, Value::Integer(i16::from_le_bytes([inputs[0], inputs[1]]).into()));
    }
}

struct SimGauge {
    counts: i16,
}

impl SimDevice for SimGauge {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.to_owned(), vendor: 0, product: 0, revision: 0 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (2, 0)
    }

    fn sdo_read(&mut self, _: u16, _: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, _: &[u8], inputs: &mut [u8], _: Duration) {
        inputs.copy_from_slice(&self.counts.to_le_bytes());
    }
}

const LEVEL: &str = "Level";
const SEEN: &str = "LevelSeen";
/// The counts the function looks for.
const MARK: i16 = 1234;

/// A gauge at ring position 0, and a virtual signal that is on while a function reads the mark.
fn gauge() -> Rig {
    let mut config = Config::new("gauge", Duration::from_millis(1));
    config.device(0, MODEL, GaugeFactory, (), vec![Signal::new(LEVEL, ())]);
    let level = config.integer_input(LEVEL);
    let seen = config.virtual_signal(SEEN, false).read_only();
    config.on_cycle(SEEN, move |io| io.set(seen, io.read(level) == Some(MARK.into())));
    Rig::new(config, ring![SimGauge { counts: 0 }])
}

fn set(rig: &Rig, counts: i16) {
    rig.sim.with_device::<SimGauge, _>(0, |gauge| gauge.counts = counts);
}

#[test]
fn a_function_reads_the_counts_an_exchange_carried_and_nothing_when_none_did() {
    let mut rig = gauge();
    set(&rig, MARK);
    rig.step();
    assert_eq!(rig.reading(SEEN).value, Value::Boolean(true));
    rig.sim.set_failing(true);
    rig.step();
    assert_eq!(rig.reading(SEEN).value, Value::Boolean(false));
}

#[test]
fn a_command_to_an_analog_input_is_rejected_as_read_only() {
    let mut rig = gauge();
    rig.step();
    assert_eq!(rig.command(LEVEL, Value::Integer(1)), Some(Outcome::Rejected(Reason::ReadOnly)));
}

#[test]
fn an_analog_input_is_described_with_the_range_its_device_states() {
    let rig = gauge();
    let description = &rig.port.description;
    let level = &description.targets[usize::from(description.target(LEVEL).unwrap())];
    assert_eq!((level.kind, level.writable, level.is_measurement()), (TargetKind::Integer, false, false));
    assert_eq!(level.limits_of(Quantity::Value), Some(RANGE));
}

/// What the events tell of the level while the gauge counts from one below the mark up to it.
fn events_of(mut rig: Rig) -> Vec<Value> {
    rig.step();
    for counts in [MARK - 1, MARK] {
        set(&rig, counts);
        rig.step();
    }
    rig.changes(LEVEL)
}

#[test]
fn every_change_of_an_inputs_counts_is_an_event_and_none_is_once_a_scale_makes_it_a_measurement() {
    assert_eq!(events_of(gauge()), [MARK - 1, MARK].map(|counts| Value::Integer(counts.into())));

    let mut config = Config::new("gauge", Duration::from_millis(1));
    config.device(0, MODEL, GaugeFactory, (), vec![Signal::new(LEVEL, ())]);
    let level = config.float_input(LEVEL);
    config.convert(level, Scale::new(NonZeroI32::new(1000).unwrap(), "bar"));
    assert_eq!(events_of(Rig::new(config, ring![SimGauge { counts: 0 }])), []);
}

#[test]
fn an_analog_input_with_a_scale_is_a_measurement_in_its_unit_for_a_client_and_a_function() {
    let mut config = Config::new("gauge", Duration::from_millis(1));
    config.device(0, MODEL, GaugeFactory, (), vec![Signal::new(LEVEL, ())]);
    let level = config.float_input(LEVEL);
    config.convert(level, Scale::new(NonZeroI32::new(1000).unwrap(), "bar"));
    let seen = config.virtual_signal(SEEN, false).read_only();
    config.on_cycle(SEEN, move |io| io.set(seen, io.read(level) == Some(1.234)));
    let mut rig = Rig::new(config, ring![SimGauge { counts: MARK }]);
    let description = &rig.port.description;
    let described = &description.targets[usize::from(description.target(LEVEL).unwrap())];
    assert_eq!((described.kind, described.unit.as_deref()), (TargetKind::Float, Some("bar")));
    assert!(described.is_measurement());
    rig.step();
    assert_eq!(rig.reading(LEVEL).value, Value::Float(Some(1.234)));
    assert_eq!(rig.reading(SEEN).value, Value::Boolean(true));
}
