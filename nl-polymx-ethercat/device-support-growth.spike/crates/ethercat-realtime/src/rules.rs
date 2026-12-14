//! Protection rules: machine logic on the cycle thread. A rule sees the current [`View`], can
//! refuse commands before they reach a driver, force outputs and raise conditions.
//!
//! A machine supplies its rules as Rust types registered by kind ([`RuleKinds::with`]), and
//! configures each instance in a `[rule.<name>]` table of its machine file.

use ethercat_port::{
    AxisCommand, AxisReading, Command, CycleEnd, Reading, RuleId, Source, TargetId, TargetInfo,
    TargetKind, Value,
};
use serde::de::DeserializeOwned;

pub trait Rule: Send + 'static {
    /// Every command, before it reaches a driver. An `Err` refuses it with that reason.
    fn admit(&mut self, _view: &View, _command: &Command) -> Result<(), &'static str> {
        Ok(())
    }

    /// Every period after the commands, also when the exchange failed. A rule has the last word.
    fn evaluate(&mut self, _view: &View, _actions: &mut Actions) {}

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

type BindFn = fn(toml::Table, &mut Binder) -> Result<Box<dyn Rule>, String>;

/// The rule kinds a server knows.
pub struct RuleKinds {
    kinds: Vec<(&'static str, BindFn)>,
}

impl RuleKinds {
    /// The kinds every server has: `mutually_exclusive` and `held_guard`.
    pub fn builtin() -> RuleKinds {
        RuleKinds { kinds: Vec::new() }
            .with::<crate::builtin::MutuallyExclusive>()
            .with::<crate::builtin::HeldGuard>()
    }

    pub fn with<R: RuleKind>(mut self) -> RuleKinds {
        assert!(
            self.find(R::KIND).is_none(),
            "rule kind {} is registered twice",
            R::KIND
        );
        self.kinds.push((R::KIND, bind_boxed::<R>));
        self
    }

    pub(crate) fn find(&self, kind: &str) -> Option<BindFn> {
        self.kinds
            .iter()
            .find(|(name, _)| *name == kind)
            .map(|(_, bind)| *bind)
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.kinds.iter().map(|(name, _)| *name)
    }
}

fn bind_boxed<R: RuleKind>(
    config: toml::Table,
    binder: &mut Binder,
) -> Result<Box<dyn Rule>, String> {
    let config: R::Config = toml::Value::Table(config)
        .try_into()
        .map_err(|error: toml::de::Error| error.to_string())?;
    Ok(Box::new(R::bind(config, binder)?))
}

/// Resolves the names a rule uses, at startup.
pub struct Binder<'a> {
    pub(crate) targets: &'a mut Vec<TargetInfo>,
    pub(crate) rule_name: &'a str,
    pub(crate) binds: Vec<String>,
    pub(crate) guard: Option<TargetId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input(TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output(TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalogOutput(TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis(TargetId);
/// Any named target, for rules that only refuse commands to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target(TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guard(TargetId);

macro_rules! handle_id {
    ($($handle:ident),*) => {$(
        impl $handle {
            pub fn id(self) -> TargetId {
                self.0
            }
        }
    )*};
}
handle_id!(Input, Output, AnalogOutput, Axis, Target, Guard);

impl Binder<'_> {
    pub fn input(&mut self, name: &str) -> Result<Input, String> {
        self.bind(name, Some(TargetKind::DigitalIn)).map(Input)
    }

    pub fn output(&mut self, name: &str) -> Result<Output, String> {
        self.bind(name, Some(TargetKind::DigitalOut)).map(Output)
    }

    pub fn analog_output(&mut self, name: &str) -> Result<AnalogOutput, String> {
        self.bind(name, Some(TargetKind::AnalogOut))
            .map(AnalogOutput)
    }

    pub fn axis(&mut self, name: &str) -> Result<Axis, String> {
        self.bind(name, Some(TargetKind::Axis)).map(Axis)
    }

    pub fn target(&mut self, name: &str) -> Result<Target, String> {
        self.bind(name, None).map(Target)
    }

    /// Declares this rule's held guard: a target named after the rule that clients apply and
    /// release. At most one per rule.
    pub fn held_guard(&mut self) -> Guard {
        assert!(
            self.guard.is_none(),
            "rule {} declares a second held guard",
            self.rule_name
        );
        let id = self.targets.len() as TargetId;
        self.targets.push(TargetInfo {
            name: self.rule_name.to_owned(),
            kind: TargetKind::HeldGuard,
            device: None,
            group: None,
            range: None,
            unit: None,
        });
        self.guard = Some(id);
        Guard(id)
    }

    fn bind(&mut self, name: &str, kind: Option<TargetKind>) -> Result<TargetId, String> {
        let Some(id) = self.targets.iter().position(|target| target.name == name) else {
            return Err(format!("no target named {name}"));
        };
        let found = self.targets[id].kind;
        if kind.is_some_and(|kind| kind != found) {
            return Err(format!(
                "{name} is a {}, not a {}",
                found.name(),
                kind.unwrap().name()
            ));
        }
        self.binds.push(name.to_owned());
        Ok(id as TargetId)
    }
}

/// What a rule sees: every target's reading in the current period.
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
    pub(crate) period: u64,
    /// Per target, this period's force and the rule behind it.
    pub(crate) forces: &'a mut [Option<(Value, RuleId)>],
    pub(crate) port: &'a mut CycleEnd,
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

    /// Reports that a condition started. Call it on the transition, not every period.
    pub fn raise(&mut self, code: &'static str) {
        self.port
            .condition(Source::Rule(self.rule), code, true, self.period);
    }

    pub fn clear(&mut self, code: &'static str) {
        self.port
            .condition(Source::Rule(self.rule), code, false, self.period);
    }
}
