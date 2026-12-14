//! Binding: how a device or a rule gets from its table in the machine file to the targets it
//! declares and the targets it reads. One [`Binder`] serves both, and it is the only code that
//! knows what a target is called.

use crate::device::{Factory, Local};
use crate::machine::Signal;
use crate::rules::{Rule, RuleKind};
use ethercat_port::{TargetId, TargetInfo, TargetKind, Value};
use serde::de::DeserializeOwned;

/// What a part gets to bind itself: its table, the entries wired to it, the means to declare
/// targets of its own and to resolve other parts' targets by the names its table gives.
pub struct Binder<'a> {
    /// What the part's own targets are named after: a rule's name, a device's model and position.
    pub(crate) label: &'a str,
    pub(crate) position: Option<u16>,
    pub(crate) config: &'a toml::Table,
    pub(crate) signals: Vec<&'a Signal>,
    /// Per signal, whether a target was declared for it.
    pub(crate) taken: Vec<bool>,
    /// Every target declared so far, by any part.
    pub(crate) targets: &'a mut Vec<TargetInfo>,
    pub(crate) initial: &'a mut Vec<Value>,
    /// This part's targets, by its own numbering.
    pub(crate) own: Vec<TargetId>,
    /// Every name this part resolved.
    pub(crate) binds: Vec<String>,
}

/// One signal the machine file wires to a device, as the device sees it: the signal's own keys.
#[derive(Clone, Copy)]
pub struct Entry<'a> {
    index: usize,
    signal: &'a Signal,
}

impl Entry<'_> {
    /// The signal's table without the keys the binder reads itself. Use
    /// `#[serde(deny_unknown_fields)]`.
    pub fn config<C: DeserializeOwned>(&self) -> Result<C, String> {
        self.signal.config()
    }

    /// A problem with this entry, worded so the start error says which signal it is.
    pub fn error(&self, problem: impl std::fmt::Display) -> String {
        format!("{}: {problem}", self.signal.name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalogOutput(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis(pub(crate) TargetId);
/// A condition another part declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag(pub(crate) TargetId);
/// Any target, to recognise it in a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guard(pub(crate) TargetId);

macro_rules! handle_id {
    ($($handle:ident),*) => {$(
        impl $handle {
            pub fn id(self) -> TargetId {
                self.0
            }
        }
    )*};
}
handle_id!(Input, Output, AnalogOutput, Axis, Flag, Target, Guard);

impl<'a> Binder<'a> {
    /// The part's own table: a `[[device]]` without `position` and `model`, a `[rule.<name>]`
    /// without `kind`. Use `#[serde(deny_unknown_fields)]`.
    pub fn config<C: DeserializeOwned>(&self) -> Result<C, String> {
        toml::Value::Table(self.config.clone())
            .try_into()
            .map_err(|error: toml::de::Error| error.to_string())
    }

    /// The signals the machine file wires to this device, in file order.
    pub fn entries(&self) -> Vec<Entry<'a>> {
        self.signals
            .iter()
            .enumerate()
            .map(|(index, signal)| Entry { index, signal })
            .collect()
    }

    /// Declares the target of one entry. Every entry needs exactly one.
    pub fn target(
        &mut self,
        entry: Entry,
        kind: TargetKind,
        initial: Value,
        range: Option<(i16, i16)>,
    ) -> Result<Local, String> {
        let signal = self.signals[entry.index];
        if self.taken[entry.index] {
            return Err(entry.error("declared twice"));
        }
        if let Some(wanted) = &signal.kind
            && wanted != kind.name()
        {
            return Err(entry.error(format_args!(
                "the machine file says {wanted}, the device offers a {}",
                kind.name()
            )));
        }
        self.taken[entry.index] = true;
        Ok(self.declare(
            TargetInfo {
                name: signal.name.clone(),
                kind,
                device: self.position,
                group: signal.group.clone(),
                range,
                unit: None,
            },
            initial,
        ))
    }

    /// States the unit of a declared target's values.
    pub fn unit(&mut self, target: Local, unit: &'static str) {
        let id = self.own[usize::from(target)];
        self.targets[usize::from(id)].unit = Some(unit);
    }

    /// Declares a condition of the part as a whole. Clients and rules read it as a target named
    /// after the part and `code`. `code` may name a piece of the part that has no target of
    /// its own, such as an axis nothing is wired to.
    pub fn condition(&mut self, code: &str) -> Local {
        let name = format!("{}.{code}", self.label);
        self.declare_condition(name)
    }

    /// Declares a condition of one of the part's targets, named after that target and `code`.
    pub fn condition_of(&mut self, target: Local, code: &str) -> Local {
        let of = &self.targets[usize::from(self.own[usize::from(target)])].name;
        let name = format!("{of}.{code}");
        self.declare_condition(name)
    }

    fn declare_condition(&mut self, name: String) -> Local {
        self.declare(
            TargetInfo {
                name,
                kind: TargetKind::Condition,
                device: self.position,
                group: None,
                range: None,
                unit: None,
            },
            Value::Digital(false),
        )
    }

    /// Declares a guard that clients apply and release, named after the part. Commands to it
    /// reach [`Rule::apply`].
    pub fn held_guard(&mut self) -> Guard {
        let local = self.declare(
            TargetInfo {
                name: self.label.to_owned(),
                kind: TargetKind::HeldGuard,
                device: self.position,
                group: None,
                range: None,
                unit: None,
            },
            Value::Digital(false),
        );
        Guard(self.own[usize::from(local)])
    }

    fn declare(&mut self, info: TargetInfo, initial: Value) -> Local {
        self.own.push(self.targets.len() as TargetId);
        self.targets.push(info);
        self.initial.push(initial);
        (self.own.len() - 1) as Local
    }

    pub fn input(&mut self, name: &str) -> Result<Input, String> {
        self.resolve(name, Some(TargetKind::DigitalIn)).map(Input)
    }

    pub fn output(&mut self, name: &str) -> Result<Output, String> {
        self.resolve(name, Some(TargetKind::DigitalOut)).map(Output)
    }

    pub fn analog_output(&mut self, name: &str) -> Result<AnalogOutput, String> {
        self.resolve(name, Some(TargetKind::AnalogOut))
            .map(AnalogOutput)
    }

    pub fn axis(&mut self, name: &str) -> Result<Axis, String> {
        self.resolve(name, Some(TargetKind::Axis)).map(Axis)
    }

    pub fn flag(&mut self, name: &str) -> Result<Flag, String> {
        self.resolve(name, Some(TargetKind::Condition)).map(Flag)
    }

    pub fn any(&mut self, name: &str) -> Result<Target, String> {
        self.resolve(name, None).map(Target)
    }

    /// A target some part declared before this one: every device's for a rule, the devices
    /// earlier on the ring for a device.
    fn resolve(&mut self, name: &str, kind: Option<TargetKind>) -> Result<TargetId, String> {
        let Some(id) = self.targets.iter().position(|target| target.name == name) else {
            return Err(format!("no target named {name}"));
        };
        let found = self.targets[id].kind;
        if let Some(kind) = kind
            && kind != found
        {
            return Err(format!(
                "{name} is a {}, not a {}",
                found.name(),
                kind.name()
            ));
        }
        self.binds.push(name.to_owned());
        Ok(id as TargetId)
    }
}

pub(crate) type BindRule = fn(&mut Binder) -> Result<Box<dyn Rule>, String>;

/// What a server can bind a machine file's tables to: device models and rule kinds.
pub struct Parts {
    factories: Vec<Box<dyn Factory>>,
    rules: Vec<(&'static str, BindRule)>,
}

impl Default for Parts {
    fn default() -> Parts {
        Parts::new()
    }
}

impl Parts {
    /// The rule kinds every server has: `mutually_exclusive` and `held_guard`. No device model.
    pub fn new() -> Parts {
        Parts {
            factories: Vec::new(),
            rules: Vec::new(),
        }
        .rule::<crate::builtin::MutuallyExclusive>()
        .rule::<crate::builtin::HeldGuard>()
    }

    pub fn device(mut self, factory: impl Factory) -> Parts {
        for model in factory.models() {
            assert!(
                self.factory(model).is_none(),
                "device model {model} is registered twice"
            );
        }
        self.factories.push(Box::new(factory));
        self
    }

    pub fn rule<R: RuleKind>(mut self) -> Parts {
        assert!(
            self.rule_kind(R::KIND).is_none(),
            "rule kind {} is registered twice",
            R::KIND
        );
        self.rules.push((R::KIND, bind_boxed::<R>));
        self
    }

    pub(crate) fn factory(&self, model: &str) -> Option<&dyn Factory> {
        self.factories
            .iter()
            .find(|factory| factory.models().contains(&model))
            .map(|factory| &**factory)
    }

    pub(crate) fn rule_kind(&self, kind: &str) -> Option<BindRule> {
        self.rules
            .iter()
            .find(|(name, _)| *name == kind)
            .map(|(_, bind)| *bind)
    }

    pub fn models(&self) -> Vec<&'static str> {
        self.factories.iter().flat_map(|f| f.models()).collect()
    }

    pub fn rule_kinds(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.rules.iter().map(|(name, _)| *name)
    }
}

fn bind_boxed<R: RuleKind>(binder: &mut Binder) -> Result<Box<dyn Rule>, String> {
    let config: R::Config = binder.config()?;
    Ok(Box::new(R::bind(config, binder)?))
}
