//! The configuration a machine's code builds before the start: the devices with their named
//! signals, the virtual signals, and the function blocks. Everything a function block needs at
//! run time is asked from here by name and captured by its closures as typed handles.
//!
//! No call here returns an error: a problem is kept, and the start reports every one of them
//! together before it touches the bus. A handle given out for a name with a problem is never
//! used, because that start fails.

use crate::bind::{Binder, Signal};
use crate::convert::{Attached, AxisMode, Converted, Convertible};
use crate::device::{DeviceSlot, Factory, Local};
use crate::io::{
    AnalogInput, AnalogOutput, Axis, Binding, Input, Io, Limited, Measured, NumberInput, Output,
    Owner, SequenceIo, Virtual, VirtualValue,
};
use ethercat_port::{
    AxisCommandKind, Command, FunctionId, FunctionInfo, Limits, Origin, Quantity, TargetId,
    TargetInfo, TargetKind, Value,
};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

/// What holds for an axis because of how the machine is built, as its machine states it with
/// [`Config::capabilities`].
// Provisional name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AxisCapabilities {
    /// The axis's reference still holds after its power stage was off: nothing moves the axis
    /// then. Left false, the axis is homed again after every time its power stage was off.
    /// Only a driver that can keep the reference takes it; with any other the start reports a
    /// problem of the configuration.
    pub keeps_reference: bool,
    /// The commands clients and function blocks use the axis with. The start reports a problem
    /// of the configuration where the axis's driver does not take one of them, and the cycle
    /// rejects every command that is not among them. A stop needs no stating. Left empty, the
    /// axis has every command its driver takes.
    pub commands: &'static [AxisCommandKind],
}

/// Why an `on_command` function refuses a command. The client gets it with the function's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal(pub &'static str);

pub(crate) type CycleFunction = Box<dyn FnMut(&Io)>;
pub(crate) type CommandFunction = Box<dyn FnMut(&Io, &Command) -> Result<(), Refusal> + Send>;
type SequenceFuture = Pin<Box<dyn Future<Output = ()>>>;

/// A function the cycle calls in every period, as the configuration holds it until the start.
pub(crate) enum EveryCycle {
    Function(Box<dyn FnMut(&Io) + Send>),
    /// Makes the sequence's future, on the thread that runs the cycle.
    Sequence(Box<dyn FnOnce(SequenceIo) -> SequenceFuture + Send>),
}

/// The cycle's own target: the last exchange failed.
pub(crate) const EXCHANGE_FAILED: usize = 0;

pub struct Config {
    pub(crate) name: String,
    pub(crate) period: Duration,
    /// In ring order.
    pub(crate) devices: Vec<DeviceSlot>,
    /// The first ring position a device can still be added at.
    next_position: u16,
    /// Per target, in description order.
    pub(crate) targets: Vec<TargetInfo>,
    pub(crate) initial: Vec<Value>,
    pub(crate) bindings: Vec<Binding>,
    /// The conversions attached to targets.
    pub(crate) conversions: Vec<Converted>,
    /// The limits the machine stated for targets, each in the unit its target is shown in.
    pub(crate) stated: Vec<(TargetId, Quantity, Limits)>,
    /// The mode the machine stated for axes; an axis without one is linear.
    pub(crate) modes: Vec<(TargetId, AxisMode)>,
    /// What the machine stated about axes beyond mode and limits.
    pub(crate) capabilities: Vec<(TargetId, AxisCapabilities)>,
    pub(crate) functions: Vec<FunctionInfo>,
    /// In the order added, which is the order they are called in.
    pub(crate) every_cycle: Vec<(FunctionId, EveryCycle)>,
    pub(crate) every_command: Vec<(FunctionId, CommandFunction)>,
    pub(crate) allow_undeclared: bool,
    pub(crate) errors: Vec<String>,
}

impl Config {
    /// A machine without devices, exchanging with its ring once per `period`.
    pub fn new(name: &str, period: Duration) -> Config {
        let mut errors = Vec::new();
        if period.is_zero() {
            errors.push("the period must be above 0".to_owned());
        }
        Config {
            name: name.to_owned(),
            period,
            devices: Vec::new(),
            next_position: 0,
            targets: vec![TargetInfo {
                name: "bus.exchange_failed".to_owned(),
                kind: TargetKind::DigitalIn,
                origin: Origin::Virtual,
                device: None,
                group: None,
                limits: Vec::new(),
                unit: None,
                fault_codes: &[],
            }],
            initial: vec![Value::Digital(false)],
            bindings: vec![Binding {
                owner: Owner::Reading,
                local: 0,
            }],
            conversions: Vec::new(),
            modes: Vec::new(),
            capabilities: Vec::new(),
            stated: Vec::new(),
            functions: Vec::new(),
            every_cycle: Vec::new(),
            every_command: Vec::new(),
            allow_undeclared: false,
            errors,
        }
    }

    /// Adds the device at a ring position: its model, the model's configuration, and its named
    /// signals. Devices are added in ring order, and every device on the ring is added, couplers
    /// included: the start compares them with what it finds on the ring. A ring device that was
    /// not added keeps the ring in PRE-OP, unless
    /// [`allow_undeclared_devices`](Self::allow_undeclared_devices) was called.
    pub fn device<F: Factory>(
        &mut self,
        position: u16,
        model: &str,
        factory: F,
        config: F::Config,
        signals: Vec<Signal<F::Wiring>>,
    ) {
        let at = format!("position {position} ({model})");
        if position < self.next_position {
            self.errors.push(format!(
                "{at}: devices are added in ring order, and position {} is the first still free",
                self.next_position
            ));
            return;
        }
        self.next_position = position + 1;
        if !factory.models().contains(&model) {
            self.errors.push(format!(
                "{at}: not a model of this factory (its models: {})",
                factory.models().join(", ")
            ));
            return;
        }
        let label = format!("{model}@{position}");
        let declared = self.targets.len();
        let mut binder = Binder {
            label: &label,
            position,
            period: self.period,
            taken: vec![false; signals.len()],
            signals: &signals,
            targets: &mut self.targets,
            initial: &mut self.initial,
            own: Vec::new(),
        };
        match factory.bind(model, config, &mut binder) {
            Ok(device) => {
                let untaken = signals.iter().zip(&binder.taken);
                let unused: Vec<String> = untaken
                    .filter(|(_, taken)| !**taken)
                    .map(|(signal, _)| {
                        format!("{at}: the device has no use for the signal {}", signal.name)
                    })
                    .collect();
                let own = binder.own;
                self.errors.extend(unused);
                self.bindings.extend((0..own.len()).map(|local| Binding {
                    owner: Owner::Device(self.devices.len()),
                    local: local as Local,
                }));
                let model = model.to_owned();
                self.devices.push(DeviceSlot {
                    position,
                    model: model.clone(),
                    is: Box::new(move |found| factory.is(&model, found)),
                    device,
                    targets: own.into(),
                    inputs: Box::new([]),
                    outputs: Box::new([]),
                    sdo_pending: false,
                });
            }
            Err(error) => {
                // What a failed bind declared is dropped, so later errors name real targets.
                self.targets.truncate(declared);
                self.initial.truncate(declared);
                self.errors.push(format!("{at}: {error}"));
            }
        }
    }

    /// Lets the machine start on a ring that holds devices nothing declares, for a test bench or
    /// a trial on part of a ring. Each such device stays in PRE-OP, where it exchanges no
    /// process data and drives no output, and the start logs it. A declared position that holds
    /// another device, or none, still keeps the whole ring in PRE-OP.
    pub fn allow_undeclared_devices(&mut self) {
        self.allow_undeclared = true;
    }

    /// Keeps a problem the start reports with every other one, before it touches the bus.
    pub fn problem(&mut self, problem: impl std::fmt::Display) {
        self.errors.push(problem.to_string());
    }

    pub fn period(&self) -> Duration {
        self.period
    }

    /// Every target declared so far: the devices' signals and conditions, the virtual signals.
    pub fn targets(&self) -> &[TargetInfo] {
        &self.targets
    }

    // -- handles --

    pub fn input(&mut self, name: &str) -> Input {
        Input(self.resolve(name, Some(TargetKind::DigitalIn)))
    }

    pub fn output(&mut self, name: &str) -> Output {
        Output(self.resolve(name, Some(TargetKind::DigitalOut)))
    }

    pub fn analog_input(&mut self, name: &str) -> AnalogInput {
        AnalogInput(self.resolve(name, Some(TargetKind::AnalogIn)))
    }

    pub fn analog_output(&mut self, name: &str) -> AnalogOutput {
        AnalogOutput(self.resolve(name, Some(TargetKind::AnalogOut)))
    }

    pub fn axis(&mut self, name: &str) -> Axis {
        Axis(self.resolve(name, Some(TargetKind::Axis)))
    }

    pub fn measurement(&mut self, name: &str) -> Measured {
        Measured(self.resolve(name, Some(TargetKind::Measurement)))
    }

    pub fn number_input(&mut self, name: &str) -> NumberInput {
        NumberInput(self.resolve(name, Some(TargetKind::NumberIn)))
    }

    /// Any target, to recognise it in a command.
    pub fn target(&mut self, name: &str) -> TargetId {
        self.resolve(name, None)
    }

    pub(crate) fn kind_of(&self, name: &str) -> Option<TargetKind> {
        let target = self.targets.iter().find(|target| target.name == name)?;
        Some(target.kind)
    }

    fn resolve(&mut self, name: &str, kind: Option<TargetKind>) -> TargetId {
        let Some(id) = self.targets.iter().position(|target| target.name == name) else {
            self.errors.push(format!("no target named {name}"));
            return 0;
        };
        let found = self.targets[id].kind;
        if let Some(kind) = kind
            && kind != found
        {
            self.errors.push(format!(
                "{name} is a {}, not a {}",
                found.name(),
                kind.name()
            ));
        }
        id as TargetId
    }

    // -- conversions --

    /// Attaches a conversion to a device's signal. From then on every function block and every
    /// client reads and sets the signal converted, and its description shows the conversion's
    /// unit and limits; the signal's driver keeps the device's values.
    pub fn convert<C, H: Convertible<C>>(&mut self, handle: H, conversion: C) {
        let Attached { converted, unit } = handle.attach(conversion);
        let target = usize::from(converted.target);
        let name = &self.targets[target].name;
        if !matches!(self.bindings[target].owner, Owner::Device(_)) {
            self.errors
                .push(format!("{name}: only a device's signal takes a conversion"));
            return;
        }
        if self.conversions.iter().any(|other| other.target == converted.target) {
            self.errors.push(format!("{name} already has a conversion"));
            return;
        }
        let info = &mut self.targets[target];
        info.unit = unit.or(info.unit);
        self.conversions.push(converted);
    }

    // -- axis modes --

    /// States how an axis's positions run. An axis without a stated mode is linear.
    // Provisional name.
    pub fn mode(&mut self, axis: Axis, mode: AxisMode) {
        let target = axis.target();
        let name = &self.targets[usize::from(target)].name;
        if !matches!(self.bindings[usize::from(target)].owner, Owner::Device(_)) {
            self.errors.push(format!("{name}: only a device's axis takes a mode"));
            return;
        }
        if self.modes.iter().any(|(of, _)| *of == target) {
            self.errors.push(format!("{name}: its mode is stated twice"));
            return;
        }
        self.modes.push((target, mode));
    }

    // -- axis capabilities --

    /// States what holds for an axis because of how the machine is built. An axis without
    /// stated capabilities has the default of each.
    pub fn capabilities(&mut self, axis: Axis, capabilities: AxisCapabilities) {
        let target = axis.target();
        let name = &self.targets[usize::from(target)].name;
        if !matches!(self.bindings[usize::from(target)].owner, Owner::Device(_)) {
            self.errors
                .push(format!("{name}: only a device's axis takes capabilities"));
            return;
        }
        if self.capabilities.iter().any(|(of, _)| *of == target) {
            self.errors
                .push(format!("{name}: its capabilities are stated twice"));
            return;
        }
        self.capabilities.push((target, capabilities));
    }

    // -- limits --

    /// States the limits of one quantity of a device's signal, in the unit function blocks and
    /// clients see it in: the unit of its conversion where it has one. They narrow what the
    /// signal's driver declared. The description shows them, the cycle rejects a command or a
    /// function's set outside them, and the driver gets them in the device's values, for a
    /// backstop of its own.
    pub fn limit<H: Limited>(&mut self, handle: H, quantity: Quantity, limits: Limits) {
        let target = handle.target();
        let name = &self.targets[usize::from(target)].name;
        if !matches!(self.bindings[usize::from(target)].owner, Owner::Device(_)) {
            self.errors
                .push(format!("{name}: only a device's signal takes limits"));
            return;
        }
        if self.stated.iter().any(|(of, what, _)| (*of, *what) == (target, quantity)) {
            self.errors
                .push(format!("{name}: limits of its {quantity:?} are stated twice"));
            return;
        }
        self.stated.push((target, quantity, limits));
    }

    // -- virtual signals --

    /// Makes a signal no terminal backs, starting at `initial`: a level (`bool`) or a number
    /// (`i32`). Every function reads and sets it; a client reads it, and watches a level.
    pub fn virtual_signal<T: VirtualValue>(
        &mut self,
        name: &str,
        initial: T,
    ) -> NewVirtual<'_, T::Handle> {
        let id = self.targets.len();
        let (read_only, client_writable) = T::kinds();
        self.targets.push(TargetInfo {
            name: name.to_owned(),
            kind: read_only,
            origin: Origin::Virtual,
            device: None,
            group: None,
            limits: Vec::new(),
            unit: None,
            fault_codes: &[],
        });
        self.initial.push(initial.value());
        self.bindings.push(Binding {
            owner: Owner::Reading,
            local: 0,
        });
        NewVirtual {
            info: &mut self.targets[id],
            client_writable,
            handle: T::handle(id as TargetId),
        }
    }

    // -- function blocks --

    /// Calls `function` in every period, after the clients' commands, also when the exchange
    /// failed. Functions run in the order added.
    pub fn on_cycle(&mut self, name: &str, function: impl FnMut(&Io) + Send + 'static) {
        let id = self.function(name);
        self.every_cycle
            .push((id, EveryCycle::Function(Box::new(function))));
    }

    /// Calls `function` for every command of a client, before the command reaches its target.
    /// Functions run in the order added; the first `Err` refuses the command and ends it, and
    /// without one the command is applied after the last function.
    pub fn on_command(
        &mut self,
        name: &str,
        function: impl FnMut(&Io, &Command) -> Result<(), Refusal> + Send + 'static,
    ) {
        let id = self.function(name);
        self.every_command.push((id, Box::new(function)));
    }

    /// Runs `start`'s future as a cycle function: in every period, at its place among the
    /// functions added with [`on_cycle`](Self::on_cycle), from where it waited to its next wait.
    /// Once the future ends nothing is run for it any more.
    pub fn sequence<F, S>(&mut self, name: &str, start: F)
    where
        F: FnOnce(SequenceIo) -> S + Send + 'static,
        S: Future<Output = ()> + 'static,
    {
        let id = self.function(name);
        let start = move |io| -> SequenceFuture { Box::pin(start(io)) };
        self.every_cycle
            .push((id, EveryCycle::Sequence(Box::new(start))));
    }

    /// The block's entry in the description. Functions added under one name are one block.
    fn function(&mut self, name: &str) -> FunctionId {
        let known = self.functions.iter().position(|info| info.name == name);
        let id = known.unwrap_or_else(|| {
            self.functions.push(FunctionInfo {
                name: name.to_owned(),
            });
            self.functions.len() - 1
        });
        id as FunctionId
    }
}

/// A virtual signal just made. Say who writes it to get its handle.
#[must_use = "finish with `read_only()` or `client_writable()` to get the signal's handle"]
pub struct NewVirtual<'a, H = Virtual> {
    info: &'a mut TargetInfo,
    /// The signal's kind once a client writes it.
    client_writable: TargetKind,
    handle: H,
}

impl<H> NewVirtual<'_, H> {
    /// Only functions set it. A client's write is refused, and to a client it shows as an input.
    pub fn read_only(self) -> H {
        self.handle
    }

    /// A client writes it too. Such a write is a command like any other: it passes every
    /// `on_command` function. To a client the signal shows as an output.
    pub fn client_writable(self) -> H {
        self.info.kind = self.client_writable;
        self.handle
    }
}
