#![allow(dead_code)]

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_machine_file::{Families, Machine};
use ethercat_port::{
    Command, CommandId, Event, FunctionId, Outcome, Port, Reason, State, TargetInfo, Value, bus_target,
};
use ethercat_realtime::{
    Config, Cycle, MailboxServer, RealtimeConfig, SimBus, SimDevice, SimHandle, StartError, Started, WakeUp, build,
    functions,
};
use ethercat_testkit::SteppedClock;
use std::collections::HashMap;
use std::time::Duration;

pub const CLAMP: &str = include_str!("../machines/clamp.toml");

pub fn families() -> Families {
    Families::new().family(Terminals)
}

/// The devices and signals of a machine file, with no function block.
pub fn devices(machine: &str) -> Config {
    ethercat_machine_file::config(machine, &families()).unwrap()
}

/// The clamp's interlock.
pub const CLAMP_VALVES: &str = "ClampValves";
/// The clamp's client-held guard.
pub const KEEP_CLOSED: &str = "KeepClosed";

/// The clamp with its function blocks.
pub fn clamp() -> Config {
    let mut config = devices(CLAMP);
    functions::utility::mutually_exclusive(&mut config, CLAMP_VALVES, &["Close", "Open"]);
    functions::utility::held_guard(&mut config, KEEP_CLOSED, &[("Close", true), ("Closed", true)], &["Close", "Open"]);
    config
}

/// The clamp's file with `stated` stated as well, or in place of what the file has there.
pub fn clamp_stating(stated: &str) -> String {
    fn state(table: &mut toml::Table, stated: toml::Table) {
        for (key, value) in stated {
            match (table.get_mut(&key), value) {
                (Some(toml::Value::Table(table)), toml::Value::Table(stated)) => state(table, stated),
                (_, value) => drop(table.insert(key, value)),
            }
        }
    }
    let mut file: toml::Table = CLAMP.parse().unwrap();
    state(&mut file, stated.parse().expect("a row states TOML"));
    file.to_string()
}

/// The clamp's file without its coupler, so ring position 0 is declared by nothing.
pub fn clamp_without_its_coupler() -> String {
    let coupler = "[[device]]\nposition = 0\nmodel = \"EK1100\"\n";
    assert!(CLAMP.contains(coupler));
    CLAMP.replace(coupler, "")
}

/// The clamp's ring, simulated.
pub fn clamp_ring() -> Vec<Box<dyn SimDevice>> {
    families().simulated_ring(&Machine::parse(CLAMP).unwrap()).unwrap()
}

/// Each of `named` holds the words that one of the problems names, and there is no other one.
pub fn assert_each_is_named(problems: &[String], named: &[&str]) {
    assert_eq!(problems.len(), named.len(), "{problems:#?}");
    for words in named {
        let names_them = |problem: &&String| words.split(' ').all(|word| problem.contains(word));
        assert!(problems.iter().any(|problem| names_them(&problem)), "{words}: {problems:#?}");
    }
}

pub const EL2008: u16 = 2;
pub const EL4002: u16 = 3;

/// A cycle on a simulated ring, stepped by the test, with its port read after every step.
pub struct Rig {
    pub cycle: Cycle<SimBus>,
    /// The cycle's clock. Every step begins a period after the one before, and later after a
    /// [`stall`](Rig::stall).
    pub clock: SteppedClock,
    /// Carries out what was asked of it before every step, on the stepping thread.
    pub mailbox: MailboxServer<SimBus>,
    pub port: Port,
    pub sim: SimHandle,
    pub state: Option<State>,
    pub outcomes: HashMap<CommandId, (Outcome, u64)>,
    /// Every change event so far: target, value, period.
    pub changed: Vec<(ethercat_port::TargetId, Value, u64)>,
    next_id: CommandId,
}

impl Rig {
    /// A configuration of the clamp's devices on the clamp's ring.
    pub fn new(config: Config) -> Rig {
        Rig::start(config, clamp_ring(), &RealtimeConfig::default()).unwrap()
    }

    pub fn start(config: Config, ring: Vec<Box<dyn SimDevice>>, realtime: &RealtimeConfig) -> Result<Rig, StartError> {
        let (bus, sim) = SimBus::with_ring(ring, config.period());
        let Started { mut cycle, port, mailbox } = build(config, bus, realtime)?;
        let clock = SteppedClock::new();
        let timed_by = clock.clone();
        cycle.time_by(move || timed_by.now());
        Ok(Rig {
            cycle,
            clock,
            mailbox,
            port,
            sim,
            state: None,
            outcomes: HashMap::new(),
            changed: Vec::new(),
            next_id: 0,
        })
    }

    /// Sets what the field wiring presents to an input channel of a simulated terminal.
    pub fn set_input(&self, position: u16, channel: u8, level: bool) {
        self.sim.with_device::<SimTerminal, _>(position, |terminal| terminal.set_input(channel, level));
    }

    pub fn step(&mut self) {
        self.mailbox.serve_pending();
        self.step_with_the_mailbox_busy();
    }

    /// One period in which the mailbox thread is still at something it was given before.
    pub fn step_with_the_mailbox_busy(&mut self) {
        self.clock.pass(self.port.description.period);
        self.cycle.step(WakeUp::ON_TIME);
        self.read();
    }

    /// The server is late for its next period by this time, in which the devices hear nothing.
    pub fn stall(&self, time: Duration) {
        self.clock.pass(time);
        self.sim.pass_without_a_frame(time);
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
                Event::Outcome { id, outcome, period, .. } => {
                    assert!(self.outcomes.insert(id, (outcome, period)).is_none(), "two outcomes for command {id}")
                }
                Event::Changed { target, value, period, .. } => self.changed.push((target, value, period)),
                _ => {}
            }
        }
    }

    pub fn send(&mut self, name: &str, value: Value) -> CommandId {
        let target = self.port.description.target(name).unwrap_or_else(|| panic!("no target {name}"));
        self.next_id += 1;
        self.port.commands.submit(Command { id: self.next_id, target, value }).expect("queue has room");
        self.next_id
    }

    /// Submits the commands as one group; their ids in the order sent.
    pub fn send_group(&mut self, commands: &[(&str, Value)]) -> Vec<CommandId> {
        let group: Vec<Command> = commands
            .iter()
            .map(|(name, value)| {
                let target = self.port.description.target(name);
                self.next_id += 1;
                Command {
                    id: self.next_id,
                    target: target.unwrap_or_else(|| panic!("no target {name}")),
                    value: *value,
                }
            })
            .collect();
        self.port.commands.submit_all(&group).expect("queue has room");
        group.iter().map(|command| command.id).collect()
    }

    pub fn outcome(&self, id: CommandId) -> Option<Outcome> {
        self.outcomes.get(&id).map(|(outcome, _)| *outcome)
    }

    pub fn reading(&self, name: &str) -> ethercat_port::Reading {
        let target = self.port.description.target(name).unwrap();
        self.state.as_ref().expect("stepped at least once").readings[usize::from(target)]
    }

    pub fn described(&self, name: &str) -> &TargetInfo {
        let description = &self.port.description;
        &description.targets[usize::from(description.target(name).unwrap())]
    }

    /// Whether the server controlled the machine in the last period.
    pub fn in_control(&self) -> bool {
        self.reading(bus_target::CONTROL_LOSS).value == Value::Integer(0)
    }

    /// Every value the change events reported for a target so far, in order.
    pub fn changes(&self, name: &str) -> Vec<Value> {
        let target = self.port.description.target(name).unwrap();
        self.changed.iter().filter(|(changed, ..)| *changed == target).map(|(_, value, _)| *value).collect()
    }

    /// The period of every change event for a target so far.
    pub fn change_periods(&self, name: &str) -> Vec<u64> {
        let target = self.port.description.target(name).unwrap();
        self.changed.iter().filter(|(changed, ..)| *changed == target).map(|(.., period)| *period).collect()
    }

    /// The function block of this name, as an outcome names it.
    pub fn function(&self, name: &str) -> FunctionId {
        let functions = &self.port.description.functions;
        let index = functions.iter().position(|function| function.name == name);
        index.unwrap_or_else(|| panic!("no function {name}")) as FunctionId
    }

    /// Whether the command was refused by the `on_command` function of this name.
    pub fn refused_by(&self, id: CommandId, function: &str) -> bool {
        matches!(
            self.outcome(id),
            Some(Outcome::Rejected(Reason::Refused { function: by, .. })) if by == self.function(function)
        )
    }
}
