//! The device interface: everything the cycle knows about a device. A device crate supplies a
//! [`Factory`] per model it supports; the factory binds a [`Device`] from the model's typed
//! configuration and the signals wired to it. The cycle calls the device at the ring's startup
//! moments and at decode, apply and encode of every period. It names no model and reads no
//! value. What only an axis has is in `axis_driver`.

use crate::axis_driver::{AxisTargetSetup, Capabilities, MoveRates};
use crate::bus::{BusError, Identity, MailboxError};
use crate::cycle::target::Target;
use crate::runtime::device_mail::{DeviceMail, SDO_BYTES, SdoError, SdoRefused, Transfer};
use crate::start::bind::Binder;
use ethercat_port::{Limits, Quantity, Reading, Reason, TargetId, Value};
use std::sync::Arc;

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
    /// Writes a line to the log. It is written within the span `device`, which holds the
    /// device's position and model: the line need not name them. While the ring is not whole a
    /// set-up that fails is tried again and again, and with each a driver begins anew: a line it
    /// wrote in the try before is left out.
    fn log(&mut self, level: tracing::Level, line: std::fmt::Arguments);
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
            Err(format!("the ring maps {granted:?} bytes (in, out), the device works with {:?}", (inputs, outputs)))
        }
    }
}

/// A copy of a driver. A driver that is [`Clone`] has it.
pub trait CloneDevice {
    fn clone_device(&self) -> Box<dyn Device>;
}

impl<D: Device + Clone> CloneDevice for D {
    fn clone_device(&self) -> Box<dyn Device> {
        Box::new(self.clone())
    }
}

/// A device's driver.
///
/// It is copied once every target is configured, and every set-up of the ring, the
/// first and each later one, is made with a new copy: what a driver holds from a period or from
/// a [`startup`](Self::startup) is gone after the next set-up, which reset the device as well.
/// What drivers share, such as in an `Arc`, is not copied and has to stay as it is.
pub trait Device: CloneDevice + Send + 'static {
    /// Called once per [`Moment`], in ring order. An `Err` ends the set-up of the ring, which
    /// stops the start and is tried again later on, and is reported with the device's position
    /// and model.
    ///
    /// The cycle hands decode and encode the bytes the ring granted, whatever their number. A
    /// device that can't work with every size checks it at [`Moment::BeforeSafeOp`], for
    /// example with [`Startup::expect_image`].
    fn startup(&mut self, _moment: Moment, _bus: &mut dyn Startup) -> Result<(), String> {
        Ok(())
    }

    /// Called once per target that is no axis before the start touches the bus, with what the
    /// machine states about the target. An `Err` is a problem of the configuration.
    fn configure(&mut self, _target: Local, _setup: &TargetSetup) -> Result<(), String> {
        Ok(())
    }

    /// The same for an axis. The answer says which of it the driver does itself.
    fn configure_axis(&mut self, _axis: Local, _setup: &AxisTargetSetup) -> Result<Capabilities, String> {
        Ok(Capabilities::default())
    }

    /// After every successful exchange: read the inputs, set the readings, raise and clear
    /// conditions. A target not set or touched here keeps its old `fresh_at`. Must not allocate
    /// or block.
    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo);

    /// The answer to the transfer the device asked for with [`DeviceIo::sdo_read`] or
    /// [`DeviceIo::sdo_write`]: the object's bytes for a read, none for a write. Called in a
    /// later period than the asking, after decode and before the commands, also when that
    /// period's exchange failed. A reading set here counts as arrived in this period. Must not
    /// allocate or block.
    fn sdo_done(&mut self, _index: u16, _sub: u8, _answer: Result<&[u8], SdoError>, _io: &mut DeviceIo) {}

    /// A client's command or a function's set for one of the device's targets. The value is of
    /// the kind the target was declared with. Either level of a boolean output and an axis's stop
    /// are accepted in every state: a function sets them without an answer. So is the value an
    /// output was declared with, which the cycle gives it when control of the machine is lost.
    /// Must not allocate or block.
    fn apply(&mut self, _target: Local, _value: Value, _io: &mut DeviceIo) -> Result<(), Reason> {
        Err(Reason::ReadOnly)
    }

    /// Whether this command is accepted although the last exchange failed or the machine is out of
    /// control. The cycle refuses every other command in that state.
    fn accepts_without_exchange(&self, _target: Local, _value: &Value) -> bool {
        false
    }

    /// Every period on a matching ring, also after a failed exchange: the outputs for the next
    /// exchange. Must not allocate or block.
    fn encode(&mut self, _outputs: &mut [u8]) {}
}

/// What the machine states about one of a device's targets, in the device's values.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct TargetSetup<'a> {
    /// The limits of the target's quantities: what the device declared, narrowed by what the
    /// machine stated. A device that keeps a backstop of its own, or cannot work without a
    /// limit, takes it from here.
    pub limits: &'a [(Quantity, Limits)],
    /// For a level: the machine reads it the other way round, such as one stated `active_low`.
    /// The device gives the level on its wire all the same; this is for a device that acts on
    /// the level itself.
    pub inverted: bool,
}

/// A device's side of one period: the readings of the targets it declared, and SDO access to
/// its own object dictionary.
pub struct DeviceIo<'a> {
    pub(crate) period: u64,
    /// True where a set reading arrived in this period: in decode, by the exchange, and in an
    /// SDO's answer.
    pub(crate) decoding: bool,
    /// The device's targets, by its own numbering.
    pub(crate) own: &'a [TargetId],
    /// Every target's record.
    pub(crate) targets: &'a mut [Target],
    pub(crate) sdo: SdoAccess<'a>,
    /// What the move being applied is made with; `None` outside the apply of a move.
    pub(crate) move_rates: Option<MoveRates>,
}

/// What a device's transfers go out through.
pub(crate) struct SdoAccess<'a> {
    pub mail: &'a mut DeviceMail,
    /// Whether the device's transfer has no answer yet.
    pub pending: &'a mut bool,
    pub slot: u16,
    pub position: u16,
}

impl DeviceIo<'_> {
    pub fn period(&self) -> u64 {
        self.period
    }

    fn reading(&mut self, target: Local) -> &mut Reading {
        &mut self.targets[usize::from(self.own[usize::from(target)])].reading
    }

    /// Sets a target's reading. In decode and in an SDO's answer it also marks the reading as
    /// arrived in this period.
    pub fn set(&mut self, target: Local, value: Value) {
        let (decoding, period) = (self.decoding, self.period);
        let reading = self.reading(target);
        reading.value = value;
        if decoding {
            reading.fresh_at = Some(period);
        }
    }

    /// Marks a reading as arrived in this period without changing it. Decode and an SDO's
    /// answer only.
    pub fn touch(&mut self, target: Local) {
        if self.decoding {
            let period = self.period;
            self.reading(target).fresh_at = Some(period);
        }
    }

    pub fn get(&self, target: Local) -> Value {
        self.targets[usize::from(self.own[usize::from(target)])].reading.value
    }

    /// States that a condition lasts. A level, not an edge: calling it every period is fine.
    pub fn raise(&mut self, condition: Local) {
        self.reading(condition).value = Value::Boolean(true);
    }

    pub fn clear(&mut self, condition: Local) {
        self.reading(condition).value = Value::Boolean(false);
    }

    /// Asks for an object of the device's own dictionary. Never waits: the mailbox thread
    /// reads it, and [`Device::sdo_done`] gets the answer in a later period.
    pub fn sdo_read(&mut self, index: u16, sub: u8) -> Result<(), SdoRefused> {
        self.transfer(index, sub, None)
    }

    /// Asks for a write to an object of the device's own dictionary, likewise.
    pub fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), SdoRefused> {
        self.transfer(index, sub, Some(data))
    }

    /// Whether the device's transfer has no answer yet.
    pub fn sdo_pending(&self) -> bool {
        *self.sdo.pending
    }

    fn transfer(&mut self, index: u16, sub: u8, write: Option<&[u8]>) -> Result<(), SdoRefused> {
        if *self.sdo.pending {
            return Err(SdoRefused::Pending);
        }
        let bytes = write.unwrap_or_default();
        if bytes.len() > SDO_BYTES {
            return Err(SdoRefused::TooLong);
        }
        let mut data = [0; SDO_BYTES];
        data[..bytes.len()].copy_from_slice(bytes);
        self.sdo.mail.ask(Transfer {
            slot: self.sdo.slot,
            position: self.sdo.position,
            index,
            sub,
            write: write.is_some(),
            len: bytes.len() as u8,
            data,
        });
        *self.sdo.pending = true;
        Ok(())
    }
}

impl Clone for Box<dyn Device> {
    fn clone(&self) -> Self {
        self.as_ref().clone_device()
    }
}

/// A bound device with what the cycle keeps for it.
#[derive(Clone)]
pub(crate) struct DeviceSlot {
    pub position: u16,
    pub model: String,
    /// Whether what the ring reports at the device's position is its model.
    pub is: Arc<dyn Fn(&Identity) -> bool + Send + Sync>,
    pub device: Box<dyn Device>,
    /// The device's targets, by its own numbering.
    pub targets: Box<[TargetId]>,
    /// The device's condition [`ethercat_port::device_condition::NOT_ANSWERING`].
    pub not_answering: TargetId,
    pub inputs: Box<[u8]>,
    pub outputs: Box<[u8]>,
    /// Whether the device's SDO transfer has no answer yet.
    pub sdo_pending: bool,
}

/// One or more device models that share a configuration type.
pub trait Factory: Send + Sync + 'static {
    /// What a device of these models is configured with, beyond its signals.
    type Config;
    /// What wires one signal to a device of these models.
    type Wiring;

    /// The model names a configuration can give.
    fn models(&self) -> Vec<&'static str>;

    /// Whether what the ring reports at the device's position is this model. A device that reports
    /// another name than its model's needs a comparison of its own.
    fn is(&self, model: &str, found: &Identity) -> bool {
        found.name == model
    }

    /// Called once when the device is added to the configuration, before the bus is touched.
    /// Checks the configuration and declares one target per entry of the binder.
    fn bind(
        &self,
        model: &str,
        config: Self::Config,
        binder: &mut Binder<Self::Wiring>,
    ) -> Result<Box<dyn Device>, String>;
}
