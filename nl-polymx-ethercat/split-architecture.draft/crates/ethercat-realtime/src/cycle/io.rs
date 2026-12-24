//! What a function block is called with: [`Io`] reads and sets any signal, wired or virtual,
//! through the typed handles the configuration gave out.

use super::convert::Conversion;
use crate::device::{AxisReading, DeviceIo, DeviceSlot, Local, MoveRates, SdoAccess};
use crate::runtime::device_mail::DeviceMail;
use crate::start::config::AxisParts;
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Limits, Quantity, Reading, Reason, TargetId,
    TargetKind, Value,
};
use std::cell::RefCell;
use std::rc::Rc;

/// A digital input, or any other read-only digital signal: a device's fault, the bus's
/// `exchange_failed`, a virtual signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis(pub(crate) TargetId);
/// A measured quantity, such as a distance sensor's reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measured(pub(crate) TargetId);
/// A number a device reports, or any other read-only number, such as a sensor's own grade of
/// its measurement or an analog input's counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberInput(pub(crate) TargetId);
/// A number a device takes, such as an analog output's counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberOutput(pub(crate) TargetId);
macro_rules! handle_id {
    ($($handle:ident),*) => {$(
        impl $handle {
            /// The target behind the handle, to recognise it in a command.
            pub fn id(self) -> TargetId {
                self.0
            }
        }
    )*};
}
pub(super) use handle_id;
handle_id!(
    Input,
    Output,
    Axis,
    Measured,
    NumberInput,
    NumberOutput
);

/// A handle of a signal whose quantities a machine can state limits for: what is commanded.
pub trait Limited: sealed::Handle + Copy {
    #[doc(hidden)]
    fn target(self) -> TargetId;
}

impl Limited for NumberOutput {
    fn target(self) -> TargetId {
        self.0
    }
}

impl Limited for Axis {
    fn target(self) -> TargetId {
        self.0
    }
}

/// Who takes what is written to a target.
#[derive(Clone, Copy)]
pub(crate) enum Owner {
    Device(usize),
    /// The reading is the whole of it: a virtual signal, the cycle's own `exchange_failed`.
    Reading,
}

#[derive(Clone, Copy)]
pub(crate) struct Binding {
    pub owner: Owner,
    pub local: Local,
}

/// What the cycle keeps about one target.
pub(crate) struct Target {
    pub kind: TargetKind,
    /// In the device's values. A converted target's is converted wherever it is read.
    pub reading: Reading,
    /// The value the last change event or the description reported.
    pub reported: Value,
    pub binding: Binding,
    /// Its value is the server's own state and so always known.
    pub always_known: bool,
    /// The limits of its quantities as the description shows them.
    pub limits: Box<[(Quantity, Limits)]>,
    /// Its conversion, with the limits its driver gets.
    pub conversion: Option<(Conversion, Box<[(Quantity, Limits)]>)>,
    /// What its axis's driver reported last, whole and in the device's values. `None` for a
    /// target that is no axis.
    pub axis: Option<AxisReading>,
    /// The targets its axis's reading is published as, beside the axis's own state.
    pub parts: Option<AxisParts>,
    /// Where the last move its axis took ends, in the device's values: what
    /// [`AxisReading::target`] shows.
    pub end: Option<i32>,
    /// One turn in the device's values, for a rotary axis.
    pub turn: Option<i32>,
    /// What its axis can be used for.
    pub features: Box<[AxisFeature]>,
    /// The targets that hold the speed and the acceleration of its axis's moves
    /// ([`ethercat_port::axis_part`]), where the axis takes moves.
    pub move_settings: Option<(TargetId, TargetId)>,
}

/// Everything a function's [`Io`] reaches. The cycle borrows it for its own steps and lets go
/// of it around every function call.
pub(crate) struct Core {
    pub period: u64,
    /// In description order.
    pub targets: Vec<Target>,
    pub devices: Vec<DeviceSlot>,
    /// The devices' SDO transfers to the mailbox thread, and its answers.
    pub mail: DeviceMail,
}

/// A move by a distance as the move to the position it ends at: from where the axis's last move
/// ends, or from its position. Every other value as it is.
fn absolute(value: Value, now: Option<AxisReading>) -> Result<Value, Reason> {
    let (Value::AxisCommand(AxisCommand::MoveBy { distance }), Some(now)) = (value, now) else {
        return Ok(value);
    };
    let from = now.target.unwrap_or(now.position);
    Ok(Value::AxisCommand(AxisCommand::MoveTo {
        position: from.checked_add(distance).ok_or(Reason::OutOfRange)?,
        direction: None,
    }))
}

/// Whether every quantity of a value is within the limits stated for it.
fn within(limits: &[(Quantity, Limits)], value: &Value) -> Result<(), Reason> {
    let mut within = true;
    value.quantities(|quantity, amount| {
        let of_quantity = limits.iter().filter(|(of, _)| *of == quantity);
        within &= of_quantity.into_iter().all(|(_, limits)| limits.contains(amount));
    });
    match within {
        true => Ok(()),
        false => Err(Reason::OutOfRange),
    }
}

impl Core {
    /// A target's value as function blocks and clients see it.
    pub fn shown(&self, target: TargetId) -> Value {
        let value = self.targets[usize::from(target)].reading.value;
        match &self.targets[usize::from(target)].conversion {
            Some((conversion, _)) => conversion.from_device(value),
            None => value,
        }
    }

    /// What an axis's driver reported last, with where the axis's last move ends, in the
    /// device's values. `None` for a target that is no axis.
    fn axis_of_device(&self, axis: TargetId) -> Option<AxisReading> {
        let of = &self.targets[usize::from(axis)];
        of.axis.map(|reading| AxisReading {
            target: of.end,
            ..reading
        })
    }

    /// An axis's whole reading as function blocks see it: in the axis's unit.
    pub fn axis(&self, axis: TargetId) -> Option<AxisReading> {
        let reading = self.axis_of_device(axis)?;
        Some(match &self.targets[usize::from(axis)].conversion {
            Some((Conversion::Axis(scale), _)) => scale.reading(reading),
            _ => reading,
        })
    }

    /// Makes every axis's parts of what the axis reads now: its measured amounts, whether it
    /// is held, its fault code, and whether its torque is kept off. Each part is as fresh as
    /// the axis's reading, and a measured part holds none until an exchange carried one. The
    /// safe-torque-off part is never fresh while the drive does not tell: unknown, not closed.
    pub fn split_axes(&mut self) {
        for axis in 0..self.targets.len() {
            let Some(parts) = self.targets[axis].parts else {
                continue;
            };
            let Some(shown) = self.axis(axis as TargetId) else {
                continue;
            };
            let fresh_at = self.targets[axis].reading.fresh_at;
            let measured = |amount: Option<i32>| {
                Value::Measurement(amount.filter(|_| fresh_at.is_some()).map(f64::from))
            };
            let code = shown.fault_code.map_or(0, |code| code as i32);
            let values = [
                (parts.position, measured(Some(shown.position))),
                (parts.speed, measured(Some(shown.speed))),
                (parts.torque, measured(shown.torque)),
                (parts.move_end, measured(shown.target)),
                (parts.held, Value::Digital(shown.held)),
                (parts.fault_code, Value::Number(code)),
            ];
            for (part, value) in values {
                self.targets[usize::from(part)].reading = Reading { value, fresh_at };
            }
            self.targets[usize::from(parts.safe_torque_off)].reading = Reading {
                value: Value::Digital(shown.safe_torque_off == Some(true)),
                fresh_at: shown.safe_torque_off.and(fresh_at),
            };
        }
    }

    /// A value written to a target, as the target's owner takes it. A command its axis does not
    /// have is rejected, and so is a move with a direction on an axis that is not rotary. A value outside the target's limits is rejected; so is one its conversion refuses, and one that is outside
    /// the limits of the target's driver once converted. A move by a distance comes out as the
    /// move to the position it ends at, and that position is held to the same limits.
    pub fn to_device(&self, target: TargetId, value: Value) -> Result<Value, Reason> {
        let of = &self.targets[usize::from(target)];
        if let Value::AxisCommand(command) = &value
            && command.feature().is_some_and(|feature| !of.features.contains(&feature))
        {
            return Err(Reason::NoSuchCommand);
        }
        let rotary = of.turn.is_some();
        if let Value::AxisCommand(AxisCommand::MoveTo { direction: Some(_), .. }) = value
            && !rotary
        {
            return Err(Reason::Axis(AxisRefusal::NotRotary));
        }
        let limits = &of.limits;
        within(limits, &value)?;
        let now = self.axis_of_device(target);
        let Some((conversion, device_limits)) = &of.conversion else {
            let value = absolute(value, now)?;
            within(limits, &value)?;
            return Ok(value);
        };
        let value = conversion.to_device(value, now)?;
        within(device_limits, &value)?;
        Ok(value)
    }

    /// What a move of this axis is made with now: its two settings, as its driver takes them.
    /// A setting that holds none refuses the move. So does one that is outside what the driver
    /// takes once converted.
    fn move_rates(&self, axis: TargetId) -> Result<MoveRates, Reason> {
        let of = &self.targets[usize::from(axis)];
        let (speed, acceleration) = of.move_settings.ok_or(Reason::NoSuchCommand)?;
        // A setting of 0 is none: the machine stated no highest value to start it from, and
        // nothing was written to it.
        let set = |setting: TargetId| match self.targets[usize::from(setting)].reading.value {
            Value::Number(number) => u32::try_from(number).ok().filter(|set| *set > 0),
            _ => None,
        };
        let speed = set(speed).ok_or(Reason::Axis(AxisRefusal::SpeedNotStated))?;
        let acceleration =
            set(acceleration).ok_or(Reason::Axis(AxisRefusal::AccelerationNotStated))?;
        let (rates, limits) = match &of.conversion {
            Some((Conversion::Axis(scale), limits)) => {
                ((scale.rate(speed)?, scale.rate(acceleration)?), limits)
            }
            _ => ((speed, acceleration), &of.limits),
        };
        let within = |quantity: Quantity, rate: u32| {
            let of_quantity = limits.iter().filter(|(of, _)| *of == quantity);
            of_quantity.into_iter().all(|(_, limits)| limits.contains(rate.into()))
        };
        if !within(Quantity::Speed, rates.0) || !within(Quantity::Acceleration, rates.1) {
            return Err(Reason::OutOfRange);
        }
        Ok(MoveRates {
            speed: rates.0,
            acceleration: rates.1,
        })
    }

    /// Forgets where an axis's last move ends once the axis is neither moving nor standing
    /// ready: homing, switched off or in a fault, it is no longer on its way there.
    pub fn drop_abandoned_ends(&mut self) {
        for target in &mut self.targets {
            if let Some(axis) = target.axis
                && !matches!(axis.state, AxisState::Idle | AxisState::Moving)
            {
                target.end = None;
            }
        }
    }

    /// Writes a value to a target's owner: a device's driver, or the reading itself. A value
    /// [`to_device`](Self::to_device) rejects doesn't reach the owner.
    pub fn write(&mut self, target: TargetId, value: Value) -> Result<(), Reason> {
        let value = self.to_device(target, value)?;
        let move_rates = match value {
            Value::AxisCommand(AxisCommand::MoveTo { .. }) => Some(self.move_rates(target)?),
            _ => None,
        };
        let Binding { owner, local } = self.targets[usize::from(target)].binding;
        match owner {
            Owner::Device(device) => {
                let slot = &mut self.devices[device];
                let mut io = DeviceIo {
                    period: self.period,
                    decoding: false,
                    own: &slot.targets,
                    targets: &mut self.targets,
                    sdo: SdoAccess {
                        mail: &mut self.mail,
                        pending: &mut slot.sdo_pending,
                        slot: device as u16,
                        position: slot.position,
                    },
                    move_rates,
                };
                slot.device.apply(local, value, &mut io)?;
                if let Value::AxisCommand(command) = value {
                    let of = &mut self.targets[usize::from(target)];
                    // A drive that starts over after every turn ends within the turn.
                    let turn = of.turn;
                    of.end = match command {
                        AxisCommand::MoveTo { position, .. } => {
                            Some(turn.map_or(position, |turn| position.rem_euclid(turn)))
                        }
                        // A held move still ends where it was going.
                        AxisCommand::Hold | AxisCommand::Resume => of.end,
                        _ => None,
                    };
                }
                Ok(())
            }
            Owner::Reading => {
                self.targets[usize::from(target)].reading.value = value;
                Ok(())
            }
        }
    }
}

/// A function's access to the signals. A read gives the value as it is now in this period: an
/// input as this period's exchange carried it, an output as the next exchange will carry it. A
/// set takes effect at once, passes no `on_command` function, and the last one in a period wins.
pub struct Io {
    pub(crate) core: Rc<RefCell<Core>>,
}

impl Io {
    /// Counts periods since start.
    pub fn period(&self) -> u64 {
        self.core.borrow().period
    }

    pub fn read<H: Read>(&self, handle: H) -> H::Reading {
        handle.read(self)
    }

    pub fn set<H: Set>(&self, handle: H, value: H::Value) -> H::Done {
        handle.set(self, value)
    }

    /// Stops the axis. A function that calls this in every period keeps it stopped, also against
    /// a move a client commands in such a period.
    pub fn stop(&self, axis: Axis) {
        self.write(axis.0, Value::AxisCommand(AxisCommand::Stop))
            .expect("a device takes an axis's stop in every state");
    }

    /// The target's value, and whether it is known: its own state, or carried by this period's
    /// exchange.
    pub(super) fn value(&self, target: TargetId) -> (Value, bool) {
        let core = self.core.borrow();
        let of = &core.targets[usize::from(target)];
        let known = of.always_known || of.reading.fresh_at == Some(core.period);
        (core.shown(target), known)
    }

    pub(super) fn write(&self, target: TargetId, value: Value) -> Result<(), Reason> {
        self.core.borrow_mut().write(target, value)
    }
}

pub(super) mod sealed {
    pub trait Handle {}
}

/// A handle [`Io::read`] takes.
pub trait Read: sealed::Handle + Copy {
    type Reading;
    #[doc(hidden)]
    fn read(self, io: &Io) -> Self::Reading;
}

/// A handle [`Io::set`] takes.
pub trait Set: sealed::Handle + Copy {
    type Value;
    /// What the set returns: nothing where the target takes every value, the device's answer
    /// where it can refuse one.
    type Done;
    #[doc(hidden)]
    fn set(self, io: &Io, value: Self::Value) -> Self::Done;
}

impl sealed::Handle for Input {}
impl sealed::Handle for Output {}
impl sealed::Handle for Axis {}
impl sealed::Handle for Measured {}
impl sealed::Handle for NumberInput {}
impl sealed::Handle for NumberOutput {}

pub(super) fn digital(value: Value) -> bool {
    match value {
        Value::Digital(level) => level,
        _ => unreachable!("a digital handle on another kind of target"),
    }
}

impl Read for Input {
    /// `None` while the level is not known: no exchange carried it in this period.
    type Reading = Option<bool>;
    fn read(self, io: &Io) -> Option<bool> {
        let (value, known) = io.value(self.0);
        known.then(|| digital(value))
    }
}

impl Read for Output {
    /// The level the next exchange carries.
    type Reading = bool;
    fn read(self, io: &Io) -> bool {
        digital(io.value(self.0).0)
    }
}

impl Set for Output {
    type Value = bool;
    type Done = ();
    fn set(self, io: &Io, level: bool) {
        io.write(self.0, Value::Digital(level))
            .expect("a device takes either level of a digital output in every state");
    }
}

impl Read for Axis {
    /// The whole of what the axis reports, in the axis's unit. `None` while it is not known:
    /// no exchange carried it in this period.
    type Reading = Option<AxisReading>;
    fn read(self, io: &Io) -> Option<AxisReading> {
        let (_, known) = io.value(self.0);
        let reading = io.core.borrow().axis(self.0);
        reading.filter(|_| known)
    }
}

impl Set for Axis {
    type Value = AxisCommand;
    /// The cycle or the axis's driver refuses a command as it would a client's; no `on_command`
    /// function sees it.
    type Done = Result<(), Reason>;
    fn set(self, io: &Io, command: AxisCommand) -> Result<(), Reason> {
        io.write(self.0, Value::AxisCommand(command))
    }
}

impl Read for Measured {
    /// `None` while the quantity is not known: no exchange carried it in this period, or the
    /// sensor has no measurement.
    type Reading = Option<f64>;
    fn read(self, io: &Io) -> Option<f64> {
        match io.value(self.0) {
            (Value::Measurement(measurement), known) => measurement.filter(|_| known),
            _ => unreachable!("a measurement handle on another kind of target"),
        }
    }
}

pub(super) fn number(value: Value) -> i32 {
    match value {
        Value::Number(number) => number,
        _ => unreachable!("a number's handle on another kind of target"),
    }
}

impl Read for NumberInput {
    /// `None` while the number is not known: no exchange carried it in this period.
    type Reading = Option<i32>;
    fn read(self, io: &Io) -> Option<i32> {
        let (value, known) = io.value(self.0);
        known.then(|| number(value))
    }
}

impl Read for NumberOutput {
    /// The number the next exchange carries.
    type Reading = i32;
    fn read(self, io: &Io) -> i32 {
        number(io.value(self.0).0)
    }
}

impl Set for NumberOutput {
    type Value = i32;
    /// The cycle refuses a number outside the output's limits, the device one it cannot carry.
    type Done = Result<(), Reason>;
    fn set(self, io: &Io, number: i32) -> Result<(), Reason> {
        io.write(self.0, Value::Number(number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by(distance: i32) -> Value {
        Value::AxisCommand(AxisCommand::MoveBy { distance })
    }

    fn to(position: i32) -> Value {
        Value::AxisCommand(AxisCommand::MoveTo {
            position,
            direction: None,
        })
    }

    /// Standing a little off where its last move ended, as an axis within its position window.
    fn standing(target: Option<i32>) -> Option<AxisReading> {
        Some(AxisReading {
            position: 1040,
            target,
            ..AxisReading::INITIAL
        })
    }

    #[test]
    fn a_move_by_a_distance_ends_that_far_from_where_the_last_move_ended_not_from_where_the_axis_stands()
    {
        assert_eq!(absolute(by(-300), standing(Some(1000))), Ok(to(700)));
    }

    #[test]
    fn a_move_by_a_distance_starts_from_the_position_where_no_move_ended() {
        assert_eq!(absolute(by(-300), standing(None)), Ok(to(740)));
    }

    #[test]
    fn a_move_by_a_distance_that_ends_beyond_what_a_position_holds_is_out_of_range() {
        let far = Some(AxisReading {
            position: i32::MAX - 1,
            ..AxisReading::INITIAL
        });
        assert_eq!(absolute(by(2), far), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_value_that_is_no_move_by_a_distance_stays_as_it_is() {
        for value in [to(5), Value::AxisCommand(AxisCommand::Stop), Value::Digital(true)] {
            assert_eq!(absolute(value, standing(Some(1000))), Ok(value));
        }
    }
}
