//! The cell on its simulated devices, stepped by the test, with a program that shows it is alive.
#![allow(dead_code)]

use ethercat_devices_axis::{ecomodul::SimEcomodul, ix7nh::SimIx7nh};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_machine_file::Machine;
use ethercat_port::{AxisCommand, AxisState, Outcome, Value};
use ethercat_testkit::Rig;
use plate_cell_server::{families, machine, ring_with_a_flipper};

pub const MACHINE: &str = include_str!("../../machine.toml");

/// Ring positions.
pub const LIGHTS: u16 = 10;
pub const SLED: u16 = 11;
/// The sled's drive counts so many per millimeter, and a light's so many per micrometer.
pub const PER_MM: f64 = 40330.0;
pub const PER_UM: f64 = 8.0;

pub const BEAT: &str = "Supervision.heartbeat";

pub struct Cell {
    pub rig: Rig,
    beats: bool,
    level: bool,
    since: u32,
}

pub fn file() -> Machine {
    Machine::parse(MACHINE).unwrap()
}

impl Cell {
    /// On the devices' own simulations: the test sets every input.
    pub fn with_inputs_of_the_test() -> Cell {
        let (file, families) = (file(), families());
        let ring = families.simulated_ring(&file).unwrap();
        Cell::on(Rig::new(machine(&file, &families).unwrap().0, ring))
    }

    /// On the ring `--sim` runs on, whose flipper follows its valves.
    pub fn with_a_flipper() -> Cell {
        let (file, families) = (file(), families());
        let ring = ring_with_a_flipper(&file, &families).unwrap();
        Cell::on(Rig::new(machine(&file, &families).unwrap().0, ring))
    }

    fn on(rig: Rig) -> Cell {
        let mut cell = Cell { rig, beats: true, level: false, since: 0 };
        cell.steps(3);
        cell
    }

    pub fn goes_quiet(&mut self) {
        self.beats = false;
    }

    pub fn beats_again(&mut self) {
        self.beats = true;
    }

    pub fn step(&mut self) {
        self.since += 1;
        if self.beats && self.since >= 5 {
            (self.level, self.since) = (!self.level, 0);
            self.rig.send(BEAT, Value::Boolean(self.level));
        }
        self.rig.step();
    }

    pub fn steps(&mut self, count: usize) {
        (0..count).for_each(|_| self.step());
    }

    pub fn until(&mut self, what: &str, limit: usize, mut done: impl FnMut(&Cell) -> bool) {
        for _ in 0..limit {
            if done(self) {
                return;
            }
            self.step();
        }
        panic!("not within {limit} periods: {what}");
    }

    /// What came of it, a period after it was sent at most.
    pub fn told(&mut self, target: &str, value: Value) -> Outcome {
        let id = self.rig.send(target, value);
        self.steps(2);
        self.rig.outcome(id).expect("an outcome")
    }

    pub fn set(&mut self, output: &str, on: bool) -> bool {
        self.told(output, Value::Boolean(on)) == Outcome::Applied
    }

    pub fn write(&mut self, output: &str, amount: f64) -> bool {
        self.told(output, Value::Float(Some(amount))) == Outcome::Applied
    }

    pub fn axis(&mut self, axis: &str, command: AxisCommand) -> bool {
        self.told(axis, Value::AxisCommand(command)) == Outcome::Applied
    }

    pub fn to(&mut self, axis: &str, position: f64) -> bool {
        self.axis(axis, AxisCommand::MoveTo { position, direction: None })
    }

    pub fn on_now(&self, level: &str) -> bool {
        self.rig.reading(level).value == Value::Boolean(true)
    }

    pub fn state(&self, axis: &str) -> AxisState {
        match self.rig.reading(axis).value {
            Value::Axis(state) => state,
            other => panic!("{other:?}"),
        }
    }

    pub fn amount(&self, name: &str) -> f64 {
        self.rig.reading(name).value.float().unwrap()
    }

    pub fn input(&self, position: u16, channel: u8, level: bool) {
        self.rig.sim.with_device::<SimTerminal, _>(position, |terminal| terminal.set_input(channel, level));
    }

    pub fn flipper_switches(&self, up: bool, down: bool) {
        self.input(1, 6, up);
        self.input(1, 7, down);
    }

    pub fn sled<R>(&self, look: impl FnOnce(&mut SimIx7nh) -> R) -> R {
        self.rig.sim.with_device(SLED, look)
    }

    pub fn lights<R>(&self, look: impl FnOnce(&mut SimEcomodul) -> R) -> R {
        self.rig.sim.with_device(LIGHTS, look)
    }

    pub fn homed(&mut self, axis: &str) {
        assert!(self.axis(axis, AxisCommand::Enable));
        self.until("the axis is on", 100, |cell| cell.state(axis) == AxisState::NotHomed);
        assert!(self.axis(axis, AxisCommand::Home));
        self.until("the axis is homed", 2000, |cell| cell.state(axis) == AxisState::Idle);
    }

    pub fn stands(&mut self, axis: &str) {
        self.until("the axis stands", 10_000, |cell| cell.state(axis) != AxisState::Moving);
    }

    pub fn goes_to(&mut self, axis: &str, position: f64) {
        assert!(self.to(axis, position), "{axis} to {position}");
        self.stands(axis);
        let at = self.amount(&format!("{axis}.position"));
        assert!((at - position).abs() <= 1.0, "{axis} is at {at}, sent to {position}");
    }
}
