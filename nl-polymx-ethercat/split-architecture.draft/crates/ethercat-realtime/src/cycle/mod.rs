//! One period of the machine, as a plain struct: `step` looks whether the machine is in control
//! and runs exchange, decode, commands, cycle functions, encode and publish once. The cycle
//! thread calls it at every period; tests call it directly. Everything in this module and below it runs in every period: it must not allocate
//! or block.

pub(crate) mod control;
pub(crate) mod io;
mod ring_restore;
pub(crate) mod target;
mod timing;
pub(crate) mod virtual_signal;

use crate::bus::{Bus, ExchangeError};
use crate::device::{DeviceIo, SdoAccess};
use crate::runtime::ring_mail::RingMail;
use crate::start::config::{
    CYCLE_LONGEST, CYCLE_TIME, CommandFunction, CycleFunction, EXCHANGE_FAILED, EXCHANGE_LONGEST, EXCHANGE_TIME,
    FAILED_EXCHANGES, FUNCTIONS_LONGEST, FUNCTIONS_TIME, OVERRUNS, Refusal, WAKE_LATE_LONGEST, WAKE_LATE_TIME,
};
use ethercat_port::{
    Command, CommandId, CycleEnd, FunctionId, NotReached, Outcome, QueuedCommand, Reading, Reason, TargetId, Value,
};
use io::{Core, Io};
use ring_restore::RingRestore;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use target::Owner;
use timing::Timing;

/// Stays on the thread that built it: a sequence's future is not required to be `Send`.
pub struct Cycle<B: Bus> {
    /// `None` while the ring is being set up again: the mailbox thread has it then.
    bus: Option<B>,
    ring_restore: RingRestore<B>,
    port: CycleEnd,
    /// The readings and the devices, shared with the `Io` of every function.
    core: Rc<RefCell<Core>>,
    /// What every function is called with.
    io: Io,
    /// In the order added.
    every_cycle: Vec<(FunctionId, Box<dyn FnMut(&Io)>)>,
    every_command: Vec<(FunctionId, CommandFunction)>,
    /// Commands handed to a driver whose exchange hasn't been acknowledged yet.
    pending: Vec<Pending>,
    period: u64,
    ring_matches: bool,
    /// The cycle is to end and an exchange has carried the start state, with every axis
    /// switched off.
    at_rest: bool,
    functions_time: Timing,
    cycle_time: Timing,
    wake_late_time: Timing,
    exchange_time: Timing,
    /// Asked for the time wherever the cycle takes one of its own times.
    clock: Box<dyn FnMut() -> Instant>,
}

/// How the cycle thread came to a period.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WakeUp {
    /// The deadlines that passed unrun before this period.
    pub missed: u64,
    /// How long after its planned time this period starts.
    pub late: Duration,
}

impl WakeUp {
    /// A period that starts at its planned time, with none missed before it.
    pub const ON_TIME: WakeUp = WakeUp { missed: 0, late: Duration::ZERO };
}

struct Pending {
    id: CommandId,
    period: u64,
    target: TargetId,
    value: Value,
}

impl<B: Bus> Cycle<B> {
    /// Starts every cycle function, on the thread that will step the cycle. `outcomes` is the
    /// most commands that can wait for their exchange at once.
    pub(crate) fn new(
        bus: B,
        ring_mail: RingMail<B>,
        port: CycleEnd,
        core: Core,
        every_cycle: Vec<(FunctionId, CycleFunction)>,
        every_command: Vec<(FunctionId, CommandFunction)>,
        ring_matches: bool,
        outcomes: usize,
        every: Duration,
    ) -> Cycle<B> {
        let ring_restore = RingRestore::new(ring_mail, core.devices.len());
        let core = Rc::new(RefCell::new(core));
        let started = every_cycle.into_iter();
        let every_cycle = started.map(|(id, start)| (id, start(Io { core: core.clone() }))).collect();
        Cycle {
            bus: Some(bus),
            ring_restore,
            port,
            io: Io { core: core.clone() },
            core,
            every_cycle,
            every_command,
            pending: Vec::with_capacity(outcomes),
            period: 0,
            ring_matches,
            at_rest: false,
            functions_time: Timing::new(FUNCTIONS_TIME, FUNCTIONS_LONGEST, every),
            cycle_time: Timing::new(CYCLE_TIME, CYCLE_LONGEST, every),
            wake_late_time: Timing::new(WAKE_LATE_TIME, WAKE_LATE_LONGEST, every),
            exchange_time: Timing::new(EXCHANGE_TIME, EXCHANGE_LONGEST, every),
            clock: Box::new(Instant::now),
        }
    }

    /// Has the cycle ask `clock` for the time wherever it takes one of its own times: at a
    /// period's start, after the exchange, around the functions and at the period's end. For
    /// whoever steps the cycle by hand and states how long its steps take; a cycle that is not
    /// told reads the computer's clock.
    pub fn time_by(&mut self, clock: impl FnMut() -> Instant + 'static) {
        self.clock = Box::new(clock);
    }

    /// Holds the machine in its start state from the next period on, for a cycle that is to end.
    pub(crate) fn end(&mut self) {
        self.core.borrow_mut().control.end();
    }

    /// Whether a cycle that is to end can: every axis is switched off, and an exchange carried
    /// that and the outputs' start values. On a ring that does not match nothing was driven.
    pub(crate) fn at_rest(&self) -> bool {
        self.at_rest || !self.ring_matches
    }

    /// Runs one period.
    pub fn step(&mut self, woke: WakeUp) {
        self.period += 1;
        let period = self.period;
        let at = (self.clock)();
        {
            let core = &mut *self.core.borrow_mut();
            core.period = period;
            count(core, OVERRUNS, woke.missed);
            self.wake_late_time.note(core, woke.late);
        }

        if self.ring_matches {
            self.look_at_control(period, at);
            let exchanged = self.exchange(period, at);
            self.answer_devices(period);
            if matches!(exchanged, Ok(()) | Err(ExchangeError::Incomplete)) {
                self.core.borrow_mut().switch_off_stopped_axes();
            }
        }
        self.apply_commands(period);
        self.run_cycle_functions();
        if self.ring_matches {
            encode(&mut self.core.borrow_mut(), &mut self.bus);
        }
        self.publish(period, at);
        // Known only now, so the next period's state tells it.
        let took = (self.clock)().saturating_duration_since(at);
        self.cycle_time.note(&mut self.core.borrow_mut(), took);
    }

    /// Before the exchange: whether the server controls the machine in this period. In the first
    /// period in which it does not, the devices go to their start state in time for this
    /// period's exchange, and the commands that wait for an exchange are refused.
    fn look_at_control(&mut self, period: u64, at: Instant) {
        let core = &mut *self.core.borrow_mut();
        let begins = core.control.look(at);
        core.tell_control_loss();
        if let Some(why) = begins {
            core.go_to_start_state();
            encode(core, &mut self.bus);
            for pending in self.pending.drain(..) {
                self.port.outcome(pending.id, Outcome::Rejected(Reason::DevicesNotReached(why)), period);
            }
        }
    }

    /// Steps 1 and 2: exchange, and decode the inputs. A failed exchange leaves every reading's
    /// `fresh_at` where it was. `started` is when the period started, which is with the exchange.
    fn exchange(&mut self, period: u64, started: Instant) -> Result<(), ExchangeError> {
        let core = &mut *self.core.borrow_mut();
        self.ring_restore.take_answer(started, &mut self.bus, core);
        let switches_axes_off = core.switches_axes_off();
        let exchanged = match &mut self.bus {
            Some(bus) => bus.exchange(period),
            None => Err(ExchangeError::Incomplete),
        };
        let took = (self.clock)().saturating_duration_since(started);
        self.exchange_time.note(core, took);
        core.targets[EXCHANGE_FAILED].reading.value = Value::Boolean(exchanged.is_err());
        core.control.exchanged(exchanged, started);
        if !core.control.ends() {
            self.ring_restore.after_exchange(started, exchanged, &mut self.bus, core);
        }
        if exchanged.is_err() {
            count(core, FAILED_EXCHANGES, 1);
            return exchanged;
        }
        let bus = self.bus.as_mut().expect("the exchange was made on it");
        self.at_rest = core.control.ends() && !switches_axes_off;

        for (index, slot) in core.devices.iter_mut().enumerate() {
            bus.read_inputs(slot.position, &mut slot.inputs);
            let mut io = DeviceIo {
                period,
                decoding: true,
                own: &slot.targets,
                targets: &mut core.targets,
                sdo: SdoAccess {
                    mail: &mut core.mail,
                    pending: &mut slot.sdo_pending,
                    slot: index as u16,
                    position: slot.position,
                },
                move_rates: None,
            };
            slot.device.decode(&slot.inputs, &mut io);
        }
        core.split_axes();
        // Commands applied in an earlier period went out in this exchange.
        let port = &mut self.port;
        self.pending.retain(|pending| {
            let carried = pending.period < period;
            if carried {
                port.outcome(pending.id, Outcome::Applied, period);
            }
            !carried
        });
        exchanged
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
                own: &slot.targets,
                targets: &mut core.targets,
                sdo: SdoAccess {
                    mail: &mut core.mail,
                    pending: &mut slot.sdo_pending,
                    slot: answer.slot,
                    position: slot.position,
                },
                move_rates: None,
            };
            let bytes = answer.result.map(|len| &answer.data[..usize::from(len)]);
            slot.device.sdo_done(answer.index, answer.sub, bytes, &mut io);
        }
    }

    /// Step 3: every command that is queued when the step starts, each put to the `on_command`
    /// functions before it reaches its target. One that is submitted later waits for the next
    /// cycle. A group stops at its first rejection: the commands after it are rejected without
    /// reaching their targets, and the ones before it stay applied.
    fn apply_commands(&mut self, period: u64) {
        self.port.read_commands();
        let mut group_stopped = false;
        while let Some(QueuedCommand { command, follows_in_group }) = self.port.pop_command() {
            group_stopped &= follows_in_group;
            let applied = match group_stopped {
                true => Err(Reason::EarlierOfGroupRejected),
                false => self.apply(&command),
            };
            match applied {
                Ok(Carried::Now) => self.port.outcome(command.id, Outcome::Applied, period),
                Ok(Carried::NextExchange) => {
                    self.pending.push(Pending { id: command.id, period, target: command.target, value: command.value })
                }
                Err(reason) => {
                    group_stopped = true;
                    self.port.outcome(command.id, Outcome::Rejected(reason), period);
                }
            }
        }
    }

    /// A command passes the checks that hold for every target, then every `on_command` function
    /// in the order added, and then goes to its target.
    fn apply(&mut self, command: &Command) -> Result<Carried, Reason> {
        if !self.ring_matches {
            return Err(Reason::DevicesNotReached(NotReached::RingMismatch));
        }
        let owner = {
            let core = self.core.borrow();
            let of = core.targets.get(usize::from(command.target));
            let of = of.ok_or(Reason::UnknownTarget)?;
            if !of.info.writable {
                return Err(Reason::ReadOnly);
            }
            if !of.info.kind.accepts(&command.value) {
                return Err(Reason::WrongValueKind);
            }
            core.takes_now(command.target, command.value)?;
            // What is waiting for an exchange is not accepted a second time: nothing would change,
            // and every outcome that waits takes a place from the commands after it.
            let waits = |pending: &Pending| (pending.target, pending.value) == (command.target, command.value);
            if core.control.exchange_failed()
                && self.pending.iter().any(waits)
                && let Some(why) = core.control.not_reached()
            {
                return Err(Reason::DevicesNotReached(why));
            }
            of.owner
        };
        for (function, on_command) in &mut self.every_command {
            self.core.borrow_mut().running = *function;
            on_command(&self.io, command).map_err(|Refusal(why)| Reason::Refused { function: *function, why })?;
        }
        self.core.borrow_mut().write(command.target, command.value)?;
        Ok(match owner {
            Owner::Device { .. } => Carried::NextExchange,
            Owner::Reading => Carried::Now,
        })
    }

    /// Step 4: every cycle function, in the order added, also when the exchange failed. What a
    /// function sets stands over a command applied in this period; the command's outcome is
    /// not changed by it.
    fn run_cycle_functions(&mut self) {
        let started = (self.clock)();
        for (function, on_cycle) in &mut self.every_cycle {
            self.core.borrow_mut().running = *function;
            on_cycle(&self.io);
        }
        let took = (self.clock)().saturating_duration_since(started);
        self.functions_time.note(&mut self.core.borrow_mut(), took);
    }

    /// Step 6: the state, and a change event for every target whose value changed as
    /// [`Value::changed`] defines it. Both carry a converted target's
    /// value converted.
    fn publish(&mut self, period: u64, at: Instant) {
        let core = &mut *self.core.borrow_mut();
        // What this period's commands and functions did to an axis, such as a new move's end.
        core.split_axes();
        for (target, of) in (0..).zip(&mut core.targets) {
            let shown = of.shown();
            if of.is_always_known() {
                of.reading.fresh_at = Some(period);
            }
            if shown.changed(&of.reported, of.info.is_measurement()) {
                self.port.changed(target, shown, period);
            }
            of.reported = shown;
        }
        let state = self.port.state_mut();
        state.period = period;
        state.at = at;
        for (slot, of) in state.readings.iter_mut().zip(&core.targets) {
            *slot = Reading { value: of.reported, fresh_at: of.reading.fresh_at };
        }
        self.port.publish();
    }
}

/// Adds to one of the cycle's own counters.
fn count(core: &mut Core, own: usize, more: u64) {
    if let Value::Integer(counted) = &mut core.targets[own].reading.value {
        *counted = counted.saturating_add_unsigned(more);
    }
}

/// Step 5: the outputs for the next exchange. Without a bus there is none to come: once the ring
/// is set up again the drivers are other ones.
fn encode<B: Bus>(core: &mut Core, bus: &mut Option<B>) {
    let Some(bus) = bus else {
        return;
    };
    for slot in &mut core.devices {
        if !slot.outputs.is_empty() {
            slot.device.encode(&mut slot.outputs);
            bus.write_outputs(slot.position, &slot.outputs);
        }
    }
}

enum Carried {
    /// Took effect in this step: a virtual signal.
    Now,
    NextExchange,
}
