//! The machine of these tests: one axis behind the drive under test, stated in a machine file whole.

use crate::drives::DriveUnderTest;
use ethercat_devices_beckhoff::Terminals;
use ethercat_machine_file::{FunctionBlockTypes, LoadError};
use ethercat_realtime::{Config, DisableWhileMoving, RealtimeConfig, SimBus, SimDevice, SimHandle, StartError, build};
use ethercat_testkit::{Rig, ring};
use serde::Serialize;
use std::time::Duration;

/// The one axis, and where its drive is on the ring.
pub const AXIS: &str = "Axis";
pub const AT: u16 = 0;
pub const PERIOD: Duration = Duration::from_millis(10);

/// What a test changes of the machine file.
#[derive(Debug, Clone, Copy)]
pub enum Change {
    /// A `path = value` on each line, in place of what the file has there.
    State(&'static str),
    /// The path the file no longer has.
    Omit(&'static str),
}

/// A machine file, with everything a start needs until a test changes it. A path leads through its
/// keys, where `device.0` is the first device.
#[derive(Debug, Clone)]
pub struct Machine(toml::Table);

impl Machine {
    pub fn of<D: DriveUnderTest>() -> Machine {
        let limited = "limits.position = { min = 0, max = 500_000 }\n\
                       limits.speed.max = 100_000\n\
                       limits.acceleration.max = 500_000";
        let machine = format!(
            "machine = \"one axis\"\nperiod_us = {}\n\n[[device]]\nposition = {AT}\n{}\n\n\
             [signal.{AXIS}]\ndevice = {AT}\nkind = \"axis\"\n{limited}\n{}\n",
            PERIOD.as_micros(),
            D::DEVICE,
            D::SIGNAL
        );
        Machine(machine.parse().expect("the machine file reads"))
    }

    /// The table that holds the last key of a path, and that key.
    fn at<'a>(&mut self, path: &'a str) -> (&mut toml::Table, &'a str) {
        let (tables, key) = path.rsplit_once('.').expect("a path into a table");
        let mut keys = tables.split('.');
        let first = self.0.entry(keys.next().unwrap()).or_insert(toml::Table::new().into());
        let table = keys.fold(first, |table, key| match table {
            toml::Value::Array(entries) => {
                let place: usize = key.parse().expect("a place in the array");
                if place == entries.len() {
                    entries.push(toml::Table::new().into());
                }
                &mut entries[place]
            }
            table => table.as_table_mut().expect("a table").entry(key).or_insert(toml::Table::new().into()),
        });
        (table.as_table_mut().expect("a table"), key)
    }

    pub fn with(self, line: &str) -> Machine {
        let (path, value) = line.split_once(" = ").expect("`path = value`");
        let read: toml::Table = format!("value = {value}").parse().expect("a value");
        self.stating(path, &read["value"])
    }

    pub fn without(mut self, path: &str) -> Machine {
        let (table, key) = self.at(path);
        assert!(table.remove(key).is_some(), "the machine file has no {path}");
        self
    }

    pub fn changed(self, change: Change) -> Machine {
        match change {
            Change::State(lines) => lines.lines().fold(self, Machine::with),
            Change::Omit(path) => self.without(path),
        }
    }

    pub fn stating(mut self, path: &str, value: impl Serialize) -> Machine {
        let (table, key) = self.at(path);
        table.insert(key.to_owned(), toml::Value::try_from(value).expect("the value has a form in the file"));
        self
    }

    pub fn disabling_in_motion(self, does: DisableWhileMoving) -> Machine {
        let in_the_file = match does {
            DisableWhileMoving::Refuse => "refuse",
            DisableWhileMoving::StopFirst => "stop_first",
            DisableWhileMoving::AtOnce => "at_once",
        };
        self.stating("signal.Axis.disable_while_moving", in_the_file)
    }

    pub fn config<D: DriveUnderTest>(&self) -> Result<Config, StartError> {
        let families = D::families().family(Terminals);
        let file = ethercat_machine_file::Machine::parse(&self.0.to_string());
        let file = file.map_err(|LoadError(problems)| StartError::Config(problems))?;
        let mut config = file.config(&families);
        file.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
        Ok(config)
    }

    /// Two periods after its start.
    pub fn started<D: DriveUnderTest>(&self, ring: Vec<Box<dyn SimDevice>>) -> Result<Rig, StartError> {
        let mut rig = Rig::start(self.config::<D>()?, ring)?;
        rig.steps(2);
        Ok(rig)
    }

    /// Only built, so that the ring can be looked at also where the start fails.
    pub fn built<D: DriveUnderTest>(&self, drive: D::Simulated) -> (Result<(), StartError>, SimHandle) {
        let (bus, sim) = SimBus::with_ring(ring![drive], PERIOD);
        let built = self.config::<D>().and_then(|config| build(config, bus, &RealtimeConfig::default()));
        (built.map(drop), sim)
    }
}
