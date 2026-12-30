//! The start: from a machine's configuration to a cycle that can be stepped. Everything in this
//! module and below it runs before the first period, and the set-up of the ring
//! ([`DeclaredRing`]) again on the mailbox thread. It may allocate and block.

pub(crate) mod bind;
pub(crate) mod config;
pub(crate) mod set_up_log;

use crate::RealtimeConfig;
use crate::bus::{Bus, BusError, FRAME_WAITED_FOR, Identity, MailboxError, OUTPUTS_LET_GO_AFTER};
use crate::cycle::Cycle;
use crate::conversion::{AxisMode, AxisScale, Conversion, TORQUE_UNIT};
use crate::cycle::io::{Core, Owner, SLOWS_DOWN_WITHIN, Target};
use crate::device::{AxisReading, DeviceSlot, Homing, Local, Moment, Startup, TargetSetup};
use crate::runtime::device_mail::device_mail;
use crate::runtime::mailbox::MailboxServer;
use crate::runtime::ring_mail::ring_mail;
use config::{CommandFunction, Config, CycleFunction, DisableWhileMoving};
use ethercat_port::{
    AxisFeature, BusState, Description, FunctionId, FunctionInfo, Limits, MailboxWake, Origin,
    Port, Quantity, Reading, Reason, State, TargetId, TargetInfo, TargetKind, Value, port,
};
use log::Level;
use set_up_log::SetUpLog;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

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
fn axis_features(
    driver: &[AxisFeature],
    stated: Option<&[AxisFeature]>,
) -> (Box<[AxisFeature]>, Vec<AxisFeature>) {
    let missing = stated.unwrap_or_default().iter().filter(|feature| !driver.contains(feature));
    (stated.unwrap_or(driver).into(), missing.copied().collect())
}

/// Everything [`build`] reports before it touches a bus: the configuration's problems, as
/// [`StartError::Config`]. Nothing is started and no bus is needed.
pub fn check(config: Config) -> Result<(), StartError> {
    checked(config).map(drop)
}

/// The description [`build`] would give, as far as it is known before a bus is touched: every
/// target with its limits and its unit settled, and the function blocks. What only the ring
/// tells is left out: no device is found, no mismatch is known, and the boot id is 0. Nothing
/// is started and no bus is needed.
pub fn described(config: Config) -> Result<Description, StartError> {
    let Checked { name, period, targets, functions, .. } = checked(config)?;
    Ok(Description {
        machine: name,
        boot_id: 0,
        fingerprint: fingerprint(&targets),
        period,
        targets,
        devices: Vec::new(),
        functions,
        ring_mismatches: Vec::new(),
    })
}

/// A configuration without problems, as far as the start has worked it out before it touches
/// the bus.
struct Checked {
    name: String,
    period: Duration,
    declared: DeclaredRing,
    /// As the description will show them.
    targets: Vec<TargetInfo>,
    /// What the cycle keeps per target.
    kept: Vec<Target>,
    functions: Vec<FunctionInfo>,
    every_cycle: Vec<(FunctionId, CycleFunction)>,
    every_command: Vec<(FunctionId, CommandFunction)>,
    control_lost_after: Duration,
}

/// Builds the cycle without starting a thread, on the thread that will step it: reports the
/// configuration's problems, checks the ring against the configured devices and, when it
/// matches, takes the declared devices to OP through every device's startup. On a mismatch the
/// cycle still starts, in PRE-OP, rejecting every command.
pub fn build<B: Bus>(
    config: Config,
    mut bus: B,
    realtime: &RealtimeConfig,
) -> Result<Started<B>, StartError> {
    let Checked {
        name,
        period,
        declared,
        targets,
        kept,
        functions,
        every_cycle,
        every_command,
        control_lost_after,
    } = checked(config)?;

    let mut log = SetUpLog::default();
    let ring = declared.set_up(&mut bus, &mut log).map_err(StartError::Bus)?;
    let RingUp { devices, discovered, mismatches: ring_mismatches } = ring;
    let ring_matches = ring_mismatches.is_empty();
    let found_at_the_start = discovered.len();

    let reporting = targets.len();
    let description = Description {
        machine: name,
        boot_id: std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish(),
        fingerprint: fingerprint(&targets),
        period,
        targets,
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
        exchanging: false,
        slows_down_within: u32::try_from(slows_down_within).unwrap_or(u32::MAX),
        targets: kept,
        devices,
        mail,
        out_of_control: Some(Reason::NotInControl),
        running: 0,
        asked_by: None,
    };
    core.split_axes();
    for target in 0..core.targets.len() {
        core.targets[target].reported = core.shown(target as TargetId);
    }
    let shown = core.targets.iter().map(|target| Reading {
        value: target.reported,
        fresh_at: target.reading.fresh_at,
    });
    let first = State {
        period: 0,
        at: Instant::now(),
        bus: BusState::default(),
        readings: shown.collect(),
    };
    let capacities = realtime.capacities(reporting);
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
        control_lost_after,
    );
    Ok(Started {
        cycle,
        port,
        mailbox,
    })
}

/// The part of the start that needs no bus: every problem of the configuration, or the
/// configuration worked out as far as it goes without a ring.
fn checked(config: Config) -> Result<Checked, StartError> {
    let Config {
        name,
        period,
        mut devices,
        mut targets,
        initial,
        bindings,
        functions,
        every_cycle,
        every_command,
        conversions: attached,
        stated,
        axes,
        move_settings,
        axis_parts,
        limited_as,
        set_later,
        used_later,
        by_travel_order,
        never_on_together,
        switched_on_later,
        control_lost_after,
        allow_undeclared,
        mut errors,
        ..
    } = config;
    errors.extend(problems_of_the_limit(control_lost_after, period));
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for target in &targets {
        *names.entry(&target.name).or_default() += 1;
    }
    errors.extend(
        names
            .into_iter()
            .filter(|(_, count)| *count > 1)
            .map(|(name, count)| format!("{count} targets are named {name}")),
    );

    // What the cycle keeps per target. The start fills each record in as it learns its part.
    let mut kept: Vec<Target> = targets
        .iter()
        .zip(initial)
        .zip(bindings)
        .map(|((info, value), binding)| {
            let always_known = info.origin == Origin::Virtual;
            Target {
                kind: info.kind,
                reading: Reading {
                    value,
                    fresh_at: always_known.then_some(0),
                },
                starts_with: value,
                reported: value,
                binding,
                always_known,
                limits: Box::default(),
                conversion: None,
                axis: (info.kind == TargetKind::Axis).then_some(AxisReading::INITIAL),
                parts: None,
                end: None,
                turn: None,
                features: Box::default(),
                move_settings: None,
                disable_while_moving: DisableWhileMoving::default(),
                braking: None,
            }
        })
        .collect();
    for converted in attached {
        let record = &mut kept[usize::from(converted.target)];
        record.conversion = Some((converted.conversion, Box::default()));
    }
    // A device's axis without a scale is in its drive's units; its torque is in percent, as on
    // every axis.
    for (info, record) in targets.iter().zip(&mut kept) {
        let of_a_device = matches!(record.binding.owner, Owner::Device(_));
        if info.kind == TargetKind::Axis && of_a_device && record.conversion.is_none() {
            let unscaled = Conversion::Axis(AxisScale::in_the_drives_units());
            record.conversion = Some((unscaled, Box::default()));
        }
    }
    // Per target, the homing and the position window its machine states, in the drive's units.
    let mut homings: Vec<Option<Homing>> = targets.iter().map(|_| None).collect();
    let mut windows: Vec<Option<u32>> = targets.iter().map(|_| None).collect();
    for (target, setup) in &axes {
        let index = usize::from(*target);
        let conversion = match &kept[index].conversion {
            Some((Conversion::Axis(scale), _)) => Some(scale),
            _ => None,
        };
        let homing = setup.homing.map(|homing| in_device_units(conversion, homing));
        let window = setup.position_window.map(|window| converted(conversion, window));
        if matches!(homing, Some(None)) || matches!(window, Some(None)) {
            errors.push(format!(
                "{}: its homing or its position window is beyond what the drive's numbers hold",
                targets[index].name
            ));
        }
        homings[index] = homing.flatten();
        windows[index] = window.flatten();
    }
    // A rotary axis's scale is its factor and the position within one turn.
    let mut device_turns: Vec<Option<NonZeroU32>> = targets.iter().map(|_| None).collect();
    for (target, setup) in &axes {
        let target = *target;
        let AxisMode::Rotary { turn } = setup.mode else {
            continue;
        };
        let info = &targets[usize::from(target)];
        let scale = match &kept[usize::from(target)].conversion {
            Some((Conversion::Axis(scale), _)) => Some(scale.scale().clone()),
            _ => None,
        };
        let rotary = scale.map(|scale| AxisScale::rotary(scale, turn));
        let Some((rotary, device_turn)) =
            rotary.and_then(|rotary| rotary.device_turn().map(|turn| (rotary, turn)))
        else {
            errors.push(format!(
                "{}: a rotary axis needs a scale under which one turn is a whole number of the \
                 drive's units",
                info.name
            ));
            continue;
        };
        kept[usize::from(target)].conversion = Some((Conversion::Axis(rotary), Box::default()));
        device_turns[usize::from(target)] = Some(device_turn);
    }
    // Per target of a device: the limits the description shows, and the limits in the device's
    // values, which the device is told and a converted value is checked against.
    for slot in &mut devices {
        for (local, target) in slot.targets.iter().enumerate() {
            let info = &mut targets[usize::from(*target)];
            let stated: Vec<(Quantity, Limits)> = stated
                .iter()
                .filter(|(of, ..)| of == target)
                .map(|(_, quantity, limits)| (*quantity, *limits))
                .collect();
            let declared = std::mem::take(&mut info.limits);
            let (shown, device) = match &kept[usize::from(*target)].conversion {
                Some((conversion, _)) => (
                    narrowed(&conversion.shown_limits(&declared), &stated),
                    narrowed(&declared, &conversion.device_limits(&stated)),
                ),
                None => {
                    let both = narrowed(&declared, &stated);
                    (both.clone(), both)
                }
            };
            if let Some((quantity, _)) = shown.iter().chain(&device).find(|(_, l)| l.is_empty()) {
                errors.push(format!(
                    "{}: the limits of its {quantity:?} leave no value",
                    info.name
                ));
            }
            let turn = device_turns[usize::from(*target)];
            let inverted = info.kind == TargetKind::DigitalIn
                && kept[usize::from(*target)].conversion.as_ref().is_some_and(|(conversion, _)| {
                    conversion.from_device(Value::Digital(false)) == Value::Digital(true)
                });
            let setup = axes
                .iter()
                .find(|(of, _)| of == target)
                .map(|(_, setup)| setup.clone())
                .unwrap_or_default();
            let keeps_reference = setup.keeps_reference;
            let setup_in_device_values = TargetSetup {
                limits: &device,
                turn,
                keeps_reference,
                homing: homings[usize::from(*target)],
                position_window: windows[usize::from(*target)],
                inverted,
            };
            match slot.device.configure(local as Local, &setup_in_device_values) {
                Ok(capabilities) => {
                    match turn {
                        Some(turn) if capabilities.wraps => {
                            kept[usize::from(*target)].turn = i32::try_from(turn.get()).ok();
                        }
                        Some(_) => errors.push(format!(
                            "{}: its drive does not start its position over, so it has no \
                             rotary axis",
                            info.name
                        )),
                        None => {}
                    }
                    if keeps_reference && !capabilities.keeps_reference {
                        errors.push(format!(
                            "{}: its driver does not keep a reference while the power stage is off",
                            info.name
                        ));
                    }
                    let stated = setup.features.as_deref();
                    if stated.is_some_and(|stated| stated.is_empty()) {
                        errors.push(format!("{}: its stated features name none", info.name));
                    }
                    let (has, missing) = axis_features(capabilities.features, stated);
                    errors.extend(missing.iter().map(|feature| {
                        format!("{}: its driver has no {feature:?}", info.name)
                    }));
                    info.features = has.to_vec();
                    kept[usize::from(*target)].features = has;
                    kept[usize::from(*target)].disable_while_moving = setup.disable_while_moving;
                }
                Err(problem) => errors.push(format!("{}: {problem}", info.name)),
            }
            let record = &mut kept[usize::from(*target)];
            record.limits = shown.clone().into();
            if let Some((_, limits)) = &mut record.conversion {
                *limits = device.into();
            }
            info.limits = shown;
        }
    }
    // A signal no device has: the limits the machine states for its value. An axis's setting
    // gets its first value below, with the axis's limits.
    let is_setting = |target: usize| {
        let target = target as TargetId;
        move_settings.iter().any(|of| of.speed == target || of.acceleration == target)
    };
    // What a signal is held to by an axis's limits ([`Config::limit_as`]).
    let of_an_axis: Vec<(TargetId, Limits)> = limited_as
        .iter()
        .map(|(signal, axis, quantity)| {
            let of_axis = kept[usize::from(*axis)].limits.iter().filter(|(of, _)| of == quantity);
            let limits = of_axis.fold(Limits::UNBOUNDED, |held, (_, limits)| held.within(*limits));
            (*signal, limits)
        })
        .collect();
    for (index, info) in targets.iter_mut().enumerate() {
        let record = &mut kept[index];
        if matches!(record.binding.owner, Owner::Device(_)) {
            continue;
        }
        let stated = stated.iter().filter(|(of, ..)| usize::from(*of) == index);
        let of_an_axis = of_an_axis.iter().filter(|(of, _)| usize::from(*of) == index);
        let stated: Vec<Limits> = stated.map(|(_, _, limits)| *limits).collect();
        // A first value is checked against what the machine stated for the signal itself.
        let first_within = stated.iter().copied().fold(Limits::UNBOUNDED, Limits::within);
        let limits: Vec<Limits> =
            stated.into_iter().chain(of_an_axis.map(|(_, limits)| *limits)).collect();
        if limits.is_empty() {
            continue;
        }
        let limits = limits.into_iter().fold(Limits::UNBOUNDED, Limits::within);
        let first_is_within = match record.reading.value {
            Value::Number(first) => first_within.contains(first.into()),
            Value::Decimal(first) | Value::Measurement(Some(first)) => first_within.contains(first),
            _ => true,
        };
        if limits.is_empty() {
            errors.push(format!("{}: its limits leave no value", info.name));
        } else if !first_is_within && !is_setting(index) {
            errors.push(format!("{}: its first value is outside its limits", info.name));
        }
        let limits = vec![(Quantity::Value, limits)];
        record.limits = limits.clone().into();
        info.limits = limits;
    }
    // An axis that takes moves: its two settings start at the highest the machine states for
    // the axis and are held to the axis's limits, in the unit the axis is shown in. On any
    // other axis they are read-only and hold none. A setting is a value with decimals; it holds
    // the drive's whole number, as any target holds its device's value.
    for settings in &move_settings {
        let axis = usize::from(settings.axis);
        let of_a_move = [AxisFeature::Positioning, AxisFeature::RelativePositioning];
        let takes_moves = kept[axis].features.iter().any(|feature| of_a_move.contains(feature));
        let parts = [
            (settings.speed, Quantity::Speed),
            (settings.acceleration, Quantity::Acceleration),
        ];
        for (part, quantity) in parts {
            let part = usize::from(part);
            let setting = match &kept[axis].conversion {
                Some((Conversion::Axis(scale), _)) => scale.of_parts().move_setting,
                _ => unreachable!("every axis of a device has its conversion"),
            };
            if !takes_moves {
                kept[part].kind = TargetKind::Measurement;
                targets[part].kind = TargetKind::Measurement;
                let read_only = match setting {
                    Conversion::Counts { scale, .. } => Conversion::Counts { scale, written: false },
                    other => other,
                };
                kept[part].conversion = Some((read_only, Box::default()));
                continue;
            }
            let of_axis = kept[axis].limits.iter().filter(|(of, _)| *of == quantity);
            let of_axis = of_axis.fold(Limits::UNBOUNDED, |held, (_, limits)| held.within(*limits));
            // The drive's number of a setting has 32 bits with a sign, and 0 is none: the lowest
            // a setting takes is one of the drive's units.
            let of_the_drive = [(Quantity::Value, Limits::between(1, i32::MAX))];
            let of_the_drive = setting.shown_limits(&of_the_drive);
            let held = of_the_drive.iter().fold(of_axis, |held, (_, limits)| held.within(*limits));
            let limits = kept[part].limits.iter().fold(held, |held, (_, own)| held.within(*own));
            if limits.is_empty() {
                errors.push(format!("{}: its limits leave no value", targets[part].name));
            }
            let first = match (of_axis.max, limits.max) {
                (Some(_), Some(highest)) => highest,
                _ => 0.0,
            };
            let limits = vec![(Quantity::Value, limits)];
            // Under the axis's scale a setting takes the scale without its direction.
            let device_limits = setting.device_limits(&limits);
            let of_device = match setting.to_device(Value::Decimal(first), None) {
                Ok(Value::Number(device)) => device,
                _ => {
                    errors.push(format!(
                        "{}: its first value is beyond what the drive's numbers hold",
                        targets[part].name
                    ));
                    0
                }
            };
            kept[part].conversion = Some((setting, device_limits.into()));
            kept[part].limits = limits.clone().into();
            targets[part].limits = limits;
            kept[part].reading.value = Value::Number(of_device);
        }
        if takes_moves {
            kept[axis].move_settings = Some((settings.speed, settings.acceleration));
        }
    }
    // Every target has its limits now: what a function block sets later has to be within them.
    for (output, number, problem) in set_later {
        let limits = kept[usize::from(output)].limits.iter();
        let mut of_its_value = limits.filter(|(quantity, _)| *quantity == Quantity::Value);
        if of_its_value.any(|(_, limits)| !limits.contains(number)) {
            errors.push(problem);
        }
    }
    // Every axis has its features now: what a function block uses has to be among them.
    for (axis, feature, by) in used_later {
        let axis = usize::from(axis);
        if !kept[axis].features.contains(&feature) {
            errors.push(format!("{by}: {} does not offer {feature:?}", targets[axis].name));
        }
    }
    // A function block that goes by the order of a travel has no rotary axis.
    for (axis, by) in by_travel_order {
        if device_turns[usize::from(axis)].is_some() {
            let name = &targets[usize::from(axis)].name;
            errors.push(format!("{by}: {name} is rotary, and the block goes by the order of a travel"));
        }
    }
    // What a function block switches on unasked could meet another member that is on.
    for (output, by) in switched_on_later {
        for (_, name) in never_on_together.iter().filter(|(members, _)| members.contains(&output)) {
            let output = &targets[usize::from(output)].name;
            errors.push(format!("{by}: it switches {output} on, which {name} holds off while another is on"));
        }
    }
    // An axis's parts and settings are in the axis's unit: its speed per second, its
    // acceleration per second squared. The position holds the travel as what it can read.
    for (axis, parts) in &axis_parts {
        let axis = usize::from(*axis);
        kept[axis].parts = Some(*parts);
        // Under the axis's scale each amount is converted as any numeric target is.
        if let Some((Conversion::Axis(scale), _)) = &kept[axis].conversion {
            let of = scale.of_parts();
            let converted = [
                (parts.position, of.position),
                (parts.move_end, of.move_end),
                (parts.speed, of.speed),
                (parts.torque, of.torque),
            ];
            for (part, conversion) in converted {
                kept[usize::from(part)].conversion = Some((conversion, Box::default()));
            }
        }
        let unit = targets[axis].unit.clone();
        let per = |per: &str| unit.as_ref().map(|unit| format!("{unit}/{per}"));
        targets[usize::from(parts.position)].unit = unit.clone();
        targets[usize::from(parts.move_end)].unit = unit.clone();
        targets[usize::from(parts.speed)].unit = per("s");
        targets[usize::from(parts.torque)].unit = Some(TORQUE_UNIT.to_owned());
        let travel = kept[axis].limits.iter().filter(|(of, _)| *of == Quantity::Position);
        let travel: Vec<_> = travel.map(|(_, limits)| (Quantity::Value, *limits)).collect();
        targets[usize::from(parts.position)].limits = travel;
        for settings in move_settings.iter().filter(|of| usize::from(of.axis) == axis) {
            targets[usize::from(settings.speed)].unit = per("s");
            targets[usize::from(settings.acceleration)].unit = per("s²");
        }
    }
    if !errors.is_empty() {
        return Err(StartError::Config(errors));
    }
    Ok(Checked {
        name,
        period,
        declared: DeclaredRing { devices, allow_undeclared },
        targets,
        kept,
        functions,
        every_cycle,
        every_command,
        control_lost_after,
    })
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
fn converted(conversion: Option<&AxisScale>, amount: u32) -> Option<u32> {
    let Some(conversion) = conversion else {
        return Some(amount);
    };
    let device = conversion.scale().magnitude().decimal_to_device(amount.into());
    (0.0..=f64::from(u32::MAX)).contains(&device).then_some(device as u32)
}

/// A homing as its machine states it, in the drive's units.
fn in_device_units(conversion: Option<&AxisScale>, homing: Homing) -> Option<Homing> {
    let rate = |rate: Option<u32>| match rate {
        Some(rate) => converted(conversion, rate).map(Some),
        None => Some(None),
    };
    Some(Homing {
        method: homing.method,
        switch_speed: converted(conversion, homing.switch_speed)?,
        zero_speed: rate(homing.zero_speed)?,
        acceleration: rate(homing.acceleration)?,
    })
}

/// A device's view of the bus during startup.
struct BusStartup<'a, B: Bus> {
    bus: &'a mut B,
    position: u16,
    model: &'a str,
    identity: &'a Identity,
    mapped: bool,
    log: &'a mut SetUpLog,
}

impl<B: Bus> Startup for BusStartup<'_, B> {
    fn log(&mut self, level: Level, line: std::fmt::Arguments) {
        self.log.line(level, format_args!("position {} ({}): {line}", self.position, self.model));
    }

    fn identity(&self) -> &Identity {
        self.identity
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        self.bus.sdo_read(self.position, index, sub)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError> {
        self.bus.sdo_write(self.position, index, sub, data)
    }

    fn register_write(&mut self, address: u16, data: &[u8]) -> Result<(), BusError> {
        self.bus.register_write(self.position, address, data)
    }

    fn image_sizes(&self) -> (usize, usize) {
        assert!(self.mapped, "the process image is laid out after Moment::PreOp");
        self.bus.image_sizes(self.position)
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
        let discovered = bus
            .discover(&positions)
            .map_err(|error| format!("discovering the ring: {error}"))?;
        if discovered.len() > bus.max_devices() {
            return Err(format!(
                "the ring has {} devices, the bus carries {}",
                discovered.len(),
                bus.max_devices()
            ));
        }
        let mut mismatches = ring_mismatches(&devices, &discovered);
        let undeclared = undeclared(&devices, &discovered);
        if self.allow_undeclared {
            for device in &undeclared {
                log.line(Level::Warn, format_args!("{device}; it stays in PRE-OP"));
            }
        } else {
            mismatches.extend(undeclared);
        }
        if mismatches.is_empty() {
            bring_up(bus, &mut devices, &discovered, log)?;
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
    let mut call = |bus: &mut B, slots: &mut [DeviceSlot], moment: Moment| {
        for slot in slots.iter_mut() {
            let mut startup = BusStartup {
                bus,
                position: slot.position,
                model: &slot.model,
                identity: &discovered[usize::from(slot.position)],
                mapped: moment != Moment::PreOp,
                log,
            };
            slot.device.startup(moment, &mut startup).map_err(|error| {
                format!("position {} ({}) at {moment:?}: {error}", slot.position, slot.model)
            })?;
        }
        Ok::<(), String>(())
    };
    call(bus, slots, Moment::PreOp)?;
    bus.map_process_data().map_err(|error| format!("laying out the process image: {error}"))?;
    let sizes = slots.iter().map(|slot| bus.image_sizes(slot.position));
    let needed: usize = sizes.map(|(inputs, outputs)| inputs + outputs).sum();
    if needed > bus.pdi_len() {
        return Err(format!(
            "the ring exchanges {needed} bytes of process data, the bus carries {}",
            bus.pdi_len()
        ));
    }
    call(bus, slots, Moment::BeforeSafeOp)?;
    bus.go_safe_op().map_err(|error| format!("going to SAFE-OP: {error}"))?;
    bus.go_op().map_err(|error| format!("going to OP: {error}"))?;
    call(bus, slots, Moment::Op)?;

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
        .map(|(position, found)| {
            format!("position {position}: found {}, but nothing declares it", found.name)
        })
        .collect()
}

/// FNV-1a over the interface: names and kinds. Calibration changes don't lock clients out.
fn fingerprint(targets: &[TargetInfo]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for target in targets {
        for byte in target
            .name
            .bytes()
            .chain([0])
            .chain(target.kind.name().bytes())
            .chain([0])
            .chain(target.unit.as_deref().unwrap_or("").bytes())
            .chain([0])
        {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}
