//! What a function block is called with: [`Io`] reads and sets any signal, wired or virtual,
//! through the typed handles the configuration gave out.

use super::control::Control;
use super::target::{Owner, READ_PARTS, Target};
use crate::axis_driver::{AxisReading, MoveRates, drive_command};
use crate::device::{DeviceIo, DeviceSlot, SdoAccess};
use crate::runtime::device_mail::DeviceMail;
use crate::start::config::CONTROL_LOSS;
use crate::start::control_loss::code_of;
use ethercat_port::{AxisCommand, AxisRefusal, Command, FunctionId, Limits, Quantity, Reason, TargetId, Value};
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

/// A signal function blocks and clients only read: a level (`bool`), an integer (`i64`) or a
/// float (`f64`), as they see it: a device's count with a conversion is a float. A device's
/// input, a fault, a measured distance, the bus's `exchange_failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input<T: SignalValue = bool>(pub(crate) TargetId, pub(crate) PhantomData<T>);

/// A signal function blocks set, of the same types as an [`Input`]: a device's output, a
/// setting of an axis, or a virtual signal, also one a client only reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output<T: SignalValue = bool>(pub(crate) TargetId, pub(crate) PhantomData<T>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis(pub(crate) TargetId);

impl<T: SignalValue> Input<T> {
    /// The target behind the handle, to recognise it in a command.
    pub fn id(self) -> TargetId {
        self.0
    }
}

impl<T: SignalValue> Output<T> {
    /// The target behind the handle, to recognise it in a command.
    pub fn id(self) -> TargetId {
        self.0
    }

    /// What this command is to set the signal to; `None` for a command to another target.
    // Provisional name.
    pub fn commanded_by(self, command: &Command) -> Option<T> {
        T::of(command.value).filter(|_| command.target == self.0)
    }
}

impl Axis {
    /// The target behind the handle, to recognise it in a command.
    pub fn id(self) -> TargetId {
        self.0
    }

    /// What this command has the axis do; `None` for a command to another target.
    // Provisional name.
    pub fn commanded_by(self, command: &Command) -> Option<AxisCommand> {
        command.value.axis_command().ok().filter(|_| command.target == self.0)
    }

    /// The limits this axis has for one quantity once the machine has started, to hold another
    /// signal to with [`Config::limit`](crate::Config::limit).
    pub fn limits_of(self, quantity: Quantity) -> StatedLimits {
        StatedLimits::OfAnAxis(self, quantity)
    }
}

/// What a machine holds a signal to with [`Config::limit`](crate::Config::limit).
#[derive(Debug, Clone, Copy)]
pub enum StatedLimits {
    These(Limits),
    /// Those of an axis, known only at the start: its driver narrows what the machine states.
    OfAnAxis(Axis, Quantity),
}

impl From<Limits> for StatedLimits {
    fn from(limits: Limits) -> StatedLimits {
        StatedLimits::These(limits)
    }
}

mod only_these {
    pub trait Value {}
    impl Value for bool {}
    impl Value for i64 {}
    impl Value for f64 {}
}

/// What a signal can hold: a level (`bool`), an integer (`i64`) or a float (`f64`).
pub trait SignalValue: only_these::Value + Copy {
    /// What setting an [`Output`] returns: nothing for a level, which every signal accepts, and
    /// for a number whether it was accepted.
    type Done;
    #[doc(hidden)]
    fn value(self) -> Value;
    /// `None` for a value of another type, and for a measurement that is absent.
    #[doc(hidden)]
    fn of(value: Value) -> Option<Self>;
    #[doc(hidden)]
    fn done(accepted: Result<(), Reason>) -> Self::Done;
}

impl SignalValue for bool {
    type Done = ();
    fn value(self) -> Value {
        Value::Boolean(self)
    }
    fn of(value: Value) -> Option<bool> {
        value.boolean().ok()
    }
    fn done(accepted: Result<(), Reason>) {
        accepted.expect("a signal accepts either level in every state");
    }
}

impl SignalValue for i64 {
    type Done = Result<(), Reason>;
    fn value(self) -> Value {
        Value::Integer(self)
    }
    fn of(value: Value) -> Option<i64> {
        value.integer().ok()
    }
    fn done(accepted: Result<(), Reason>) -> Result<(), Reason> {
        accepted
    }
}

impl SignalValue for f64 {
    type Done = Result<(), Reason>;
    fn value(self) -> Value {
        Value::Float(Some(self))
    }
    fn of(value: Value) -> Option<f64> {
        value.float().ok()
    }
    fn done(accepted: Result<(), Reason>) -> Result<(), Reason> {
        accepted
    }
}

/// A handle of a signal whose quantities a machine can state limits for: what is commanded. The
/// [`TargetId`] is for code that does not know which type the signal ends up with, such as what
/// reads a machine file.
pub trait Limited: sealed::Handle + Copy {
    #[doc(hidden)]
    fn target(self) -> TargetId;
}

impl Limited for Output<i64> {
    fn target(self) -> TargetId {
        self.0
    }
}

impl Limited for Output<f64> {
    fn target(self) -> TargetId {
        self.0
    }
}

impl Limited for TargetId {
    fn target(self) -> TargetId {
        self
    }
}

impl Limited for Axis {
    fn target(self) -> TargetId {
        self.0
    }
}

/// How long an axis that was sent a stop may go on without slowing down before its power stage
/// may be switched off in motion: its drive ignores the stop then. A gentle ramp takes as
/// long as it takes.
pub(crate) const SLOWS_DOWN_WITHIN: Duration = Duration::from_secs(1);

/// Everything a function's [`Io`] reaches. The cycle borrows it for its own steps and lets go
/// of it around every function call.
pub(crate) struct Core {
    pub period: u64,
    /// [`SLOWS_DOWN_WITHIN`] in periods.
    pub slows_down_within: u32,
    /// In description order.
    pub targets: Vec<Target>,
    pub devices: Vec<DeviceSlot>,
    /// The devices' SDO transfers to the mailbox thread, and its answers.
    pub mail: DeviceMail,
    pub control: Control,
    /// The function that is being called.
    pub running: FunctionId,
}

impl Core {
    /// Takes the declared devices of a ring that was set up again, with their new drivers and the
    /// queue of their transfers, and gives back those before. Every target of a device is as
    /// after a start, also one that a function block has set since control was lost: that is
    /// where the set-up left the devices.
    pub fn begin_anew(&mut self, devices: Vec<DeviceSlot>, mail: DeviceMail) -> (Vec<DeviceSlot>, DeviceMail) {
        for target in &mut self.targets {
            target.begin_anew();
        }
        (std::mem::replace(&mut self.devices, devices), std::mem::replace(&mut self.mail, mail))
    }

    /// States per declared device whether it answers, as its condition for that.
    pub fn note_who_answers(&mut self, answering: impl IntoIterator<Item = bool>) {
        for (slot, answers) in self.devices.iter().zip(answering) {
            let condition = &mut self.targets[usize::from(slot.not_answering)];
            condition.reading.value = Value::Boolean(!answers);
        }
    }

    /// Whether the device of a target answered when it was looked at last.
    fn answers(&self, target: TargetId) -> bool {
        let Owner::Device { slot, .. } = self.targets[usize::from(target)].owner else {
            return true;
        };
        let condition = self.devices[slot].not_answering;
        self.targets[usize::from(condition)].reading.value == Value::Boolean(false)
    }

    /// Has the cycle's own target for it tell what keeps the server from controlling the machine.
    pub fn tell_control_loss(&mut self) {
        let code = self.control.lost_because().map_or(0, code_of);
        self.targets[CONTROL_LOSS].reading.value = Value::Integer(code.into());
    }

    /// Makes every axis's parts of what the axis reads now.
    pub fn split_axes(&mut self) {
        for axis in 0..self.targets.len() {
            let Some(record) = &self.targets[axis].axis else {
                continue;
            };
            let (shown, first_part) = (record.shown(), usize::from(record.parts));
            let fresh_at = self.targets[axis].reading.fresh_at;
            for (target, part) in self.targets[first_part..].iter_mut().zip(&READ_PARTS) {
                target.reading = part.reading(&shown, fresh_at);
            }
        }
    }

    /// What a move of this axis is made with now: its two settings, which hold the device's
    /// values as any target does. A setting that holds none refuses the move.
    fn move_rates(&self, axis: TargetId) -> Result<MoveRates, Reason> {
        let axis = self.targets[usize::from(axis)].axis.as_ref().ok_or(Reason::NoSuchCommand)?;
        let [speed, acceleration] = axis.move_settings();
        // A setting of 0 is none: the machine stated no highest value to start it from, and
        // nothing was written to it.
        let set = |setting: TargetId| {
            let counts = self.targets[usize::from(setting)].reading.value.integer().ok()?;
            u32::try_from(counts).ok().filter(|set| *set > 0)
        };
        let speed = set(speed).ok_or(Reason::Axis(AxisRefusal::SpeedNotStated))?;
        let acceleration = set(acceleration).ok_or(Reason::Axis(AxisRefusal::AccelerationNotStated))?;
        Ok(MoveRates { speed, acceleration })
    }

    /// Follows every axis that was sent a stop until it no longer moves. One that is to be
    /// switched off then is, and also when it did not slow down for [`SLOWS_DOWN_WITHIN`]. An
    /// axis whose driver does not accept the disable yet is tried again in the next period.
    /// Called after an exchange whose frame came back: the drives that are on the ring have
    /// their stop then. Where not every device took part no reading came with it, and an axis
    /// counts as moving on at the speed it read last. One whose drive does not answer has no
    /// stop yet: it is followed again once its drive does.
    pub fn switch_off_stopped_axes(&mut self) {
        for target in 0..self.targets.len() {
            let Some(axis) = &self.targets[target].axis else {
                continue;
            };
            let id = target as TargetId;
            if axis.in_motion() && !self.answers(id) {
                continue;
            }
            let slows_down_within = self.slows_down_within;
            if self.targets[target].axis.as_mut().is_some_and(|axis| axis.brakes(slows_down_within)) {
                // One that is refused leaves the axis to be switched off in the next period.
                let _ = self.hand_over(id, Value::AxisCommand(AxisCommand::Disable));
            }
        }
    }

    /// Whether an axis is still to be switched off.
    pub fn switches_axes_off(&self) -> bool {
        self.targets.iter().any(Target::is_to_be_switched_off)
    }

    /// Whether an axis whose drive answers still brakes before it is switched off. It ends: an
    /// axis that does not slow down is switched off too.
    pub fn brakes_an_axis(&self) -> bool {
        let mut axes = (0..).zip(&self.targets).filter(|(_, target)| target.is_to_be_switched_off());
        axes.any(|(axis, _)| self.answers(axis))
    }

    /// Puts the devices where they are after a start, whatever was commanded: every output at
    /// the value it starts with, every axis stopped and switched off once it stands.
    pub fn go_to_start_state(&mut self) {
        for target in 0..self.targets.len() {
            let of = &mut self.targets[target];
            if !of.info.writable || !of.is_of_a_device() {
                continue;
            }
            let value = match &mut of.axis {
                Some(axis) => {
                    axis.stop_then_switch_off();
                    Value::AxisCommand(AxisCommand::Stop)
                }
                None => of.starts_with,
            };
            self.hand_over(target as TargetId, value)
                .expect("a device accepts an output's first value and an axis's stop in every state");
        }
        self.switch_off_stopped_axes();
    }

    /// Whether a target accepts this value now, for what the exchange with the ring has to do
    /// with it: while the machine is out of control and while exchanges fail a device accepts
    /// only what its driver accepts without an exchange.
    pub fn takes_now(&self, target: TargetId, value: Value) -> Result<(), Reason> {
        let of = &self.targets[usize::from(target)];
        let Owner::Device { slot, local } = of.owner else {
            return Ok(());
        };
        let Some(why) = self.control.not_reached() else {
            return Ok(());
        };
        let value = of.to_device(value)?;
        match self.devices[slot].device.accepts_without_exchange(local, &value) {
            true => Ok(()),
            false => Err(Reason::DevicesNotReached(why)),
        }
    }

    /// Writes a value to a target's owner: a device's driver, or the reading itself. A value
    /// [`Target::to_device`] rejects doesn't reach the owner, and an axis's command reaches it
    /// as [`AxisRecord::accepts`](super::target::AxisRecord::accepts) gives it.
    pub fn write(&mut self, target: TargetId, value: Value) -> Result<(), Reason> {
        let of = &mut self.targets[usize::from(target)];
        let value = match (of.to_device(value)?, &mut of.axis) {
            (Value::AxisCommand(command), Some(axis)) => match axis.accepts(command, self.slows_down_within)? {
                Some(accepted) => Value::AxisCommand(accepted),
                None => return Ok(()),
            },
            (other, _) => other,
        };
        self.hand_over(target, value)
    }

    /// Gives a target's owner a value that is in the owner's own values.
    fn hand_over(&mut self, target: TargetId, value: Value) -> Result<(), Reason> {
        let move_rates = match value {
            Value::AxisCommand(AxisCommand::MoveTo { .. } | AxisCommand::MoveBy { .. }) => {
                Some(self.move_rates(target)?)
            }
            _ => None,
        };
        let of = &self.targets[usize::from(target)];
        let by_starts_at = of.axis.as_ref().map(|axis| axis.move_by_starts_at());
        match of.owner {
            Owner::Device { slot: index, local } => {
                let slot = &mut self.devices[index];
                let mut io = DeviceIo {
                    period: self.period,
                    decoding: false,
                    own: &slot.targets,
                    targets: &mut self.targets,
                    sdo: SdoAccess {
                        mail: &mut self.mail,
                        pending: &mut slot.sdo_pending,
                        slot: index as u16,
                        position: slot.position,
                    },
                    move_rates,
                };
                slot.device.apply(local, value, &mut io)?;
                // In the drive's units by now: whole numbers.
                if let Ok(command) = drive_command(value)
                    && let Some(axis) = &mut self.targets[usize::from(target)].axis
                    && let Some(by_starts_at) = by_starts_at
                {
                    axis.accepted(command, by_starts_at);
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
            .expect("a device accepts an axis's stop in every state");
    }

    /// Asks for the machine's start state, for as long as a function asks in every period: from
    /// the next period on the machine is as after a loss of control. Every output of a device
    /// goes once to the value it starts with, every axis is stopped and switched off,
    /// `bus.control_loss` holds the code of the function that asked first in the period before,
    /// and a command to a device is refused with its name. What a function sets on an output
    /// stands.
    ///
    /// Do not ask because `bus.control_loss` is not 0: the asking keeps it so. A function that
    /// asks because of the ring reads `bus.exchange_failed`.
    // Provisional name.
    pub fn ask_for_start_state(&self) {
        let core = &mut *self.core.borrow_mut();
        core.control.ask_for_start_state(core.running);
    }

    /// Where `command` would have the axis's move end, in the axis's unit: for an `on_command`
    /// function that holds an axis to positions, whichever way the move is sent. The position
    /// of a move to one; for a move by a distance, that far from where the axis's last move
    /// ends, or from where the axis stands where it has no such end. `None` for a command that
    /// is no such move, and for an end that is no finite number, which the cycle rejects. An
    /// `on_command` function is asked before the cycle looks whether the axis accepts a move by a
    /// distance at all.
    pub fn move_end(&self, axis: Axis, command: AxisCommand) -> Option<f64> {
        self.core.borrow().targets[usize::from(axis.0)].axis.as_ref()?.move_end(command)
    }

    /// The target's value, and whether it is known: its own state, or carried by this period's
    /// exchange.
    pub(super) fn value(&self, target: TargetId) -> (Value, bool) {
        let core = self.core.borrow();
        let of = &core.targets[usize::from(target)];
        let known = of.is_always_known() || of.reading.fresh_at == Some(core.period);
        (of.shown(), known)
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
    /// What the set returns: nothing where the target accepts every value, the device's answer
    /// where it can refuse one.
    type Done;
    #[doc(hidden)]
    fn set(self, io: &Io, value: Self::Value) -> Self::Done;
}

impl<T: SignalValue> sealed::Handle for Input<T> {}
impl<T: SignalValue> sealed::Handle for Output<T> {}
impl sealed::Handle for Axis {}
impl sealed::Handle for TargetId {}

impl<T: SignalValue> Read for Input<T> {
    /// `None` while the value is not known: no exchange carried it in this period, or the
    /// sensor has no measurement.
    type Reading = Option<T>;
    fn read(self, io: &Io) -> Option<T> {
        let (value, known) = io.value(self.0);
        T::of(value).filter(|_| known)
    }
}

impl<T: SignalValue> Read for Output<T> {
    /// What it was last set to: of a device's output what the next exchange carries, a number
    /// as close as the device resolves it.
    type Reading = T;
    fn read(self, io: &Io) -> T {
        T::of(io.value(self.0).0).expect("the start checked the type, and an output is never absent")
    }
}

impl<T: SignalValue> Set for Output<T> {
    type Value = T;
    /// The cycle refuses a float that is not finite and a number outside the signal's limits; the
    /// device refuses one it cannot carry.
    type Done = T::Done;
    fn set(self, io: &Io, value: T) -> T::Done {
        T::done(io.write(self.0, value.value()))
    }
}

impl Read for Axis {
    /// The whole of what the axis reports, in the axis's unit, each amount with its decimals.
    /// `None` while it is not known: no exchange carried it in this period.
    type Reading = Option<AxisReading<f64>>;
    fn read(self, io: &Io) -> Option<AxisReading<f64>> {
        let (_, known) = io.value(self.0);
        let core = io.core.borrow();
        let axis = core.targets[usize::from(self.0)].axis.as_ref();
        axis.filter(|_| known).map(|axis| axis.shown())
    }
}

impl Set for Axis {
    type Value = AxisCommand;
    /// The cycle or the axis's driver refuses a command as it would a client's, also for the
    /// exchange that failed; no `on_command` function sees it.
    type Done = Result<(), Reason>;
    fn set(self, io: &Io, command: AxisCommand) -> Result<(), Reason> {
        let command = Value::AxisCommand(command);
        io.core.borrow().takes_now(self.0, command)?;
        io.write(self.0, command)
    }
}
