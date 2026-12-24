//! What a device crate's tests need: a cycle on a simulated ring that the test steps, and a
//! counter for allocations on the stepping thread.

#![deny(unsafe_code)]

use ethercat_port::{
    AxisReading, Command, CommandId, Event, FunctionId, Outcome, Port, Reading, State, TargetId, Value,
};
pub use ethercat_realtime::SimDevice;
use ethercat_realtime::{
    Config, Cycle, MailboxServer, RealtimeConfig, SimBus, SimHandle, SimMailbox, StartError,
    Started, build,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;

/// A cycle on a simulated ring, stepped by the test, with its port read after every step.
pub struct Rig {
    pub cycle: Cycle<SimBus>,
    /// Carries out what was asked of the mailbox before every step, on the stepping thread.
    pub mailbox: MailboxServer<SimMailbox>,
    pub port: Port,
    pub sim: SimHandle,
    pub state: Option<State>,
    pub outcomes: HashMap<CommandId, (Outcome, u64)>,
    /// Every change event so far, in order.
    pub changes: Vec<(TargetId, Value)>,
    next_id: CommandId,
}

impl Rig {
    /// A configuration on the simulated ring the test built. Panics when it doesn't start.
    pub fn new(config: Config, ring: Vec<Box<dyn SimDevice>>) -> Rig {
        Rig::start(config, ring).expect("the machine starts")
    }

    pub fn start(config: Config, ring: Vec<Box<dyn SimDevice>>) -> Result<Rig, StartError> {
        Rig::start_with(config, ring, &RealtimeConfig::default())
    }

    pub fn start_with(
        config: Config,
        ring: Vec<Box<dyn SimDevice>>,
        realtime: &RealtimeConfig,
    ) -> Result<Rig, StartError> {
        let (bus, sim) = SimBus::with_ring(ring, config.period());
        let Started {
            cycle,
            port,
            mailbox,
        } = build(config, bus, realtime)?;
        Ok(Rig {
            cycle,
            mailbox,
            port,
            sim,
            state: None,
            outcomes: HashMap::new(),
            changes: Vec::new(),
            next_id: 0,
        })
    }

    pub fn step(&mut self) {
        self.mailbox.serve_pending();
        self.cycle.step(0);
        self.read();
    }

    pub fn steps(&mut self, count: usize) {
        for _ in 0..count {
            self.step();
        }
    }

    /// Steps until `done` holds, and panics with `what` when it doesn't within `limit` periods.
    pub fn step_until(&mut self, what: &str, limit: usize, mut done: impl FnMut(&Rig) -> bool) {
        for _ in 0..limit {
            self.step();
            if done(self) {
                return;
            }
        }
        panic!("not within {limit} periods: {what}");
    }

    pub fn read(&mut self) {
        let update = self.port.updates.wait().expect("the cycle is running");
        self.state = Some(update.state.clone());
        for event in update.events {
            match event {
                Event::Outcome {
                    id,
                    outcome,
                    period,
                } => assert!(
                    self.outcomes.insert(id, (outcome, period)).is_none(),
                    "two outcomes for command {id}"
                ),
                Event::Changed { target, value, .. } => self.changes.push((target, value)),
                _ => {}
            }
        }
    }

    pub fn send(&mut self, name: &str, value: Value) -> CommandId {
        let target = self
            .port
            .description
            .target(name)
            .unwrap_or_else(|| panic!("no target {name}"));
        self.next_id += 1;
        self.port
            .commands
            .submit(Command {
                id: self.next_id,
                target,
                value,
            })
            .expect("queue has room");
        self.next_id
    }

    /// Sends a command and steps until its outcome is there: one period for a refusal, one
    /// more for the exchange that carries an accepted command.
    pub fn command(&mut self, name: &str, value: Value) -> Option<Outcome> {
        let id = self.send(name, value);
        for _ in 0..2 {
            self.step();
            if self.outcome(id).is_some() {
                break;
            }
        }
        self.outcome(id)
    }

    pub fn outcome(&self, id: CommandId) -> Option<Outcome> {
        self.outcomes.get(&id).map(|(outcome, _)| *outcome)
    }

    pub fn reading(&self, name: &str) -> Reading {
        let target = self.port.description.target(name).unwrap();
        self.state.as_ref().expect("stepped at least once").readings[usize::from(target)]
    }

    /// What the axis of this name reports, put together from its group's members.
    pub fn axis(&self, name: &str) -> AxisReading {
        let group = self.port.description.group(name);
        let members = &group.unwrap_or_else(|| panic!("no group {name}")).members;
        let state = self.state.as_ref().expect("stepped at least once");
        let readings = members.iter().map(|(role, of)| (*role, state.readings[usize::from(*of)]));
        AxisReading::gathered(readings, state.period)
    }

    /// The function block of this name, as an outcome names it.
    pub fn function(&self, name: &str) -> FunctionId {
        let functions = &self.port.description.functions;
        let index = functions.iter().position(|function| function.name == name);
        index.unwrap_or_else(|| panic!("no function {name}")) as FunctionId
    }

    /// Every value the change events reported for a target so far, in order.
    pub fn changes(&self, name: &str) -> Vec<Value> {
        let target = self.port.description.target(name).unwrap();
        self.changes
            .iter()
            .filter(|(changed, _)| *changed == target)
            .map(|(_, value)| *value)
            .collect()
    }

    /// How often a digital signal was reported true and false so far.
    pub fn edges(&self, name: &str) -> (usize, usize) {
        let changes = self.changes(name);
        let count = |level: bool| {
            changes
                .iter()
                .filter(|value| **value == Value::Digital(level))
                .count()
        };
        (count(true), count(false))
    }

    /// Runs one period and returns how many allocations its step made. The test binary must
    /// install [`CountingAllocator`] as its global allocator.
    pub fn step_counting_allocations(&mut self) -> u64 {
        self.mailbox.serve_pending();
        let allocations = count_allocations(|| self.cycle.step(0));
        self.read();
        allocations
    }
}

/// Runs `run` and returns how many allocations it made on this thread. The test binary must
/// install [`CountingAllocator`] as its global allocator.
pub fn count_allocations(run: impl FnOnce()) -> u64 {
    let before = ALLOCATIONS.with(Cell::get);
    COUNTING.with(|on| on.set(true));
    run();
    COUNTING.with(|on| on.set(false));
    ALLOCATIONS.with(Cell::get) - before
}

/// Counts the allocations of the thread that asks for it, only while it asks.
pub struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

// The one place the crate needs it: an allocator can only be written as `unsafe`.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// A simulated ring from simulated devices in ring order.
#[macro_export]
macro_rules! ring {
    ($($device:expr),* $(,)?) => {
        vec![$(Box::new($device) as Box<dyn $crate::SimDevice>),*]
    };
}
