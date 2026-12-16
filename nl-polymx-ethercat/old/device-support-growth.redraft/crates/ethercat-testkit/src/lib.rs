//! What a device crate's tests need: a cycle on a simulated ring that the test steps, and a
//! counter for allocations on the stepping thread.

use ethercat_port::{Command, CommandId, Event, Outcome, Port, Reading, State, TargetId, Value};
pub use ethercat_realtime::SimDevice;
use ethercat_realtime::{
    Cycle, Machine, Parts, RealtimeConfig, SimBus, SimHandle, StartError, Started, build,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;

/// A cycle on a simulated ring, stepped by the test, with its port read after every step.
pub struct Rig {
    pub cycle: Cycle<SimBus>,
    pub port: Port,
    pub sim: SimHandle,
    pub state: Option<State>,
    pub outcomes: HashMap<CommandId, (Outcome, u64)>,
    /// Every change event so far, in order.
    pub changes: Vec<(TargetId, Value)>,
    next_id: CommandId,
}

impl Rig {
    /// A machine on the simulated ring the test built. Panics when it doesn't start.
    pub fn new(machine: &str, ring: Vec<Box<dyn SimDevice>>, parts: &Parts) -> Rig {
        Rig::start(machine, ring, parts).expect("the machine starts")
    }

    pub fn start(
        machine: &str,
        ring: Vec<Box<dyn SimDevice>>,
        parts: &Parts,
    ) -> Result<Rig, StartError> {
        let machine = Machine::parse(machine).expect("the machine file loads");
        let (bus, sim) = SimBus::with_ring(ring, machine.period);
        let Started { cycle, port, .. } = build(machine, bus, parts, &RealtimeConfig::default())?;
        Ok(Rig {
            cycle,
            port,
            sim,
            state: None,
            outcomes: HashMap::new(),
            changes: Vec::new(),
            next_id: 0,
        })
    }

    pub fn step(&mut self) {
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

    pub fn rule(&self, name: &str) -> u16 {
        self.port
            .description
            .rules
            .iter()
            .position(|rule| rule.name == name)
            .unwrap() as u16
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

    /// How often a condition was reported raised and cleared so far.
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
        let before = ALLOCATIONS.with(Cell::get);
        COUNTING.with(|on| on.set(true));
        self.cycle.step(0);
        COUNTING.with(|on| on.set(false));
        self.read();
        ALLOCATIONS.with(Cell::get) - before
    }
}

/// Counts the allocations of the thread that asks for it, only while it asks.
pub struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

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
