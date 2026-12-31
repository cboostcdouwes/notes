//! The device interface: everything the cycle knows about a device. A device crate supplies a
//! [`Factory`] per model it supports; the factory binds a [`Device`] from the model's typed
//! configuration and the signals wired to it. The cycle calls the device at the ring's startup
//! moments and at decode, apply and encode of every period. It names no model and reads no
//! value.

use crate::bus::{BusError, Identity, MailboxError};
use crate::cycle::target::Target;
use crate::runtime::device_mail::{DeviceMail, SDO_BYTES, SdoError, SdoRefused, Transfer};
use crate::start::bind::Binder;
use derive_setters::Setters;
use ethercat_port::{AxisCommand, AxisFeature, AxisState, Limits, Quantity, Reading, Reason, TargetId, Value};
use std::num::NonZeroU32;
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
/// It is copied after its last [`configure`](Self::configure), and every set-up of the ring, the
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

    /// Called once per target before the start touches the bus, with what the machine states
    /// about the target. The answer says which of it the device does itself. An `Err` is a
    /// problem of the configuration.
    fn configure(&mut self, _target: Local, _setup: &TargetSetup) -> Result<Capabilities, String> {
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

/// A side of the travel, or the direction towards it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
pub enum Side {
    Negative,
    Positive,
}

/// Where the reference is, at a point where a home switch changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
pub enum SwitchReference {
    /// The first index pulse on this side of the point.
    IndexPulse(Side),
    /// The point itself, as the axis passes it in this direction.
    Passing(Side),
}

/// What an axis takes as its reference when it homes: the same name on every drive, whatever
/// number the drive has for it. A drive that has no such method stops the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumCount)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
pub enum HomingMethod {
    /// Where the axis stands. Nothing moves.
    Here,
    /// The motor's next index pulse in this direction.
    IndexPulse { towards: Side },
    /// The limit switch at this end of the travel.
    LimitSwitch {
        at: Side,
        /// The first index pulse back from the switch, not the switch itself.
        at_index_pulse: bool,
    },
    /// The mechanical stop at this end of the travel, which the axis drives into.
    Stop {
        at: Side,
        /// The first index pulse back from the stop, not the stop itself.
        at_index_pulse: bool,
    },
    /// A home switch that changes at one point of the travel: on everywhere on one side of
    /// that point, off on the other.
    HomeSwitchToEnd {
        /// The side of the switching point at which the switch is on.
        on_side: Side,
        reference: SwitchReference,
    },
    /// A home switch that is on over a short stretch of the travel. The reference is at one
    /// end of that stretch.
    HomeSwitchInTravel {
        /// The way the axis sets off to find the switch. It turns around at that end's limit
        /// switch.
        search_towards: Side,
        /// Which end of the stretch.
        stretch_end: Side,
        reference: SwitchReference,
    },
    /// A method only this drive has, by the drive's own number.
    DriveSpecific(i8),
}

impl HomingMethod {
    /// How many kinds of method there are, for a test that has to see every one.
    pub const KINDS: usize = <HomingMethod as strum::EnumCount>::COUNT;
}

/// How an axis finds its reference, as its machine states it: the same for every drive. The
/// speeds and the acceleration are in the axis's unit, per second and per second squared. A
/// drive is told them as `Homing<u32>`, in its own units.
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Setters)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
#[setters(strip_option)]
#[non_exhaustive]
pub struct Homing<Rate = f64> {
    #[setters(skip)]
    pub method: HomingMethod,
    /// The speed while the axis searches the switch or the stop.
    #[setters(skip)]
    pub switch_speed: Rate,
    /// The speed while it searches the reference point after that, for a method that does.
    pub zero_speed: Option<Rate>,
    /// The acceleration of the homing run, for a drive that takes one.
    pub acceleration: Option<Rate>,
}

impl<Rate> Homing<Rate> {
    /// A homing with what every one needs. The rest is stated with the setter of its field.
    pub fn new(method: HomingMethod, switch_speed: Rate) -> Homing<Rate> {
        Homing { method, switch_speed, zero_speed: None, acceleration: None }
    }
}

/// What the machine states about one of a device's targets, in the device's values.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct TargetSetup<'a> {
    /// The limits of the target's quantities: what the device declared, narrowed by what the
    /// machine stated. A device that keeps a backstop of its own, or cannot work without a
    /// limit, takes it from here.
    pub limits: &'a [(Quantity, Limits)],
    /// One turn, for an axis the machine states as rotary
    /// ([`AxisMode::Rotary`](crate::AxisMode)). No axis has one yet: a rotary axis is not built.
    pub turn: Option<NonZeroU32>,
    /// For an axis: its reference still holds after its power stage was off
    /// ([`AxisSetup::keeps_reference`](crate::AxisSetup)).
    pub keeps_reference: bool,
    /// For an axis: how it finds its reference ([`AxisSetup::homing`](crate::AxisSetup)).
    pub homing: Option<Homing<u32>>,
    /// For an axis: how close to its target it counts as there
    /// ([`AxisSetup::position_window`](crate::AxisSetup)).
    pub position_window: Option<u32>,
    /// For a level: the machine reads it the other way round, such as one stated `active_low`.
    /// The device gives the level on its wire all the same; this is for a device that acts on
    /// the level itself.
    pub inverted: bool,
}

/// What a device can do itself of what the machine states. `Capabilities::default()` is
/// nothing of it.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct Capabilities {
    /// The drive starts its own position over after every stated turn, reads from zero up to
    /// the turn, and accepts a move to a position beyond the turn or below zero as a move that
    /// far on from where it stands. Left false, the drive has no rotary axis: a counted
    /// position ends where the drive's counter is full. Nothing reads it yet: a rotary axis is
    /// not built.
    pub wraps: bool,
    /// The driver keeps the axis's reference while the power stage is off. Left false where
    /// the machine states a kept reference, the start reports a problem of the configuration:
    /// a drive that loses its position by itself is not overruled.
    pub keeps_reference: bool,
    /// What the driver can do with an axis beyond what every axis accepts. The cycle rejects every
    /// command of another feature before it reaches the driver, and the start reports a problem
    /// of the configuration where the machine states one for the axis that is missing. A
    /// driver states [`AxisFeature::RelativePositioning`] only where its drive moves by a
    /// distance itself, from where its last move ends or from where it stands: it then gets
    /// the distance in the drive's units, and the cycle has held the move's end to the
    /// axis's positions.
    pub features: &'static [AxisFeature],
}

/// What an axis's driver is told: an axis command whose amounts are whole numbers of the
/// drive's units. The cycle makes it of the command a client or a function block sent in the
/// axis's unit.
pub type DriveCommand = AxisCommand<i32>;

/// The command in a value the cycle hands an axis's driver ([`Device::apply`]), in the drive's
/// units. The cycle rounded its amount to a whole one of them that a drive's number holds.
pub fn drive_command(value: Value) -> Result<DriveCommand, Reason> {
    let whole = |counts: f64| {
        let holds = counts.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&counts);
        holds.then_some(counts as i32).ok_or(Reason::OutOfRange)
    };
    value.axis_command()?.try_map(whole)
}

/// What an axis reports in one exchange. From its driver it is in the drive's values, each
/// amount a whole number (`Amount` is `i32`). The cycle keeps that whole for the function
/// blocks, which read it in the axis's unit with decimals (`Amount` is `f64`), and publishes it
/// as the axis's state and its parts ([`ethercat_port::axis_part`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisReading<Amount = i32> {
    pub state: AxisState,
    pub position: Amount,
    /// Per second.
    pub speed: Amount,
    /// Where the last move the axis accepted ends, while the axis moves there or stands there.
    /// `None` once the axis was stopped, homed, switched off or in a fault, and before its
    /// first move. The cycle keeps it, not the drive's driver, which tells
    /// when the move ended without a command ([`DeviceIo::drop_move_end`]).
    pub target: Option<Amount>,
    /// From a driver in 0.1% of rated torque, `None` when the drive doesn't report it; to a
    /// function block in percent, with the drive's decimals.
    pub torque: Option<Amount>,
    /// A hold was asked for; true while decelerating and while standing held.
    pub held: bool,
    /// The drive's alarm code while it reports a fault; `None` without a fault, or when the
    /// drive doesn't put the code on the wire.
    pub fault_code: Option<u32>,
    /// Whether the safe-torque-off input is open; `None` means unknown, never closed.
    pub safe_torque_off: Option<bool>,
    /// The axis has its reference: its position counts from where its homing put it. Also
    /// while the power stage is off or the drive is in a fault, where the driver still holds
    /// the reference then.
    pub referenced: bool,
}

impl<Amount: Copy> AxisReading<Amount> {
    /// Where a move by a distance starts from: where the axis's last move ends, or its
    /// position where it has no such end.
    pub fn move_by_starts_at(&self) -> Amount {
        self.target.unwrap_or(self.position)
    }
}

impl AxisReading {
    pub const INITIAL: AxisReading = AxisReading {
        state: AxisState::NotHomed,
        position: 0,
        speed: 0,
        target: None,
        torque: None,
        held: false,
        fault_code: None,
        safe_torque_off: None,
        referenced: false,
    };
}

/// The speed and the acceleration an axis's driver makes a move with, in the drive's values:
/// what the axis's two settings ([`ethercat_port::axis_part`]) hold when the move is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveRates {
    pub speed: u32,
    pub acceleration: u32,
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

    /// Sets what an axis reports: its state as the axis's own reading, and the whole for the
    /// cycle to keep. Marks it as arrived as [`set`](Self::set) does.
    pub fn set_axis(&mut self, axis: Local, reading: AxisReading) {
        self.set(axis, Value::Axis(reading.state));
        if let Some(record) = &mut self.targets[usize::from(self.own[usize::from(axis)])].axis {
            record.report(reading);
        }
    }

    /// Forgets where the axis's last move ends: a move by a distance then starts from where the
    /// axis stands. For a driver whose axis neither goes to that end nor stands there although no
    /// command ended the move: after a fault, without power, or where the drive braked by itself.
    /// Calling it every period is fine.
    pub fn drop_move_end(&mut self, axis: Local) {
        if let Some(record) = &mut self.targets[usize::from(self.own[usize::from(axis)])].axis {
            record.drop_move_end();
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

    /// In [`Device::apply`] of an axis's move, to a position or by a distance: the speed and
    /// the acceleration to make the move with. `None` in every other call.
    pub fn move_rates(&self) -> Option<MoveRates> {
        self.move_rates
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

    /// Whether what the ring reports at the device's position is this model.
    fn is(&self, model: &str, found: &Identity) -> bool;

    /// Called once when the device is added to the configuration, before the bus is touched.
    /// Checks the configuration and declares one target per entry of the binder.
    fn bind(
        &self,
        model: &str,
        config: Self::Config,
        binder: &mut Binder<Self::Wiring>,
    ) -> Result<Box<dyn Device>, String>;
}
