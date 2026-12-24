//! What a function block is called with: [`Io`] reads and sets any signal, wired or virtual,
//! through the typed handles the configuration gave out.

use super::convert::Conversion;
use crate::device::{DeviceIo, DeviceSlot, Local, SdoAccess};
use crate::runtime::device_mail::DeviceMail;
use ethercat_port::{
    AxisCommand, AxisFeature, AxisReading, AxisRefusal, AxisState, Limits, Quantity, Reading,
    Reason, Role, TargetId, TargetKind, Value,
};
use std::cell::RefCell;
use std::rc::Rc;

/// A digital input, or any other read-only digital signal: a device's fault, the bus's
/// `exchange_failed`, a virtual signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output(pub(crate) TargetId);
/// An analog input: terminal counts, read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalogInput(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalogOutput(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis(pub(crate) TargetId);
/// A measured quantity, such as a distance sensor's reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measured(pub(crate) TargetId);
/// A number a device reports, or any other read-only number, such as a sensor's own grade of
/// its measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberInput(pub(crate) TargetId);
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
    AnalogInput,
    AnalogOutput,
    Axis,
    Measured,
    NumberInput
);

/// A handle of a signal whose quantities a machine can state limits for: what is commanded.
pub trait Limited: sealed::Handle + Copy {
    #[doc(hidden)]
    fn target(self) -> TargetId;
}

impl Limited for AnalogOutput {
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
    /// The members of its axis's group, for the target that takes the axis's commands. Empty for
    /// any other.
    pub members: Box<[(Role, TargetId)]>,
    /// For what an axis reports: the target that takes that axis's commands, and what this one
    /// is of the axis.
    pub member_of: Option<(TargetId, Role)>,
    /// One turn in the device's values, for a rotary axis.
    pub turn: Option<i32>,
    /// What its axis can be used for.
    pub features: Box<[AxisFeature]>,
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
fn absolute(value: Value, now: AxisReading) -> Result<Value, Reason> {
    let Value::AxisCommand(AxisCommand::MoveBy {
        distance,
        speed,
        acceleration,
    }) = value
    else {
        return Ok(value);
    };
    let from = now.target.unwrap_or(now.position);
    Ok(Value::AxisCommand(AxisCommand::MoveTo {
        position: from.checked_add(distance).ok_or(Reason::OutOfRange)?,
        speed,
        acceleration,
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
        let of = &self.targets[usize::from(target)];
        let value = of.reading.value;
        match (&of.conversion, of.member_of) {
            // Converted as a whole: one member can depend on another, as a speed behind a
            // linkage on the position.
            (_, Some((axis, role))) => self.shown_axis(axis).member(role).unwrap_or(value),
            (Some((conversion, _)), _) => conversion.from_device(value),
            (None, _) => value,
        }
    }

    /// What an axis reports, as function blocks and clients see it.
    pub fn shown_axis(&self, axis: TargetId) -> AxisReading {
        let device = self.device_axis(axis);
        match &self.targets[usize::from(axis)].conversion {
            Some((Conversion::Axis(conversion), _)) => conversion.reading(device),
            _ => device,
        }
    }

    /// What an axis reports, in its drive's values. `axis` takes its commands.
    fn device_axis(&self, axis: TargetId) -> AxisReading {
        let members = self.targets[usize::from(axis)].members.iter();
        let readings = members.map(|(role, of)| (*role, self.targets[usize::from(*of)].reading));
        AxisReading::gathered(readings, self.period)
    }

    /// Keeps where an axis's last move ends, in its drive's values.
    fn set_last_move_end(&mut self, axis: TargetId, end: Option<i32>) {
        let members = self.targets[usize::from(axis)].members.iter();
        if let Some((_, of)) = members.into_iter().find(|(role, _)| *role == Role::LastMoveEnd) {
            let of = usize::from(*of);
            self.targets[of].reading.value = Value::Measurement(end.map(f64::from));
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
        let now = self.device_axis(target);
        let Some((conversion, device_limits)) = &of.conversion else {
            let value = absolute(value, now)?;
            within(limits, &value)?;
            return Ok(value);
        };
        let value = conversion.to_device(value, &now)?;
        within(device_limits, &value)?;
        Ok(value)
    }

    /// Forgets where an axis's last move ends once the axis is neither moving nor standing
    /// ready: homing, switched off or in a fault, it is no longer on its way there.
    pub fn drop_abandoned_ends(&mut self) {
        for target in 0..self.targets.len() {
            if self.targets[target].members.is_empty() {
                continue;
            }
            let axis = target as TargetId;
            let state = self.device_axis(axis).state;
            if !matches!(state, AxisState::Idle | AxisState::Moving) {
                self.set_last_move_end(axis, None);
            }
        }
    }

    /// Writes a value to a target's owner: a device's driver, or the reading itself. A value
    /// [`to_device`](Self::to_device) rejects doesn't reach the owner.
    pub fn write(&mut self, target: TargetId, value: Value) -> Result<(), Reason> {
        let given = value;
        let value = self.to_device(target, value)?;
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
                };
                slot.device.apply(local, value, &mut io)?;
                if let Value::AxisCommand(command) = value {
                    // A drive that starts over after every turn ends within the turn.
                    let turn = self.targets[usize::from(target)].turn;
                    let end = match command {
                        AxisCommand::MoveTo { position, .. }
                        | AxisCommand::MoveProfile { position, .. } => {
                            Some(turn.map_or(position, |turn| position.rem_euclid(turn)))
                        }
                        // A held move still ends where it was going.
                        AxisCommand::Hold | AxisCommand::Resume => self.device_axis(target).target,
                        _ => None,
                    };
                    self.set_last_move_end(target, end);
                    self.targets[usize::from(target)].reading.value = given;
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
impl sealed::Handle for AnalogInput {}
impl sealed::Handle for AnalogOutput {}
impl sealed::Handle for Axis {}
impl sealed::Handle for Measured {}
impl sealed::Handle for NumberInput {}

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

fn analog(value: Value) -> i16 {
    match value {
        Value::Analog(counts) => counts,
        _ => unreachable!("an analog handle on another kind of target"),
    }
}

impl Read for AnalogInput {
    /// `None` while the counts are not known: no exchange carried them in this period.
    type Reading = Option<i16>;
    fn read(self, io: &Io) -> Option<i16> {
        let (value, known) = io.value(self.0);
        known.then(|| analog(value))
    }
}

impl Read for AnalogOutput {
    /// The counts the next exchange carries.
    type Reading = i16;
    fn read(self, io: &Io) -> i16 {
        analog(io.value(self.0).0)
    }
}

impl Set for AnalogOutput {
    type Value = i16;
    /// The device refuses counts outside the output's range.
    type Done = Result<(), Reason>;
    fn set(self, io: &Io, counts: i16) -> Result<(), Reason> {
        io.write(self.0, Value::Analog(counts))
    }
}

impl Read for Axis {
    /// `None` while what the axis reports is not known.
    type Reading = Option<AxisReading>;
    fn read(self, io: &Io) -> Option<AxisReading> {
        let (_, known) = io.value(self.0);
        known.then(|| io.core.borrow().shown_axis(self.0))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn by(distance: i32) -> Value {
        Value::AxisCommand(AxisCommand::MoveBy {
            distance,
            speed: Some(7),
            acceleration: None,
        })
    }

    fn to(position: i32) -> Value {
        Value::AxisCommand(AxisCommand::MoveTo {
            position,
            speed: Some(7),
            acceleration: None,
            direction: None,
        })
    }

    /// Standing a little off where its last move ended, as an axis within its position window.
    fn standing(target: Option<i32>) -> AxisReading {
        AxisReading {
            position: 1040,
            target,
            ..AxisReading::INITIAL
        }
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
        let far = AxisReading {
            position: i32::MAX - 1,
            ..AxisReading::INITIAL
        };
        assert_eq!(absolute(by(2), far), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_value_that_is_no_move_by_a_distance_stays_as_it_is() {
        for value in [to(5), Value::AxisCommand(AxisCommand::Stop), Value::Digital(true)] {
            assert_eq!(absolute(value, standing(Some(1000))), Ok(value));
        }
    }
}
