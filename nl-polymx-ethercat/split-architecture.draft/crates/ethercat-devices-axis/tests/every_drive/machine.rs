//! The machine of these tests, stated in a machine file whole: one axis behind the drive under test,
//! and beside it an input, which is no axis, and a level.

use crate::drives::{DriveUnderTest, Ix7nh};
use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_machine_file::{FunctionBlockTypes, LoadError};
use ethercat_port::{AxisCommand, AxisState, Outcome, Reason, Value};
use ethercat_realtime::{Config, DisableWhileMoving, RealtimeConfig, SimBus, SimDevice, SimHandle, StartError, build};
use ethercat_testkit::{Rig, ring};
use serde::Serialize;
use std::time::Duration;

/// The drive behind the axis where a rule is the cycle's or a function block's, whatever the drive.
pub type OneDrive = Ix7nh;

/// The one axis, and where its drive is on the ring.
pub const AXIS: &str = "Axis";
pub const AT: u16 = 0;
/// Where the terminal of the input is.
pub const ANOTHER_AT: u16 = 1;
/// The level, which no device has.
pub const BESIDE: &str = "Beside";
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
             [[device]]\nposition = {ANOTHER_AT}\nmodel = \"EL1008\"\n\n\
             [signal.Input]\ndevice = {ANOTHER_AT}\nchannel = 0\n\n\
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
            toml::Value::Array(entries) => &mut entries[key.parse::<usize>().expect("a place in the array")],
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

    /// What the file states at a path, where that is a number.
    pub fn number(&self, path: &str) -> Option<f64> {
        let mut file = self.clone();
        let (table, key) = file.at(path);
        let stated = table.get(key)?;
        stated.as_float().or(stated.as_integer().map(|number| number as f64))
    }

    pub fn config<D: DriveUnderTest>(&self) -> Result<Config, StartError> {
        let families = D::families().family(Terminals);
        let file = ethercat_machine_file::Machine::parse(&self.0.to_string());
        let file = file.map_err(|LoadError(problems)| StartError::Config(problems))?;
        let mut config = file.config(&families);
        config.virtual_signal(BESIDE, false).client_writable();
        file.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
        Ok(config)
    }

    /// Two periods after its start.
    pub fn started<D: DriveUnderTest>(&self, drive: D::Simulated) -> Result<Rig, StartError> {
        self.started_with::<D>(drive, |_| ())
    }

    /// With function blocks that the test writes in code.
    pub fn started_with<D: DriveUnderTest>(
        &self,
        drive: D::Simulated,
        add_blocks: impl FnOnce(&mut Config),
    ) -> Result<Rig, StartError> {
        let mut config = self.config::<D>()?;
        add_blocks(&mut config);
        let mut rig = Rig::start(config, ring(drive))?;
        rig.steps(2);
        Ok(rig)
    }

    /// Only built, so that the ring can be looked at also where the start fails.
    pub fn built<D: DriveUnderTest>(&self, drive: D::Simulated) -> (Result<(), StartError>, SimHandle) {
        let (bus, sim) = SimBus::with_ring(ring(drive), PERIOD);
        let built = self.config::<D>().and_then(|config| build(config, bus, &RealtimeConfig::default()));
        (built.map(drop), sim)
    }

    pub fn homed<D: DriveUnderTest>(&self) -> Rig {
        self.homed_with::<D>(|_| ())
    }

    pub fn homed_with<D: DriveUnderTest>(&self, add_blocks: impl FnOnce(&mut Config)) -> Rig {
        let mut rig = self.started_with::<D>(D::simulated(20), add_blocks).expect("the machine starts");
        homes(&mut rig);
        rig
    }
}

fn ring(drive: impl SimDevice) -> Vec<Box<dyn SimDevice>> {
    ring![drive, SimTerminal::new("EL1008")]
}

/// The first object every drive is sent.
pub fn controlword(sent: &[u8]) -> u16 {
    u16::from_le_bytes([sent[0], sent[1]])
}

// -- its axis --

pub fn command(rig: &mut Rig, command: AxisCommand) -> Option<Outcome> {
    rig.command(AXIS, Value::AxisCommand(command))
}

#[track_caller]
pub fn commanded(rig: &mut Rig, given: AxisCommand) {
    assert_eq!(command(rig, given), Some(Outcome::Applied), "{given:?}");
}

/// Writes one of the settings of its moves.
#[track_caller]
pub fn set(rig: &mut Rig, setting: &str, amount: f64) {
    let written = rig.command(&format!("{AXIS}.{setting}"), Value::Float(Some(amount)));
    assert_eq!(written, Some(Outcome::Applied), "{setting}");
}

pub fn move_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo { position: position.into(), direction: None }
}

/// More periods than any motion of these tests takes.
const COMES_TO_REST_WITHIN: usize = 5000;

/// Until it neither moves nor homes.
pub fn comes_to_rest(rig: &mut Rig) {
    rig.step_until("the axis stands", COMES_TO_REST_WITHIN, |rig| {
        !matches!(rig.axis(AXIS).state, AxisState::Moving | AxisState::Homing)
    });
}

/// Switches the axis on and homes it.
pub fn homes(rig: &mut Rig) {
    commanded(rig, AxisCommand::Enable);
    rig.step_until("the axis is on", 100, |rig| rig.axis(AXIS).state != AxisState::Disabled);
    commanded(rig, AxisCommand::Home);
    comes_to_rest(rig);
    assert_eq!(rig.axis(AXIS).state, AxisState::Idle);
}

/// Whether the function block of this name refused a command.
pub fn refused_by(rig: &Rig, block: &str, outcome: Option<Outcome>) -> bool {
    matches!(outcome, Some(Outcome::Rejected(Reason::Refused { function, .. })) if function == rig.function(block))
}

/// Until the axis goes at `speed` or faster, whichever way.
pub fn goes(rig: &mut Rig, speed: i32) {
    rig.step_until("the axis picks up speed", 500, |rig| rig.axis(AXIS).speed.abs() >= speed);
}
