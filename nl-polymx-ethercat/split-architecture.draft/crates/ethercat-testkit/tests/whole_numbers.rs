//! Whole numbers of 32 bits, with a sign and without one, from a client to a device and back.
//! The device exists only in this test: it sends back what it was sent.

use ethercat_port::{Outcome, Reason, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, Binder, Config, Device, DeviceIo, Factory, Identity, Local, Scale, Signal,
    SimDevice,
};
use ethercat_testkit::{Rig, ring};
use std::num::NonZeroI32;
use std::time::Duration;

const MODEL: &str = "ECHO";

/// The signals, in the order the device declares them.
const NAMES: [&str; 4] = ["Signed", "Unsigned", "SignedBack", "UnsignedBack"];
const SIGNED: Local = 0;
const UNSIGNED: Local = 1;
const SIGNED_BACK: Local = 2;
const UNSIGNED_BACK: Local = 3;

#[derive(Clone)]
struct EchoFactory;
#[derive(Clone, Default)]
struct Echo {
    signed: i32,
    unsigned: u32,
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
        let zero = Value::whole(0);
        for (local, entry) in (0..).zip(binder.entries()) {
            match local {
                SIGNED | UNSIGNED => binder.output(entry, zero)?,
                _ => binder.input(entry, zero)?,
            };
        }
        Ok(Box::new(Echo::default()))
    }
}

impl Device for Echo {
    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        let word = |at: usize| [inputs[at], inputs[at + 1], inputs[at + 2], inputs[at + 3]];
        io.set(SIGNED_BACK, Value::whole(i32::from_le_bytes(word(0))));
        io.set(UNSIGNED_BACK, Value::Number(Some(u32::from_le_bytes(word(4)).into())));
        io.touch(SIGNED);
        io.touch(UNSIGNED);
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        if target == SIGNED {
            self.signed = value.counts()?;
        } else {
            let number = value.number()?;
            if !(0.0..=u32::MAX.into()).contains(&number) {
                return Err(Reason::OutOfRange);
            }
            self.unsigned = number as u32;
        }
        io.set(target, value);
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        outputs[..4].copy_from_slice(&self.signed.to_le_bytes());
        outputs[4..].copy_from_slice(&self.unsigned.to_le_bytes());
    }
}

/// Holds the bytes it was sent last.
struct SimEcho([u8; 8]);

impl SimDevice for SimEcho {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.to_owned(), vendor: 0, product: 0, revision: 0 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (8, 8)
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
    let mut rig = Rig::new(config, ring![SimEcho([0; 8])]);
    rig.step();
    rig
}

fn name(local: Local) -> &'static str {
    NAMES[usize::from(local)]
}

/// The bytes the device was sent for its number with a sign, and for the one without.
fn sent(rig: &Rig) -> ([u8; 4], [u8; 4]) {
    let bytes = rig.sim.with_device::<SimEcho, _>(0, |echo| echo.0);
    let (signed, unsigned) = bytes.split_at(4);
    (signed.try_into().unwrap(), unsigned.try_into().unwrap())
}

fn command(rig: &mut Rig, local: Local, number: f64) -> Option<Outcome> {
    let outcome = rig.command(name(local), Value::Number(Some(number)));
    rig.step();
    outcome
}

fn reads(rig: &Rig, local: Local) -> Value {
    rig.reading(name(local)).value
}

#[test]
fn every_whole_number_of_32_bits_reaches_the_device_and_comes_back_as_it_is() {
    let mut rig = started(config());
    for number in [i32::MIN, i32::MIN + 1, -1, 0, i32::MAX - 1, i32::MAX] {
        assert_eq!(command(&mut rig, SIGNED, number.into()), Some(Outcome::Applied), "{number}");
        assert_eq!(sent(&rig).0, number.to_le_bytes());
        assert_eq!([SIGNED, SIGNED_BACK].map(|local| reads(&rig, local)), [Value::whole(number); 2]);
    }
    for number in [0, i32::MAX as u32, 1 << 31, u32::MAX - 1, u32::MAX] {
        assert_eq!(command(&mut rig, UNSIGNED, number.into()), Some(Outcome::Applied), "{number}");
        assert_eq!(sent(&rig).1, number.to_le_bytes());
        let told = Value::Number(Some(number.into()));
        assert_eq!([UNSIGNED, UNSIGNED_BACK].map(|local| reads(&rig, local)), [told; 2]);
    }
}

#[test]
fn a_whole_number_the_devices_own_does_not_hold_is_out_of_range_and_changes_nothing() {
    let mut rig = started(config());
    command(&mut rig, SIGNED, 7.0);
    command(&mut rig, UNSIGNED, 8.0);
    let held = sent(&rig);
    for (local, beyond) in [
        (SIGNED, f64::from(i32::MAX) + 1.0),
        (SIGNED, f64::from(i32::MIN) - 1.0),
        (UNSIGNED, -1.0),
        (UNSIGNED, f64::from(u32::MAX) + 1.0),
    ] {
        let outcome = command(&mut rig, local, beyond);
        assert_eq!(outcome, Some(Outcome::Rejected(Reason::OutOfRange)), "{beyond}");
        assert_eq!(sent(&rig), held, "{beyond}");
    }
}

#[test]
fn a_number_through_a_scale_reaches_the_whole_range_of_the_devices_own_and_nothing_beyond_it() {
    const PER_METRE: i32 = 1000;
    let mut config = config();
    for local in [SIGNED, UNSIGNED] {
        let output = config.number_output(name(local));
        config.convert(output, Scale::new(NonZeroI32::new(PER_METRE).unwrap(), "m"));
    }
    let mut rig = started(config);
    let metres = |counts: f64| counts / f64::from(PER_METRE);
    let (highest, highest_unsigned) = (f64::from(i32::MAX), f64::from(u32::MAX));
    assert_eq!(command(&mut rig, SIGNED, metres(highest)), Some(Outcome::Applied));
    assert_eq!(command(&mut rig, UNSIGNED, metres(highest_unsigned)), Some(Outcome::Applied));
    let ends = (i32::MAX.to_le_bytes(), u32::MAX.to_le_bytes());
    assert_eq!(sent(&rig), ends);
    for (local, beyond) in [
        (SIGNED, metres(highest + 1.0)),
        (UNSIGNED, metres(highest_unsigned + 1.0)),
        (UNSIGNED, metres(-1.0)),
        (SIGNED, f64::MAX),
    ] {
        let outcome = command(&mut rig, local, beyond);
        assert_eq!(outcome, Some(Outcome::Rejected(Reason::OutOfRange)), "{beyond}");
        assert_eq!(sent(&rig), ends, "{beyond}");
    }
}
