//! The configuration a machine's code builds before the start: the devices with their named
//! signals, the virtual signals, and the function blocks. Everything a function block needs at
//! run time is asked from here by name and captured by its closures as typed handles.
//!
//! No call here returns an error: a problem is kept, and the start reports every one of them
//! together before it touches the bus. A handle given out for a name with a problem is never
//! used, because that start fails.

use super::bind::{Binder, Signal};
use crate::axis_driver::Homing;
use crate::conversion::{Attached, AxisMode, Convertible};
use crate::cycle::io::{Axis, Input, Io, Limited, Output, StatedLimits};
use crate::cycle::target::{AxisRecord, MOVE_SETTINGS, Owner, READ_PARTS, Target};
use crate::device::{DeviceSlot, Factory};
use derive_setters::Setters;
use ethercat_port::{
    AxisFeature, Command, FunctionId, FunctionInfo, Limits, Origin, Quantity, TargetId, TargetInfo, TargetKind, Value,
    axis_part, bus_target, device_condition,
};
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

/// What holds for an axis because of how the machine is built, as its machine states it with
/// [`Config::configure`]. A machine starts from `AxisSetup::default()`, or from what its
/// machine file states in the axis's table, and calls the setter of each field it states itself.
// Provisional name.
#[derive(Debug, Clone, Default, PartialEq, Setters)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(default))]
#[setters(strip_option)]
#[non_exhaustive]
pub struct AxisSetup {
    /// How the axis's positions run.
    pub mode: AxisMode,
    /// The axis's reference still holds after its power stage was off: nothing moves the axis
    /// then. Left false, the axis is homed again after every time its power stage was off. An axis
    /// whose power stage goes off before it stopped is homed again in any case.
    /// Only a driver that can keep the reference takes it; with any other the start reports a
    /// problem of the configuration.
    pub keeps_reference: bool,
    /// What the axis offers clients and function blocks, of what its driver has. The start
    /// reports a problem of the configuration where the driver lacks one of them or none is
    /// named, and the cycle rejects every command of another feature. Left out, the axis offers
    /// every feature its driver has.
    #[setters(into)]
    pub features: Option<Vec<AxisFeature>>,
    /// How the axis finds its reference, in the axis's unit. A driver that homes its axis needs
    /// it. The sides its method names are the drive's own, also where the axis's scale is
    /// reversed: the method is the drive's run, with the drive's switches.
    pub homing: Option<Homing>,
    /// How close to its target the axis counts as there, in the axis's unit.
    pub position_window: Option<f64>,
    /// What a `Disable` does that is sent while the axis moves or homes.
    pub disable_while_moving: DisableWhileMoving,
}

/// What a `Disable` does that is sent while its axis moves or homes: a fact of how the axis is
/// built, since a power stage switched off in motion lets an axis without a brake run on and
/// lose its reference. The cycle carries it out, whatever the axis's driver. When control of the
/// machine is lost every axis is stopped first and then switched off, whatever is stated here.
// Provisional names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case"))]
pub enum DisableWhileMoving {
    /// The command is rejected as [`AxisRefusal::Busy`](ethercat_port::AxisRefusal): whoever
    /// sent it stops the axis first. An axis that has not slowed down for its stop within a
    /// second accepts it, and is switched off in motion.
    Refuse,
    /// The axis is stopped, and its power stage is switched off once it no longer moves. Until
    /// then the axis accepts a `Stop` and a `Disable`, which change nothing, and rejects every
    /// other command as busy.
    #[default]
    StopFirst,
    /// The power stage is switched off in motion, as the drive does it.
    AtOnce,
}

/// Why an `on_command` function refuses a command. The client gets it with the function's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal(pub &'static str);

impl Refusal {
    /// A refusal whose words are put together while the machine is configured, such as one
    /// that names a signal of the machine. The words are kept for as long as the process runs:
    /// for a function block's setup, never for a function that runs in the cycle.
    pub fn naming(words: String) -> Refusal {
        Refusal(Box::leak(words.into_boxed_str()))
    }
}

/// A cycle function as the configuration holds it: called once on the cycle thread, with an `Io`
/// it may keep, it gives what the cycle calls in every period from then on. The configuration
/// crosses to the cycle thread, so this does too; what it gives never leaves that thread and so
/// does not have to.
pub(crate) type CycleFunction = Box<dyn FnOnce(Io) -> Box<dyn FnMut(&Io)> + Send>;
pub(crate) type CommandFunction = Box<dyn FnMut(&Io, &Command) -> Result<(), Refusal> + Send>;

/// The cycle's own targets, the first of every machine: [`ethercat_port::bus_target`].
pub(crate) const EXCHANGE_FAILED: usize = 0;
pub(crate) const FAILED_EXCHANGES: usize = 1;
pub(crate) const OVERRUNS: usize = 2;
pub(crate) const FUNCTIONS_TIME: usize = 3;
pub(crate) const FUNCTIONS_LONGEST: usize = 4;
pub(crate) const CYCLE_TIME: usize = 5;
pub(crate) const CYCLE_LONGEST: usize = 6;
pub(crate) const WAKE_LATE_TIME: usize = 7;
pub(crate) const WAKE_LATE_LONGEST: usize = 8;
pub(crate) const EXCHANGE_TIME: usize = 9;
pub(crate) const EXCHANGE_LONGEST: usize = 10;
pub(crate) const CONTROL_LOSS: usize = 11;
/// In the order of the indexes above: name, first value, and of a time its unit.
const CYCLES_OWN: [(&str, Value, Option<&str>); bus_target::ALL.len()] = [
    (bus_target::EXCHANGE_FAILED, Value::Boolean(false), None),
    (bus_target::FAILED_EXCHANGES, Value::Integer(0), None),
    (bus_target::OVERRUNS, Value::Integer(0), None),
    a_time(bus_target::FUNCTIONS_TIME),
    a_time(bus_target::FUNCTIONS_LONGEST),
    a_time(bus_target::CYCLE_TIME),
    a_time(bus_target::CYCLE_LONGEST),
    a_time(bus_target::WAKE_LATE_TIME),
    a_time(bus_target::WAKE_LATE_LONGEST),
    a_time(bus_target::EXCHANGE_TIME),
    a_time(bus_target::EXCHANGE_LONGEST),
    (bus_target::CONTROL_LOSS, Value::Integer(0), None),
];

/// How long after the last whole exchange control of the machine is lost, where the machine
/// does not say.
const CONTROL_LOST_AFTER: Duration = Duration::from_millis(80);

/// One of the cycle's own times: a measurement in microseconds.
const fn a_time(name: &str) -> (&str, Value, Option<&str>) {
    (name, Value::Float(Some(0.0)), Some("us"))
}

pub struct Config {
    pub(crate) name: String,
    pub(crate) period: Duration,
    /// In ring order.
    pub(crate) devices: Vec<DeviceSlot>,
    /// The first ring position a device can still be added at.
    next_position: u16,
    /// In description order.
    pub(crate) targets: Vec<Target>,
    /// Every typed handle given out by a target's name, with the kind of signal it is for. The
    /// start checks them: a conversion attached later can still make an integer a float.
    pub(crate) handles: Vec<(TargetId, TargetKind)>,
    pub(crate) functions: Vec<FunctionInfo>,
    /// In the order added, which is the order they are called in.
    pub(crate) every_cycle: Vec<(FunctionId, CycleFunction)>,
    pub(crate) every_command: Vec<(FunctionId, CommandFunction)>,
    pub(crate) control_lost_after: Duration,
    pub(crate) allow_undeclared: bool,
    pub(crate) errors: Vec<String>,
    /// The signals a problem in `errors` kept out.
    left_out: Vec<String>,
}

impl Config {
    /// A machine without devices, exchanging with its ring once per `period`.
    pub fn new(name: &str, period: Duration) -> Config {
        let mut errors = Vec::new();
        if period.is_zero() {
            errors.push("the period must be above 0".to_owned());
        }
        let cycles_own = CYCLES_OWN.iter().map(|(name, first, unit)| {
            let info = TargetInfo { unit: unit.map(str::to_owned), ..TargetInfo::new(*name, TargetKind::of(first)) };
            Target::new(info, *first, Owner::Reading)
        });
        Config {
            name: name.to_owned(),
            period,
            devices: Vec::new(),
            next_position: 0,
            targets: cycles_own.collect(),
            handles: Vec::new(),
            functions: Vec::new(),
            every_cycle: Vec::new(),
            every_command: Vec::new(),
            control_lost_after: CONTROL_LOST_AFTER,
            allow_undeclared: false,
            errors,
            left_out: Vec::new(),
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
            self.errors
                .push(format!("{at}: not a model of this factory (its models: {})", factory.models().join(", ")));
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
            slot: self.devices.len(),
            own: Vec::new(),
        };
        match factory.bind(model, config, &mut binder) {
            Ok(device) => {
                let untaken = signals.iter().zip(&binder.taken);
                let unused: Vec<String> = untaken
                    .filter(|(_, taken)| !**taken)
                    .map(|(signal, _)| format!("{at}: the device has no use for the signal {}", signal.name))
                    .collect();
                let own = binder.own.clone();
                binder.condition(device_condition::NOT_ANSWERING);
                let not_answering = binder.own[own.len()];
                self.errors.extend(unused);
                // The cycle states it: the driver knows nothing of it.
                self.targets[usize::from(not_answering)].owner = Owner::Reading;
                for target in &own {
                    if self.targets[usize::from(*target)].info.kind == TargetKind::Axis {
                        self.add_axis_record(*target);
                    }
                }
                let model = model.to_owned();
                self.devices.push(DeviceSlot {
                    position,
                    model: model.clone(),
                    is: Arc::new(move |found| factory.is(&model, found)),
                    device,
                    targets: own.into(),
                    not_answering,
                    inputs: Box::new([]),
                    outputs: Box::new([]),
                    sdo_pending: false,
                });
            }
            Err(error) => {
                // What a failed bind declared is dropped, so later errors name real targets.
                self.targets.truncate(declared);
                self.left_out.extend(signals.iter().map(|signal| signal.name.clone()));
                self.errors.push(format!("{at}: {error}"));
            }
        }
    }

    /// Adds a target no device takes the writes of.
    pub(crate) fn add(&mut self, info: TargetInfo, first: Value) -> TargetId {
        self.targets.push(Target::new(info, first, Owner::Reading));
        (self.targets.len() - 1) as TargetId
    }

    /// Gives a device's axis its record, and adds its parts: what its reading is published as,
    /// and the settings of its moves. The start settles each, once it knows the axis's unit and
    /// limits. The names of the drive's fault codes go to the part that reports the code.
    fn add_axis_record(&mut self, axis: TargetId) {
        let record = AxisRecord::new(self.targets.len() as TargetId);
        let nothing_read = record.shown();
        let of = &mut self.targets[usize::from(axis)];
        of.axis = Some(Box::new(record));
        let mut fault_codes = std::mem::take(&mut of.info.codes);
        let (whole, device) = (of.info.name.clone(), of.info.device);
        let described = |part: &str, kind| TargetInfo {
            device,
            part_of: Some(axis),
            ..TargetInfo::new(format!("{whole}.{part}"), kind)
        };
        for part in &READ_PARTS {
            let first = part.reading(&nothing_read, None).value;
            let info = TargetInfo {
                origin: Origin::Wired,
                codes: match part.name {
                    axis_part::FAULT_CODE => std::mem::take(&mut fault_codes),
                    _ => Vec::new(),
                },
                ..described(part.name, TargetKind::of(&first))
            };
            self.add(info, first);
        }
        for setting in &MOVE_SETTINGS {
            // It holds the drive's integer, as any target holds its device's value, and the start
            // gives it the axis's scale.
            let info = described(setting.name, TargetKind::Float);
            self.add(TargetInfo { writable: true, ..info }, Value::Integer(0));
        }
    }

    /// Lets the machine start on a ring that holds devices nothing declares, for a test bench or
    /// a trial on part of a ring. Each such device stays in PRE-OP, where it exchanges no
    /// process data and drives no output, and the start logs it. A declared position that holds
    /// another device, or none, still keeps the whole ring in PRE-OP.
    pub fn allow_undeclared_devices(&mut self) {
        self.allow_undeclared = true;
    }

    /// States how long after the last whole exchange with the ring the server has lost control of
    /// the machine, whether the ring is silent, a device is missing or the server itself was
    /// late: every output of a device then goes to the value it starts with and every axis is
    /// stopped and switched off. Not stated, it is `CONTROL_LOST_AFTER`. The start refuses a
    /// time after which output terminals have let go by themselves
    /// ([`OUTPUTS_LET_GO_AFTER`](crate::OUTPUTS_LET_GO_AFTER)), and one that a single failed
    /// exchange takes.
    // Provisional name.
    pub fn control_lost_after(&mut self, time: Duration) {
        self.control_lost_after = time;
    }

    /// Keeps a problem the start reports with every other one, before it touches the bus.
    pub fn problem(&mut self, problem: impl std::fmt::Display) {
        self.errors.push(problem.to_string());
    }

    /// Keeps a problem that kept these signals out, so that no problem is made of their being missing.
    pub fn problem_leaves_out<'a>(
        &mut self,
        problem: impl std::fmt::Display,
        signals: impl IntoIterator<Item = &'a str>,
    ) {
        self.problem(problem);
        self.left_out.extend(signals.into_iter().map(str::to_owned));
    }

    /// Runs what adds the function block `name`. Every problem it comes across names the block.
    pub fn function_block(&mut self, name: &str, add: impl FnOnce(&mut Config) -> Result<(), String>) {
        let before = self.errors.len();
        if let Err(problem) = add(self) {
            self.errors.push(problem);
        }
        for problem in self.errors[before..].iter_mut().filter(|problem| !problem.starts_with(name)) {
            *problem = format!("{name}: {problem}");
        }
    }

    pub fn period(&self) -> Duration {
        self.period
    }

    /// Every target declared so far: the devices' signals and conditions, the virtual signals.
    pub fn targets(&self) -> impl ExactSizeIterator<Item = &TargetInfo> {
        self.targets.iter().map(|target| &target.info)
    }

    // -- handles --
    //
    // A handle has the type of the signal as function blocks see it, which for a device's integer
    // with a conversion is a float. The start reports a handle of another type, so it does not
    // matter whether the handle is taken before the conversion is attached or after it.

    /// A level that is only read.
    pub fn input(&mut self, name: &str) -> Input {
        Input(self.handle(name, TargetKind::Boolean, false), PhantomData)
    }

    /// A level that is written.
    pub fn output(&mut self, name: &str) -> Output {
        Output(self.handle(name, TargetKind::Boolean, true), PhantomData)
    }

    /// An integer that is only read: a device's count without a conversion, a code, a counter.
    pub fn integer_input(&mut self, name: &str) -> Input<i64> {
        Input(self.handle(name, TargetKind::Integer, false), PhantomData)
    }

    /// An integer that is written: a device's count without a conversion.
    pub fn integer_output(&mut self, name: &str) -> Output<i64> {
        Output(self.handle(name, TargetKind::Integer, true), PhantomData)
    }

    /// A float that is only read: a measurement, a device's count with a conversion
    /// ([`Config::convert`]), or a part of an axis such as its position.
    pub fn float_input(&mut self, name: &str) -> Input<f64> {
        Input(self.handle(name, TargetKind::Float, false), PhantomData)
    }

    /// A float that is written: a device's count with a conversion ([`Config::convert`]), or the
    /// speed or the acceleration of an axis's moves.
    pub fn float_output(&mut self, name: &str) -> Output<f64> {
        Output(self.handle(name, TargetKind::Float, true), PhantomData)
    }

    pub fn axis(&mut self, name: &str) -> Axis {
        Axis(self.handle(name, TargetKind::Axis, true))
    }

    /// Any target, to recognise it in a command.
    pub fn target(&mut self, name: &str) -> TargetId {
        self.find(name).unwrap_or_default()
    }

    /// `None`, and a problem the start reports, where no target has this name.
    fn find(&mut self, name: &str) -> Option<TargetId> {
        let found = self.targets().position(|target| target.name == name);
        let is_it_or_a_part = |left_out: &String| {
            name.strip_prefix(left_out.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        if found.is_none() && !self.left_out.iter().any(is_it_or_a_part) {
            self.errors.push(format!("no target named {name}"));
        }
        found.map(|index| index as TargetId)
    }

    /// The target of a handle for a signal of this kind, which clients write or only read.
    fn handle(&mut self, name: &str, kind: TargetKind, writable: bool) -> TargetId {
        let Some(id) = self.find(name) else {
            return TargetId::default();
        };
        if self.targets[usize::from(id)].info.writable != writable {
            self.errors.push(match writable {
                true => format!("{name} is read-only, and a handle that writes it was taken"),
                false => format!("{name} is written, and a handle that only reads it was taken"),
            });
        }
        self.handles.push((id, kind));
        id
    }

    // -- conversions --

    /// Attaches a conversion to a device's signal: to a level [`Inverted`](crate::Inverted),
    /// to a number a [`Scale`](crate::Scale) or [`Points`](crate::Points), to either one that
    /// the machine writes itself ([`Conversion`](crate::Conversion)), and to an axis a scale. From
    /// then on every function block and every client reads and sets the signal converted, an
    /// integer as a float, and its description shows that kind and the conversion's unit and
    /// limits; the signal's driver keeps the device's values.
    pub fn convert<C, H: Convertible<C>>(&mut self, handle: H, conversion: C) {
        let Attached { target, conversion } = handle.attach(conversion);
        let of = &mut self.targets[usize::from(target)];
        let name = &of.info.name;
        if !of.is_of_a_device() {
            self.errors.push(format!("{name}: only a device's signal takes a conversion"));
            return;
        }
        if of.converted {
            self.errors.push(format!("{name} already has a conversion"));
            return;
        }
        of.convert(conversion);
    }

    // -- axes --

    /// States what holds for an axis because of how the machine is built. An axis that is not
    /// configured has the default of each.
    // Provisional name.
    pub fn configure(&mut self, axis: Axis, setup: AxisSetup) {
        let of = &mut self.targets[usize::from(axis.id())];
        let name = &of.info.name;
        match &mut of.axis {
            None => self.errors.push(format!("{name}: only a device's axis is configured")),
            Some(record) if record.setup.is_some() => {
                self.errors.push(format!("{name}: it is configured twice"));
            }
            Some(record) => record.setup = Some(setup),
        }
    }

    // -- limits --

    /// States the limits of one quantity of a signal, in the unit function blocks and clients
    /// see it in: the unit of its conversion where it has one. The description shows them, and
    /// the cycle rejects a command or a function's set outside them. For a device's signal
    /// they narrow what its driver declared, and the driver gets them in the device's values,
    /// for a backstop of its own. A virtual signal that holds a number takes limits of its
    /// value ([`Quantity::Value`]); its first value has to be within them. Limits are
    /// in the signal's unit and may have decimals; a value is compared with them as it is.
    ///
    /// A virtual signal through which a position or a speed of an axis is sent takes the
    /// limits of that axis ([`Axis::limits_of`]), of several axes too: it is held to all of
    /// them. Its first value is not, since nobody gave it.
    pub fn limit<H: Limited>(&mut self, handle: H, quantity: Quantity, limits: impl Into<StatedLimits>) {
        let stated = limits.into();
        let of = &mut self.targets[usize::from(handle.target())];
        let name = &of.info.name;
        let has_the_quantity = match of.info.kind {
            TargetKind::Integer | TargetKind::Float => quantity == Quantity::Value,
            TargetKind::Axis => quantity != Quantity::Value,
            _ => false,
        };
        let only_measured = of.is_of_a_device() && !of.info.writable;
        if !has_the_quantity || only_measured {
            let kind = of.info.kind.name();
            self.errors.push(format!("{name}: this {kind} has no limits of its {quantity:?} to state"));
            return;
        }
        match stated {
            StatedLimits::OfAnAxis(..) if of.is_of_a_device() => {
                self.errors.push(format!("{name}: only a virtual signal is held to the limits of an axis"));
                return;
            }
            StatedLimits::OfAnAxis(..) => {}
            StatedLimits::These(_) if of.stated_in_numbers().iter().any(|(what, _)| *what == quantity) => {
                self.errors.push(format!("{name}: limits of its {quantity:?} are stated twice"));
                return;
            }
            StatedLimits::These(Limits { min, max }) => {
                if [min, max].into_iter().flatten().any(|bound| !bound.is_finite()) {
                    self.errors.push(format!("{name}: a limit of its {quantity:?} is no finite number"));
                    return;
                }
            }
        }
        of.stated.push((quantity, stated));
    }

    // -- function blocks --

    /// Calls `function` in every period, after the clients' commands, also when the exchange
    /// failed. Functions run in the order added.
    pub fn on_cycle(&mut self, name: &str, function: impl FnMut(&Io) + Send + 'static) {
        self.cycle_function(name, Box::new(move |_| Box::new(function)));
    }

    pub(crate) fn cycle_function(&mut self, name: &str, function: CycleFunction) {
        let id = self.function(name);
        self.every_cycle.push((id, function));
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

    /// The block's entry in the description. Functions added under one name are one block.
    fn function(&mut self, name: &str) -> FunctionId {
        let known = self.functions.iter().position(|info| info.name == name);
        let id = known.unwrap_or_else(|| {
            self.functions.push(FunctionInfo { name: name.to_owned() });
            self.functions.len() - 1
        });
        id as FunctionId
    }
}
