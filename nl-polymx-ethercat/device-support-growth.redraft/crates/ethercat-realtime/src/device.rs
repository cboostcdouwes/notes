//! The device interface: everything the cycle knows about a device. A device crate supplies a
//! [`Factory`] per model it supports; the factory binds a [`Device`] from the machine file's
//! tables. The cycle calls the device at the ring's startup moments and at decode, apply and
//! encode of every period. It names no model and reads no value.

use crate::bind::Binder;
use crate::bus::{BusError, Identity, MailboxError};
use crate::rules::View;
use ethercat_port::{Reading, Reason, TargetId, Value};

/// A part's own number for one of its targets: the order it declared them in.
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

    /// Refuses the start unless the ring granted exactly these process data bytes.
    fn expect_image(&self, inputs: usize, outputs: usize) -> Result<(), String> {
        let granted = self.image_sizes();
        if granted == (inputs, outputs) {
            Ok(())
        } else {
            Err(format!(
                "the ring maps {granted:?} bytes (in, out), the device works with {:?}",
                (inputs, outputs)
            ))
        }
    }
}

pub trait Device: Send + 'static {
    /// Called once per [`Moment`], in ring order. An `Err` stops the start and is reported with
    /// the device's position and model.
    ///
    /// The cycle hands decode and encode the bytes the ring granted, whatever their number. A
    /// device that can't work with every size checks it at [`Moment::BeforeSafeOp`], for
    /// example with [`Startup::expect_image`].
    fn startup(&mut self, _moment: Moment, _bus: &mut dyn Startup) -> Result<(), String> {
        Ok(())
    }

    /// After every successful exchange: read the inputs, set the readings, raise and clear
    /// conditions. A target not set or touched here keeps its old `fresh_at`. Must not allocate
    /// or block.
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

/// A part's side of one period: the readings of the targets it declared.
pub struct Io<'a> {
    pub(crate) period: u64,
    /// True in decode, where a set reading was carried by this period's exchange.
    pub(crate) decoding: bool,
    pub(crate) targets: &'a [TargetId],
    pub(crate) readings: &'a mut [Reading],
}

impl Io<'_> {
    pub fn period(&self) -> u64 {
        self.period
    }

    fn reading(&mut self, target: Local) -> &mut Reading {
        &mut self.readings[usize::from(self.targets[usize::from(target)])]
    }

    /// Sets a target's reading. In decode it also marks the reading as carried by this period's
    /// exchange.
    pub fn set(&mut self, target: Local, value: Value) {
        let (decoding, period) = (self.decoding, self.period);
        let reading = self.reading(target);
        reading.value = value;
        if decoding {
            reading.fresh_at = Some(period);
        }
    }

    /// Marks a reading as carried by this period's exchange without changing it. Decode only.
    pub fn touch(&mut self, target: Local) {
        if self.decoding {
            let period = self.period;
            self.reading(target).fresh_at = Some(period);
        }
    }

    pub fn get(&self, target: Local) -> Value {
        self.readings[usize::from(self.targets[usize::from(target)])].value
    }

    /// States that a condition lasts. A level, not an edge: calling it every period is fine.
    pub fn raise(&mut self, condition: Local) {
        self.reading(condition).value = Value::Digital(true);
    }

    pub fn clear(&mut self, condition: Local) {
        self.reading(condition).value = Value::Digital(false);
    }

    /// Every target's reading, for the handles this part resolved when it was bound. In decode
    /// a device later on the ring still shows the previous period.
    pub fn view(&self) -> View<'_> {
        View {
            period: self.period,
            readings: self.readings,
        }
    }
}

/// One or more device models.
pub trait Factory: Send + Sync + 'static {
    /// The model names a machine file can write.
    fn models(&self) -> Vec<&'static str>;

    /// Whether what the ring reports at the device's position is this model.
    fn is(&self, model: &str, found: &Identity) -> bool;

    /// Called once at startup, before the bus is touched. Reads the device's table and the
    /// entries the machine file wires to it, and declares one target per entry.
    fn bind(&self, model: &str, binder: &mut Binder) -> Result<Box<dyn Device>, String>;
}
