//! One period of the machine, as a plain struct: `step` runs exchange, decode, commands, cycle
//! functions, encode and publish once. The cycle thread calls it at every period; tests call it
//! directly. Everything in this module and below it runs in every period: it must not allocate
//! or block.

pub(crate) mod io;
pub(crate) mod virtual_signal;

use crate::bus::Bus;
use crate::device::{DeviceIo, SdoAccess};
use crate::start::config::{
    CYCLE_LONGEST, CYCLE_TIME, CommandFunction, CycleFunction, EXCHANGE_FAILED, EXCHANGE_LONGEST,
    EXCHANGE_TIME, FAILED_EXCHANGES, FUNCTIONS_LONGEST, FUNCTIONS_TIME, OVERRUNS, Refusal,
    WAKE_LATE_LONGEST, WAKE_LATE_TIME,
};
use ethercat_port::{
    BusState, Command, CommandId, CycleEnd, FunctionId, Outcome, Reading, Reason, Taken, TargetId,
    Value,
};
use io::{Core, Io, Owner};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Stays on the thread that built it: a sequence's future is not required to be `Send`.
pub struct Cycle<B: Bus> {
    bus: B,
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
    bus_state: BusState,
    functions_longest: LongestOfASecond,
    cycle_longest: LongestOfASecond,
    wake_late_longest: LongestOfASecond,
    exchange_longest: LongestOfASecond,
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

/// The longest of the times noted in the periods of the last second.
struct LongestOfASecond {
    /// How many periods a second has.
    periods: u64,
    /// The periods of the last second that can still be the longest, with their times: each
    /// time is longer than every one after it, so the first is the longest.
    candidates: VecDeque<(u64, Duration)>,
}

impl LongestOfASecond {
    /// Room for every period of a second, so that noting a time never allocates.
    fn with_a_cycle_every(period: Duration) -> LongestOfASecond {
        let periods = Duration::from_secs(1).as_nanos().div_ceil(period.as_nanos().max(1));
        let periods = usize::try_from(periods).unwrap_or(usize::MAX).max(1);
        LongestOfASecond {
            periods: periods as u64,
            candidates: VecDeque::with_capacity(periods),
        }
    }

    /// Notes what `period` took, and gives the longest of the last second.
    fn note(&mut self, period: u64, took: Duration) -> Duration {
        // A time that is not longer than this one, and older, can no longer be the longest.
        while self.candidates.back().is_some_and(|(_, time)| *time <= took) {
            self.candidates.pop_back();
        }
        if self.candidates.front().is_some_and(|(at, _)| at + self.periods <= period) {
            self.candidates.pop_front();
        }
        self.candidates.push_back((period, took));
        self.candidates.front().map_or(took, |(_, time)| *time)
    }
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
        port: CycleEnd,
        core: Core,
        every_cycle: Vec<(FunctionId, CycleFunction)>,
        every_command: Vec<(FunctionId, CommandFunction)>,
        ring_matches: bool,
        outcomes: usize,
        every: Duration,
    ) -> Cycle<B> {
        let core = Rc::new(RefCell::new(core));
        let started = every_cycle.into_iter();
        let every_cycle = started
            .map(|(id, start)| (id, start(Io { core: core.clone() })))
            .collect();
        Cycle {
            bus,
            port,
            io: Io { core: core.clone() },
            core,
            every_cycle,
            every_command,
            pending: Vec::with_capacity(outcomes),
            period: 0,
            ring_matches,
            bus_state: BusState::default(),
            functions_longest: LongestOfASecond::with_a_cycle_every(every),
            cycle_longest: LongestOfASecond::with_a_cycle_every(every),
            wake_late_longest: LongestOfASecond::with_a_cycle_every(every),
            exchange_longest: LongestOfASecond::with_a_cycle_every(every),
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

    /// Runs one period.
    pub fn step(&mut self, woke: WakeUp) {
        self.period += 1;
        let period = self.period;
        let at = (self.clock)();
        self.bus_state.overruns += woke.missed;
        self.bus_state.woke_late = woke.late;
        self.bus_state.wake_late_longest = self.wake_late_longest.note(period, woke.late);
        self.core.borrow_mut().period = period;

        if self.ring_matches {
            self.exchange(period, at);
            self.answer_devices(period);
            if self.bus_state.exchanging {
                self.core.borrow_mut().switch_off_stopped_axes();
            }
        }
        self.apply_commands(period);
        self.run_cycle_functions();
        if self.ring_matches {
            self.encode();
        }
        self.publish(period, at);
        // Known only now, so the next period's state tells it.
        let took = (self.clock)().saturating_duration_since(at);
        self.bus_state.cycle_took = took;
        self.bus_state.cycle_longest = self.cycle_longest.note(period, took);
    }

    /// Steps 1 and 2: exchange, and decode the inputs. A failed exchange leaves every reading's
    /// `fresh_at` where it was. `started` is when the period started, which is with the exchange.
    fn exchange(&mut self, period: u64, started: Instant) {
        let core = &mut *self.core.borrow_mut();
        let failed = self.bus.exchange().is_err();
        let took = (self.clock)().saturating_duration_since(started);
        self.bus_state.exchange_took = took;
        self.bus_state.exchange_longest = self.exchange_longest.note(period, took);
        core.targets[EXCHANGE_FAILED].reading.value = Value::Digital(failed);
        self.bus_state.exchanging = !failed;
        core.exchanging = !failed;
        if failed {
            self.bus_state.failed_exchanges += 1;
            return;
        }

        for (index, slot) in core.devices.iter_mut().enumerate() {
            self.bus.read_inputs(slot.position, &mut slot.inputs);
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
        core.drop_abandoned_ends();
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
        self.port.take_commands();
        let mut group_stopped = false;
        while let Some(Taken { command, follows_in_group }) = self.port.pop_command() {
            group_stopped &= follows_in_group;
            let applied = match group_stopped {
                true => Err(Reason::EarlierOfGroupRejected),
                false => self.apply(&command),
            };
            match applied {
                Ok(Carried::Now) => self.port.outcome(command.id, Outcome::Applied, period),
                Ok(Carried::NextExchange) => self.pending.push(Pending {
                    id: command.id,
                    period,
                    target: command.target,
                    value: command.value,
                }),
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
            return Err(Reason::RingMismatch);
        }
        let owner = {
            let core = self.core.borrow();
            let of = core.targets.get(usize::from(command.target));
            let of = of.ok_or(Reason::UnknownTarget)?;
            if !of.kind.writable() {
                return Err(Reason::ReadOnly);
            }
            if !of.kind.takes(&command.value) {
                return Err(Reason::WrongValueKind);
            }
            core.takes_now(command.target, command.value)?;
            // What is waiting for an exchange is not taken a second time: nothing would change,
            // and every outcome that waits takes a place from the commands after it.
            let waits = |pending: &Pending| (pending.target, pending.value) == (command.target, command.value);
            if !core.exchanging && self.pending.iter().any(waits) {
                return Err(Reason::NotExchanging);
            }
            of.binding.owner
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
        let started = (self.clock)();
        for (_, on_cycle) in &mut self.every_cycle {
            on_cycle(&self.io);
        }
        let took = (self.clock)().saturating_duration_since(started);
        self.bus_state.functions_took = took;
        self.bus_state.functions_longest = self.functions_longest.note(self.period, took);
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

    /// Step 6: the state, and a change event for every target whose value changed as
    /// [`Value::changed`] defines it. Both carry a converted target's
    /// value converted.
    fn publish(&mut self, period: u64, at: Instant) {
        let core = &mut *self.core.borrow_mut();
        // What this period's commands and functions did to an axis, such as a new move's end.
        core.split_axes();
        let bus = self.bus_state;
        for (target, count) in [(FAILED_EXCHANGES, bus.failed_exchanges), (OVERRUNS, bus.overruns)] {
            let shown = i32::try_from(count).unwrap_or(i32::MAX);
            core.targets[target].reading.value = Value::Number(shown);
        }
        let times = [
            (FUNCTIONS_TIME, bus.functions_took),
            (FUNCTIONS_LONGEST, bus.functions_longest),
            (CYCLE_TIME, bus.cycle_took),
            (CYCLE_LONGEST, bus.cycle_longest),
            (WAKE_LATE_TIME, bus.woke_late),
            (WAKE_LATE_LONGEST, bus.wake_late_longest),
            (EXCHANGE_TIME, bus.exchange_took),
            (EXCHANGE_LONGEST, bus.exchange_longest),
        ];
        for (target, time) in times {
            let microseconds = time.as_micros() as f64;
            core.targets[target].reading.value = Value::Measurement(Some(microseconds));
        }
        for target in 0..core.targets.len() {
            let shown = core.shown(target as TargetId);
            let of = &mut core.targets[target];
            if of.always_known {
                of.reading.fresh_at = Some(period);
            }
            if shown.changed(&of.reported) {
                self.port.changed(target as TargetId, shown, period);
            }
            of.reported = shown;
        }
        let state = self.port.state_mut();
        state.period = period;
        state.at = at;
        state.bus = self.bus_state;
        for (slot, of) in state.readings.iter_mut().zip(&core.targets) {
            *slot = Reading {
                value: of.reported,
                fresh_at: of.reading.fresh_at,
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
