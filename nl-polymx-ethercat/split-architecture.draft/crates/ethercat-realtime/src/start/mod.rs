//! The start: from a machine's configuration to a cycle that can be stepped. Everything in this
//! module and below it runs before the first period, and the set-up of the ring
//! ([`DeclaredRing`]) again on the mailbox thread. It may allocate and block.

pub(crate) mod bind;
pub(crate) mod config;
pub(crate) mod control_loss;
#[cfg(feature = "simulated-ring")]
pub(crate) mod drivers_alone;
pub(crate) mod set_up_log;

use crate::RealtimeConfig;
use crate::axis_driver::{AxisTargetSetup, Capabilities, Homing};
use crate::bus::{Bus, BusError, BusMailbox, FRAME_WAITED_FOR, Identity, MailboxError, OUTPUTS_LET_GO_AFTER};
use crate::conversion::{AxisMode, AxisScale, SignalConversion, device_limits, shown_limits, whole_for_device};
use crate::cycle::Cycle;
use crate::cycle::control::Control;
use crate::cycle::io::{Core, SLOWS_DOWN_WITHIN, StatedLimits};
use crate::cycle::target::{MOVE_SETTINGS, READ_PARTS, Target, within};
use crate::device::{Device, DeviceSlot, Local, Moment, Startup, TargetSetup};
use crate::runtime::device_mail::device_mail;
use crate::runtime::mailbox::MailboxServer;
use crate::runtime::ring_mail::ring_mail;
use config::{CONTROL_LOSS, Config};
use ethercat_port::{
    AxisFeature, Description, Limits, MailboxWake, NotReached, Port, Quantity, Reading, State, TargetInfo, TargetKind,
    Value, axis_part, port,
};
use set_up_log::SetUpLog;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::Level;

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The configuration doesn't hold together. Lists every problem.
    #[error("{} configuration problem(s): {}", .0.len(), .0.join("; "))]
    Config(Vec<String>),
    #[error("bus: {0}")]
    Bus(String),
    #[error("realtime setup: {0}")]
    Realtime(String),
}

/// What [`build`] returns: the cycle, the front end's port, and the mailbox server that
/// answers the port's SDO requests, carries out the devices' SDO transfers and sets the ring up
/// again when the cycle asks for it.
pub struct Started<B: Bus> {
    pub cycle: Cycle<B>,
    pub port: Port,
    pub mailbox: MailboxServer<B>,
}

/// The features an axis offers, and those of `stated` its driver lacks: `stated` where the
/// machine states what the axis offers, else all its driver has.
fn axis_features(driver: &[AxisFeature], stated: Option<&[AxisFeature]>) -> (Vec<AxisFeature>, Vec<AxisFeature>) {
    let missing = stated.unwrap_or_default().iter().filter(|feature| !driver.contains(feature));
    (stated.unwrap_or(driver).to_vec(), missing.copied().collect())
}

/// Everything [`build`] reports before it touches a bus: the configuration's problems, as
/// [`StartError::Config`]. Nothing is started and no bus is needed.
pub fn check(config: Config) -> Result<(), StartError> {
    settled(config).map(drop)
}

/// The description [`build`] would give, as far as it is known before a bus is touched: every
/// target with its limits and its unit settled, and the function blocks. What only the ring
/// tells is left out: no device is found, no mismatch is known, and the boot id is 0. Nothing
/// is started and no bus is needed.
pub fn described(config: Config) -> Result<Description, StartError> {
    let Config { name, period, targets, functions, .. } = settled(config)?;
    let targets: Vec<TargetInfo> = targets.into_iter().map(|target| target.info).collect();
    Ok(Description {
        machine: name,
        simulated: false,
        boot_id: 0,
        fingerprint: fingerprint(&targets),
        period,
        targets,
        devices: Vec::new(),
        functions,
        ring_mismatches: Vec::new(),
    })
}

/// Builds the cycle without starting a thread, on the thread that will step it: reports the
/// configuration's problems, checks the ring against the configured devices and, when it
/// matches, takes the declared devices to OP through every device's startup. On a mismatch the
/// cycle still starts, in PRE-OP, rejecting every command.
pub fn build<B: Bus>(config: Config, mut bus: B, realtime: &RealtimeConfig) -> Result<Started<B>, StartError> {
    let Config {
        name,
        period,
        devices,
        allow_undeclared,
        targets,
        functions,
        every_cycle,
        every_command,
        control_lost_after,
        ..
    } = settled(config)?;
    let declared = DeclaredRing { devices, allow_undeclared };

    let mut log = SetUpLog::default();
    let ring = declared.set_up(&mut bus, &mut log).map_err(StartError::Bus)?;
    let RingUp { devices, discovered, mismatches: ring_mismatches } = ring;
    let ring_matches = ring_mismatches.is_empty();
    let found_at_the_start = discovered.len();

    let described: Vec<TargetInfo> = targets.iter().map(|target| target.info.clone()).collect();
    let description = Description {
        machine: name,
        simulated: bus.simulated(),
        boot_id: std::collections::hash_map::RandomState::new().build_hasher().finish(),
        fingerprint: fingerprint(&described),
        period,
        targets: described,
        devices: discovered,
        functions,
        ring_mismatches,
    };
    let wake = MailboxWake::default();
    let (mail, device_mail_end) = device_mail(devices.len(), wake.clone());
    let (ring_mail, ring_mail_end) = ring_mail(wake);
    let slows_down_within = SLOWS_DOWN_WITHIN.as_nanos().div_ceil(period.as_nanos().max(1));
    let mut core = Core {
        period: 0,
        slows_down_within: u32::try_from(slows_down_within).unwrap_or(u32::MAX),
        targets,
        devices,
        mail,
        control: Control::new(
            control_lost_after,
            match ring_matches {
                true => NotReached::NoExchangeYet,
                false => NotReached::RingMismatch,
            },
        ),
        running: 0,
    };
    core.tell_control_loss();
    core.split_axes();
    for target in &mut core.targets {
        target.reported = target.shown();
    }
    let shown = core.targets.iter().map(|target| Reading { value: target.reported, fresh_at: target.reading.fresh_at });
    let first = State { period: 0, at: Instant::now(), readings: shown.collect() };
    let capacities = realtime.capacities(core.targets.len());
    let (port, cycle_end, mailbox_end) = port(Arc::new(description), first, capacities);
    let mailbox = MailboxServer {
        mailbox: bus.mailbox(),
        end: mailbox_end,
        devices: device_mail_end,
        ring: ring_mail_end,
        declared,
        found_at_the_start,
        not_set_up: None,
        log,
    };
    let cycle = Cycle::new(
        bus,
        ring_mail,
        cycle_end,
        core,
        every_cycle,
        every_command,
        ring_matches,
        capacities.events,
        period,
    );
    Ok(Started { cycle, port, mailbox })
}

/// The part of the start that needs no bus: every problem of the configuration, or the
/// configuration with every target settled as far as it goes without a ring.
fn settled(mut config: Config) -> Result<Config, StartError> {
    let mut errors = std::mem::take(&mut config.errors);
    errors.extend(problems_of_the_limit(config.control_lost_after, config.period));
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for target in config.targets() {
        *names.entry(&target.name).or_default() += 1;
    }
    errors.extend(
        names
            .into_iter()
            .filter(|(_, count)| *count > 1)
            .map(|(name, count)| format!("{count} targets are named {name}")),
    );

    errors.extend(handles_of_another_kind(&config));

    let targets = &mut config.targets;
    targets[CONTROL_LOSS].info.codes = control_loss::causes(&config.functions);
    for slot in &mut config.devices {
        for (local, target) in slot.targets.iter().enumerate() {
            let target = &mut targets[usize::from(*target)];
            let problems = settle_of_a_device(target, local as Local, &mut *slot.device);
            errors.extend(problems.iter().map(|problem| format!("{}: {problem}", target.info.name)));
        }
    }
    for index in 0..targets.len() {
        if targets[index].is_of_a_device() {
            continue;
        }
        let stated = targets[index].stated.iter();
        let of_axes = stated.filter_map(|(_, stated)| match stated {
            StatedLimits::OfAnAxis(axis, quantity) => Some(targets[usize::from(axis.id())].limits_of(*quantity)),
            StatedLimits::These(_) => None,
        });
        let of_axes: Vec<Limits> = of_axes.collect();
        errors.extend(settle_without_a_device(&mut targets[index], &of_axes));
    }
    for index in 0..targets.len() {
        let (target, after) = targets[index..].split_first_mut().expect("the index of a target");
        if let Some(axis) = &target.axis {
            // An axis's parts are declared after it.
            let parts = &mut after[usize::from(axis.parts) - index - 1..];
            errors.extend(settle_parts(target, &axis.scale, parts));
        }
    }
    match errors.is_empty() {
        true => Ok(config),
        false => Err(StartError::Config(errors)),
    }
}

/// Every handle whose type is not that of its signal, now that every conversion is attached.
fn handles_of_another_kind(config: &Config) -> Vec<String> {
    let mut problems = Vec::new();
    for (target, taken_as) in &config.handles {
        let TargetInfo { name, kind, .. } = &config.targets[usize::from(*target)].info;
        if kind != taken_as {
            problems.push(format!("{name}: its kind is {}, and its handle is for {}", kind.name(), taken_as.name()));
        }
    }
    problems
}

/// Settles the limits of a device's target, those the description shows and those in the
/// device's values, tells the driver what the machine states of the target, and takes what an
/// axis can be used for. Gives what stands against it.
fn settle_of_a_device(target: &mut Target, local: Local, device: &mut dyn Device) -> Vec<String> {
    let mut problems = Vec::new();
    let setup = target.axis.as_ref().and_then(|axis| axis.setup.clone()).unwrap_or_default();
    match setup.mode {
        AxisMode::Linear => {}
        // What whoever builds it has to settle:
        // - Where a move around zero ends. How a drive counts turns decides from which turn
        //   it takes a target: with the wrong one a move that is resumed, that replaces
        //   another or that is sent as a distance ends up to a whole turn off.
        // - Who picks the way round a move goes, the drive or the server.
        // - Turning at a speed: by its manual the iX7NH's Modulo function holds in profile
        //   position mode only.
        // - What refuses a drive that cannot do it: its driver ignores the turn it is told
        //   (`AxisTargetSetup::turn`) and leaves `Capabilities::wraps` false.
        AxisMode::Rotary { .. } => {
            todo!("{}: a rotary axis is not built yet", target.info.name)
        }
    }
    let scale = target.axis.as_ref().map(|axis| &axis.scale);
    let homing = scale.zip(setup.homing).map(|(scale, homing)| in_device_units(scale, homing));
    let window = scale.zip(setup.position_window).map(|(scale, window)| converted(scale, window));
    if matches!(homing, Some(None)) || matches!(window, Some(None)) {
        problems.push(
            "its homing or its position window is below zero, or beyond what the drive's \
             numbers hold"
                .to_owned(),
        );
    }

    let declared = std::mem::take(&mut target.info.limits);
    let stated = target.stated_in_numbers();
    let (shown, of_device) = match (scale, &target.conversion) {
        (Some(scale), _) => (scale.shown_limits(&declared), scale.device_limits(&stated)),
        (None, Some(conversion)) => (conversion.shown_limits(&declared), conversion.device_limits(&stated)),
        (None, None) => (declared.clone(), stated.clone()),
    };
    target.info.limits = narrowed(&shown, &stated);
    target.device_limits = narrowed(&declared, &of_device);
    let mut limits = target.info.limits.iter().chain(&target.device_limits);
    if let Some((quantity, _)) = limits.find(|(_, limits)| limits.is_empty()) {
        problems.push(format!("the limits of its {quantity:?} leave no value"));
    }
    let mut limits = target.info.limits.iter().chain(&target.device_limits);
    if limits.any(|(_, Limits { min, max })| [min, max].into_iter().flatten().any(|bound| bound.is_nan())) {
        problems.push("its conversion makes no number of a limit".to_owned());
    }

    let read_level = target.info.kind == TargetKind::Boolean && !target.info.writable;
    let limits = &target.device_limits;
    let configured = match &target.axis {
        Some(_) => device.configure_axis(
            local,
            &AxisTargetSetup {
                limits,
                turn: None,
                keeps_reference: setup.keeps_reference,
                homing: homing.flatten(),
                position_window: window.flatten(),
            },
        ),
        None => {
            let inverted = read_level && target.converted_from_device(Value::Boolean(false)) == Value::Boolean(true);
            device.configure(local, &TargetSetup { limits, inverted }).map(|()| Capabilities::default())
        }
    };
    let capabilities = match configured {
        Ok(capabilities) => capabilities,
        Err(problem) => {
            problems.push(problem);
            return problems;
        }
    };
    if setup.keeps_reference && !capabilities.keeps_reference {
        problems.push("its driver does not keep a reference while the power stage is off".to_owned());
    }
    let stated = setup.features.as_deref();
    if stated.is_some_and(|stated| stated.is_empty()) {
        problems.push("its stated features name none".to_owned());
    }
    let (has, missing) = axis_features(capabilities.features, stated);
    problems.extend(missing.iter().map(|feature| format!("its driver has no {feature:?}")));
    target.info.features = has;
    problems
}

/// Settles the limits of a target no device has: those the machine states for its value in
/// numbers, and those `of_axes` that it states as well. Gives what stands against it.
fn settle_without_a_device(target: &mut Target, of_axes: &[Limits]) -> Option<String> {
    let stated = target.stated_in_numbers();
    if stated.is_empty() && of_axes.is_empty() {
        return None;
    }
    // A first value is checked against what the machine stated for the signal itself.
    let first_within = stated.into_iter().fold(Limits::UNBOUNDED, |held, (_, limits)| held.within(limits));
    let limits = of_axes.iter().copied().fold(first_within, Limits::within);
    let first_is_within = within(&[(Quantity::Value, first_within)], &target.reading.value).is_ok();
    target.info.limits = vec![(Quantity::Value, limits)];
    // An axis's setting gets its first value with the axis's limits.
    let is_setting = target.info.part_of.is_some();
    let problem = match limits.is_empty() {
        true => "its limits leave no value",
        false if !first_is_within && !is_setting => "its first value is outside its limits",
        false => return None,
    };
    Some(format!("{}: {problem}", target.info.name))
}

/// Settles an axis's parts, the first of `parts`. They are in the axis's unit: its speed per
/// second, its acceleration per second squared. The position holds the travel as what it can
/// read. The settings of an axis that accepts moves start at the highest the machine states for
/// the axis and are held to the axis's limits; on any other axis they are read-only and hold
/// none. Gives what stands against them.
fn settle_parts(axis: &Target, scale: &AxisScale, parts: &mut [Target]) -> Vec<String> {
    let (read, settings) = parts.split_at_mut(READ_PARTS.len());
    for (target, part) in read.iter_mut().zip(&READ_PARTS) {
        target.info.unit = part.unit.on(&axis.info);
        if part.name == axis_part::POSITION {
            let travel = axis.info.limits.iter().filter(|(of, _)| *of == Quantity::Position);
            target.info.limits = travel.map(|(_, limits)| (Quantity::Value, *limits)).collect();
        }
    }
    let of_a_move = [AxisFeature::Positioning, AxisFeature::RelativePositioning];
    let takes_moves = axis.info.features.iter().any(|feature| of_a_move.contains(feature));
    // A speed and an acceleration of a move have no direction, whichever way round the axis
    // counts.
    let scale = scale.scale().magnitude();
    let mut problems = Vec::new();
    for (target, setting) in settings.iter_mut().zip(&MOVE_SETTINGS) {
        target.info.unit = setting.unit.on(&axis.info);
        target.info.writable = takes_moves;
        let conversion = SignalConversion::Integer(Box::new(scale.clone()));
        if !takes_moves {
            target.conversion = Some(conversion);
            continue;
        }
        let of_axis = axis.limits_of(setting.quantity);
        // The drive's number of a setting has 32 bits with a sign, and 0 is none: the lowest
        // a setting takes is one of the drive's units.
        let of_the_drive = shown_limits(&scale, Limits::between(1, i32::MAX));
        let limits = of_axis.within(of_the_drive).within(target.limits_of(Quantity::Value));
        if limits.is_empty() {
            problems.push(format!("{}: its limits leave no value", target.info.name));
            continue;
        }
        let first = Value::Float(Some(of_axis.max.and(limits.max).unwrap_or(0.0)));
        target.reading.value = conversion.to_device(first).expect("0 and a limit of the drive's are its integers");
        target.info.limits = vec![(Quantity::Value, limits)];
        target.device_limits = vec![(Quantity::Value, device_limits(&scale, limits))];
        target.conversion = Some(conversion);
    }
    problems
}

/// What stands against losing control of the machine this long after the last whole exchange.
///
/// From the start of a whole exchange to the period after a failed one a period passes, and
/// then another or as long as a frame is waited for: a limit within that would lose control at
/// one lost frame.
fn problems_of_the_limit(limit: Duration, period: Duration) -> Vec<String> {
    let after_one_failure = period + period.max(FRAME_WAITED_FOR);
    let mut problems = Vec::new();
    if limit >= OUTPUTS_LET_GO_AFTER {
        problems.push(format!(
            "control_lost_after is {limit:?}: it has to be below {OUTPUTS_LET_GO_AFTER:?}, after \
             which an output terminal that gets no frame switches off by itself, and on again \
             with the next frame"
        ));
    }
    if limit <= after_one_failure {
        let too_long = match after_one_failure < OUTPUTS_LET_GO_AFTER {
            true => "",
            false => ", which the period is too long for",
        };
        problems.push(format!(
            "control_lost_after is {limit:?}: with a period of {period:?} the last whole exchange \
             is {after_one_failure:?} ago after a single failed one, so it has to be above that \
             and below {OUTPUTS_LET_GO_AFTER:?}{too_long}"
        ));
    }
    problems
}

/// An amount without a direction (a speed, an acceleration, a distance) in the drive's units.
/// `None` where the drive's number cannot hold it.
fn converted(scale: &AxisScale, amount: f64) -> Option<u32> {
    let device = whole_for_device(&scale.scale().magnitude(), amount);
    (0.0..=f64::from(u32::MAX)).contains(&device).then_some(device as u32)
}

/// A homing as its machine states it, in the drive's units.
fn in_device_units(scale: &AxisScale, homing: Homing) -> Option<Homing<u32>> {
    let rate = |rate: Option<f64>| match rate {
        Some(rate) => converted(scale, rate).map(Some),
        None => Some(None),
    };
    Some(Homing {
        method: homing.method,
        switch_speed: converted(scale, homing.switch_speed)?,
        zero_speed: rate(homing.zero_speed)?,
        acceleration: rate(homing.acceleration)?,
    })
}

/// A device's view of the bus during startup.
struct BusStartup<'a, D> {
    devices: &'a mut D,
    position: u16,
    identity: &'a Identity,
    /// `None` until the process image is laid out.
    image_sizes: Option<(usize, usize)>,
    log: &'a mut SetUpLog,
}

impl<D> BusStartup<'_, D> {
    /// The line of one write to the device. A failure is no more than told here: whether it stops
    /// the start is the driver's to say.
    fn log_write(&mut self, to: std::fmt::Arguments, data: &[u8], written: &Result<(), MailboxError>) {
        let position = Some(self.position);
        match written {
            Ok(()) => self.log.line_of(position, Level::DEBUG, format_args!("{to} = {data:02X?}")),
            Err(error) => self.log.line_of(position, Level::DEBUG, format_args!("{to} = {data:02X?}: {error}")),
        }
    }
}

impl<D: BusMailbox> Startup for BusStartup<'_, D> {
    fn log(&mut self, level: Level, line: std::fmt::Arguments) {
        self.log.line_of(Some(self.position), level, line);
    }

    fn identity(&self) -> &Identity {
        self.identity
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        self.devices.sdo_read(self.position, index, sub)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError> {
        let written = self.devices.sdo_write(self.position, index, sub, data);
        self.log_write(format_args!("object {index:#06X}:{sub:02X}"), data, &written);
        written
    }

    fn register_write(&mut self, address: u16, data: &[u8]) -> Result<(), BusError> {
        let written = self.devices.register_write(self.position, address, data);
        self.log_write(format_args!("register {address:#06X}"), data, &written);
        written.map_err(|error| BusError(error.to_string()))
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.image_sizes.expect("the process image is laid out after Moment::PreOp")
    }
}

/// The ring as the machine declares it, which can be set up as often as it takes.
pub(crate) struct DeclaredRing {
    /// The declared devices as the configuration left them. A set-up works with a copy.
    devices: Vec<DeviceSlot>,
    allow_undeclared: bool,
}

/// What a set-up of the ring ends with.
pub(crate) struct RingUp {
    /// The declared devices as the set-up left them.
    pub devices: Vec<DeviceSlot>,
    /// What is on the ring, in ring order.
    pub discovered: Vec<Identity>,
    /// Where the ring is not the declared one. Where there is one the ring stays in PRE-OP, else
    /// it is in OP.
    pub mismatches: Vec<String>,
}

impl DeclaredRing {
    /// The ring positions of the declared devices, in ring order.
    pub fn positions(&self) -> impl Iterator<Item = u16> + '_ {
        self.devices.iter().map(|device| device.position)
    }

    /// Resets every device on the ring, compares the ring with the declared one and, where they
    /// match, takes it to OP with drivers that hold nothing but their configuration.
    pub fn set_up<B: Bus>(&self, bus: &mut B, log: &mut SetUpLog) -> Result<RingUp, String> {
        let mut devices = self.devices.clone();
        let positions: Vec<u16> = self.positions().collect();
        let discovered = bus.discover(&positions).map_err(|error| format!("discovering the ring: {error}"))?;
        if discovered.len() > bus.max_devices() {
            return Err(format!("the ring has {} devices, the bus carries {}", discovered.len(), bus.max_devices()));
        }
        let found = (0..).zip(&discovered).map(|(position, found): (usize, _)| format!("{}@{position}", found.name));
        log.line(Level::INFO, format_args!("found on the ring: {}", found.collect::<Vec<_>>().join(", ")));
        let mut mismatches = ring_mismatches(&devices, &discovered);
        let undeclared = undeclared(&devices, &discovered);
        if self.allow_undeclared {
            for device in &undeclared {
                log.line(Level::WARN, format_args!("{device}; it stays in PRE-OP"));
            }
        } else {
            mismatches.extend(undeclared);
        }
        if mismatches.is_empty() {
            bring_up(bus, &mut devices, &discovered, log)?;
            log.line(Level::INFO, format_args!("every declared device is in OP"));
        }
        Ok(RingUp { devices, discovered, mismatches })
    }
}

/// Takes a matching ring to OP, calling every device at each [`Moment`]. Afterwards each
/// device's images are the bytes the ring granted it.
fn bring_up<B: Bus>(
    bus: &mut B,
    slots: &mut [DeviceSlot],
    discovered: &[Identity],
    log: &mut SetUpLog,
) -> Result<(), String> {
    let call = |bus: &mut B, slots: &mut [DeviceSlot], log: &mut SetUpLog, moment: Moment| {
        for slot in slots.iter_mut() {
            // At the level that is always written, so that a warning has it where the log starts
            // at warnings.
            let _device = tracing::error_span!("device", position = slot.position, model = slot.model).entered();
            let image_sizes = (moment != Moment::PreOp).then(|| bus.image_sizes(slot.position));
            let mut startup = BusStartup {
                devices: &mut bus.devices(),
                position: slot.position,
                identity: &discovered[usize::from(slot.position)],
                image_sizes,
                log,
            };
            slot.device
                .startup(moment, &mut startup)
                .map_err(|error| format!("position {} ({}) at {moment:?}: {error}", slot.position, slot.model))?;
        }
        Ok::<(), String>(())
    };
    call(bus, slots, log, Moment::PreOp)?;
    bus.map_process_data().map_err(|error| format!("laying out the process image: {error}"))?;
    let sizes = slots.iter().map(|slot| bus.image_sizes(slot.position));
    let needed: usize = sizes.map(|(inputs, outputs)| inputs + outputs).sum();
    if needed > bus.pdi_len() {
        return Err(format!("the ring exchanges {needed} bytes of process data, the bus carries {}", bus.pdi_len()));
    }
    log.line(Level::DEBUG, format_args!("the devices are set up in PRE-OP and exchange {needed} bytes"));
    call(bus, slots, log, Moment::BeforeSafeOp)?;
    bus.go_safe_op().map_err(|error| format!("going to SAFE-OP: {error}"))?;
    bus.go_op().map_err(|error| format!("going to OP: {error}"))?;
    call(bus, slots, log, Moment::Op)?;

    for slot in slots {
        let (inputs, outputs) = bus.image_sizes(slot.position);
        slot.inputs = vec![0; inputs].into();
        slot.outputs = vec![0; outputs].into();
    }
    Ok(())
}

/// The limits of two lists as one: per quantity, what every entry for it holds.
fn narrowed(one: &[(Quantity, Limits)], other: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
    let mut narrowed: Vec<(Quantity, Limits)> = Vec::new();
    for (quantity, limits) in one.iter().chain(other) {
        match narrowed.iter_mut().find(|(of, _)| of == quantity) {
            Some((_, held)) => *held = held.within(*limits),
            None => narrowed.push((*quantity, *limits)),
        }
    }
    narrowed
}

/// Every declared position that holds another device or none, so a shifted ring shows as a
/// shift rather than as its first symptom.
fn ring_mismatches(declared: &[DeviceSlot], discovered: &[Identity]) -> Vec<String> {
    let mut mismatches = Vec::new();
    for device in declared {
        match discovered.get(usize::from(device.position)) {
            Some(found) if (device.is)(found) => {}
            Some(found) => mismatches.push(format!(
                "position {}: declared {}, found {} (vendor {:#x}, product {:#x})",
                device.position, device.model, found.name, found.vendor, found.product
            )),
            None => mismatches.push(format!(
                "position {}: declared {}, but the ring has only {} devices",
                device.position,
                device.model,
                discovered.len()
            )),
        }
    }
    mismatches
}

/// Every device on the ring that nothing declares.
fn undeclared(declared: &[DeviceSlot], discovered: &[Identity]) -> Vec<String> {
    let declares = |position| declared.iter().any(|device| usize::from(device.position) == position);
    let found = discovered.iter().enumerate();
    found
        .filter(|(position, _)| !declares(*position))
        .map(|(position, found)| format!("position {position}: found {}, but nothing declares it", found.name))
        .collect()
}

/// FNV-1a over the interface: names, kinds and who writes. Calibration changes don't lock clients out.
fn fingerprint(targets: &[TargetInfo]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for target in targets {
        for byte in target
            .name
            .bytes()
            .chain([0])
            .chain(target.kind.name().bytes())
            .chain([target.writable.into()])
            .chain(target.unit.as_deref().unwrap_or("").bytes())
            .chain([0])
        {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}
