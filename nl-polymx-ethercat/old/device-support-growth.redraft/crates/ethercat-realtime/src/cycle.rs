//! One period of the machine, as a plain struct: `step` runs exchange, decode, commands, rules,
//! encode and publish once. The cycle thread calls it at every period; tests call it directly.

use crate::RealtimeConfig;
use crate::bind::{Binder, Parts};
use crate::bus::{Bus, BusError, BusMailbox, Identity, MailboxError};
use crate::device::{Device, Io, Local, Moment, Startup};
use crate::machine::{DeviceEntry, Machine, Signal};
use crate::rules::{Actions, Rule, View};
use ethercat_port::{
    BusState, Command, CommandId, CycleEnd, Description, MailboxEnd, Outcome, Port, Reading,
    Reason, RuleId, RuleInfo, State, TargetId, TargetInfo, TargetKind, Value, port,
};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug)]
pub enum StartError {
    /// The devices or the rules don't bind against the machine file. Lists every problem.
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

pub struct Cycle<B: Bus> {
    bus: B,
    port: CycleEnd,
    devices: Vec<DeviceSlot>,
    rules: Vec<RuleSlot>,
    /// Per target, in description order.
    bindings: Vec<Binding>,
    kinds: Vec<TargetKind>,
    readings: Vec<Reading>,
    /// Per target, the value the last change event or the description reported.
    reported: Vec<Value>,
    /// Per target, the force set in the latest period's rules step.
    forces: Vec<Option<(Value, RuleId)>>,
    /// Per target, a condition level a rule stated in the latest period's rules step.
    stated: Vec<Option<bool>>,
    /// Commands handed to a driver whose exchange hasn't been acknowledged yet.
    pending: Vec<Pending>,
    period: u64,
    ring_matches: bool,
    bus_state: BusState,
    max_commands: usize,
}

struct DeviceSlot {
    position: u16,
    device: Box<dyn Device>,
    /// The device's targets, by its own numbering.
    targets: Box<[TargetId]>,
    inputs: Box<[u8]>,
    outputs: Box<[u8]>,
}

struct RuleSlot {
    rule: Box<dyn Rule>,
    /// The rule's own targets, by its numbering.
    targets: Box<[TargetId]>,
}

/// Who declared a target and takes the commands for it.
#[derive(Clone, Copy)]
enum Owner {
    Device(usize),
    Rule(usize),
    /// The cycle's own conditions.
    Cycle,
}

#[derive(Clone, Copy)]
struct Binding {
    owner: Owner,
    local: Local,
}

struct Pending {
    id: CommandId,
    target: TargetId,
    period: u64,
}

/// The cycle's own condition: the last exchange failed.
const EXCHANGE_FAILED: usize = 0;

/// What [`build`] returns: the cycle, the front end's port, and the mailbox server that
/// answers the port's SDO requests.
pub struct Started<B: Bus> {
    pub cycle: Cycle<B>,
    pub port: Port,
    pub mailbox: MailboxServer<B::Mailbox>,
}

/// Serves SDO requests from the port's mailbox, one at a time, off the cycle thread.
pub struct MailboxServer<M> {
    bus: M,
    end: MailboxEnd,
}

impl<M: BusMailbox> MailboxServer<M> {
    /// Blocks until every [`ethercat_port::Mailbox`] is dropped.
    pub fn serve(mut self) {
        for request in self.end.requests.iter() {
            let reply = self
                .bus
                .sdo_read(request.device, request.index, request.sub);
            // The requester may have given up waiting; its reply then has no reader.
            let _ = request.reply.send(reply);
        }
    }
}

/// Builds the cycle without starting a thread: binds the devices and the rules, checks the ring
/// against the machine file and, when it matches, takes the ring to OP through every device's
/// startup. On a mismatch the cycle still starts, in PRE-OP, rejecting every command.
pub fn build<B: Bus>(
    machine: Machine,
    mut bus: B,
    parts: &Parts,
    config: &RealtimeConfig,
) -> Result<Started<B>, StartError> {
    let mut targets = vec![TargetInfo {
        name: "bus.exchange_failed".to_owned(),
        kind: TargetKind::Condition,
        device: None,
        group: None,
        range: None,
        unit: None,
    }];
    let mut initial = vec![Value::Digital(false)];
    let mut bindings = vec![Binding {
        owner: Owner::Cycle,
        local: 0,
    }];
    let mut errors = Vec::new();

    let mut slots = Vec::new();
    for entry in &machine.devices {
        let at = format!("position {} ({})", entry.position, entry.model);
        let Some(factory) = parts.factory(&entry.model) else {
            errors.push(format!(
                "{at}: unknown model (known: {})",
                parts.models().join(", ")
            ));
            continue;
        };
        let signals: Vec<&Signal> = machine
            .signals
            .iter()
            .filter(|signal| signal.device == entry.position)
            .collect();
        let label = format!("{}@{}", entry.model, entry.position);
        let mut binder = Binder {
            label: &label,
            position: Some(entry.position),
            config: &entry.config,
            taken: vec![false; signals.len()],
            signals,
            targets: &mut targets,
            initial: &mut initial,
            own: Vec::new(),
            binds: Vec::new(),
        };
        match factory.bind(&entry.model, &mut binder) {
            Ok(device) => {
                let untaken = binder.signals.iter().zip(&binder.taken);
                errors.extend(untaken.filter(|(_, taken)| !**taken).map(|(signal, _)| {
                    format!("{at}: the device has no use for the signal {}", signal.name)
                }));
                let own = binder.own;
                bindings.extend((0..own.len()).map(|local| Binding {
                    owner: Owner::Device(slots.len()),
                    local: local as Local,
                }));
                slots.push(DeviceSlot {
                    position: entry.position,
                    device,
                    targets: own.into(),
                    inputs: Box::new([]),
                    outputs: Box::new([]),
                });
            }
            Err(error) => {
                // What a failed bind declared is dropped, so later errors name real targets.
                targets.truncate(bindings.len());
                initial.truncate(bindings.len());
                errors.push(format!("{at}: {error}"));
            }
        }
    }
    if !errors.is_empty() {
        return Err(StartError::Config(errors));
    }

    let mut rules = Vec::new();
    let mut rule_infos = Vec::new();
    for entry in &machine.rules {
        let Some(bind) = parts.rule_kind(&entry.kind) else {
            let known: Vec<_> = parts.rule_kinds().collect();
            errors.push(format!(
                "rule {}: unknown kind {} (known: {})",
                entry.name,
                entry.kind,
                known.join(", ")
            ));
            continue;
        };
        let mut binder = Binder {
            label: &entry.name,
            position: None,
            config: &entry.config,
            signals: Vec::new(),
            taken: Vec::new(),
            targets: &mut targets,
            initial: &mut initial,
            own: Vec::new(),
            binds: Vec::new(),
        };
        match bind(&mut binder) {
            Ok(rule) => {
                let (own, binds) = (binder.own, binder.binds);
                bindings.extend((0..own.len()).map(|local| Binding {
                    owner: Owner::Rule(rules.len()),
                    local: local as Local,
                }));
                rule_infos.push(RuleInfo {
                    name: entry.name.clone(),
                    kind: entry.kind.clone(),
                    binds,
                });
                rules.push(RuleSlot {
                    rule,
                    targets: own.into(),
                });
            }
            Err(error) => {
                targets.truncate(bindings.len());
                initial.truncate(bindings.len());
                errors.push(format!("rule {}: {error}", entry.name));
            }
        }
    }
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
    if !errors.is_empty() {
        return Err(StartError::Config(errors));
    }

    let discovered = bus
        .discover()
        .map_err(|error| StartError::Bus(format!("discovering the ring: {error}")))?;
    let ring_mismatches = ring_mismatches(&machine.devices, parts, &discovered);
    let ring_matches = ring_mismatches.is_empty();
    if ring_matches {
        bring_up(&mut bus, &machine.devices, &mut slots, &discovered)?;
    }

    let kinds: Vec<TargetKind> = targets.iter().map(|target| target.kind).collect();
    let readings: Vec<Reading> = initial
        .iter()
        .zip(&kinds)
        .map(|(value, kind)| Reading {
            value: *value,
            fresh_at: kind.own_state().then_some(0),
            forced_by: None,
        })
        .collect();
    let description = Description {
        machine: machine.name.clone(),
        boot_id: std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish(),
        fingerprint: fingerprint(&targets),
        period: machine.period,
        targets,
        rules: rule_infos,
        ring_mismatches,
    };
    let first = State {
        period: 0,
        at: Instant::now(),
        bus: BusState::default(),
        readings: readings.clone().into(),
    };
    let (port, cycle_end, mailbox_end) = port(Arc::new(description), first, config.capacities);
    let mailbox = MailboxServer {
        bus: bus.mailbox(),
        end: mailbox_end,
    };

    let cycle = Cycle {
        bus,
        port: cycle_end,
        devices: slots,
        rules,
        forces: vec![None; bindings.len()],
        stated: vec![None; bindings.len()],
        bindings,
        kinds,
        readings,
        reported: initial,
        pending: Vec::with_capacity(config.capacities.events),
        period: 0,
        ring_matches,
        bus_state: BusState::default(),
        max_commands: config.max_commands_per_period,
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
    entries: &[DeviceEntry],
    slots: &mut [DeviceSlot],
    discovered: &[Identity],
) -> Result<(), StartError> {
    let call = |bus: &mut B, slots: &mut [DeviceSlot], moment: Moment| {
        for (slot, entry) in slots.iter_mut().zip(entries) {
            let mut startup = BusStartup {
                bus,
                position: slot.position,
                identity: &discovered[usize::from(slot.position)],
                mapped: moment != Moment::PreOp,
            };
            slot.device.startup(moment, &mut startup).map_err(|error| {
                StartError::Bus(format!(
                    "position {} ({}) at {moment:?}: {error}",
                    entry.position, entry.model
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

        if self.ring_matches {
            self.exchange(period);
        }
        self.apply_commands(period);
        self.run_rules(period);
        if self.ring_matches {
            self.encode();
        }
        self.publish(period, at);
    }

    /// Steps 1 and 2: exchange, and decode the inputs. A failed exchange leaves every reading's
    /// `fresh_at` where it was.
    fn exchange(&mut self, period: u64) {
        let failed = self.bus.exchange().is_err();
        self.readings[EXCHANGE_FAILED].value = Value::Digital(failed);
        self.bus_state.exchanging = !failed;
        if failed {
            self.bus_state.failed_exchanges += 1;
            return;
        }

        for slot in &mut self.devices {
            self.bus.read_inputs(slot.position, &mut slot.inputs);
            let mut io = Io {
                period,
                decoding: true,
                targets: &slot.targets,
                readings: &mut self.readings,
            };
            slot.device.decode(&slot.inputs, &mut io);
        }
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

    /// Step 3: at most `max_commands` commands, each put to the rules before it reaches a driver.
    fn apply_commands(&mut self, period: u64) {
        for _ in 0..self.max_commands {
            let Some(command) = self.port.pop_command() else {
                break;
            };
            match self.apply(&command, period) {
                Ok(Carried::Now) => self.port.outcome(command.id, Outcome::Applied, period),
                Ok(Carried::NextExchange) => self.pending.push(Pending {
                    id: command.id,
                    target: command.target,
                    period,
                }),
                Err(reason) => self
                    .port
                    .outcome(command.id, Outcome::Rejected(reason), period),
            }
        }
    }

    /// A command goes to whoever declared its target, a device or a rule, after the checks
    /// that hold for both.
    fn apply(&mut self, command: &Command, period: u64) -> Result<Carried, Reason> {
        if !self.ring_matches {
            return Err(Reason::RingMismatch);
        }
        let target = usize::from(command.target);
        let Binding { owner, local } = *self.bindings.get(target).ok_or(Reason::UnknownTarget)?;
        if !self.kinds[target].writable() {
            return Err(Reason::ReadOnly);
        }
        if !self.kinds[target].takes(&command.value) {
            return Err(Reason::WrongValueKind);
        }
        if let Owner::Device(device) = owner
            && !self.bus_state.exchanging
            && !self.devices[device]
                .device
                .accepts_without_exchange(local, &command.value)
        {
            return Err(Reason::NotExchanging);
        }
        if let Some((_, rule)) = self.forces[target] {
            return Err(Reason::Rule {
                rule,
                why: "forced by this rule",
            });
        }
        let view = View {
            period,
            readings: &self.readings,
        };
        for (rule, slot) in self.rules.iter_mut().enumerate() {
            slot.rule
                .admit(&view, command)
                .map_err(|why| Reason::Rule {
                    rule: rule as RuleId,
                    why,
                })?;
        }
        match owner {
            Owner::Device(device) => {
                let slot = &mut self.devices[device];
                let mut io = Io {
                    period,
                    decoding: false,
                    targets: &slot.targets,
                    readings: &mut self.readings,
                };
                slot.device.apply(local, command.value, &mut io)?;
                Ok(Carried::NextExchange)
            }
            Owner::Rule(rule) => {
                let slot = &mut self.rules[rule];
                let mut io = Io {
                    period,
                    decoding: false,
                    targets: &slot.targets,
                    readings: &mut self.readings,
                };
                slot.rule
                    .apply(local, command.value, &mut io)
                    .map_err(|why| Reason::Rule {
                        rule: rule as RuleId,
                        why,
                    })?;
                Ok(Carried::Now)
            }
            Owner::Cycle => Err(Reason::ReadOnly),
        }
    }

    /// Step 4: every rule, also when the exchange failed. Forces write through to the drivers,
    /// and a command applied this period to a forced output is reported as overridden.
    fn run_rules(&mut self, period: u64) {
        self.forces.fill(None);
        self.stated.fill(None);
        let started = Instant::now();
        for (rule, slot) in self.rules.iter_mut().enumerate() {
            let view = View {
                period,
                readings: &self.readings,
            };
            let mut actions = Actions {
                rule: rule as RuleId,
                forces: &mut self.forces,
                targets: &slot.targets,
                stated: &mut self.stated,
            };
            slot.rule.evaluate(&view, &mut actions);
        }
        self.bus_state.rules_max = self.bus_state.rules_max.max(started.elapsed());

        for (target, level) in self.stated.iter().enumerate() {
            if let Some(level) = level {
                self.readings[target].value = Value::Digital(*level);
            }
        }
        for (target, force) in self.forces.iter().enumerate() {
            self.readings[target].forced_by = force.map(|(_, rule)| rule);
            if let (Some((value, _)), Owner::Device(device)) = (*force, self.bindings[target].owner)
            {
                let slot = &mut self.devices[device];
                let mut io = Io {
                    period,
                    decoding: false,
                    targets: &slot.targets,
                    readings: &mut self.readings,
                };
                // A rule's typed handle fixes the value's variant, and a device takes a force
                // in every state: it has no way to refuse the rule.
                let _ = slot
                    .device
                    .apply(self.bindings[target].local, value, &mut io);
            }
        }
        let (port, forces) = (&mut self.port, &self.forces);
        self.pending.retain(|pending| {
            let overridden =
                pending.period == period && forces[usize::from(pending.target)].is_some();
            if let (true, Some((_, rule))) = (overridden, forces[usize::from(pending.target)]) {
                port.outcome(
                    pending.id,
                    Outcome::Rejected(Reason::Rule {
                        rule,
                        why: "overridden by this rule",
                    }),
                    period,
                );
            }
            !overridden
        });
    }

    /// Step 5: the outputs for the next exchange.
    fn encode(&mut self) {
        for slot in &mut self.devices {
            if !slot.outputs.is_empty() {
                slot.device.encode(&mut slot.outputs);
                self.bus.write_outputs(slot.position, &slot.outputs);
            }
        }
    }

    /// Step 6: the state, and a change event for every target whose value changed as
    /// [`Value::changed`] defines it.
    fn publish(&mut self, period: u64, at: Instant) {
        for (target, reading) in self.readings.iter_mut().enumerate() {
            if self.kinds[target].own_state() {
                reading.fresh_at = Some(period);
            }
            if reading.value.changed(&self.reported[target]) {
                self.port.changed(target as TargetId, reading.value, period);
            }
            self.reported[target] = reading.value;
        }
        let state = self.port.state_mut();
        state.period = period;
        state.at = at;
        state.bus = self.bus_state;
        state.readings.copy_from_slice(&self.readings);
        self.port.publish();
    }
}

enum Carried {
    /// Took effect in this step: a rule's own target.
    Now,
    NextExchange,
}

/// Every difference between the declared ring and the discovered one, so a shifted ring shows
/// as a shift rather than as its first symptom.
pub(crate) fn ring_mismatches(
    declared: &[DeviceEntry],
    parts: &Parts,
    discovered: &[Identity],
) -> Vec<String> {
    let mut mismatches = Vec::new();
    for device in declared {
        let factory = parts
            .factory(&device.model)
            .expect("every declared model was bound before the ring is read");
        match discovered.get(usize::from(device.position)) {
            Some(found) if factory.is(&device.model, found) => {}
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
    for (position, found) in discovered.iter().enumerate().skip(declared.len()) {
        mismatches.push(format!(
            "position {position}: found {}, but nothing declares it",
            found.name
        ));
    }
    mismatches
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
