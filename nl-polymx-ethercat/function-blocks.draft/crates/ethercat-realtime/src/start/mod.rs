//! The start: from a machine's configuration to a cycle that can be stepped. Everything in this
//! module and below it runs once, before the first period, and may allocate and block.

pub(crate) mod bind;
pub(crate) mod config;

use crate::RealtimeConfig;
use crate::bus::{Bus, BusError, Identity, MailboxError};
use crate::cycle::Cycle;
use crate::cycle::convert::{AxisConversion, AxisMode, Conversion, Linear, Rotary};
use crate::cycle::io::Core;
use crate::device::{DeviceSlot, Homing, Local, Moment, Startup, TargetSetup};
use crate::runtime::device_mail::device_mail;
use crate::runtime::mailbox::MailboxServer;
use config::Config;
use ethercat_port::{
    AxisCommandKind, BusState, Description, Limits, Origin, Port, Quantity, Reading, State,
    TargetId, TargetInfo, TargetKind, Value, port,
};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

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
/// answers the port's SDO requests and carries out the devices' SDO transfers.
pub struct Started<B: Bus> {
    pub cycle: Cycle<B>,
    pub port: Port,
    pub mailbox: MailboxServer<B::Mailbox>,
}

/// The commands an axis has besides a stop, and those of `used` it lacks: `used` where the
/// machine states what it uses the axis with, else all its driver takes. A move by a distance
/// is made from the driver's move to a position.
fn axis_commands(
    taken: &[AxisCommandKind],
    used: &[AxisCommandKind],
) -> (Box<[AxisCommandKind]>, Vec<AxisCommandKind>) {
    let moves_by = taken
        .contains(&AxisCommandKind::MoveTo)
        .then_some(AxisCommandKind::MoveBy);
    let all: Vec<AxisCommandKind> = taken.iter().copied().chain(moves_by).collect();
    if used.is_empty() {
        return (all.into(), Vec::new());
    }
    let has = |kind: &&AxisCommandKind| **kind == AxisCommandKind::Stop || all.contains(kind);
    let missing = used.iter().filter(|kind| !has(kind)).copied().collect();
    (used.into(), missing)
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
        allow_undeclared,
        mut errors,
        ..
    } = config;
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

    // Per target of a device: the limits the description shows, and the limits in the device's
    // values, which the device is told and a converted value is checked against.
    let mut conversions: Vec<Option<Conversion>> = targets.iter().map(|_| None).collect();
    for converted in attached {
        conversions[usize::from(converted.target)] = Some(converted.conversion);
    }
    // A rotary axis's conversion is its scale and the position within one turn.
    // Per target, the homing and the position window its machine states, in the drive's units.
    let mut homings: Vec<Option<Homing>> = targets.iter().map(|_| None).collect();
    let mut windows: Vec<Option<u32>> = targets.iter().map(|_| None).collect();
    for (target, setup) in &axes {
        let index = usize::from(*target);
        let conversion = match &conversions[index] {
            Some(Conversion::Axis(conversion)) => Some(conversion.as_ref()),
            _ => None,
        };
        let homing = setup.homing.map(|homing| in_device_units(conversion, homing));
        let window = setup.position_window;
        let window = window.map(|window| converted(conversion, Quantity::Position, window));
        if matches!(homing, Some(None)) || matches!(window, Some(None)) {
            errors.push(format!(
                "{}: its homing or its position window is beyond what the drive's numbers hold",
                targets[index].name
            ));
        }
        homings[index] = homing.flatten();
        windows[index] = window.flatten();
    }
    let mut device_turns: Vec<Option<NonZeroU32>> = targets.iter().map(|_| None).collect();
    for (target, setup) in &axes {
        let target = *target;
        let AxisMode::Rotary { turn } = setup.mode else {
            continue;
        };
        let info = &targets[usize::from(target)];
        let scale = match &conversions[usize::from(target)] {
            None => Some(Linear::new(NonZeroU32::MIN, info.unit.unwrap_or_default())),
            Some(Conversion::Axis(conversion)) => conversion.proportional(),
            Some(Conversion::Digital(_)) => None,
        };
        let rotary = scale.map(|scale| Rotary::new(scale, turn));
        let Some((rotary, device_turn)) = rotary.and_then(|rotary| Some((rotary, rotary.device_turn()?)))
        else {
            errors.push(format!(
                "{}: a rotary axis needs a proportional conversion under which one turn is a \
                 whole number of the drive's units",
                info.name
            ));
            continue;
        };
        conversions[usize::from(target)] = Some(Conversion::Axis(Box::new(rotary)));
        device_turns[usize::from(target)] = Some(device_turn);
    }
    // Per target, one turn in the device's values where the drive itself starts over after it.
    let mut turns: Vec<Option<i32>> = targets.iter().map(|_| None).collect();
    let mut device_limits: Vec<Box<[(Quantity, Limits)]>> =
        targets.iter().map(|_| Box::default()).collect();
    let mut commands: Vec<Box<[AxisCommandKind]>> =
        targets.iter().map(|_| Box::default()).collect();
    for slot in &mut devices {
        for (local, target) in slot.targets.iter().enumerate() {
            let info = &mut targets[usize::from(*target)];
            let stated: Vec<(Quantity, Limits)> = stated
                .iter()
                .filter(|(of, ..)| of == target)
                .map(|(_, quantity, limits)| (*quantity, *limits))
                .collect();
            let declared = std::mem::take(&mut info.limits);
            let (shown, device) = match &conversions[usize::from(*target)] {
                Some(Conversion::Axis(conversion)) => (
                    narrowed(&conversion.limits(&declared), &stated),
                    narrowed(&declared, &conversion.device_limits(&stated)),
                ),
                _ => {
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
            let setup = axes
                .iter()
                .find(|(of, _)| of == target)
                .map(|(_, setup)| *setup)
                .unwrap_or_default();
            let keeps_reference = setup.keeps_reference;
            let setup_in_device_values = TargetSetup {
                limits: &device,
                turn,
                keeps_reference,
                homing: homings[usize::from(*target)],
                position_window: windows[usize::from(*target)],
            };
            match slot.device.configure(local as Local, &setup_in_device_values) {
                Ok(capabilities) => {
                    match turn {
                        Some(turn) if capabilities.wraps => {
                            turns[usize::from(*target)] = i32::try_from(turn.get()).ok();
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
                    let (has, missing) = axis_commands(capabilities.commands, setup.commands);
                    errors.extend(missing.iter().map(|kind| {
                        format!("{}: its driver does not take {kind:?}", info.name)
                    }));
                    commands[usize::from(*target)] = has;
                }
                Err(problem) => errors.push(format!("{}: {problem}", info.name)),
            }
            info.limits = shown;
            device_limits[usize::from(*target)] = device.into();
        }
    }
    if !errors.is_empty() {
        return Err(StartError::Config(errors));
    }

    let declared: Vec<u16> = devices.iter().map(|device| device.position).collect();
    let discovered = bus
        .discover(&declared)
        .map_err(|error| StartError::Bus(format!("discovering the ring: {error}")))?;
    if discovered.len() > bus.max_devices() {
        return Err(StartError::Bus(format!(
            "the ring has {} devices, the bus carries {}",
            discovered.len(),
            bus.max_devices()
        )));
    }
    let mut ring_mismatches = ring_mismatches(&devices, &discovered);
    let undeclared = undeclared(&devices, &discovered);
    if allow_undeclared {
        for device in &undeclared {
            log::warn!("{device}; it stays in PRE-OP");
        }
    } else {
        ring_mismatches.extend(undeclared);
    }
    let ring_matches = ring_mismatches.is_empty();
    if ring_matches {
        bring_up(&mut bus, &mut devices, &discovered)?;
    }

    let kinds: Vec<TargetKind> = targets.iter().map(|target| target.kind).collect();
    let limits = targets.iter().map(|target| target.limits.clone().into());
    let limits = limits.collect();
    let conversions = conversions
        .into_iter()
        .zip(device_limits)
        .map(|(conversion, limits)| conversion.map(|conversion| (conversion, limits)))
        .collect();
    let always_known: Vec<bool> = targets
        .iter()
        .map(|target| target.origin == Origin::Virtual)
        .collect();
    let readings: Vec<Reading> = initial
        .iter()
        .zip(&always_known)
        .map(|(value, known)| Reading {
            value: *value,
            fresh_at: known.then_some(0),
        })
        .collect();
    let description = Description {
        machine: name,
        boot_id: std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish(),
        fingerprint: fingerprint(&targets),
        period,
        targets,
        functions,
        ring_mismatches,
    };
    let (mail, device_mail_end) = device_mail(devices.len());
    let core = Core {
        period: 0,
        readings,
        bindings,
        always_known,
        limits,
        conversions,
        ends: vec![None; kinds.len()],
        turns,
        commands,
        devices,
        mail,
    };
    let shown: Vec<Reading> = (0..core.readings.len())
        .map(|target| Reading {
            value: core.shown(target as TargetId),
            fresh_at: core.readings[target].fresh_at,
        })
        .collect();
    let reported: Vec<Value> = shown.iter().map(|reading| reading.value).collect();
    let first = State {
        period: 0,
        at: Instant::now(),
        bus: BusState::default(),
        readings: shown.into(),
    };
    let reporting = kinds.iter().filter(|kind| kind.reports_changes()).count();
    let capacities = realtime.capacities(reporting);
    let (port, cycle_end, mailbox_end) = port(Arc::new(description), first, capacities);
    let mailbox = MailboxServer::new(bus.mailbox(), mailbox_end, device_mail_end);
    let cycle = Cycle::new(
        bus,
        cycle_end,
        core,
        every_cycle,
        every_command,
        kinds,
        reported,
        ring_matches,
        capacities.events,
    );
    Ok(Started {
        cycle,
        port,
        mailbox,
    })
}

/// An amount of one of an axis's quantities in the drive's units: converted as the upper limit of
/// that quantity is. `None` where the drive's number cannot hold it.
fn converted(
    conversion: Option<&dyn AxisConversion>,
    quantity: Quantity,
    amount: u32,
) -> Option<u32> {
    let Some(conversion) = conversion else {
        return Some(amount);
    };
    let stated = Limits {
        min: None,
        max: Some(amount.into()),
    };
    let device = conversion.device_limits(&[(quantity, stated)]);
    let (_, limits) = device.iter().find(|(of, _)| *of == quantity)?;
    u32::try_from(limits.max?).ok()
}

/// A homing as its machine states it, in the drive's units.
fn in_device_units(conversion: Option<&dyn AxisConversion>, homing: Homing) -> Option<Homing> {
    let rate = |quantity, rate: Option<u32>| match rate {
        Some(rate) => converted(conversion, quantity, rate).map(Some),
        None => Some(None),
    };
    Some(Homing {
        method: homing.method,
        switch_speed: converted(conversion, Quantity::Speed, homing.switch_speed)?,
        zero_speed: rate(Quantity::Speed, homing.zero_speed)?,
        acceleration: rate(Quantity::Acceleration, homing.acceleration)?,
    })
}

/// A device's view of the bus during startup.
struct BusStartup<'a, B: Bus> {
    bus: &'a mut B,
    position: u16,
    identity: &'a Identity,
    mapped: bool,
}

impl<B: Bus> Startup for BusStartup<'_, B> {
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

/// Takes a matching ring to OP, calling every device at each [`Moment`]. Afterwards each
/// device's images are the bytes the ring granted it.
fn bring_up<B: Bus>(
    bus: &mut B,
    slots: &mut [DeviceSlot],
    discovered: &[Identity],
) -> Result<(), StartError> {
    let call = |bus: &mut B, slots: &mut [DeviceSlot], moment: Moment| {
        for slot in slots.iter_mut() {
            let mut startup = BusStartup {
                bus,
                position: slot.position,
                identity: &discovered[usize::from(slot.position)],
                mapped: moment != Moment::PreOp,
            };
            slot.device.startup(moment, &mut startup).map_err(|error| {
                StartError::Bus(format!(
                    "position {} ({}) at {moment:?}: {error}",
                    slot.position, slot.model
                ))
            })?;
        }
        Ok(())
    };
    call(bus, slots, Moment::PreOp)?;
    bus.map_process_data()
        .map_err(|error| StartError::Bus(format!("laying out the process image: {error}")))?;
    let sizes = slots.iter().map(|slot| bus.image_sizes(slot.position));
    let needed: usize = sizes.map(|(inputs, outputs)| inputs + outputs).sum();
    if needed > bus.pdi_len() {
        return Err(StartError::Bus(format!(
            "the ring exchanges {needed} bytes of process data, the bus carries {}",
            bus.pdi_len()
        )));
    }
    call(bus, slots, Moment::BeforeSafeOp)?;
    bus.go_safe_op()
        .map_err(|error| StartError::Bus(format!("going to SAFE-OP: {error}")))?;
    bus.go_op()
        .map_err(|error| StartError::Bus(format!("going to OP: {error}")))?;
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
            .chain(target.unit.unwrap_or("").bytes())
            .chain([0])
        {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}
