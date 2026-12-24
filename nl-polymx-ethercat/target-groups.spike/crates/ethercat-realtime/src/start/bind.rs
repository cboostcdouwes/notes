//! Binding: how a device gets from its configuration and its named signals to the targets it
//! declares. The [`Binder`] is the only code that knows what a target is called.

use std::time::Duration;
use crate::device::Local;
use ethercat_port::{
    AxisCommand, AxisReading, AxisState, Group, GroupKind, Limits, Origin, Quantity, Role,
    TargetId, TargetInfo, TargetKind, Value,
};

/// A named signal of a device: its name and what wires it to the device, in the device's own
/// terms (a channel, a port, an axis).
#[derive(Debug, Clone, PartialEq)]
pub struct Signal<W> {
    pub name: String,
    /// When given, the name of the kind the device must declare for the signal.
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
    /// Every group declared so far, by any device.
    pub(crate) groups: &'a mut Vec<Group>,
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

    /// Declares the axis of one entry: the target that takes its commands, which the answer
    /// names, and a target for each thing the axis reports, all in one group. `reports` is what
    /// the driver reports beyond what every axis does: its torque, its safe-torque-off input.
    /// The driver sets them all at once with [`DeviceIo::report_axis`](crate::DeviceIo).
    pub fn axis(
        &mut self,
        entry: Entry<W>,
        reports: &[Role],
        fault_codes: &'static [(i32, &'static str)],
    ) -> Result<Local, String> {
        let off = Value::AxisCommand(AxisCommand::Disable);
        let axis = self.wired(entry, TargetKind::Axis, off)?;
        let name = &self.signals[entry.index].name;
        let mut members = vec![(Role::Command, self.own[usize::from(axis)])];
        let always = [
            Role::State,
            Role::Position,
            Role::Speed,
            Role::LastMoveEnd,
            Role::Held,
            Role::FaultCode,
        ];
        for role in always.iter().chain(reports) {
            let initial = AxisReading::INITIAL.member(*role).unwrap_or(Value::Digital(false));
            let local = self.declare(
                TargetInfo {
                    name: format!("{name}.{}", role.name()),
                    kind: match initial {
                        Value::Digital(_) => TargetKind::DigitalIn,
                        Value::Number(_) => TargetKind::NumberIn,
                        _ => TargetKind::Measurement,
                    },
                    // The cycle keeps where the last move ends.
                    origin: match role {
                        Role::LastMoveEnd => Origin::Virtual,
                        _ => Origin::Wired,
                    },
                    device: Some(self.position),
                    features: Vec::new(),
                    limits: Vec::new(),
                    unit: None,
                    meanings: match role {
                        Role::State => &AxisState::MEANINGS,
                        Role::FaultCode => fault_codes,
                        _ => &[],
                    },
                },
                initial,
            );
            members.push((*role, self.own[usize::from(local)]));
        }
        self.groups.push(Group {
            name: name.clone(),
            kind: GroupKind::Axis,
            members,
        });
        Ok(axis)
    }

    /// Declares the target of one entry. Every entry needs exactly one. An axis is declared with
    /// [`axis`](Self::axis).
    pub fn target(
        &mut self,
        entry: Entry<W>,
        kind: TargetKind,
        initial: Value,
    ) -> Result<Local, String> {
        if kind == TargetKind::Axis {
            return Err(entry.error("an axis is more than one target"));
        }
        self.wired(entry, kind, initial)
    }

    fn wired(
        &mut self,
        entry: Entry<W>,
        kind: TargetKind,
        initial: Value,
    ) -> Result<Local, String> {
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
                origin: Origin::Wired,
                device: Some(self.position),
                features: Vec::new(),
                limits: Vec::new(),
                unit: None,
                meanings: &[],
            },
            initial,
        ))
    }

    /// States the limits of one quantity of a declared target, in the target's unit. The cycle
    /// rejects a command or a function's set outside them before it reaches the device.
    pub fn limit(&mut self, target: Local, quantity: Quantity, limits: Limits) {
        let id = self.own[usize::from(target)];
        self.targets[usize::from(id)].limits.push((quantity, limits));
    }

    /// States the unit of a declared target's values.
    pub fn unit(&mut self, target: Local, unit: &'static str) {
        let id = self.own[usize::from(target)];
        self.targets[usize::from(id)].unit = Some(unit.into());
    }

    /// Declares a condition of the device as a whole: something it reports as going on, such as
    /// a fault. Clients and functions read it as a digital input that is always known, true
    /// while it lasts, named after the device and `code`. `code` may name a piece of the device
    /// that has no target of its own, such as an axis nothing is wired to.
    pub fn condition(&mut self, code: &str) -> Local {
        let name = format!("{}.{code}", self.label);
        self.declare_condition(name)
    }

    /// Declares a condition of one of the device's targets, named after that target and `code`.
    pub fn condition_of(&mut self, target: Local, code: &str) -> Local {
        let of = &self.targets[usize::from(self.own[usize::from(target)])].name;
        let name = format!("{of}.{code}");
        self.declare_condition(name)
    }

    fn declare_condition(&mut self, name: String) -> Local {
        self.declare(
            TargetInfo {
                name,
                kind: TargetKind::DigitalIn,
                origin: Origin::Virtual,
                device: Some(self.position),
                features: Vec::new(),
                limits: Vec::new(),
                unit: None,
                meanings: &[],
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
