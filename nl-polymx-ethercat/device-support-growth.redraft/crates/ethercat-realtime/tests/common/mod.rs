#![allow(dead_code)]

use ethercat_port::{Command, CommandId, Event, Outcome, Port, State, Value};
use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_realtime::{
    Cycle, Machine, Parts, RealtimeConfig, SimBus, SimDevice, SimHandle, Started, build,
};
use std::collections::HashMap;

pub const CLAMP: &str = include_str!("../machines/clamp.toml");

pub fn parts() -> Parts {
    Parts::new().device(Terminals)
}

/// A simulated terminal for every device the machine file declares.
pub fn terminals(machine: &Machine) -> Vec<Box<dyn SimDevice>> {
    machine
        .devices
        .iter()
        .map(|device| Box::new(SimTerminal::new(&device.model)) as Box<dyn SimDevice>)
        .collect()
}

pub const EL2008: u16 = 2;
pub const EL4002: u16 = 3;

/// A cycle on a simulated ring, stepped by the test, with its port read after every step.
pub struct Rig {
    pub cycle: Cycle<SimBus>,
    pub port: Port,
    pub sim: SimHandle,
    pub state: Option<State>,
    pub outcomes: HashMap<CommandId, (Outcome, u64)>,
    /// Every change event so far: target, value, period.
    pub changed: Vec<(ethercat_port::TargetId, Value, u64)>,
    next_id: CommandId,
}

impl Rig {
    pub fn new(machine: &str, parts: &Parts) -> Rig {
        Rig::with_config(machine, parts, &RealtimeConfig::default())
    }

    pub fn with_config(machine: &str, parts: &Parts, config: &RealtimeConfig) -> Rig {
        let machine = Machine::parse(machine).unwrap();
        let (bus, sim) = SimBus::with_ring(terminals(&machine), machine.period);
        let Started { cycle, port, .. } = build(machine, bus, parts, config).unwrap();
        Rig {
            cycle,
            port,
            sim,
            state: None,
            outcomes: HashMap::new(),
            changed: Vec::new(),
            next_id: 0,
        }
    }

    pub fn from_parts(cycle: Cycle<SimBus>, port: Port, sim: SimHandle) -> Rig {
        Rig {
            cycle,
            port,
            sim,
            state: None,
            outcomes: HashMap::new(),
            changed: Vec::new(),
            next_id: 0,
        }
    }

    /// Sets what the field wiring presents to an input channel of a simulated terminal.
    pub fn set_input(&self, position: u16, channel: u8, level: bool) {
        self.sim
            .with_device::<SimTerminal, _>(position, |terminal| terminal.set_input(channel, level));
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
                Event::Changed {
                    target,
                    value,
                    period,
                } => self.changed.push((target, value, period)),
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

    pub fn outcome(&self, id: CommandId) -> Option<Outcome> {
        self.outcomes.get(&id).map(|(outcome, _)| *outcome)
    }

    pub fn reading(&self, name: &str) -> ethercat_port::Reading {
        let target = self.port.description.target(name).unwrap();
        self.state.as_ref().expect("stepped at least once").readings[usize::from(target)]
    }

    /// Every value the change events reported for a target so far, in order.
    pub fn changes(&self, name: &str) -> Vec<Value> {
        let target = self.port.description.target(name).unwrap();
        self.changed
            .iter()
            .filter(|(changed, ..)| *changed == target)
            .map(|(_, value, _)| *value)
            .collect()
    }

    /// The period of every change event for a target so far.
    pub fn change_periods(&self, name: &str) -> Vec<u64> {
        let target = self.port.description.target(name).unwrap();
        self.changed
            .iter()
            .filter(|(changed, ..)| *changed == target)
            .map(|(.., period)| *period)
            .collect()
    }

    pub fn rule(&self, name: &str) -> u16 {
        self.port
            .description
            .rules
            .iter()
            .position(|rule| rule.name == name)
            .unwrap() as u16
    }
}
