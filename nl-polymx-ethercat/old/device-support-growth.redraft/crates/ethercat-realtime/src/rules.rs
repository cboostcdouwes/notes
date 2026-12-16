//! Protection rules: machine logic on the cycle thread. A rule sees the current [`View`], can
//! refuse commands before they reach a driver, force outputs and raise conditions.
//!
//! A machine supplies its rules as Rust types registered by kind ([`crate::Parts::rule`]), and
//! configures each instance in a `[rule.<name>]` table of its machine file.

use crate::bind::{AnalogOutput, Axis, Binder, Flag, Guard, Input, Output};
use crate::device::{Io, Local};
use ethercat_port::{AxisCommand, AxisReading, Command, Reading, RuleId, TargetId, Value};
use serde::de::DeserializeOwned;

pub trait Rule: Send + 'static {
    /// Every command, before it reaches its owner. An `Err` refuses it with that reason.
    fn admit(&mut self, _view: &View, _command: &Command) -> Result<(), &'static str> {
        Ok(())
    }

    /// Every period after the commands, also when the exchange failed. A rule has the last word.
    fn evaluate(&mut self, _view: &View, _actions: &mut Actions) {}

    /// A command for a target this rule declared. As it stands it is a held guard's latch:
    /// applying an applied guard and releasing a released one are refused, and applying asks
    /// [`Rule::may_apply`].
    fn apply(&mut self, target: Local, value: Value, io: &mut Io) -> Result<(), &'static str> {
        let apply = value == Value::Digital(true);
        let applied = io.get(target) == Value::Digital(true);
        if apply == applied {
            return Err(if apply {
                "already applied"
            } else {
                "not applied"
            });
        }
        if apply {
            self.may_apply(&io.view())?;
        }
        io.set(target, value);
        Ok(())
    }

    /// A client asks to apply this rule's held guard. `Ok` latches it in the same step.
    fn may_apply(&mut self, _view: &View) -> Result<(), &'static str> {
        Err("this rule has no held guard")
    }
}

/// A rule type a machine file can name in `kind`.
pub trait RuleKind: Rule + Sized {
    const KIND: &'static str;
    /// The rest of the rule's table. Use `#[serde(deny_unknown_fields)]`.
    type Config: DeserializeOwned;

    /// Called once at startup. Resolves names to typed handles; an unknown or mistyped name is a
    /// startup error.
    fn bind(config: Self::Config, binder: &mut Binder) -> Result<Self, String>;
}

/// Every target's reading in the current period.
pub struct View<'a> {
    pub(crate) period: u64,
    pub(crate) readings: &'a [Reading],
}

impl View<'_> {
    pub fn period(&self) -> u64 {
        self.period
    }

    /// The input's level, or `None` when this period's exchange didn't carry it.
    pub fn input(&self, input: Input) -> Option<bool> {
        let reading = self.readings[usize::from(input.0)];
        (reading.fresh_at == Some(self.period)).then(|| digital(reading.value))
    }

    /// The level the next exchange carries.
    pub fn output(&self, output: Output) -> bool {
        digital(self.readings[usize::from(output.0)].value)
    }

    pub fn analog_output(&self, output: AnalogOutput) -> i16 {
        match self.readings[usize::from(output.0)].value {
            Value::Analog(counts) => counts,
            _ => unreachable!("an analog handle on another kind of target"),
        }
    }

    /// What the axis reported, or `None` when this period's exchange didn't carry it.
    pub fn axis(&self, axis: Axis) -> Option<AxisReading> {
        let reading = self.readings[usize::from(axis.0)];
        match reading.value {
            Value::Axis(status) => (reading.fresh_at == Some(self.period)).then_some(status),
            _ => unreachable!("an axis handle on another kind of target"),
        }
    }

    /// Whether the condition lasts, as its owner last stated it.
    pub fn raised(&self, flag: Flag) -> bool {
        digital(self.readings[usize::from(flag.0)].value)
    }

    pub fn applied(&self, guard: Guard) -> bool {
        digital(self.readings[usize::from(guard.0)].value)
    }
}

fn digital(value: Value) -> bool {
    match value {
        Value::Digital(level) => level,
        _ => unreachable!("a digital handle on another kind of target"),
    }
}

/// What a rule can do in [`Rule::evaluate`].
///
/// A force writes through: the output keeps the forced value after the rule lets go, so a
/// refused or overridden command can't take effect later. While a rule forces an output, every
/// command to it is refused naming the rule. When two rules force one output, the first in the
/// machine file wins.
pub struct Actions<'a> {
    pub(crate) rule: RuleId,
    /// Per target, this period's force and the rule behind it.
    pub(crate) forces: &'a mut [Option<(Value, RuleId)>],
    /// The rule's own targets, by its numbering.
    pub(crate) targets: &'a [TargetId],
    /// Per target, a condition level stated in this period's rules step.
    pub(crate) stated: &'a mut [Option<bool>],
}

impl Actions<'_> {
    pub fn force(&mut self, output: Output, level: bool) {
        self.force_value(output.0, Value::Digital(level));
    }

    pub fn force_analog(&mut self, output: AnalogOutput, counts: i16) {
        self.force_value(output.0, Value::Analog(counts));
    }

    /// Stops the axis and refuses every command to it while the rule keeps calling this.
    pub fn stop(&mut self, axis: Axis) {
        self.force_value(axis.0, Value::AxisCommand(AxisCommand::Stop));
    }

    fn force_value(&mut self, target: TargetId, value: Value) {
        let slot = &mut self.forces[usize::from(target)];
        if slot.is_none() {
            *slot = Some((value, self.rule));
        }
    }

    /// States that a condition this rule declared lasts. A level, not an edge.
    pub fn raise(&mut self, condition: Local) {
        self.stated[usize::from(self.targets[usize::from(condition)])] = Some(true);
    }

    pub fn clear(&mut self, condition: Local) {
        self.stated[usize::from(self.targets[usize::from(condition)])] = Some(false);
    }
}
