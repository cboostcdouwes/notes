//! The machine file: which devices sit where on the ring, the named signals wired to them, and
//! the function blocks of the types the machine's `main` lists; and the utility that turns one
//! into the [`Config`] the realtime part takes. A machine's `main` reads its file here, makes
//! the configuration of its devices and signals, adds the function blocks it writes itself,
//! then those the file names, and starts.
//!
//! A signal's `active_low` is the machine's wiring, not its device's: the utility attaches it to
//! the signal as a conversion, and the device's driver never sees it. The same holds for what
//! a signal's table states of the machine's mechanics: a `scale`, `limits`, and an axis's setup.
//!
//! What a device's table and a signal's table hold beyond the fields below is the device
//! model's own: its [`Factory::Config`] and [`Factory::Wiring`], read with their `Deserialize`.
//! [`Families`] lists the device models a file may name.
//!
//! A `[function.<name>]` table is one function block: its `type`, and that type's keys.
//! [`FunctionBlockTypes`] lists the types a file may name. A block is still code; the file says
//! which type, under what name, on which signals.
//!
//! An `[abstraction.<name>]` table is for the machine's own server, which reads what it needs of it
//! ([`Machine::abstractions`]). A server that makes no abstractions refuses a file with one.
//!
//! What is the machine's and not the computer's beside that: `[realtime]`, the sizes of the
//! realtime part's queues and when control of the machine is lost, and `[clients]`, how long
//! clients may keep things waiting. A key left out keeps the value the code has.
//!
//! With the feature `simulated-ring`, [`Families`] also makes a file's simulated ring
//! (`simulated_ring.rs`). A build without the feature holds nothing of that.

#![forbid(unsafe_code)]

mod reference;
#[cfg_attr(not(feature = "simulated-ring"), path = "no_simulated_ring.rs")]
mod simulated_ring;

pub use reference::reference;
use reference::unknown_keys;
pub use simulated_ring::*;

use ethercat_port::{Limits, Quantity, TargetKind, Value};
use ethercat_realtime::functions::utility;
use ethercat_realtime::{AxisSetup, Config, Conversion, Factory, Inverted, Points, RealtimeConfig, Scale};
use indexmap::IndexMap;
use schemars::{JsonSchema, Schema, schema_for};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::num::NonZeroUsize;
use std::num::{NonZeroI32, NonZeroU32};
use std::path::Path;
use std::time::Duration;

/// Reads the machine file at `path` into a configuration of its devices and signals.
pub fn load(path: &Path, families: &Families) -> Result<Config, LoadError> {
    Ok(Machine::load(path)?.config(families))
}

/// Reads a machine file's text into a configuration of its devices and signals.
pub fn config(text: &str, families: &Families) -> Result<Config, LoadError> {
    Ok(Machine::parse(text)?.config(families))
}

/// A machine file, checked as far as it can be without knowing any device model.
#[derive(Debug, Clone)]
pub struct Machine {
    pub name: String,
    pub period: Duration,
    /// The file's `allow_undeclared_devices`: the file may leave ring positions out, and the
    /// devices there stay in PRE-OP. For a test bench; a machine's own file declares its whole
    /// ring.
    pub allow_undeclared_devices: bool,
    /// In ring order. Every device on the ring is declared, couplers included, unless
    /// `allow_undeclared_devices` is set.
    pub devices: Vec<DeviceEntry>,
    /// In file order.
    pub signals: Vec<Signal>,
    /// The file's `[function.<name>]` tables, in file order.
    pub functions: Vec<FunctionBlock>,
    /// The file's `[abstraction.<name>]` tables as they are written.
    pub abstraction: toml::Table,
    /// The file's `[realtime]` table.
    pub realtime: StatedRealtime,
    /// The file's `[clients]` table.
    pub client_limits: StatedClientLimits,
}

/// The keys at the top of the file and its tables.
// The tables of the devices, the signals and the function blocks are read one by one, so that a problem
// in one hides none of another.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct File {
    /// The machine's name.
    machine: String,
    /// The period of the cycle, in microseconds.
    period_us: u64,
    /// The file may leave ring positions out, and the devices there stay in PRE-OP. For a test bench; a
    /// machine's own file declares its whole ring.
    #[serde(default)]
    allow_undeclared_devices: bool,
    #[schemars(skip)]
    #[serde(default)]
    device: Vec<toml::Table>,
    #[schemars(skip)]
    #[serde(default)]
    signal: IndexMap<String, toml::Table>,
    #[schemars(skip)]
    #[serde(default)]
    function: IndexMap<String, toml::Table>,
    #[schemars(skip)]
    #[serde(default)]
    abstraction: toml::Table,
    #[serde(default)]
    realtime: StatedRealtime,
    #[serde(default)]
    clients: StatedClientLimits,
}

/// A function block: its `type`, and the keys of that type. The blocks run in the order of the file,
/// and the last has the last word.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
pub struct FunctionBlock {
    #[serde(skip)]
    pub name: String,
    /// One of the types below, or one the machine's own server adds.
    #[serde(rename = "type")]
    pub block_type: String,
    /// The rest of the table: the type's keys.
    #[schemars(skip)]
    #[serde(flatten)]
    pub keys: toml::Table,
}

/// The sizes of the realtime part's queues, and when control of the machine is lost. What is left out
/// keeps the server's own value.
// `None` where the file states nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatedRealtime {
    /// How many commands one period takes: the size of the command queue.
    pub max_commands_per_period: Option<NonZeroUsize>,
    /// For how many periods the front end may fall behind before readings are lost.
    pub max_unprocessed_periods: Option<NonZeroUsize>,
    /// How many reads and writes of devices' objects may wait.
    pub mailbox_requests: Option<NonZeroUsize>,
    /// How long after the last whole exchange with the ring every output goes back to its start value and
    /// every axis is stopped and switched off.
    pub control_lost_after_ms: Option<u64>,
}

/// How long clients may keep things waiting. What is left out keeps the server's own value.
// `None` where the file states nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatedClientLimits {
    /// How many readings a client may leave unread of what it follows with one call.
    pub unread: Option<usize>,
    /// How long a command waits for room in the command queue.
    pub queue_wait_ms: Option<u64>,
}

/// A device on the ring, couplers included, with the keys of its model.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
pub struct DeviceEntry {
    /// Its place in the order of the cable, from 0.
    pub position: u16,
    /// One of the models below, or one the machine's own server adds.
    pub model: String,
    /// The group a front end shows the device's signals and its own targets in, where a signal
    /// has none of its own.
    pub group: Option<String>,
    /// The rest of the table: the model's configuration.
    #[schemars(skip)]
    #[serde(flatten)]
    pub config: toml::Table,
}

/// A signal of a device, with the keys of the device's model.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
pub struct Signal {
    #[serde(skip)]
    pub name: String,
    /// The ring position of its device.
    pub device: u16,
    /// When given it must be the kind the device declares for the signal.
    pub kind: Option<String>,
    /// Which signals a front end shows together.
    pub group: Option<String>,
    /// The signal is true when its wire is low. For a boolean signal, read or driven.
    #[serde(default)]
    pub active_low: bool,
    /// What holds for an axis because of how the machine is built. The machine's code can add to
    /// it before it calls [`Machine::config`].
    #[serde(flatten)]
    pub setup: AxisSetup,
    /// The unit the signal is shown in, and what of it the device's numbers stand for. For an
    /// axis, a measurement or a number.
    #[schemars(with = "Option<ScaleKeys>")]
    pub scale: Option<StatedScale>,
    /// `limits.position = { min = 0, max = 1207 }`, one key per quantity, in the unit the signal is
    /// shown in, both ends included; an end that is left out is open. An axis has a `position`,
    /// `speed`, `acceleration` and `torque`, a number that is written a `value`.
    #[serde(default)]
    pub limits: IndexMap<Quantity, Limits>,
    /// The rest of the table: what wires the signal to its device.
    #[schemars(skip)]
    #[serde(flatten)]
    pub config: toml::Table,
}

/// A signal's `scale`, in one of its two forms.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "ScaleKeys")]
pub enum StatedScale {
    /// `{ unit = "um", device = 40330, units = 1000 }`: so many of the device's units per so many
    /// of the signal's unit, `units` being 1 where it is left out. A negative `device` is a
    /// device that counts the other way round.
    Ratio(Scale),
    /// `{ unit = "%", points = [[0, 100], [32767, 35]] }`: the device's number and the value it
    /// stands for, straight between two points. For a number only: an axis takes a ratio.
    Points(Points),
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ScaleKeys {
    /// The unit the signal is shown in.
    unit: String,
    /// So many of the device's units stand for `units` of the signal's. Negative for a device that counts
    /// the other way round.
    device: Option<NonZeroI32>,
    /// 1 where it is left out.
    units: Option<NonZeroU32>,
    /// In place of `device`, for a number and not for an axis: `[[0, 100], [32767, 35]]`, the device's
    /// number and the value it stands for, straight between two points.
    points: Option<Vec<[f64; 2]>>,
}

impl TryFrom<ScaleKeys> for StatedScale {
    type Error = String;

    fn try_from(keys: ScaleKeys) -> Result<StatedScale, String> {
        let ScaleKeys { unit, device, units, points } = keys;
        match (device, units, points) {
            (Some(device), units, None) => {
                Ok(StatedScale::Ratio(Scale::ratio(device, units.unwrap_or(NonZeroU32::MIN), &unit)))
            }
            (None, None, Some(points)) => {
                Points::new(&points, &unit).map(StatedScale::Points).map_err(|problem| format!("`points`: {problem}"))
            }
            _ => Err("a scale needs either `device`, with `units` or without, or `points`".to_owned()),
        }
    }
}

impl StatedScale {
    fn conversion(&self) -> &dyn Conversion<f64> {
        match self {
            StatedScale::Ratio(scale) => scale,
            StatedScale::Points(points) => points,
        }
    }
}

impl Conversion<f64> for StatedScale {
    fn from_device(&self, device: f64) -> f64 {
        self.conversion().from_device(device)
    }

    fn to_device(&self, value: f64) -> f64 {
        self.conversion().to_device(value)
    }

    fn unit(&self) -> Option<&str> {
        self.conversion().unit()
    }
}

/// Every problem found in a machine file, so one edit fixes them all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("machine file has {} problem(s): {}", .0.len(), .0.join("; "))]
pub struct LoadError(pub Vec<String>);

/// A device family as the file's tables reach it.
trait Family: Send + Sync + Simulated {
    fn models(&self) -> Vec<&'static str>;

    /// Reads the device's table and its signals' tables into the family's own types and adds
    /// the device to the configuration, or keeps the problems there.
    fn add(&self, config: &mut Config, device: &DeviceEntry, signals: &[&Signal]);

    /// What the family's part of a device's table and of a signal's table holds.
    fn keys(&self) -> [Schema; 2];
}

fn read<C: DeserializeOwned>(table: &toml::Table) -> Result<C, String> {
    toml::Value::Table(table.clone()).try_into().map_err(|error: toml::de::Error| error.to_string())
}

impl<F> Family for F
where
    F: Factory + Clone + Simulated,
    F::Config: DeserializeOwned + JsonSchema,
    F::Wiring: DeserializeOwned + JsonSchema,
{
    fn models(&self) -> Vec<&'static str> {
        Factory::models(self)
    }

    fn keys(&self) -> [Schema; 2] {
        [schema_for!(F::Config), schema_for!(F::Wiring)]
    }

    fn add(&self, config: &mut Config, device: &DeviceEntry, signals: &[&Signal]) {
        let [device_keys, signal_keys] = self.keys();
        let mut problems = unknown_keys(&device.config, [&schema_for!(DeviceEntry), &device_keys]);
        // A table with an unknown key is not read further: that would name the key again.
        let table = problems.is_empty().then(|| read::<F::Config>(&device.config));
        let table = table.and_then(|table| table.map_err(|problem| problems.push(problem)).ok());
        let mut wired = Vec::new();
        let every_signals_keys = schema_for!(Signal);
        for signal in signals {
            let unknown = unknown_keys(&signal.config, [&every_signals_keys, &signal_keys]);
            if !unknown.is_empty() {
                problems.extend(unknown.iter().map(|problem| format!("{}: {problem}", signal.name)));
                continue;
            }
            match read::<F::Wiring>(&signal.config) {
                Ok(wiring) => wired.push(ethercat_realtime::Signal {
                    name: signal.name.clone(),
                    kind: signal.kind.clone(),
                    wiring,
                }),
                Err(problem) => problems.push(format!("{}: {problem}", signal.name)),
            }
        }
        match table {
            Some(table) if problems.is_empty() => {
                config.device(device.position, &device.model, self.clone(), table, wired)
            }
            _ => config.problem_leaves_out(
                format_args!("position {} ({}): {}", device.position, device.model, problems.join("; ")),
                signals.iter().map(|signal| signal.name.as_str()),
            ),
        }
    }
}

/// The device families a machine file may name: every model of each.
#[derive(Default)]
pub struct Families {
    families: Vec<Box<dyn Family>>,
}

impl Families {
    pub fn new() -> Families {
        Families::default()
    }

    /// Lets machine files name the factory's models. The factory's configuration and wiring
    /// types are read from the file's tables; a device crate derives that behind its
    /// `machine-file` feature.
    pub fn family<F>(mut self, factory: F) -> Families
    where
        F: Factory + Clone + Simulated,
        F::Config: DeserializeOwned + JsonSchema,
        F::Wiring: DeserializeOwned + JsonSchema,
    {
        for model in Factory::models(&factory) {
            assert!(self.of(model).is_none(), "device model {model} is registered twice");
        }
        self.families.push(Box::new(factory));
        self
    }

    fn of(&self, model: &str) -> Option<&dyn Family> {
        self.families.iter().find(|family| family.models().contains(&model)).map(|family| &**family)
    }

    pub fn models(&self) -> Vec<&'static str> {
        self.families.iter().flat_map(|f| f.models()).collect()
    }
}

/// Adds one block of a type to the configuration, from the block's name and its keys.
type AddBlock = Box<dyn Fn(&mut Config, &str, &toml::Table) -> Result<(), String> + Send + Sync>;

struct BlockType {
    name: &'static str,
    keys: Schema,
    add: AddBlock,
}

/// The function block types a machine file may name. A machine's `main` builds the list: the
/// types every machine can use, and the machine's own.
#[derive(Default)]
pub struct FunctionBlockTypes {
    types: Vec<BlockType>,
}

impl FunctionBlockTypes {
    /// No type: a file that names a function block is refused.
    pub fn new() -> FunctionBlockTypes {
        FunctionBlockTypes::default()
    }

    /// The types the realtime crate's `functions::utility` has: `mutually_exclusive`
    /// ([`MutuallyExclusiveKeys`]), `held_guard` ([`HeldGuardKeys`]), `move_profile`
    /// ([`MoveProfileKeys`]) and `fallback` ([`FallbackKeys`]).
    pub fn every_machines() -> FunctionBlockTypes {
        FunctionBlockTypes::new()
            .block_type("mutually_exclusive", |config, name, keys: MutuallyExclusiveKeys| {
                let members: Vec<&str> = keys.members.iter().map(String::as_str).collect();
                utility::mutually_exclusive(config, name, &members);
            })
            .block_type("held_guard", |config, name, keys: HeldGuardKeys| {
                let require: Vec<(&str, bool)> =
                    keys.require.iter().map(|(signal, level)| (signal.as_str(), *level)).collect();
                let refuse: Vec<&str> = keys.refuse.iter().map(String::as_str).collect();
                utility::held_guard(config, name, &require, &refuse);
            })
            .block_type("move_profile", |config, name, keys: MoveProfileKeys| {
                utility::move_profile(config, name, &keys.axis);
            })
            .block_type("fallback", |config, name, keys: FallbackKeys| {
                let set: Vec<(&str, Value)> =
                    keys.set.iter().map(|(output, to)| (output.as_str(), (*to).into())).collect();
                let [hold, stop] =
                    [&keys.hold, &keys.stop].map(|names| names.iter().map(String::as_str).collect::<Vec<_>>());
                utility::fallback(config, name, Duration::from_millis(keys.quiet_ms), &set, &hold, &stop);
            })
    }

    /// Lets machine files name the type `name`. `add` adds one block of it to the
    /// configuration, from the block's name and the keys of its table, read into `K`: a `K`
    /// that refuses unknown fields makes a misspelt key a problem.
    pub fn block_type<K: DeserializeOwned + JsonSchema>(
        mut self,
        name: &'static str,
        add: impl Fn(&mut Config, &str, K) + Send + Sync + 'static,
    ) -> FunctionBlockTypes {
        assert!(self.of(name).is_none(), "function block type {name} is listed twice");
        let add = move |config: &mut Config, block: &str, keys: &toml::Table| {
            add(config, block, read::<K>(keys)?);
            Ok(())
        };
        self.types.push(BlockType { name, keys: schema_for!(K), add: Box::new(add) });
        self
    }

    fn of(&self, name: &str) -> Option<&AddBlock> {
        self.types.iter().find(|listed| listed.name == name).map(|listed| &listed.add)
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.types.iter().map(|listed| listed.name).collect()
    }
}

/// Refuses to switch an output on while another of its members is on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MutuallyExclusiveKeys {
    /// The outputs of which at most one is on.
    pub members: Vec<String>,
}

/// A guard a client applies and releases, which refuses commands in between.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HeldGuardKeys {
    /// `{ DoorClosed = true }`: the levels that must hold when a client applies the guard.
    #[serde(default)]
    pub require: IndexMap<String, bool>,
    /// The signals that take no command while it is applied.
    pub refuse: Vec<String>,
}

/// Moves of an axis that change speed on the way. A client sends the changes with each move. It comes
/// before a block that stops the same axis.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveProfileKeys {
    /// The axis it moves.
    pub axis: String,
}

/// What happens when no client toggles `<name>.heartbeat` any more. What it lists refuses commands until
/// the heartbeat is back. It comes last.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FallbackKeys {
    /// How long the heartbeat may keep one level, in milliseconds.
    pub quiet_ms: u64,
    /// `{ Valve = false, Light = 1000 }`: what outputs are set to.
    #[serde(default)]
    pub set: IndexMap<String, SetTo>,
    /// The outputs that keep what they have.
    #[serde(default)]
    pub hold: Vec<String>,
    /// The axes that are stopped.
    #[serde(default)]
    pub stop: Vec<String>,
}

/// An output's value as the file writes it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SetTo {
    Boolean(bool),
    Integer(i64),
    Float(f64),
}

impl From<SetTo> for Value {
    fn from(to: SetTo) -> Value {
        match to {
            SetTo::Boolean(level) => Value::Boolean(level),
            SetTo::Integer(number) => Value::Integer(number),
            SetTo::Float(number) => Value::Float(Some(number)),
        }
    }
}

impl Machine {
    pub fn load(path: &Path) -> Result<Machine, LoadError> {
        let text =
            std::fs::read_to_string(path).map_err(|error| LoadError(vec![format!("{}: {error}", path.display())]))?;
        Machine::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Machine, LoadError> {
        let file: File = toml::from_str(text).map_err(|error| LoadError(vec![error.to_string()]))?;
        let mut errors = Vec::new();

        if file.period_us == 0 {
            errors.push("period_us must be above 0".to_owned());
        }
        let entries = file.device.iter().enumerate();
        let mut devices: Vec<DeviceEntry> = entries
            .filter_map(|(index, table)| read_named(&format!("device entry {index}"), table, &mut errors))
            .collect();
        devices.sort_by_key(|device| device.position);
        for pair in devices.windows(2) {
            if pair[0].position == pair[1].position {
                errors.push(format!("device position {} is declared more than once", pair[0].position));
            }
        }
        let positions = devices.iter().enumerate();
        for (expected, device) in positions.filter(|_| !file.allow_undeclared_devices) {
            if usize::from(device.position) != expected {
                errors.push(format!(
                    "device positions must count up from 0 without gaps; found {} where {expected} belongs",
                    device.position
                ));
                break;
            }
        }

        let mut signals = Vec::new();
        for (name, table) in file.signal {
            let Some(signal) = read_named::<Signal>(&name, &table, &mut errors) else { continue };
            if !devices.iter().any(|device| device.position == signal.device) {
                errors.push(format!("{name}: no device at position {}", signal.device));
            }
            signals.push(Signal { name, ..signal });
        }

        let mut functions = Vec::new();
        for (name, table) in file.function {
            let block = read_named::<FunctionBlock>(&format!("function {name}"), &table, &mut errors);
            functions.extend(block.map(|block| FunctionBlock { name, ..block }));
        }

        if !errors.is_empty() {
            return Err(LoadError(errors));
        }
        Ok(Machine {
            name: file.machine,
            period: Duration::from_micros(file.period_us),
            allow_undeclared_devices: file.allow_undeclared_devices,
            devices,
            signals,
            functions,
            abstraction: file.abstraction,
            realtime: file.realtime,
            client_limits: file.clients,
        })
    }

    /// `given` with the queue sizes the file states in place of its own.
    pub fn realtime(&self, given: RealtimeConfig) -> RealtimeConfig {
        let stated = self.realtime;
        RealtimeConfig {
            max_commands_per_period: stated
                .max_commands_per_period
                .map_or(given.max_commands_per_period, NonZeroUsize::get),
            max_unprocessed_periods: stated
                .max_unprocessed_periods
                .map_or(given.max_unprocessed_periods, NonZeroUsize::get),
            mailbox_requests: stated.mailbox_requests.map_or(given.mailbox_requests, NonZeroUsize::get),
            ..given
        }
    }

    /// The group each signal is shown in, for the signals the file gives one: a signal's name
    /// with its `group`.
    pub fn display_groups(&self) -> Vec<(String, String)> {
        let grouped = self.signals.iter().filter_map(|signal| {
            let group = signal.group.clone()?;
            Some((signal.name.clone(), group))
        });
        grouped.collect()
    }

    /// The group each device's targets are shown in, for the devices the file gives one: a
    /// device's ring position with its `group`.
    pub fn device_display_groups(&self) -> Vec<(u16, String)> {
        let grouped = self.devices.iter().filter_map(|device| Some((device.position, device.group.clone()?)));
        grouped.collect()
    }

    /// Adds the file's function blocks to the configuration, in file order, after whatever the
    /// configuration holds already: a machine's `main` calls this where the file's blocks
    /// belong among its own. A block of a type `types` lacks, and keys its type cannot read,
    /// are problems the configuration keeps.
    pub fn function_blocks(&self, config: &mut Config, types: &FunctionBlockTypes) {
        for block in &self.functions {
            let Some(add) = types.of(&block.block_type) else {
                config.problem(format_args!(
                    "function {}: unknown type {} (known: {})",
                    block.name,
                    block.block_type,
                    types.names().join(", ")
                ));
                continue;
            };
            config.function_block(&block.name, |config| add(config, &block.name, &block.keys));
        }
    }

    /// The file's `[abstraction]` tables, read into what the machine's own server takes: a `K` that
    /// refuses unknown fields makes a misspelt name a problem.
    pub fn abstractions<K: DeserializeOwned>(&self) -> Result<K, LoadError> {
        read(&self.abstraction).map_err(|problem| LoadError(vec![format!("abstraction: {problem}")]))
    }

    pub fn device(&self, position: u16) -> Option<&DeviceEntry> {
        self.devices.iter().find(|device| device.position == position)
    }

    /// The configuration of the file's devices and signals. What the file's tables hold that a
    /// device family can't read, and a model no family has, are problems the configuration
    /// keeps: the start reports them with every other one.
    pub fn config(&self, families: &Families) -> Config {
        let mut config = Config::new(&self.name, self.period);
        if self.allow_undeclared_devices {
            config.allow_undeclared_devices();
        }
        if let Some(milliseconds) = self.realtime.control_lost_after_ms {
            config.control_lost_after(Duration::from_millis(milliseconds));
        }
        for device in &self.devices {
            let signals: Vec<&Signal> = self.signals.iter().filter(|signal| signal.device == device.position).collect();
            let Some(family) = families.of(&device.model) else {
                let known = families.models().join(", ");
                config.problem_leaves_out(
                    format_args!("position {} ({}): unknown model (known: {known})", device.position, device.model),
                    signals.iter().map(|signal| signal.name.as_str()),
                );
                continue;
            };
            family.add(&mut config, device, &signals);
        }
        for signal in &self.signals {
            let name = &signal.name;
            let declared = config.targets().find(|target| target.name == *name);
            // Without it, the signal's device was not added, and the configuration holds that
            // problem.
            let Some((kind, writable)) = declared.map(|target| (target.kind, target.writable)) else {
                continue;
            };
            if signal.active_low {
                match kind {
                    TargetKind::Boolean if writable => {
                        let output = config.output(name);
                        config.convert(output, Inverted);
                    }
                    TargetKind::Boolean => {
                        let input = config.input(name);
                        config.convert(input, Inverted);
                    }
                    kind => config.problem(format_args!(
                        "{name}: active_low is for a boolean signal, and this is of the kind {}",
                        kind.name()
                    )),
                }
            }
            if signal.setup != AxisSetup::default() {
                match kind {
                    TargetKind::Axis => {
                        let axis = config.axis(name);
                        config.configure(axis, signal.setup.clone());
                    }
                    kind => config.problem(format_args!(
                        "{name}: a setup is for an axis, and this is of the kind {}",
                        kind.name()
                    )),
                }
            }
            if let Some(scale) = signal.scale.clone() {
                match kind {
                    TargetKind::Axis => match scale {
                        StatedScale::Ratio(scale) => {
                            let axis = config.axis(name);
                            config.convert(axis, scale);
                        }
                        StatedScale::Points(_) => config.problem(format_args!(
                            "{name}: the scale of an axis is a ratio, since with points one speed \
                             would be another speed of the drive at every position"
                        )),
                    },
                    TargetKind::Integer | TargetKind::Float if writable => {
                        let output = config.float_output(name);
                        config.convert(output, scale);
                    }
                    TargetKind::Integer | TargetKind::Float => {
                        let input = config.float_input(name);
                        config.convert(input, scale);
                    }
                    kind => config.problem(format_args!(
                        "{name}: a scale is for an axis or a number, and this is of the kind {}",
                        kind.name()
                    )),
                }
            }
            // The machine's code can still attach a conversion, which makes an integer a float.
            let target = config.target(name);
            for (quantity, limits) in &signal.limits {
                config.limit(target, *quantity, *limits);
            }
        }
        config
    }
}

/// Reads one of the file's tables; what is wrong with it goes to `errors` under `name`.
fn read_named<T: DeserializeOwned>(name: &str, table: &toml::Table, errors: &mut Vec<String>) -> Option<T> {
    read(table).map_err(|problem| errors.push(format!("{name}: {problem}"))).ok()
}
