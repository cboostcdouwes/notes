//! One period of the machine, as a plain struct: `step` runs exchange, decode, commands, cycle
//! functions, encode and publish once. The cycle thread calls it at every period; tests call it
//! directly.

use crate::RealtimeConfig;
use crate::bus::{Bus, BusError, BusMailbox, Identity, MailboxError};
use crate::config::{
    CommandFunction, Config, CycleFunction, EXCHANGE_FAILED, EveryCycle, Refusal,
};
use crate::convert::{AxisMode, Conversion, Linear, Rotary};
use crate::device::{DeviceIo, DeviceSlot, Local, Moment, SdoAccess, Startup, Stated};
use crate::device_mail::{DeviceMailEnd, device_mail};
use crate::io::{Binding, Core, Io, Owner, SequenceIo};
use ethercat_port::{
    AxisCommandKind, BusState, Command, CommandId, CycleEnd, Description, FunctionId, Limits,
    MailboxEnd, Origin, Outcome, Port, Quantity, Reading, Reason, State, TargetId, TargetInfo,
    TargetKind, Value, port,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::task::{Context, Waker};
use std::time::Instant;

#[derive(Debug)]
pub enum StartError {
    /// The configuration doesn't hold together. Lists every problem.
    Config(Vec<String>),
    Bus(String),
    Realtime(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Config(errors) => write!(
                f,
                "{} configuration problem(s): {}",
                errors.len(),
                errors.join("; ")
            ),
            StartError::Bus(error) => write!(f, "bus: {error}"),
            StartError::Realtime(error) => write!(f, "realtime setup: {error}"),
        }
    }
}

impl std::error::Error for StartError {}

/// Stays on the thread that built it: a sequence's future is not required to be `Send`.
pub struct Cycle<B: Bus> {
    bus: B,
    port: CycleEnd,
    /// The readings and the devices, shared with the `Io` of every function.
    core: Rc<RefCell<Core>>,
    /// What every function is called with.
    io: Io,
    /// In the order added. A sequence is one of them: a function that polls its future.
    every_cycle: Vec<(FunctionId, CycleFunction)>,
    every_command: Vec<(FunctionId, CommandFunction)>,
    /// Per target, in description order.
    kinds: Vec<TargetKind>,
    /// Per target, the value the last change event or the description reported.
    reported: Vec<Value>,
    /// Commands handed to a driver whose exchange hasn't been acknowledged yet.
    pending: Vec<Pending>,
    period: u64,
    ring_matches: bool,
    bus_state: BusState,
    max_commands: usize,
}

struct Pending {
    id: CommandId,
    period: u64,
}

/// What [`build`] returns: the cycle, the front end's port, and the mailbox server that
/// answers the port's SDO requests and carries out the devices' SDO transfers.
pub struct Started<B: Bus> {
    pub cycle: Cycle<B>,
    pub port: Port,
    pub mailbox: MailboxServer<B::Mailbox>,
}

/// Serves the SDO requests of the port's mailbox and the SDO transfers the devices ask for,
/// one at a time, off the cycle thread.
pub struct MailboxServer<M> {
    bus: M,
    end: MailboxEnd,
    devices: DeviceMailEnd,
}

enum Served {
    Something,
    Nothing,
    /// Nothing, and nobody is left to ask.
    Ended,
}

impl<M: BusMailbox> MailboxServer<M> {
    /// Blocks until every [`ethercat_port::Mailbox`] is dropped and the cycle is gone.
    pub fn serve(mut self) {
        self.end.wake.serve_here();
        self.devices.wake.serve_here();
        loop {
            match self.pass() {
                Served::Something => {}
                // A request queued since the pass has left the wake-up set, so this returns.
                Served::Nothing => std::thread::park(),
                Served::Ended => return,
            }
        }
    }

    /// Carries out what was asked for so far and returns, for a caller that steps the cycle
    /// itself.
    pub fn serve_pending(&mut self) {
        while let Served::Something = self.pass() {}
    }

    fn pass(&mut self) -> Served {
        let mut served = Served::Nothing;
        while let Some(transfer) = self.devices.transfer() {
            let (position, index, sub) = (transfer.position, transfer.index, transfer.sub);
            let read = match transfer.write {
                true => {
                    let data = &transfer.data[..usize::from(transfer.len)];
                    let written = self.bus.sdo_write(position, index, sub, data);
                    written.map(|()| Vec::new())
                }
                false => self.bus.sdo_read(position, index, sub),
            };
            self.devices.answer(&transfer, read);
            served = Served::Something;
        }
        loop {
            match self.end.requests.try_recv() {
                Ok(request) => {
                    let reply = self
                        .bus
                        .sdo_read(request.device, request.index, request.sub);
                    // The requester may have given up waiting; its reply then has no reader.
                    let _ = request.reply.send(reply);
                    served = Served::Something;
                }
                Err(TryRecvError::Empty) => return served,
                Err(TryRecvError::Disconnected) => {
                    return match served {
                        Served::Nothing if self.devices.abandoned() => Served::Ended,
                        served => served,
                    };
                }
            }
        }
    }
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
        modes,
        capabilities,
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
    // An endless axis's conversion is its scale and the position within one turn.
    let mut device_turns: Vec<Option<NonZeroU32>> = targets.iter().map(|_| None).collect();
    for (target, mode) in modes {
        let AxisMode::Endless { turn, direction } = mode else {
            continue;
        };
        let info = &targets[usize::from(target)];
        let scale = match &conversions[usize::from(target)] {
            None => Some(Linear::new(NonZeroU32::MIN, info.unit.unwrap_or_default())),
            Some(Conversion::Axis(conversion)) => conversion.proportional(),
            Some(Conversion::Digital(_)) => None,
        };
        let rotary = scale.map(|scale| Rotary::new(scale, turn, direction));
        let Some((rotary, device_turn)) = rotary.and_then(|rotary| Some((rotary, rotary.device_turn()?)))
        else {
            errors.push(format!(
                "{}: an endless axis needs a proportional conversion under which one turn is a \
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
            let capabilities = capabilities
                .iter()
                .find(|(of, _)| of == target)
                .map(|(_, capabilities)| *capabilities)
                .unwrap_or_default();
            let keeps_reference = capabilities.keeps_reference;
            let facts = Stated {
                limits: &device,
                turn,
                keeps_reference,
            };
            match slot.device.stated(local as Local, &facts) {
                Ok(taken) => {
                    if let Some(turn) = turn.filter(|_| taken.wraps) {
                        turns[usize::from(*target)] = i32::try_from(turn.get()).ok();
                    }
                    if keeps_reference && !taken.keeps_reference {
                        errors.push(format!(
                            "{}: its driver does not keep a reference while the power stage is off",
                            info.name
                        ));
                    }
                    let (has, missing) = axis_commands(taken.commands, capabilities.commands);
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
    let mailbox = MailboxServer {
        bus: bus.mailbox(),
        end: mailbox_end,
        devices: device_mail_end,
    };

    let core = Rc::new(RefCell::new(core));
    let every_cycle = every_cycle
        .into_iter()
        .map(|(id, function)| {
            let function: CycleFunction = match function {
                EveryCycle::Function(function) => function,
                EveryCycle::Sequence(start) => {
                    let mut future = Some(start(SequenceIo(Io { core: core.clone() })));
                    Box::new(move |_| {
                        let mut context = Context::from_waker(Waker::noop());
                        if let Some(running) = &mut future
                            && running.as_mut().poll(&mut context).is_ready()
                        {
                            future = None;
                        }
                    })
                }
            };
            (id, function)
        })
        .collect();

    let cycle = Cycle {
        bus,
        port: cycle_end,
        io: Io { core: core.clone() },
        core,
        every_cycle,
        every_command,
        kinds,
        reported,
        pending: Vec::with_capacity(capacities.events),
        period: 0,
        ring_matches,
        bus_state: BusState::default(),
        max_commands: realtime.max_commands_per_period,
    };
    Ok(Started {
        cycle,
        port,
        mailbox,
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

impl<B: Bus> Cycle<B> {
    /// Runs one period. `missed` counts the deadlines that passed before this one.
    pub fn step(&mut self, missed: u64) {
        self.period += 1;
        let period = self.period;
        let at = Instant::now();
        self.bus_state.overruns += missed;
        self.core.borrow_mut().period = period;

        if self.ring_matches {
            self.exchange(period);
            self.answer_devices(period);
        }
        self.apply_commands(period);
        self.run_cycle_functions();
        if self.ring_matches {
            self.encode();
        }
        self.publish(period, at);
    }

    /// Steps 1 and 2: exchange, and decode the inputs. A failed exchange leaves every reading's
    /// `fresh_at` where it was.
    fn exchange(&mut self, period: u64) {
        let core = &mut *self.core.borrow_mut();
        let failed = self.bus.exchange().is_err();
        core.readings[EXCHANGE_FAILED].value = Value::Digital(failed);
        self.bus_state.exchanging = !failed;
        if failed {
            self.bus_state.failed_exchanges += 1;
            return;
        }

        for (index, slot) in core.devices.iter_mut().enumerate() {
            self.bus.read_inputs(slot.position, &mut slot.inputs);
            let mut io = DeviceIo {
                period,
                decoding: true,
                targets: &slot.targets,
                readings: &mut core.readings,
                sdo: SdoAccess {
                    mail: &mut core.mail,
                    pending: &mut slot.sdo_pending,
                    slot: index as u16,
                    position: slot.position,
                },
            };
            slot.device.decode(&slot.inputs, &mut io);
        }
        core.drop_abandoned_ends();
        // Commands applied in an earlier period went out in this exchange.
        let port = &mut self.port;
        self.pending.retain(|pending| {
            let carried = pending.period < period;
            if carried {
                port.outcome(pending.id, Outcome::Applied, period);
            }
            !carried
        });
    }

    /// Every answer the mailbox thread has for a device's SDO transfer, to that device.
    fn answer_devices(&mut self, period: u64) {
        let core = &mut *self.core.borrow_mut();
        while let Some(answer) = core.mail.answer() {
            let slot = &mut core.devices[usize::from(answer.slot)];
            slot.sdo_pending = false;
            let mut io = DeviceIo {
                period,
                decoding: true,
                targets: &slot.targets,
                readings: &mut core.readings,
                sdo: SdoAccess {
                    mail: &mut core.mail,
                    pending: &mut slot.sdo_pending,
                    slot: answer.slot,
                    position: slot.position,
                },
            };
            let bytes = answer.result.map(|len| &answer.data[..usize::from(len)]);
            slot.device.sdo_done(answer.index, answer.sub, bytes, &mut io);
        }
    }

    /// Step 3: at most `max_commands` commands, each put to the `on_command` functions before
    /// it reaches its target.
    fn apply_commands(&mut self, period: u64) {
        for _ in 0..self.max_commands {
            let Some(command) = self.port.pop_command() else {
                break;
            };
            match self.apply(&command) {
                Ok(Carried::Now) => self.port.outcome(command.id, Outcome::Applied, period),
                Ok(Carried::NextExchange) => self.pending.push(Pending {
                    id: command.id,
                    period,
                }),
                Err(reason) => self
                    .port
                    .outcome(command.id, Outcome::Rejected(reason), period),
            }
        }
    }

    /// A command passes the checks that hold for every target, then every `on_command` function
    /// in the order added, and then goes to its target.
    fn apply(&mut self, command: &Command) -> Result<Carried, Reason> {
        if !self.ring_matches {
            return Err(Reason::RingMismatch);
        }
        let target = usize::from(command.target);
        let kind = *self.kinds.get(target).ok_or(Reason::UnknownTarget)?;
        if !kind.writable() {
            return Err(Reason::ReadOnly);
        }
        if !kind.takes(&command.value) {
            return Err(Reason::WrongValueKind);
        }
        let owner = {
            let core = self.core.borrow();
            let Binding { owner, local } = core.bindings[target];
            if let Owner::Device(device) = owner
                && !self.bus_state.exchanging
            {
                let value = core.to_device(command.target, command.value)?;
                if !core.devices[device]
                    .device
                    .accepts_without_exchange(local, &value)
                {
                    return Err(Reason::NotExchanging);
                }
            }
            owner
        };
        for (function, on_command) in &mut self.every_command {
            on_command(&self.io, command).map_err(|Refusal(why)| Reason::Refused {
                function: *function,
                why,
            })?;
        }
        self.core.borrow_mut().write(command.target, command.value)?;
        Ok(match owner {
            Owner::Device(_) => Carried::NextExchange,
            Owner::Reading => Carried::Now,
        })
    }

    /// Step 4: every cycle function, in the order added, also when the exchange failed. What a
    /// function sets stands over a command applied in this period; the command's outcome is
    /// not changed by it.
    fn run_cycle_functions(&mut self) {
        let started = Instant::now();
        for (_, on_cycle) in &mut self.every_cycle {
            on_cycle(&self.io);
        }
        self.bus_state.functions_max = self.bus_state.functions_max.max(started.elapsed());
    }

    /// Step 5: the outputs for the next exchange.
    fn encode(&mut self) {
        for slot in &mut self.core.borrow_mut().devices {
            if !slot.outputs.is_empty() {
                slot.device.encode(&mut slot.outputs);
                self.bus.write_outputs(slot.position, &slot.outputs);
            }
        }
    }

    /// Step 6: the state, and a change event for every target whose kind reports changes and
    /// whose value changed as [`Value::changed`] defines it. Both carry a converted target's
    /// value converted.
    fn publish(&mut self, period: u64, at: Instant) {
        let core = &mut *self.core.borrow_mut();
        for target in 0..core.readings.len() {
            if core.always_known[target] {
                core.readings[target].fresh_at = Some(period);
            }
            let shown = core.shown(target as TargetId);
            if self.kinds[target].reports_changes() && shown.changed(&self.reported[target]) {
                self.port.changed(target as TargetId, shown, period);
            }
            self.reported[target] = shown;
        }
        let state = self.port.state_mut();
        state.period = period;
        state.at = at;
        state.bus = self.bus_state;
        let shown = core.readings.iter().zip(&self.reported);
        for (slot, (reading, shown)) in state.readings.iter_mut().zip(shown) {
            *slot = Reading {
                value: *shown,
                fresh_at: reading.fresh_at,
            };
        }
        self.port.publish();
    }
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

enum Carried {
    /// Took effect in this step: a virtual signal.
    Now,
    NextExchange,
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
