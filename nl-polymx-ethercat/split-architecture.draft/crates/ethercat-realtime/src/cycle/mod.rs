//! One period of the machine, as a plain struct: `step` looks whether the machine is in control
//! and runs exchange, decode, commands, cycle functions, encode and publish once. The cycle
//! thread calls it at every period; tests call it directly. Everything in this module and below it runs in every period: it must not allocate
//! or block.

pub(crate) mod io;
mod ring_restore;
pub(crate) mod target;
pub(crate) mod virtual_signal;

use crate::bus::{Bus, ExchangeError};
use crate::device::{DeviceIo, SdoAccess};
use crate::runtime::ring_mail::RingMail;
use crate::start::config::{
    CYCLE_LONGEST, CYCLE_TIME, CommandFunction, CycleFunction, EXCHANGE_FAILED, EXCHANGE_LONGEST,
    EXCHANGE_TIME, FAILED_EXCHANGES, FUNCTIONS_LONGEST, FUNCTIONS_TIME, IN_CONTROL, OVERRUNS,
    Refusal, WAKE_LATE_LONGEST, WAKE_LATE_TIME,
};
use ethercat_port::{
    Command, CommandId, ControlLoss, CycleEnd, FunctionId, NotReached, Outcome,
    Reading, Reason, Taken, TargetId, Value,
};
use io::{Core, Io};
use ring_restore::RingRestore;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};
use target::Owner;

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
    /// The last loss of control, as the state publishes it.
    control_loss: Option<ControlLoss>,
    /// How long after the last whole exchange control of the machine is lost.
    control_lost_after: Duration,
    /// When the last period whose exchange was whole started.
    last_whole: Option<Instant>,
    /// What came of the last period's exchange.
    exchanged: Result<(), ExchangeError>,
    /// What held the machine in its start state in the last period.
    held: HeldBy,
    /// Why there was no whole exchange for too long, for as long as there is none.
    no_exchange_because: NotReached,
    /// When the last period with a whole exchange before the last loss of control started.
    lost_since: Instant,
    /// The cycle is to end: it holds the machine in its start state until then.
    ends: bool,
    /// The cycle is to end and an exchange has carried the start state, with every axis
    /// switched off.
    at_rest: bool,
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

/// What holds the machine in its start state. Each of them, when it begins, puts it there once.
#[derive(Clone, Copy, Default)]
struct HeldBy {
    /// There was no whole exchange yet, or none for too long.
    no_whole_exchange: bool,
    /// The cycle is to end.
    the_end: bool,
    /// A function asked for it in the period before.
    a_function: bool,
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
        ring_mail: RingMail<B>,
        port: CycleEnd,
        core: Core,
        every_cycle: Vec<(FunctionId, CycleFunction)>,
        every_command: Vec<(FunctionId, CommandFunction)>,
        ring_matches: bool,
        outcomes: usize,
        every: Duration,
        control_lost_after: Duration,
    ) -> Cycle<B> {
        let ring_restore = RingRestore::new(ring_mail, core.devices.len());
        let core = Rc::new(RefCell::new(core));
        let started = every_cycle.into_iter();
        let every_cycle = started
            .map(|(id, start)| (id, start(Io { core: core.clone() })))
            .collect();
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
            control_loss: None,
            control_lost_after,
            last_whole: None,
            exchanged: Ok(()),
            // Everything has the value it starts with: a start does not put it there.
            held: HeldBy { no_whole_exchange: true, ..HeldBy::default() },
            no_exchange_because: NotReached::NoExchangeYet,
            lost_since: Instant::now(),
            ends: false,
            at_rest: false,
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

    /// Holds the machine in its start state from the next period on, for a cycle that is to end.
    pub(crate) fn end(&mut self) {
        self.ends = true;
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
            time(core, WAKE_LATE_TIME, woke.late);
            time(core, WAKE_LATE_LONGEST, self.wake_late_longest.note(period, woke.late));
        }

        if self.ring_matches {
            self.look_at_control(period, at);
            self.exchange(period, at);
            self.answer_devices(period);
            if matches!(self.exchanged, Ok(()) | Err(ExchangeError::Incomplete)) {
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
        let core = &mut *self.core.borrow_mut();
        time(core, CYCLE_TIME, took);
        time(core, CYCLE_LONGEST, self.cycle_longest.note(period, took));
    }

    /// Before the exchange: whether the server controls the machine in this period. In the first
    /// period in which it does not, the devices go to their start state in time for this
    /// period's exchange, and the commands that wait for an exchange are refused.
    fn look_at_control(&mut self, period: u64, at: Instant) {
        let core = &mut *self.core.borrow_mut();
        let asked_by = core.asked_by.take();
        let too_long = |whole| at.saturating_duration_since(whole) >= self.control_lost_after;
        let held = HeldBy {
            no_whole_exchange: self.last_whole.is_none_or(too_long),
            the_end: self.ends,
            a_function: asked_by.is_some(),
        };
        let before = std::mem::replace(&mut self.held, held);

        let exchange_lost = held.no_whole_exchange && !before.no_whole_exchange;
        if exchange_lost {
            self.no_exchange_because = match self.exchanged {
                Ok(()) => NotReached::ServerLate,
                Err(error) => why_failed(error),
            };
        }
        core.not_reached = match asked_by {
            _ if held.no_whole_exchange => Some(self.no_exchange_because),
            _ if held.the_end => Some(NotReached::ServerEnds),
            asked_by => asked_by.map(NotReached::AskedFor),
        };
        let in_control = core.not_reached.is_none();
        core.targets[IN_CONTROL].reading.value = Value::Digital(in_control);

        let begins = if exchange_lost {
            Some(self.no_exchange_because)
        } else if held.the_end && !before.the_end {
            Some(NotReached::ServerEnds)
        } else {
            asked_by.filter(|_| !before.a_function).map(NotReached::AskedFor)
        };
        let last = &mut self.control_loss;
        if let (Some(cause), Some(why)) = (begins, core.not_reached) {
            let count = last.map_or(0, |loss| loss.count) + 1;
            *last = Some(ControlLoss { count, cause, lasted: Duration::ZERO, over: false });
            self.lost_since = self.last_whole.unwrap_or(at);
            core.go_to_start_state();
            encode(core, &mut self.bus);
            for pending in self.pending.drain(..) {
                self.port.outcome(pending.id, Outcome::Rejected(Reason::DevicesNotReached(why)), period);
            }
        }
        if let Some(loss) = last.as_mut().filter(|loss| !loss.over) {
            loss.lasted = at.saturating_duration_since(self.lost_since);
            loss.over = in_control;
        }
    }

    /// Steps 1 and 2: exchange, and decode the inputs. A failed exchange leaves every reading's
    /// `fresh_at` where it was. `started` is when the period started, which is with the exchange.
    fn exchange(&mut self, period: u64, started: Instant) {
        let core = &mut *self.core.borrow_mut();
        self.ring_restore.take_answer(started, &mut self.bus, core);
        let switches_axes_off = core.switches_axes_off();
        self.exchanged = match &mut self.bus {
            Some(bus) => bus.exchange(),
            None => Err(ExchangeError::Incomplete),
        };
        let took = (self.clock)().saturating_duration_since(started);
        time(core, EXCHANGE_TIME, took);
        time(core, EXCHANGE_LONGEST, self.exchange_longest.note(period, took));
        core.targets[EXCHANGE_FAILED].reading.value = Value::Digital(self.exchanged.is_err());
        if !self.ends {
            let lost = self.held.no_whole_exchange;
            let ring = &mut self.ring_restore;
            ring.after_exchange(started, self.exchanged, lost, &mut self.bus, core);
        }
        if let Err(error) = self.exchanged {
            count(core, FAILED_EXCHANGES, 1);
            core.not_reached.get_or_insert(why_failed(error));
            return;
        }
        let bus = self.bus.as_mut().expect("the exchange was made on it");
        self.last_whole = Some(started);
        self.at_rest = self.held.the_end && !switches_axes_off;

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
            return Err(Reason::DevicesNotReached(NotReached::RingMismatch));
        }
        let owner = {
            let core = self.core.borrow();
            let of = core.targets.get(usize::from(command.target));
            let of = of.ok_or(Reason::UnknownTarget)?;
            if !of.info.writable {
                return Err(Reason::ReadOnly);
            }
            if !of.takes(&command.value) {
                return Err(Reason::WrongValueKind);
            }
            core.takes_now(command.target, command.value)?;
            // What is waiting for an exchange is not taken a second time: nothing would change,
            // and every outcome that waits takes a place from the commands after it.
            let waits = |pending: &Pending| (pending.target, pending.value) == (command.target, command.value);
            if let Err(error) = self.exchanged
                && self.pending.iter().any(waits)
            {
                let why = core.not_reached.unwrap_or(why_failed(error));
                return Err(Reason::DevicesNotReached(why));
            }
            of.owner
        };
        for (function, on_command) in &mut self.every_command {
            self.core.borrow_mut().running = *function;
            on_command(&self.io, command).map_err(|Refusal(why)| Reason::Refused {
                function: *function,
                why,
            })?;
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
        let core = &mut *self.core.borrow_mut();
        time(core, FUNCTIONS_TIME, took);
        time(core, FUNCTIONS_LONGEST, self.functions_longest.note(self.period, took));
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
            if shown.changed(&of.reported, of.info.measured) {
                self.port.changed(target, shown, period);
            }
            of.reported = shown;
        }
        let state = self.port.state_mut();
        state.period = period;
        state.at = at;
        state.control_loss = self.control_loss;
        for (slot, of) in state.readings.iter_mut().zip(&core.targets) {
            *slot = Reading {
                value: of.reported,
                fresh_at: of.reading.fresh_at,
            };
        }
        self.port.publish();
    }
}

/// Why an exchange that failed carried no command to every device.
fn why_failed(error: ExchangeError) -> NotReached {
    match error {
        ExchangeError::Incomplete => NotReached::DevicesMissing,
        ExchangeError::NoResponse | ExchangeError::Bus => NotReached::NoFrame,
    }
}

/// Adds to one of the cycle's own counts, which stops at the largest number of 32 bits.
fn count(core: &mut Core, own: usize, more: u64) {
    let counted = &mut core.targets[own].reading.value;
    if let Ok(before) = counted.counts() {
        *counted = Value::whole(before.saturating_add(i32::try_from(more).unwrap_or(i32::MAX)));
    }
}

/// Sets one of the cycle's own times.
fn time(core: &mut Core, own: usize, took: Duration) {
    core.targets[own].reading.value = Value::Number(Some(took.as_micros() as f64));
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
