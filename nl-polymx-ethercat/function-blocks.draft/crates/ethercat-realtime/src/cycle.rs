//! One period of the machine, as a plain struct: `step` runs exchange, decode, commands, cycle
//! functions, encode and publish once. The cycle thread calls it at every period; tests call it
//! directly. Everything in this module and below it runs in every period: it must not allocate
//! or block.

pub(crate) mod convert;
pub(crate) mod io;

use crate::bus::Bus;
use crate::device::{DeviceIo, SdoAccess};
use crate::start::config::{
    CommandFunction, CycleFunction, EXCHANGE_FAILED, EveryCycle, Refusal,
};
use ethercat_port::{
    BusState, Command, CommandId, CycleEnd, FunctionId, Outcome, Reading, Reason, TargetId,
    TargetKind, Value,
};
use io::{Binding, Core, Io, Owner, SequenceIo};
use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Context, Waker};
use std::time::Instant;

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

impl<B: Bus> Cycle<B> {
    /// `outcomes` is the most commands that can wait for their exchange at once.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        bus: B,
        port: CycleEnd,
        core: Core,
        every_cycle: Vec<(FunctionId, EveryCycle)>,
        every_command: Vec<(FunctionId, CommandFunction)>,
        kinds: Vec<TargetKind>,
        reported: Vec<Value>,
        ring_matches: bool,
        max_commands: usize,
        outcomes: usize,
    ) -> Cycle<B> {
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
        Cycle {
            bus,
            port,
            io: Io { core: core.clone() },
            core,
            every_cycle,
            every_command,
            kinds,
            reported,
            pending: Vec::with_capacity(outcomes),
            period: 0,
            ring_matches,
            bus_state: BusState::default(),
            max_commands,
        }
    }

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

enum Carried {
    /// Took effect in this step: a virtual signal.
    Now,
    NextExchange,
}
