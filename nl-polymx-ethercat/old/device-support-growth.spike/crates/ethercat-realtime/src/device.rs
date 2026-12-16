//! The device interface: everything the cycle knows about a device. A device crate supplies a
//! [`Factory`] per model it supports; the factory binds a [`Device`] from the machine file's
//! tables and builds the model's simulated device. The cycle calls the device at the ring's
//! startup moments and at decode, apply and encode of every period. It names no model and reads
//! no value.

use crate::bus::{BusError, Identity, MailboxError};
use crate::machine::Signal;
use crate::sim::SimDevice;
use ethercat_port::{CycleEnd, Reading, Reason, Source, TargetId, TargetInfo, TargetKind, Value};
use serde::de::DeserializeOwned;

/// A device's own number for one of its targets: the order it declared them in.
pub type Local = u16;

/// When in the ring's startup a device is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Moment {
    /// PRE-OP, mailbox up, process data not laid out yet: mapping and parameter objects.
    PreOp,
    /// PRE-OP with the process image laid out: the last chance before the ring asks for SAFE-OP.
    BeforeSafeOp,
    /// OP, before the first period.
    Op,
}

/// What a device can do to itself during startup. Blocking; never available in a period.
pub trait Startup {
    fn identity(&self) -> &Identity;
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError>;
    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError>;
    fn register_write(&mut self, address: u16, data: &[u8]) -> Result<(), BusError>;
    /// Process data bytes `(inputs, outputs)` the ring granted. Valid from
    /// [`Moment::BeforeSafeOp`].
    fn image_sizes(&self) -> (usize, usize);
}

pub trait Device: Send + 'static {
    /// Called once per [`Moment`], in ring order. An `Err` stops the start and is reported with
    /// the device's position and model.
    fn startup(&mut self, _moment: Moment, _bus: &mut dyn Startup) -> Result<(), String> {
        Ok(())
    }

    /// Process data bytes `(inputs, outputs)` this device decodes and encodes. Asked after
    /// [`Moment::Op`]; the start fails when the ring maps something else.
    fn image_sizes(&self) -> (usize, usize);

    /// After every successful exchange: read the inputs, set the readings, raise conditions.
    /// A target not set or touched here keeps its old `fresh_at`. Must not allocate or block.
    fn decode(&mut self, inputs: &[u8], io: &mut Io);

    /// A command or a rule's force for one of the device's targets. The value is of a variant
    /// the target's kind takes. Must not allocate or block.
    fn apply(&mut self, _target: Local, _value: Value, _io: &mut Io) -> Result<(), Reason> {
        Err(Reason::ReadOnly)
    }

    /// Whether this command is taken although the last exchange failed. The cycle refuses
    /// every other command in that state.
    fn accepts_without_exchange(&self, _target: Local, _value: &Value) -> bool {
        false
    }

    /// Every period on a matching ring, also after a failed exchange: the outputs for the next
    /// exchange. Must not allocate or block.
    fn encode(&mut self, _outputs: &mut [u8]) {}
}

/// A device's side of one period: its targets' readings and the event queue.
pub struct Io<'a> {
    pub(crate) period: u64,
    pub(crate) position: u16,
    /// True in decode, where a set reading was carried by this period's exchange.
    pub(crate) decoding: bool,
    pub(crate) targets: &'a [TargetId],
    pub(crate) readings: &'a mut [Reading],
    pub(crate) port: &'a mut CycleEnd,
}

impl Io<'_> {
    pub fn period(&self) -> u64 {
        self.period
    }

    /// Sets a target's reading. In decode it also marks the reading as carried by this period's
    /// exchange.
    pub fn set(&mut self, target: Local, value: Value) {
        let reading = &mut self.readings[usize::from(self.targets[usize::from(target)])];
        reading.value = value;
        if self.decoding {
            reading.fresh_at = Some(self.period);
        }
    }

    /// Marks a reading as carried by this period's exchange without changing it. Decode only.
    pub fn touch(&mut self, target: Local) {
        if self.decoding {
            self.readings[usize::from(self.targets[usize::from(target)])].fresh_at =
                Some(self.period);
        }
    }

    pub fn get(&self, target: Local) -> Value {
        self.readings[usize::from(self.targets[usize::from(target)])].value
    }

    /// Reports that a condition started. Call it on the transition, not every period.
    pub fn raise(&mut self, code: &'static str) {
        self.port
            .condition(Source::Device(self.position), code, true, self.period);
    }

    pub fn clear(&mut self, code: &'static str) {
        self.port
            .condition(Source::Device(self.position), code, false, self.period);
    }
}

/// One or more device models.
pub trait Factory: Send + Sync + 'static {
    /// The model names a machine file can write.
    fn models(&self) -> Vec<&'static str>;

    /// Whether what the ring reports at the device's position is this model.
    fn is(&self, model: &str, found: &Identity) -> bool;

    /// Called once at startup, before the bus is touched. Reads the device's table and its
    /// signals from the machine file and declares one target per signal.
    fn bind(&self, model: &str, binder: &mut DeviceBinder) -> Result<Box<dyn Device>, String>;

    /// The model's simulated device, for a ring without hardware. Written from the device's
    /// manual, not from its driver.
    fn simulated(&self, model: &str, config: &toml::Table) -> Result<Box<dyn SimDevice>, String>;
}

/// The device models a server knows.
#[derive(Default)]
pub struct Devices {
    factories: Vec<Box<dyn Factory>>,
}

impl Devices {
    pub fn new() -> Devices {
        Devices::default()
    }

    pub fn with(mut self, factory: impl Factory) -> Devices {
        for model in factory.models() {
            assert!(
                self.find(model).is_none(),
                "device model {model} is registered twice"
            );
        }
        self.factories.push(Box::new(factory));
        self
    }

    pub(crate) fn find(&self, model: &str) -> Option<&dyn Factory> {
        self.factories
            .iter()
            .find(|factory| factory.models().contains(&model))
            .map(|factory| &**factory)
    }

    pub fn models(&self) -> Vec<&'static str> {
        self.factories.iter().flat_map(|f| f.models()).collect()
    }
}

/// What a factory gets to bind one device: the device's table, the signals wired to it, and
/// the means to declare a target for each.
pub struct DeviceBinder<'a> {
    pub(crate) position: u16,
    pub(crate) config: &'a toml::Table,
    pub(crate) signals: Vec<&'a Signal>,
    pub(crate) declared: Vec<Declared>,
}

pub(crate) struct Declared {
    pub signal: usize,
    pub info: TargetInfo,
    pub initial: Value,
}

impl<'a> DeviceBinder<'a> {
    pub fn position(&self) -> u16 {
        self.position
    }

    /// The device's `[[device]]` table without `position` and `model`. Use
    /// `#[serde(deny_unknown_fields)]`.
    pub fn config<C: DeserializeOwned>(&self) -> Result<C, String> {
        toml::Value::Table(self.config.clone())
            .try_into()
            .map_err(|error: toml::de::Error| error.to_string())
    }

    /// The signals the machine file wires to this device, in file order.
    pub fn signals(&self) -> Vec<&'a Signal> {
        self.signals.clone()
    }

    /// Declares the target of one of this device's signals. Every signal needs exactly one.
    pub fn target(
        &mut self,
        signal: &Signal,
        kind: TargetKind,
        initial: Value,
        range: Option<(i16, i16)>,
    ) -> Result<Local, String> {
        let index = self
            .signals
            .iter()
            .position(|own| std::ptr::eq(*own, signal))
            .ok_or_else(|| format!("{}: not a signal of this device", signal.name))?;
        if self.declared.iter().any(|declared| declared.signal == index) {
            return Err(format!("{}: declared twice", signal.name));
        }
        if let Some(wanted) = &signal.kind
            && wanted != kind.name()
        {
            return Err(format!(
                "{}: the machine file says {wanted}, the device offers a {}",
                signal.name,
                kind.name()
            ));
        }
        self.declared.push(Declared {
            signal: index,
            info: TargetInfo {
                name: signal.name.clone(),
                kind,
                device: Some(self.position),
                group: signal.group.clone(),
                range,
                unit: None,
            },
            initial,
        });
        Ok((self.declared.len() - 1) as Local)
    }

    /// States the unit of a declared target's values.
    pub fn unit(&mut self, target: Local, unit: &'static str) {
        self.declared[usize::from(target)].info.unit = Some(unit);
    }
}
