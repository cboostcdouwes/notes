//! Binding: how a device gets from its configuration and its named signals to the targets it
//! declares. The [`Binder`] is the only code that knows what a target is called.

use std::time::Duration;
use crate::device::Local;
use ethercat_port::{Limits, Origin, Quantity, TargetId, TargetInfo, TargetKind, Value};

/// A named signal of a device: its name and what wires it to the device, in the device's own
/// terms (a channel, a port, an axis).
#[derive(Debug, Clone, PartialEq)]
pub struct Signal<W> {
    pub name: String,
    /// When given, the name of the kind of value the device must declare for the signal.
    pub kind: Option<String>,
    pub wiring: W,
}

impl<W> Signal<W> {
    pub fn new(name: &str, wiring: W) -> Signal<W> {
        Signal {
            name: name.to_owned(),
            kind: None,
            wiring,
        }
    }

    /// Refuses the start unless the device declares a target of this kind for the signal.
    pub fn kind(mut self, kind: TargetKind) -> Signal<W> {
        self.kind = Some(kind.name().to_owned());
        self
    }
}

/// What a device gets to bind itself: the signals wired to it, and the means to declare targets
/// of its own.
pub struct Binder<'a, W> {
    /// What the device's conditions are named after: its model and position.
    pub(crate) label: &'a str,
    pub(crate) position: u16,
    pub(crate) period: Duration,
    pub(crate) signals: &'a [Signal<W>],
    /// Per signal, whether a target was declared for it.
    pub(crate) taken: Vec<bool>,
    /// Every target declared so far, by any device.
    pub(crate) targets: &'a mut Vec<TargetInfo>,
    pub(crate) initial: &'a mut Vec<Value>,
    /// This device's targets, by its own numbering.
    pub(crate) own: Vec<TargetId>,
}

/// One signal wired to a device, as the device sees it.
pub struct Entry<'a, W> {
    index: usize,
    signal: &'a Signal<W>,
}

impl<W> Clone for Entry<'_, W> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<W> Copy for Entry<'_, W> {}

impl<'a, W> Entry<'a, W> {
    pub fn wiring(&self) -> &'a W {
        &self.signal.wiring
    }

    /// A problem with this entry, worded so the start error says which signal it is.
    pub fn error(&self, problem: impl std::fmt::Display) -> String {
        format!("{}: {problem}", self.signal.name)
    }
}

impl<'a, W> Binder<'a, W> {
    /// How long one period of the machine's cycle is: what a device counts its own times in.
    pub fn period(&self) -> Duration {
        self.period
    }

    /// The signals wired to this device, in the order the configuration gave them.
    pub fn entries(&self) -> Vec<Entry<'a, W>> {
        self.signals
            .iter()
            .enumerate()
            .map(|(index, signal)| Entry { index, signal })
            .collect()
    }

    /// Declares the target of one entry, which clients only read. Its kind is that of
    /// `initial`. Every entry needs exactly one target.
    pub fn input(&mut self, entry: Entry<W>, initial: Value) -> Result<Local, String> {
        self.target(entry, false, initial)
    }

    /// Declares the target of one entry, which clients write: an output or an axis. Its kind
    /// is that of `initial`. Every entry needs exactly one target.
    pub fn output(&mut self, entry: Entry<W>, initial: Value) -> Result<Local, String> {
        self.target(entry, true, initial)
    }

    fn target(&mut self, entry: Entry<W>, writable: bool, initial: Value) -> Result<Local, String> {
        let kind = TargetKind::of(&initial);
        let signal = &self.signals[entry.index];
        if self.taken[entry.index] {
            return Err(entry.error("declared twice"));
        }
        if let Some(wanted) = &signal.kind
            && wanted != kind.name()
        {
            return Err(entry.error(format_args!(
                "the configuration says {wanted}, the device offers a {}",
                kind.name()
            )));
        }
        self.taken[entry.index] = true;
        Ok(self.declare(
            TargetInfo {
                name: signal.name.clone(),
                kind,
                writable,
                origin: Origin::Wired,
                device: Some(self.position),
                features: Vec::new(),
                limits: Vec::new(),
                unit: None,
                fault_codes: &[],
                part_of: None,
            },
            initial,
        ))
    }

    /// Declares a further target of the device as a part of one it declared: named
    /// `<whole>.<part>` and described as belonging to it. For what a signal of the configuration
    /// brings with it beyond its own target, such as a sensor's grade of its measurement.
    /// `writable` says whether clients write it.
    pub fn part_of(&mut self, whole: Local, part: &str, writable: bool, initial: Value) -> Local {
        let of = self.own[usize::from(whole)];
        let name = format!("{}.{part}", self.targets[usize::from(of)].name);
        self.declare(
            TargetInfo {
                name,
                kind: TargetKind::of(&initial),
                writable,
                origin: Origin::Wired,
                device: Some(self.position),
                features: Vec::new(),
                limits: Vec::new(),
                unit: None,
                fault_codes: &[],
                part_of: Some(of),
            },
            initial,
        )
    }

    /// States the limits of one quantity of a declared target, in the target's unit. The cycle
    /// rejects a command or a function's set outside them before it reaches the device.
    pub fn limit(&mut self, target: Local, quantity: Quantity, limits: Limits) {
        let id = self.own[usize::from(target)];
        self.targets[usize::from(id)].limits.push((quantity, limits));
    }

    /// States what the fault codes a declared target reports mean, by code.
    pub fn fault_codes(&mut self, target: Local, codes: &'static [(u32, &'static str)]) {
        let id = self.own[usize::from(target)];
        self.targets[usize::from(id)].fault_codes = codes;
    }

    /// States the unit of a declared target's values.
    pub fn unit(&mut self, target: Local, unit: &str) {
        let id = self.own[usize::from(target)];
        self.targets[usize::from(id)].unit = Some(unit.to_owned());
    }

    /// Declares a condition of the device as a whole: something it reports as going on, such as
    /// a fault. Clients and functions read it as a level that is always known, true
    /// while it lasts, named after the device and `code`. `code` may name a piece of the device
    /// that has no target of its own, such as an axis nothing is wired to.
    pub fn condition(&mut self, code: &str) -> Local {
        let name = format!("{}.{code}", self.label);
        self.declare_condition(name, None)
    }

    /// Declares a condition of one of the device's targets, named after that target and `code`
    /// and described as a part of it.
    pub fn condition_of(&mut self, target: Local, code: &str) -> Local {
        let of = self.own[usize::from(target)];
        let name = format!("{}.{code}", self.targets[usize::from(of)].name);
        self.declare_condition(name, Some(of))
    }

    fn declare_condition(&mut self, name: String, part_of: Option<TargetId>) -> Local {
        self.declare(
            TargetInfo {
                name,
                kind: TargetKind::Digital,
                writable: false,
                origin: Origin::Virtual,
                device: Some(self.position),
                features: Vec::new(),
                limits: Vec::new(),
                unit: None,
                fault_codes: &[],
                part_of,
            },
            Value::Digital(false),
        )
    }

    fn declare(&mut self, info: TargetInfo, initial: Value) -> Local {
        self.own.push(self.targets.len() as TargetId);
        self.targets.push(info);
        self.initial.push(initial);
        (self.own.len() - 1) as Local
    }
}
