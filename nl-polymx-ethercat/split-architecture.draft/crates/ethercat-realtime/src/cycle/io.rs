//! What a function block is called with: [`Io`] reads and sets any signal, wired or virtual,
//! through the typed handles the configuration gave out.

use crate::conversion::Conversion;
use crate::device::{AxisReading, DeviceIo, DeviceSlot, Local, MoveRates, SdoAccess, drive_command};
use crate::runtime::device_mail::DeviceMail;
use crate::start::config::{AxisParts, DisableWhileMoving};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, FunctionId, Limits, Quantity, Reading, Reason,
    TargetId, TargetKind, Value,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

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
/// A whole number a device reports, or any other read-only whole number, such as a sensor's own
/// grade of its measurement or an analog input's counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberInput(pub(crate) TargetId);
/// A whole number a device takes, such as an analog output's counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberOutput(pub(crate) TargetId);
/// A value with decimals that is written, in its signal's unit: a device's number through its
/// scale, such as a brightness in percent, or the speed an axis's moves are made at.
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecimalOutput(pub(crate) TargetId);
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
    NumberOutput,
    DecimalOutput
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

impl Limited for DecimalOutput {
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
    /// The value it starts with, in the device's values.
    pub starts_with: Value,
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
    /// What a `Disable` of its axis does while the axis moves or homes.
    pub disable_while_moving: DisableWhileMoving,
    /// Its axis was given a stop and still moves.
    pub braking: Option<Braking>,
}

/// How an axis that was given a stop slows down.
#[derive(Clone, Copy)]
pub(crate) struct Braking {
    /// The lowest speed it had since the stop, either way round, in the device's values.
    slowest: u32,
    /// For how many periods it has not been slower.
    no_slower_for: u32,
    /// It is switched off once it no longer moves, or no longer slows down.
    then_off: bool,
}

impl Braking {
    /// As the stop is given.
    const BEGUN: Braking = Braking { slowest: u32::MAX, no_slower_for: 0, then_off: false };

    /// The same after a period in which the axis had this `speed`.
    fn after(self, speed: i32) -> Braking {
        match speed.unsigned_abs() {
            slower if slower < self.slowest => Braking { slowest: slower, no_slower_for: 0, ..self },
            _ => Braking { no_slower_for: self.no_slower_for.saturating_add(1), ..self },
        }
    }
}

/// How long an axis that was given a stop may go on without slowing down before its power stage
/// may be switched off in motion: its drive does not take the stop then. A gentle ramp takes as
/// long as it takes.
pub(crate) const SLOWS_DOWN_WITHIN: Duration = Duration::from_secs(1);

impl Target {
    /// A device's target as after a start, for a device whose driver begins anew. What the cycle
    /// keeps itself stays as it is.
    fn begin_anew(&mut self) {
        // Every field is named, so that whoever adds one decides here what becomes of it.
        let Target {
            reading,
            axis,
            end,
            braking,
            starts_with,
            binding,
            kind: _,
            reported: _,
            always_known: _,
            limits: _,
            conversion: _,
            parts: _,
            turn: _,
            features: _,
            move_settings: _,
            disable_while_moving: _,
        } = self;
        if !matches!(binding.owner, Owner::Device(_)) {
            return;
        }
        *reading = Reading { value: *starts_with, fresh_at: None };
        *axis = axis.map(|_| AxisReading::INITIAL);
        *end = None;
        *braking = None;
    }

    /// Its axis is given a stop and is then to be switched off.
    fn stop_then_switch_off(&mut self) {
        let braking = self.braking.unwrap_or(Braking::BEGUN);
        self.braking = Some(Braking { then_off: true, ..braking });
    }
}

/// Everything a function's [`Io`] reaches. The cycle borrows it for its own steps and lets go
/// of it around every function call.
pub(crate) struct Core {
    pub period: u64,
    /// Whether this period's exchange worked.
    pub exchanging: bool,
    /// [`SLOWS_DOWN_WITHIN`] in periods.
    pub slows_down_within: u32,
    /// In description order.
    pub targets: Vec<Target>,
    pub devices: Vec<DeviceSlot>,
    /// The devices' SDO transfers to the mailbox thread, and its answers.
    pub mail: DeviceMail,
    /// Why devices take no command in this period; `None` while the machine is in control
    /// ([`ethercat_port::bus_target::IN_CONTROL`]).
    pub out_of_control: Option<Reason>,
    /// The function that is being called.
    pub running: FunctionId,
    /// The first function that asked for the start state since this period started.
    pub asked_by: Option<FunctionId>,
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
    /// Takes the declared devices of a ring that was set up again, with their new drivers and the
    /// queue of their transfers, and gives back those before. Every target of a device is as
    /// after a start, also one that a function block has set since control was lost: that is
    /// where the set-up left the devices.
    pub fn begin_anew(
        &mut self,
        devices: Vec<DeviceSlot>,
        mail: DeviceMail,
    ) -> (Vec<DeviceSlot>, DeviceMail) {
        for target in &mut self.targets {
            target.begin_anew();
        }
        (std::mem::replace(&mut self.devices, devices), std::mem::replace(&mut self.mail, mail))
    }

    /// States per declared device whether it answers, as its condition for that.
    pub fn note_who_answers(&mut self, answering: impl IntoIterator<Item = bool>) {
        for (slot, answers) in self.devices.iter().zip(answering) {
            let condition = &mut self.targets[usize::from(slot.not_answering)];
            condition.reading.value = Value::Digital(!answers);
        }
    }

    /// Whether the device of a target answered when it was looked at last.
    fn answers(&self, target: TargetId) -> bool {
        let Owner::Device(device) = self.targets[usize::from(target)].binding.owner else {
            return true;
        };
        let condition = self.devices[device].not_answering;
        self.targets[usize::from(condition)].reading.value == Value::Digital(false)
    }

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

    /// An axis's whole reading as function blocks see it: in the axis's unit, each amount
    /// with its decimals.
    pub fn axis(&self, axis: TargetId) -> Option<AxisReading<f64>> {
        let reading = self.axis_of_device(axis)?;
        match &self.targets[usize::from(axis)].conversion {
            Some((Conversion::Axis(scale), _)) => Some(scale.reading(reading)),
            // Every axis of a device has its conversion.
            _ => None,
        }
    }

    /// Makes every axis's parts of what the axis reads now: its measured amounts, whether it
    /// is held, whether it has its reference, its fault code, and whether its torque is kept off. Each part gets the device's
    /// value, as any target holds it, and is converted where it is read. Each is as fresh as
    /// the axis's reading, and a measured part holds none until an exchange carried one. The
    /// safe-torque-off part is never fresh while the drive does not tell: unknown, not closed.
    pub fn split_axes(&mut self) {
        for axis in 0..self.targets.len() {
            let Some(parts) = self.targets[axis].parts else {
                continue;
            };
            let Some(shown) = self.axis_of_device(axis as TargetId) else {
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
                (parts.referenced, Value::Digital(shown.referenced)),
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

    /// A value written to a target, as the target's owner takes it. A value that is not a
    /// finite number is rejected, whoever gives it. A command its axis does not
    /// have is rejected, and so is a move with a direction on an axis that is not rotary. A
    /// value outside the target's limits is rejected; so is one its conversion refuses, and one
    /// that is outside the limits of the target's driver once converted. A move by a distance
    /// is held to the positions a move to where it ends is held to.
    pub fn to_device(&self, target: TargetId, value: Value) -> Result<Value, Reason> {
        if !value.is_finite() {
            return Err(Reason::OutOfRange);
        }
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
        within(&of.limits, &value)?;
        if let Value::AxisCommand(by @ AxisCommand::MoveBy { .. }) = value {
            let position = self.move_end(target, by).ok_or(Reason::OutOfRange)?;
            let to_its_end = AxisCommand::MoveTo { position, direction: None };
            within(&of.limits, &Value::AxisCommand(to_its_end))?;
        }
        let Some((conversion, device_limits)) = &of.conversion else {
            return Ok(value);
        };
        let value = conversion.to_device(value, self.axis_of_device(target))?;
        within(device_limits, &value)?;
        Ok(value)
    }

    /// Where a command would have an axis's move end, in the axis's unit: the position of a
    /// move to one, and for a move by a distance that far from where the axis's last move
    /// ends, or from where the axis stands where it has no such end, which is where the port
    /// says such a move starts whichever drive makes it. On a rotary axis it is a place of
    /// the turn. `None` for a command that is no such move, and for an end that is no finite
    /// number.
    pub fn move_end(&self, axis: TargetId, command: AxisCommand) -> Option<f64> {
        let end = match command {
            AxisCommand::MoveTo { position, .. } => position,
            AxisCommand::MoveBy { distance } => self.axis(axis)?.move_by_starts_at() + distance,
            _ => return None,
        };
        let end = match &self.targets[usize::from(axis)].conversion {
            Some((Conversion::Axis(scale), _)) => scale.within_turn(end),
            _ => end,
        };
        Some(end).filter(|end| end.is_finite())
    }

    /// What a move of this axis is made with now: its two settings, which hold the device's
    /// values as any target does. A setting that holds none refuses the move.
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
        Ok(MoveRates { speed, acceleration })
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

    /// Whether an axis moves or homes, by what its driver reported last.
    fn in_motion(&self, axis: TargetId) -> bool {
        let state = self.targets[usize::from(axis)].axis.map(|axis| axis.state);
        matches!(state, Some(AxisState::Moving | AxisState::Homing))
    }

    /// What reaches an axis's driver of a command, by what the axis's machine states for a
    /// `Disable` in motion ([`DisableWhileMoving`]): the command itself, the stop that goes
    /// ahead of a disable, or `None` for a command that changes nothing because the axis is
    /// already on its way to being switched off.
    fn as_the_axis_takes_it(
        &mut self,
        axis: TargetId,
        command: AxisCommand,
    ) -> Result<Option<AxisCommand>, Reason> {
        let moving = self.in_motion(axis);
        let of = &mut self.targets[usize::from(axis)];
        if of.braking.is_some_and(|braking| braking.then_off) {
            return match command {
                AxisCommand::Stop => Ok(Some(command)),
                AxisCommand::Disable => Ok(None),
                _ => Err(Reason::Axis(AxisRefusal::Busy)),
            };
        }
        if command != AxisCommand::Disable || !moving {
            return Ok(Some(command));
        }
        let stop_not_taken =
            of.braking.is_some_and(|braking| braking.no_slower_for >= self.slows_down_within);
        match of.disable_while_moving {
            DisableWhileMoving::Refuse if !stop_not_taken => Err(Reason::Axis(AxisRefusal::Busy)),
            DisableWhileMoving::StopFirst => {
                of.stop_then_switch_off();
                Ok(Some(AxisCommand::Stop))
            }
            DisableWhileMoving::Refuse | DisableWhileMoving::AtOnce => Ok(Some(command)),
        }
    }

    /// Follows every axis that was given a stop until it no longer moves. One that is to be
    /// switched off then is, and also when it did not slow down for [`SLOWS_DOWN_WITHIN`]. An
    /// axis whose driver does not take the disable yet is tried again in the next period.
    /// Called after an exchange whose frame came back: the drives that are on the ring have
    /// their stop then. Where not every device took part no reading came with it, and an axis
    /// counts as moving on at the speed it read last. One whose drive does not answer has no
    /// stop yet: it is followed again once its drive does.
    pub fn switch_off_stopped_axes(&mut self) {
        for axis in 0..self.targets.len() {
            let axis = axis as TargetId;
            let moves = self.in_motion(axis);
            if moves && !self.answers(axis) {
                continue;
            }
            let of = &mut self.targets[usize::from(axis)];
            let Some(braking) = of.braking else {
                continue;
            };
            let braking = braking.after(of.axis.map_or(0, |axis| axis.speed));
            of.braking = Some(braking).filter(|braking| moves || braking.then_off);
            let done = !moves || braking.no_slower_for >= self.slows_down_within;
            if done && braking.then_off {
                // One that is refused leaves the axis to be switched off in the next period.
                let _ = self.hand_over(axis, Value::AxisCommand(AxisCommand::Disable));
            }
        }
    }

    /// Whether an axis is still to be switched off.
    pub fn switches_axes_off(&self) -> bool {
        let to_be = |target: &Target| target.braking.is_some_and(|braking| braking.then_off);
        self.targets.iter().any(to_be)
    }

    /// Puts the devices where they are after a start, whatever was commanded: every output at
    /// the value it starts with, every axis stopped and switched off once it stands.
    pub fn go_to_start_state(&mut self) {
        for target in 0..self.targets.len() {
            let of = &mut self.targets[target];
            if !of.kind.writable() || !matches!(of.binding.owner, Owner::Device(_)) {
                continue;
            }
            let value = match of.kind {
                TargetKind::Axis => {
                    of.stop_then_switch_off();
                    Value::AxisCommand(AxisCommand::Stop)
                }
                _ => of.starts_with,
            };
            self.hand_over(target as TargetId, value)
                .expect("a device takes an output's first value and an axis's stop in every state");
        }
        self.switch_off_stopped_axes();
    }

    /// Whether a target takes this value now, for what the exchange with the ring has to do
    /// with it: while the machine is out of control and while exchanges fail a device takes
    /// only what its driver accepts without an exchange.
    pub fn takes_now(&self, target: TargetId, value: Value) -> Result<(), Reason> {
        let Binding { owner, local } = self.targets[usize::from(target)].binding;
        let Owner::Device(device) = owner else {
            return Ok(());
        };
        let why = match self.out_of_control {
            Some(why) => why,
            None if self.exchanging => return Ok(()),
            None => Reason::NotExchanging,
        };
        let value = self.to_device(target, value)?;
        match self.devices[device].device.accepts_without_exchange(local, &value) {
            true => Ok(()),
            false => Err(why),
        }
    }

    /// Writes a value to a target's owner: a device's driver, or the reading itself. A value
    /// [`to_device`](Self::to_device) rejects doesn't reach the owner, and an axis's command
    /// reaches it as [`as_the_axis_takes_it`](Self::as_the_axis_takes_it) gives it.
    pub fn write(&mut self, target: TargetId, value: Value) -> Result<(), Reason> {
        let value = self.to_device(target, value)?;
        let value = match value {
            Value::AxisCommand(command) => match self.as_the_axis_takes_it(target, command)? {
                Some(taken) => Value::AxisCommand(taken),
                None => return Ok(()),
            },
            other => other,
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
        // In the device's values, as the command is by now.
        let by_starts_at = self.axis_of_device(target).map(|axis| axis.move_by_starts_at());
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
                // In the drive's units by now: whole numbers.
                if let Ok(command) = drive_command(value) {
                    let of = &mut self.targets[usize::from(target)];
                    // A drive that starts over after every turn ends within the turn.
                    let turn = of.turn;
                    let within_turn = |position: i32| {
                        turn.map_or(position, |turn| position.rem_euclid(turn))
                    };
                    of.end = match command {
                        AxisCommand::MoveTo { position, .. } => Some(within_turn(position)),
                        AxisCommand::MoveBy { distance } => by_starts_at
                            .and_then(|from| from.checked_add(distance))
                            .map(within_turn),
                        // A held move still ends where it was going.
                        AxisCommand::Hold | AxisCommand::Resume => of.end,
                        _ => None,
                    };
                    of.braking = match command {
                        AxisCommand::Stop => Some(of.braking.unwrap_or(Braking::BEGUN)),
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

    /// Asks for the machine's start state, for as long as a function asks in every period: from
    /// the next period on the machine is as after a loss of control. Every output of a device
    /// goes once to the value it starts with, every axis is stopped and switched off,
    /// `bus.in_control` is off, and a command to a device is refused with the name of the
    /// function that asked first in the period before. What a function sets on an output
    /// stands.
    ///
    /// Do not ask because `bus.in_control` is off: the asking keeps it off. A function that
    /// asks because of the ring reads `bus.exchange_failed`.
    // Provisional name.
    pub fn ask_for_start_state(&self) {
        let core = &mut *self.core.borrow_mut();
        core.asked_by.get_or_insert(core.running);
    }

    /// Where `command` would have the axis's move end, in the axis's unit: for an `on_command`
    /// function that holds an axis to positions, whichever way the move is given. The position
    /// of a move to one; for a move by a distance, that far from where the axis's last move
    /// ends, or from where the axis stands where it has no such end; a place of the turn on a
    /// rotary axis. `None` for a command that is no such move, and for an end that is no
    /// finite number, which the cycle rejects. An `on_command` function is asked before the
    /// cycle looks whether the axis takes a move by a distance at all.
    pub fn move_end(&self, axis: Axis, command: AxisCommand) -> Option<f64> {
        self.core.borrow().move_end(axis.0, command)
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
impl sealed::Handle for DecimalOutput {}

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
    /// The whole of what the axis reports, in the axis's unit, each amount with its decimals.
    /// `None` while it is not known: no exchange carried it in this period.
    type Reading = Option<AxisReading<f64>>;
    fn read(self, io: &Io) -> Option<AxisReading<f64>> {
        let (_, known) = io.value(self.0);
        let reading = io.core.borrow().axis(self.0);
        reading.filter(|_| known)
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

/// A value with decimals that is always there. It is a measurement where no client writes it: a
/// virtual signal only functions set, and a move setting of an axis that takes no moves.
pub(super) fn decimal(value: Value) -> f64 {
    match value {
        Value::Decimal(value) | Value::Measurement(Some(value)) => value,
        _ => unreachable!("a handle of a value with decimals on another kind of target"),
    }
}

impl Read for DecimalOutput {
    /// The value the next exchange carries, in the signal's unit: what was set, as close as
    /// the device resolves it.
    type Reading = f64;
    fn read(self, io: &Io) -> f64 {
        decimal(io.value(self.0).0)
    }
}

impl Set for DecimalOutput {
    type Value = f64;
    /// The cycle refuses a value that is no finite number and one outside the signal's limits,
    /// the device one it cannot carry.
    type Done = Result<(), Reason>;
    fn set(self, io: &Io, value: f64) -> Result<(), Reason> {
        io.write(self.0, Value::Decimal(value))
    }
}
