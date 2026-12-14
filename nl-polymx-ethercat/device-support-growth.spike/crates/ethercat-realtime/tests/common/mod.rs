#![allow(dead_code)]

use ethercat_port::{Command, CommandId, Event, Outcome, Port, State, Value};
use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_realtime::{
    Cycle, Devices, Machine, RealtimeConfig, RuleKinds, SimBus, SimHandle, Started, build,
};
use std::collections::HashMap;

pub const CLAMP: &str = include_str!("../machines/clamp.toml");

pub fn devices() -> Devices {
    Devices::new().with(Terminals)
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
    pub conditions: Vec<(&'static str, bool)>,
    next_id: CommandId,
}

impl Rig {
    pub fn new(machine: &str, kinds: &RuleKinds) -> Rig {
        Rig::with_config(machine, kinds, &RealtimeConfig::default())
    }

    pub fn with_config(machine: &str, kinds: &RuleKinds, config: &RealtimeConfig) -> Rig {
        let machine = Machine::parse(machine).unwrap();
        let devices = devices();
        let (bus, sim) = SimBus::new(&machine, &devices).unwrap();
        let Started { cycle, port, .. } = build(machine, bus, &devices, kinds, config).unwrap();
        Rig {
            cycle,
            port,
            sim,
            state: None,
            outcomes: HashMap::new(),
            conditions: Vec::new(),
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
            conditions: Vec::new(),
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
                Event::Condition { code, raised, .. } => self.conditions.push((code, raised)),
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

    pub fn rule(&self, name: &str) -> u16 {
        self.port
            .description
            .rules
            .iter()
            .position(|rule| rule.name == name)
            .unwrap() as u16
    }
}
