//! The configuration a machine's code builds before the start: the devices with their named
//! signals, the virtual signals, and the function blocks. Everything a function block needs at
//! run time is asked from here by name and captured by its closures as typed handles.
//!
//! No call here returns an error: a problem is kept, and the start reports every one of them
//! together before it touches the bus. A handle given out for a name with a problem is never
//! used, because that start fails.

use super::bind::{Binder, Signal};
use crate::conversion::{Attached, AxisMode, Converted, Convertible};
use crate::device::{DeviceSlot, Factory, Homing, Local};
use crate::cycle::io::{
    Axis, Binding, Input, Io, Limited, Output,
    Owner,
};
use crate::conversion::{Conversion, Scale};
use derive_setters::Setters;
use ethercat_port::{
    AxisFeature, Command, FunctionId, FunctionInfo, Limits, Origin, Quantity, TargetId,
    TargetInfo, TargetKind, Value, axis_part, bus_target, device_condition,
};
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

/// What holds for an axis because of how the machine is built, as its machine states it with
/// [`Config::configure`]. A machine starts from `AxisSetup::default()`, or from what its
/// machine file states in the axis's table, and calls the setter of each field it states itself.
// Provisional name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Setters)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(default))]
#[setters(strip_option)]
#[non_exhaustive]
pub struct AxisSetup {
    /// How the axis's positions run.
    pub mode: AxisMode,
    /// The axis's reference still holds after its power stage was off: nothing moves the axis
    /// then. Left false, the axis is homed again after every time its power stage was off.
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
    pub position_window: Option<u32>,
    /// What a `Disable` does that is given while the axis moves or homes.
    pub disable_while_moving: DisableWhileMoving,
}

/// What a `Disable` does that is given while its axis moves or homes: a fact of how the axis is
/// built, since a power stage switched off in motion lets an axis without a brake run on and
/// lose its reference. The cycle carries it out, whatever the axis's driver. When control of the
/// machine is lost every axis is stopped first and then switched off, whatever is stated here.
// Provisional names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case"))]
pub enum DisableWhileMoving {
    /// The command is rejected as [`AxisRefusal::Busy`](ethercat_port::AxisRefusal): whoever
    /// gave it stops the axis first. An axis that has not slowed down for its stop within a
    /// second takes it, and is switched off in motion.
    Refuse,
    /// The axis is stopped, and its power stage is switched off once it no longer moves. Until
    /// then the axis takes a `Stop` and a `Disable`, which change nothing, and rejects every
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

/// The two parts of an axis that hold the speed and the acceleration of its moves
/// ([`ethercat_port::axis_part`]). The cycle keeps them, so an axis has them whatever its
/// driver.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MoveSettings {
    pub axis: TargetId,
    pub speed: TargetId,
    pub acceleration: TargetId,
}

/// The parts an axis's reading is published as beside the axis's own state
/// ([`ethercat_port::axis_part`]). The cycle makes them, so an axis has them whatever its
/// driver.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AxisParts {
    pub position: TargetId,
    pub speed: TargetId,
    pub torque: TargetId,
    pub move_end: TargetId,
    pub held: TargetId,
    pub fault_code: TargetId,
    pub safe_torque_off: TargetId,
    pub referenced: TargetId,
}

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
pub(crate) const IN_CONTROL: usize = 11;
/// In the order of the indexes above: name, first value, unit.
const CYCLES_OWN: [(&str, Value, Option<&str>); bus_target::ALL.len()] = [
    (bus_target::EXCHANGE_FAILED, Value::Digital(false), None),
    (bus_target::FAILED_EXCHANGES, Value::Number(0), None),
    (bus_target::OVERRUNS, Value::Number(0), None),
    a_time(bus_target::FUNCTIONS_TIME),
    a_time(bus_target::FUNCTIONS_LONGEST),
    a_time(bus_target::CYCLE_TIME),
    a_time(bus_target::CYCLE_LONGEST),
    a_time(bus_target::WAKE_LATE_TIME),
    a_time(bus_target::WAKE_LATE_LONGEST),
    a_time(bus_target::EXCHANGE_TIME),
    a_time(bus_target::EXCHANGE_LONGEST),
    (bus_target::IN_CONTROL, Value::Digital(false), None),
];

/// How long after the last whole exchange control of the machine is lost, where the machine
/// does not say.
const CONTROL_LOST_AFTER: Duration = Duration::from_millis(80);

/// One of the cycle's own times: a measurement in microseconds.
const fn a_time(name: &str) -> (&str, Value, Option<&str>) {
    (name, Value::Decimal(Some(0.0)), Some("us"))
}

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
    /// What the machine stated for axes beyond conversion and limits.
    pub(crate) axes: Vec<(TargetId, AxisSetup)>,
    /// Per axis of a device, its two settings.
    pub(crate) move_settings: Vec<MoveSettings>,
    /// Per axis of a device, the parts its reading is published as.
    pub(crate) axis_parts: Vec<(TargetId, AxisParts)>,
    /// Virtual numbers held to the limits of an axis's quantity: the signal, the axis, the
    /// quantity.
    pub(crate) limited_as: Vec<(TargetId, TargetId, Quantity)>,
    /// The targets a whole number's handle was given out for: none of them gets a scale
    /// afterwards, which would leave that handle on a signal of another kind.
    whole_number_handles: Vec<TargetId>,
    pub(crate) functions: Vec<FunctionInfo>,
    /// In the order added, which is the order they are called in.
    pub(crate) every_cycle: Vec<(FunctionId, CycleFunction)>,
    pub(crate) every_command: Vec<(FunctionId, CommandFunction)>,
    pub(crate) control_lost_after: Duration,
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
            targets: CYCLES_OWN
                .iter()
                .map(|(name, first, unit)| TargetInfo {
                    name: (*name).to_owned(),
                    kind: TargetKind::of(first),
                    writable: false,
                    origin: Origin::Virtual,
                    device: None,
                    features: Vec::new(),
                    limits: Vec::new(),
                    unit: unit.map(str::to_owned),
                    fault_codes: &[],
                    part_of: None,
                })
                .collect(),
            initial: CYCLES_OWN.iter().map(|(_, first, _)| *first).collect(),
            bindings: vec![Binding { owner: Owner::Reading, local: 0 }; CYCLES_OWN.len()],
            conversions: Vec::new(),
            axes: Vec::new(),
            move_settings: Vec::new(),
            axis_parts: Vec::new(),
            limited_as: Vec::new(),
            whole_number_handles: Vec::new(),
            stated: Vec::new(),
            functions: Vec::new(),
            every_cycle: Vec::new(),
            every_command: Vec::new(),
            control_lost_after: CONTROL_LOST_AFTER,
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
                let own = binder.own.clone();
                binder.condition(device_condition::NOT_ANSWERING);
                let not_answering = binder.own[own.len()];
                self.errors.extend(unused);
                self.bindings.extend((0..own.len()).map(|local| Binding {
                    owner: Owner::Device(self.devices.len()),
                    local: local as Local,
                }));
                // The cycle states it: the driver knows nothing of it.
                self.bindings.push(Binding { owner: Owner::Reading, local: 0 });
                for axis in own.iter().copied() {
                    if self.targets[usize::from(axis)].kind == TargetKind::Axis {
                        let parts = self.axis_parts(axis, position);
                        self.axis_parts.push((axis, parts));
                        let [speed, acceleration] = [axis_part::MOVE_SPEED, axis_part::MOVE_ACCELERATION]
                            .map(|part| self.move_setting(axis, position, part));
                        self.move_settings.push(MoveSettings { axis, speed, acceleration });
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
                self.initial.truncate(declared);
                self.errors.push(format!("{at}: {error}"));
            }
        }
    }

    /// Declares the parts an axis's reading is published as. The start gives each its unit, once
    /// it knows the axis's. The table of the drive's fault codes goes to the part that reports
    /// the code.
    fn axis_parts(&mut self, axis: TargetId, position: u16) -> AxisParts {
        let fault_codes = std::mem::take(&mut self.targets[usize::from(axis)].fault_codes);
        let none = Value::Decimal(None);
        let mut part = |part: &str, first: Value, codes| {
            let name = format!("{}.{part}", self.targets[usize::from(axis)].name);
            self.targets.push(TargetInfo {
                name,
                kind: TargetKind::of(&first),
                writable: false,
                origin: Origin::Wired,
                device: Some(position),
                features: Vec::new(),
                limits: Vec::new(),
                unit: None,
                fault_codes: codes,
                part_of: Some(axis),
            });
            self.initial.push(first);
            self.bindings.push(Binding {
                owner: Owner::Reading,
                local: 0,
            });
            (self.targets.len() - 1) as TargetId
        };
        AxisParts {
            position: part(axis_part::POSITION, none, &[]),
            speed: part(axis_part::SPEED, none, &[]),
            torque: part(axis_part::TORQUE, none, &[]),
            move_end: part(axis_part::MOVE_END, none, &[]),
            held: part(axis_part::HELD, Value::Digital(false), &[]),
            fault_code: part(axis_part::FAULT_CODE, Value::Number(0), fault_codes),
            safe_torque_off: part(axis_part::SAFE_TORQUE_OFF, Value::Digital(false), &[]),
            referenced: part(axis_part::REFERENCED, Value::Digital(false), &[]),
        }
    }

    /// Declares one of an axis's [`MoveSettings`]. The start gives it its limits and its first
    /// value, once it knows the axis's.
    fn move_setting(&mut self, axis: TargetId, position: u16, part: &str) -> TargetId {
        let name = format!("{}.{part}", self.targets[usize::from(axis)].name);
        self.targets.push(TargetInfo {
            name,
            kind: TargetKind::Decimal,
            writable: true,
            origin: Origin::Virtual,
            device: Some(position),
            features: Vec::new(),
            limits: Vec::new(),
            unit: None,
            fault_codes: &[],
            part_of: Some(axis),
        });
        self.initial.push(Value::Number(0));
        self.bindings.push(Binding {
            owner: Owner::Reading,
            local: 0,
        });
        (self.targets.len() - 1) as TargetId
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

    pub fn period(&self) -> Duration {
        self.period
    }

    /// Every target declared so far: the devices' signals and conditions, the virtual signals.
    pub fn targets(&self) -> &[TargetInfo] {
        &self.targets
    }

    // -- handles --

    pub fn input(&mut self, name: &str) -> Input {
        Input(self.resolve(name, Some((TargetKind::Digital, false))), PhantomData)
    }

    pub fn output(&mut self, name: &str) -> Output {
        Output(self.resolve(name, Some((TargetKind::Digital, true))), PhantomData)
    }

    pub fn axis(&mut self, name: &str) -> Axis {
        Axis(self.resolve(name, Some((TargetKind::Axis, true))))
    }

    pub fn number_input(&mut self, name: &str) -> Input<i32> {
        let target = self.resolve(name, Some((TargetKind::Number, false)));
        self.whole_number_handles.push(target);
        Input(target, PhantomData)
    }

    pub fn number_output(&mut self, name: &str) -> Output<i32> {
        let target = self.resolve(name, Some((TargetKind::Number, true)));
        self.whole_number_handles.push(target);
        Output(target, PhantomData)
    }

    /// A value with decimals that is only read: a measurement, a device's number that has its
    /// scale ([`Config::scale`]), or a part of an axis such as its position.
    pub fn decimal_input(&mut self, name: &str) -> Input<f64> {
        Input(self.resolve(name, Some((TargetKind::Decimal, false))), PhantomData)
    }

    /// A value with decimals that is written: a device's number that has its scale
    /// ([`Config::scale`]), or the speed or the acceleration of an axis's moves.
    pub fn decimal_output(&mut self, name: &str) -> Output<f64> {
        Output(self.resolve(name, Some((TargetKind::Decimal, true))), PhantomData)
    }

    /// Any target, to recognise it in a command.
    pub fn target(&mut self, name: &str) -> TargetId {
        self.resolve(name, None)
    }

    /// The target named `name`, which has to be of the kind and as writable as `wanted`.
    fn resolve(&mut self, name: &str, wanted: Option<(TargetKind, bool)>) -> TargetId {
        let Some(id) = self.targets.iter().position(|target| target.name == name) else {
            self.errors.push(format!("no target named {name}"));
            return 0;
        };
        let found = (self.targets[id].kind, self.targets[id].writable);
        if let Some(wanted) = wanted
            && wanted != found
        {
            let told = |(kind, writable): (TargetKind, bool)| match writable {
                true => format!("writable {}", kind.name()),
                false => format!("read-only {}", kind.name()),
            };
            self.errors.push(format!("{name} is a {}, not a {}", told(found), told(wanted)));
        }
        id as TargetId
    }

    // -- conversions --

    /// Gives a device's whole number its scale, which makes it a value with decimals in the
    /// scale's unit ([`Config::decimal_input`], [`Config::decimal_output`]). The device keeps
    /// its whole number; what is set is rounded to the nearest of them.
    ///
    /// The signal is named, not given by a handle: a whole number's handle of it would be left
    /// on a signal that is none, so where one was given out before, the start reports it.
    pub fn scale(&mut self, name: &str, scale: Scale) {
        let Some(at) = self.targets.iter().position(|target| target.name == name) else {
            self.errors.push(format!("no target named {name}"));
            return;
        };
        let target = at as TargetId;
        let kind = self.targets[at].kind;
        if kind != TargetKind::Number {
            self.errors.push(format!(
                "{name} is a {}: only a whole number gets a scale by its name",
                kind.name()
            ));
            return;
        }
        if !matches!(self.bindings[at].owner, Owner::Device(_)) {
            self.errors.push(format!("{name}: only a device's signal takes a conversion"));
            return;
        }
        if self.whole_number_handles.contains(&target) {
            self.errors.push(format!(
                "{name}: it was taken as a whole number before it got its scale, which makes it a \
                 value with decimals"
            ));
            return;
        }
        let info = &mut self.targets[at];
        info.kind = TargetKind::Decimal;
        info.unit = Some(scale.unit().to_owned());
        self.conversions.push(Converted {
            target,
            conversion: Conversion::Scale(scale),
        });
    }

    /// Attaches a conversion to a device's signal: to a level one of the machine's own or
    /// [`Inverted`](crate::Inverted), to a measurement or an axis its
    /// [`Scale`](crate::Scale). From
    /// then on every function block and every client reads and sets the signal converted, and
    /// its description shows the conversion's unit and limits; the signal's driver keeps the
    /// device's values.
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
        info.unit = unit.or(info.unit.take());
        self.conversions.push(converted);
    }

    // -- axes --

    /// States what holds for an axis because of how the machine is built. An axis that is not
    /// configured has the default of each.
    // Provisional name.
    pub fn configure(&mut self, axis: Axis, setup: AxisSetup) {
        let target = axis.target();
        let name = &self.targets[usize::from(target)].name;
        if !matches!(self.bindings[usize::from(target)].owner, Owner::Device(_)) {
            self.errors
                .push(format!("{name}: only a device's axis is configured"));
            return;
        }
        if self.axes.iter().any(|(of, _)| *of == target) {
            self.errors.push(format!("{name}: it is configured twice"));
            return;
        }
        self.axes.push((target, setup));
    }

    // -- limits --

    /// States the limits of one quantity of a signal, in the unit function blocks and clients
    /// see it in: the unit of its conversion where it has one. The description shows them, and
    /// the cycle rejects a command or a function's set outside them. For a device's signal
    /// they narrow what its driver declared, and the driver gets them in the device's values,
    /// for a backstop of its own. A virtual signal that holds a number takes limits of its
    /// value ([`Quantity::Value`]); its first value has to be within them. Limits are
    /// in the signal's unit and may have decimals; a value is compared with them as it is.
    pub fn limit<H: Limited>(&mut self, handle: H, quantity: Quantity, limits: Limits) {
        self.state_limits(handle.target(), quantity, limits);
    }

    /// States the limits of the value of a written number by the signal's name, whole or with
    /// decimals, as [`limit`](Self::limit) does. It gives out no handle, so a device's whole
    /// number can still get its scale afterwards; the limits are then in the scale's unit.
    pub fn limit_value(&mut self, name: &str, limits: Limits) {
        let target = self.resolve(name, None);
        let info = &self.targets[usize::from(target)];
        let named = info.name == name;
        let a_number = matches!(info.kind, TargetKind::Number | TargetKind::Decimal);
        if named && !(a_number && info.writable) {
            self.errors.push(format!("{name}: only a written number has limits of its value to state"));
            return;
        }
        if named {
            self.state_limits(target, Quantity::Value, limits);
        }
    }

    fn state_limits(&mut self, target: TargetId, quantity: Quantity, limits: Limits) {
        let name = &self.targets[usize::from(target)].name;
        let of_a_device = matches!(self.bindings[usize::from(target)].owner, Owner::Device(_));
        if !of_a_device && quantity != Quantity::Value {
            self.errors
                .push(format!("{name}: a virtual signal has limits of its value only"));
            return;
        }
        if self.stated.iter().any(|(of, what, _)| (*of, *what) == (target, quantity)) {
            self.errors
                .push(format!("{name}: limits of its {quantity:?} are stated twice"));
            return;
        }
        if [limits.min, limits.max].into_iter().flatten().any(|bound| !bound.is_finite()) {
            self.errors.push(format!("{name}: a limit of its {quantity:?} is no finite number"));
            return;
        }
        self.stated.push((target, quantity, limits));
    }

    /// Holds a virtual signal's value to the limits of one quantity of an axis, as they are
    /// when the machine starts: for a signal through which a position or a speed of that axis
    /// is given. What is written to it is held to them; the value it starts with is not, since
    /// nobody gave it.
    pub fn limit_as<H: Limited>(&mut self, signal: H, axis: Axis, quantity: Quantity) {
        self.limited_as.push((signal.target(), axis.id(), quantity));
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
            self.functions.push(FunctionInfo {
                name: name.to_owned(),
            });
            self.functions.len() - 1
        });
        id as FunctionId
    }
}
