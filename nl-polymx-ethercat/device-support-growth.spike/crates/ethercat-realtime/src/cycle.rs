//! One period of the machine, as a plain struct: `step` runs exchange, decode, commands, rules,
//! encode and publish once. The cycle thread calls it at every period; tests call it directly.

use crate::RealtimeConfig;
use crate::bus::{Bus, BusError, BusMailbox, Identity, MailboxError};
use crate::device::{Device, DeviceBinder, Devices, Io, Local, Moment, Startup};
use crate::machine::{DeviceEntry, Machine};
use crate::rules::{Actions, Binder, Rule, RuleKinds, View};
use ethercat_port::{
    BusState, Command, CommandId, CycleEnd, Description, MailboxEnd, Outcome, Port, Reading,
    Reason, RuleId, RuleInfo, Source, State, TargetId, TargetInfo, Value, port,
};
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
    /// Per target, in description order.
    bindings: Vec<Binding>,
    kinds: Vec<ethercat_port::TargetKind>,
    readings: Vec<Reading>,
    rules: Vec<Box<dyn Rule>>,
    /// Per target, the force set in the latest period's rules step.
    forces: Vec<Option<(Value, RuleId)>>,
    /// Commands handed to a driver whose exchange hasn't been acknowledged yet.
    pending: Vec<Pending>,
    period: u64,
    ring_matches: bool,
    bus_state: BusState,
    exchange_failure_raised: bool,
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

#[derive(Clone, Copy)]
enum Binding {
    Device { device: usize, local: Local },
    Guard { rule: RuleId },
}

struct Pending {
    id: CommandId,
    target: TargetId,
    period: u64,
}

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
    devices: &Devices,
    kinds: &RuleKinds,
    config: &RealtimeConfig,
) -> Result<Started<B>, StartError> {
    let mut targets = Vec::new();
    let mut bindings = Vec::new();
    let mut initial = Vec::new();
    let mut errors = Vec::new();
    let mut slots = Vec::new();
    for (index, entry) in machine.devices.iter().enumerate() {
        match bind_device(entry, &machine, devices) {
            Ok((device, declared)) => {
                let mut own = Vec::new();
                for (local, declared) in declared.into_iter().enumerate() {
                    own.push(targets.len() as TargetId);
                    bindings.push(Binding::Device {
                        device: index,
                        local: local as Local,
                    });
                    initial.push(declared.initial);
                    targets.push(declared.info);
                }
                slots.push(DeviceSlot {
                    position: entry.position,
                    device,
                    targets: own.into(),
                    inputs: Box::new([]),
                    outputs: Box::new([]),
                });
            }
            Err(problems) => errors.extend(problems),
        }
    }
    if !errors.is_empty() {
        return Err(StartError::Config(errors));
    }
    let (rules, rule_infos) = bind_rules(&machine, kinds, &mut targets, &mut bindings)?;
    initial.resize(targets.len(), Value::Digital(false));

    let discovered = bus
        .discover()
        .map_err(|error| StartError::Bus(format!("discovering the ring: {error}")))?;
    let ring_mismatches = ring_mismatches(&machine.devices, devices, &discovered);
    let ring_matches = ring_mismatches.is_empty();
    if ring_matches {
        bring_up(&mut bus, &machine.devices, &mut slots, &discovered)?;
    }

    let readings: Vec<Reading> = bindings
        .iter()
        .zip(&initial)
        .map(|(binding, value)| Reading {
            value: *value,
            // A held guard is the cycle's own state, so it is never stale.
            fresh_at: matches!(binding, Binding::Guard { .. }).then_some(0),
            forced_by: None,
        })
        .collect();
    let kinds = targets.iter().map(|target| target.kind).collect();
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
    let initial = State {
        period: 0,
        at: Instant::now(),
        bus: BusState::default(),
        readings: readings.clone().into(),
    };
    let (port, cycle_end, mailbox_end) = port(Arc::new(description), initial, config.capacities);
    let mailbox = MailboxServer {
        bus: bus.mailbox(),
        end: mailbox_end,
    };

    let cycle = Cycle {
        bus,
        port: cycle_end,
        devices: slots,
        forces: vec![None; bindings.len()],
        bindings,
        kinds,
        readings,
        rules,
        pending: Vec::with_capacity(config.capacities.events),
        period: 0,
        ring_matches,
        bus_state: BusState::default(),
        exchange_failure_raised: false,
        max_commands: config.max_commands_per_period,
    };
    Ok(Started {
        cycle,
        port,
        mailbox,
    })
}

type Bound = (Box<dyn Device>, Vec<crate::device::Declared>);

fn bind_device(entry: &DeviceEntry, machine: &Machine, devices: &Devices) -> Result<Bound, Vec<String>> {
    let at = format!("position {} ({})", entry.position, entry.model);
    let Some(factory) = devices.find(&entry.model) else {
        return Err(vec![format!(
            "{at}: unknown model (known: {})",
            devices.models().join(", ")
        )]);
    };
    let signals: Vec<_> = machine
        .signals
        .iter()
        .filter(|signal| signal.device == entry.position)
        .collect();
    let mut binder = DeviceBinder {
        position: entry.position,
        config: &entry.config,
        signals,
        declared: Vec::new(),
    };
    let device = factory
        .bind(&entry.model, &mut binder)
        .map_err(|error| vec![format!("{at}: {error}")])?;
    let untaken: Vec<String> = binder
        .signals
        .iter()
        .enumerate()
        .filter(|(index, _)| !binder.declared.iter().any(|d| d.signal == *index))
        .map(|(_, signal)| format!("{at}: the device has no use for the signal {}", signal.name))
        .collect();
    if !untaken.is_empty() {
        return Err(untaken);
    }
    Ok((device, binder.declared))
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

/// Takes a matching ring to OP, calling every device at each [`Moment`].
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

    let mut wrong = Vec::new();
    for (slot, entry) in slots.iter_mut().zip(entries) {
        let mapped = bus.image_sizes(slot.position);
        let expected = slot.device.image_sizes();
        if mapped != expected {
            wrong.push(format!(
                "position {} ({}) maps {mapped:?} bytes (in, out), the device expects {expected:?}",
                entry.position, entry.model
            ));
        }
        slot.inputs = vec![0; mapped.0].into();
        slot.outputs = vec![0; mapped.1].into();
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(StartError::Bus(wrong.join("; ")))
    }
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
        if self.bus.exchange().is_err() {
            self.bus_state.failed_exchanges += 1;
            self.bus_state.exchanging = false;
            if !self.exchange_failure_raised {
                self.exchange_failure_raised = true;
                self.port
                    .condition(Source::Bus, "exchange_failed", true, period);
            }
            return;
        }
        if self.exchange_failure_raised {
            self.exchange_failure_raised = false;
            self.port
                .condition(Source::Bus, "exchange_failed", false, period);
        }
        self.bus_state.exchanging = true;

        for slot in &mut self.devices {
            self.bus.read_inputs(slot.position, &mut slot.inputs);
            let mut io = Io {
                period,
                position: slot.position,
                decoding: true,
                targets: &slot.targets,
                readings: &mut self.readings,
                port: &mut self.port,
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

    fn apply(&mut self, command: &Command, period: u64) -> Result<Carried, Reason> {
        if !self.ring_matches {
            return Err(Reason::RingMismatch);
        }
        let target = usize::from(command.target);
        let binding = *self.bindings.get(target).ok_or(Reason::UnknownTarget)?;
        let view = View {
            period,
            readings: &self.readings,
        };
        match binding {
            Binding::Guard { rule } => {
                let Value::Digital(apply) = command.value else {
                    return Err(Reason::WrongValueKind);
                };
                let applied = self.readings[target].value == Value::Digital(true);
                if apply == applied {
                    let why = if apply {
                        "already applied"
                    } else {
                        "not applied"
                    };
                    return Err(Reason::Rule { rule, why });
                }
                if apply {
                    self.rules[usize::from(rule)]
                        .may_apply(&view)
                        .map_err(|why| Reason::Rule { rule, why })?;
                }
                self.readings[target].value = command.value;
                Ok(Carried::Now)
            }
            Binding::Device { device, local } => {
                let slot = &mut self.devices[device];
                if !self.kinds[target].writable() {
                    return Err(Reason::ReadOnly);
                }
                if !self.kinds[target].takes(&command.value) {
                    return Err(Reason::WrongValueKind);
                }
                if !self.bus_state.exchanging
                    && !slot.device.accepts_without_exchange(local, &command.value)
                {
                    return Err(Reason::NotExchanging);
                }
                if let Some((_, rule)) = self.forces[target] {
                    return Err(Reason::Rule {
                        rule,
                        why: "forced by this rule",
                    });
                }
                for (rule, guard) in self.rules.iter_mut().enumerate() {
                    guard.admit(&view, command).map_err(|why| Reason::Rule {
                        rule: rule as RuleId,
                        why,
                    })?;
                }
                let mut io = Io {
                    period,
                    position: slot.position,
                    decoding: false,
                    targets: &slot.targets,
                    readings: &mut self.readings,
                    port: &mut self.port,
                };
                slot.device.apply(local, command.value, &mut io)?;
                Ok(Carried::NextExchange)
            }
        }
    }

    /// Step 4: every rule, also when the exchange failed. Forces write through to the drivers,
    /// and a command applied this period to a forced output is reported as overridden.
    fn run_rules(&mut self, period: u64) {
        self.forces.fill(None);
        let started = Instant::now();
        for (rule, guard) in self.rules.iter_mut().enumerate() {
            let view = View {
                period,
                readings: &self.readings,
            };
            let mut actions = Actions {
                rule: rule as RuleId,
                period,
                forces: &mut self.forces,
                port: &mut self.port,
            };
            guard.evaluate(&view, &mut actions);
        }
        self.bus_state.rules_max = self.bus_state.rules_max.max(started.elapsed());

        for (target, force) in self.forces.iter().enumerate() {
            self.readings[target].forced_by = force.map(|(_, rule)| rule);
            if let (Some((value, _)), Binding::Device { device, local }) =
                (*force, self.bindings[target])
            {
                let slot = &mut self.devices[device];
                let mut io = Io {
                    period,
                    position: slot.position,
                    decoding: false,
                    targets: &slot.targets,
                    readings: &mut self.readings,
                    port: &mut self.port,
                };
                // A rule's typed handle fixes the value's variant, and a device takes a force
                // in every state: it has no way to refuse the rule.
                let _ = slot.device.apply(local, value, &mut io);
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

    /// Step 6.
    fn publish(&mut self, period: u64, at: Instant) {
        for (reading, binding) in self.readings.iter_mut().zip(&self.bindings) {
            if let Binding::Guard { .. } = binding {
                reading.fresh_at = Some(period);
            }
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
    /// Took effect in this step: a held guard.
    Now,
    NextExchange,
}

type BoundRules = (Vec<Box<dyn Rule>>, Vec<RuleInfo>);

fn bind_rules(
    machine: &Machine,
    kinds: &RuleKinds,
    targets: &mut Vec<TargetInfo>,
    bindings: &mut Vec<Binding>,
) -> Result<BoundRules, StartError> {
    let mut rules = Vec::new();
    let mut infos = Vec::new();
    let mut errors = Vec::new();
    for entry in &machine.rules {
        let Some(bind) = kinds.find(&entry.kind) else {
            let known: Vec<_> = kinds.names().collect();
            errors.push(format!(
                "rule {}: unknown kind {} (known: {})",
                entry.name,
                entry.kind,
                known.join(", ")
            ));
            continue;
        };
        let mut binder = Binder {
            targets,
            rule_name: &entry.name,
            binds: Vec::new(),
            guard: None,
        };
        match bind(entry.config.clone(), &mut binder) {
            Ok(rule) => {
                let rule_id = rules.len() as RuleId;
                if binder.guard.is_some() {
                    bindings.push(Binding::Guard { rule: rule_id });
                }
                infos.push(RuleInfo {
                    name: entry.name.clone(),
                    kind: entry.kind.clone(),
                    binds: binder.binds,
                });
                rules.push(rule);
            }
            Err(error) => {
                // A failed bind may have declared its guard; drop it so ids stay aligned.
                if binder.guard.is_some() {
                    targets.pop();
                }
                errors.push(format!("rule {}: {error}", entry.name));
            }
        }
    }
    if errors.is_empty() {
        Ok((rules, infos))
    } else {
        Err(StartError::Config(errors))
    }
}

/// Every difference between the declared ring and the discovered one, so a shifted ring shows
/// as a shift rather than as its first symptom.
pub(crate) fn ring_mismatches(
    declared: &[DeviceEntry],
    devices: &Devices,
    discovered: &[Identity],
) -> Vec<String> {
    let mut mismatches = Vec::new();
    for device in declared {
        let factory = devices
            .find(&device.model)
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
