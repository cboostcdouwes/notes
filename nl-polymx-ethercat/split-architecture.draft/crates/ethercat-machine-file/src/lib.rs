//! The machine file: which devices sit where on the ring and the named signals wired to them,
//! and the utility that turns one into the [`Config`] the realtime part takes. A machine's
//! `main` loads its file here, adds its function blocks to the configuration in code, and
//! starts. Nothing of a function block is in the file.
//!
//! A signal's `active_low` is the machine's wiring, not its device's: the utility attaches it to
//! the signal as a conversion, and the device's driver never sees it.
//!
//! What a device's table and a signal's table hold beyond the fields below is the device
//! model's own: its [`Factory::Config`] and [`Factory::Wiring`], read with their `Deserialize`.
//! [`Families`] lists the device models a file may name.

#![forbid(unsafe_code)]

use ethercat_port::TargetKind;
use ethercat_realtime::{AxisSetup, Config, Factory, Inverted};
use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::DeserializeOwned;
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceEntry {
    pub position: u16,
    pub model: String,
    /// The rest of the `[[device]]` table: the model's configuration.
    pub config: toml::Table,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub name: String,
    pub device: u16,
    /// Optional in the file; when given it must be the kind the device declares for the signal.
    pub kind: Option<String>,
    /// Which signals a front end shows together.
    pub group: Option<String>,
    /// The signal is true when its wire is low. For a digital signal, read or driven.
    pub active_low: bool,
    /// What the table states of an [`AxisSetup`], by its fields' names: what holds for an axis
    /// because of how the machine is built. `None` where it states none of them. The machine's
    /// code can add to it before it calls [`Machine::config`].
    pub setup: Option<AxisSetup>,
    /// The rest of the `[signal.<name>]` table: what wires the signal to its device.
    pub config: toml::Table,
}

/// Every problem found in a machine file, so one edit fixes them all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("machine file has {} problem(s): {}", .0.len(), .0.join("; "))]
pub struct LoadError(pub Vec<String>);

/// A device family as the file's tables reach it.
trait Family: Send + Sync {
    fn models(&self) -> Vec<&'static str>;

    /// Reads the device's table and its signals' tables into the family's own types and adds
    /// the device to the configuration, or keeps the problems there.
    fn add(&self, config: &mut Config, device: &DeviceEntry, signals: &[&Signal]);
}

fn read<C: DeserializeOwned>(table: &toml::Table) -> Result<C, String> {
    toml::Value::Table(table.clone())
        .try_into()
        .map_err(|error: toml::de::Error| error.to_string())
}

impl<F> Family for F
where
    F: Factory + Clone,
    F::Config: DeserializeOwned,
    F::Wiring: DeserializeOwned,
{
    fn models(&self) -> Vec<&'static str> {
        Factory::models(self)
    }

    fn add(&self, config: &mut Config, device: &DeviceEntry, signals: &[&Signal]) {
        let mut problems = Vec::new();
        let table = read::<F::Config>(&device.config);
        let table = table.map_err(|problem| problems.push(problem)).ok();
        let mut wired = Vec::new();
        for signal in signals {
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
            _ => config.problem(format_args!(
                "position {} ({}): {}",
                device.position,
                device.model,
                problems.join("; ")
            )),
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
        F: Factory + Clone,
        F::Config: DeserializeOwned,
        F::Wiring: DeserializeOwned,
    {
        for model in Factory::models(&factory) {
            assert!(
                self.of(model).is_none(),
                "device model {model} is registered twice"
            );
        }
        self.families.push(Box::new(factory));
        self
    }

    fn of(&self, model: &str) -> Option<&dyn Family> {
        self.families
            .iter()
            .find(|family| family.models().contains(&model))
            .map(|family| &**family)
    }

    pub fn models(&self) -> Vec<&'static str> {
        self.families.iter().flat_map(|f| f.models()).collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    machine: String,
    period_us: u64,
    #[serde(default)]
    allow_undeclared_devices: bool,
    #[serde(default, rename = "device")]
    devices: Vec<toml::Table>,
    #[serde(default)]
    signal: IndexMap<String, toml::Table>,
}

/// A signal's table without the keys every signal has: the fields of an axis's setup, and
/// what is left for the signal's device.
#[derive(Deserialize)]
struct SetupAndWiring {
    #[serde(flatten)]
    setup: AxisSetup,
    #[serde(flatten)]
    wiring: toml::Table,
}

impl Machine {
    pub fn load(path: &Path) -> Result<Machine, LoadError> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| LoadError(vec![format!("{}: {error}", path.display())]))?;
        Machine::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Machine, LoadError> {
        let file: File =
            toml::from_str(text).map_err(|error| LoadError(vec![error.to_string()]))?;
        let mut errors = Vec::new();

        if file.period_us == 0 {
            errors.push("period_us must be above 0".to_owned());
        }
        let mut devices = Vec::new();
        for (index, mut config) in file.devices.into_iter().enumerate() {
            let position = take(&mut config, "position")
                .and_then(|value| value.as_integer())
                .and_then(|position| u16::try_from(position).ok());
            let model = take(&mut config, "model").and_then(|value| match value {
                toml::Value::String(model) => Some(model),
                _ => None,
            });
            match (position, model) {
                (Some(position), Some(model)) => devices.push(DeviceEntry {
                    position,
                    model,
                    config,
                }),
                _ => errors.push(format!(
                    "device entry {index}: needs `position = <number>` and `model = \"...\"`"
                )),
            }
        }
        devices.sort_by_key(|device| device.position);
        for pair in devices.windows(2) {
            if pair[0].position == pair[1].position {
                errors.push(format!(
                    "device position {} is declared more than once",
                    pair[0].position
                ));
            }
        }
        let positions = devices.iter().enumerate();
        for (expected, device) in positions.filter(|_| !file.allow_undeclared_devices) {
            if usize::from(device.position) != expected {
                errors.push(format!("device positions must count up from 0 without gaps; found {} where {expected} belongs", device.position));
                break;
            }
        }

        let mut signals = Vec::new();
        for (name, mut config) in file.signal {
            let device = take(&mut config, "device")
                .and_then(|value| value.as_integer())
                .and_then(|device| u16::try_from(device).ok());
            let kind = take_string(&mut config, "kind", &name, &mut errors);
            let group = take_string(&mut config, "group", &name, &mut errors);
            let active_low = match take(&mut config, "active_low") {
                None => false,
                Some(toml::Value::Boolean(active_low)) => active_low,
                Some(_) => {
                    errors.push(format!("{name}: `active_low` must be true or false"));
                    false
                }
            };
            let setup = match toml::Value::Table(config.clone()).try_into() {
                Ok(SetupAndWiring { setup, wiring }) => {
                    config = wiring;
                    Some(setup).filter(|setup| *setup != AxisSetup::default())
                }
                Err(error) => {
                    errors.push(format!("{name}: {error}"));
                    None
                }
            };
            let Some(device) = device else {
                errors.push(format!("{name}: needs `device = <ring position>`"));
                continue;
            };
            if !devices.iter().any(|d| d.position == device) {
                errors.push(format!("{name}: no device at position {device}"));
            }
            signals.push(Signal {
                name,
                device,
                kind,
                group,
                active_low,
                setup,
                config,
            });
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
        })
    }

    pub fn device(&self, position: u16) -> Option<&DeviceEntry> {
        self.devices
            .iter()
            .find(|device| device.position == position)
    }

    /// The configuration of the file's devices and signals. What the file's tables hold that a
    /// device family can't read, and a model no family has, are problems the configuration
    /// keeps: the start reports them with every other one.
    pub fn config(&self, families: &Families) -> Config {
        let mut config = Config::new(&self.name, self.period);
        if self.allow_undeclared_devices {
            config.allow_undeclared_devices();
        }
        for device in &self.devices {
            let Some(family) = families.of(&device.model) else {
                config.problem(format_args!(
                    "position {} ({}): unknown model (known: {})",
                    device.position,
                    device.model,
                    families.models().join(", ")
                ));
                continue;
            };
            let signals: Vec<&Signal> = self
                .signals
                .iter()
                .filter(|signal| signal.device == device.position)
                .collect();
            family.add(&mut config, device, &signals);
        }
        for signal in self.signals.iter().filter(|signal| signal.active_low) {
            let declared = config.targets().iter().find(|target| target.name == signal.name);
            match declared.map(|target| target.kind) {
                Some(TargetKind::DigitalIn) => {
                    let input = config.input(&signal.name);
                    config.convert(input, Inverted);
                }
                Some(TargetKind::DigitalOut) => {
                    let output = config.output(&signal.name);
                    config.convert(output, Inverted);
                }
                Some(kind) => config.problem(format_args!(
                    "{}: active_low is for a digital signal, not a {}",
                    signal.name,
                    kind.name()
                )),
                // Its device was not added, and the configuration holds that problem.
                None => {}
            }
        }
        for signal in &self.signals {
            let Some(setup) = &signal.setup else { continue };
            let declared = config.targets().iter().find(|target| target.name == signal.name);
            match declared.map(|target| target.kind) {
                Some(TargetKind::Axis) => {
                    let axis = config.axis(&signal.name);
                    config.configure(axis, setup.clone());
                }
                Some(kind) => config.problem(format_args!(
                    "{}: a setup is for an axis, not a {}",
                    signal.name,
                    kind.name()
                )),
                // Its device was not added, and the configuration holds that problem.
                None => {}
            }
        }
        config
    }
}

fn take(table: &mut toml::Table, key: &str) -> Option<toml::Value> {
    table.remove(key)
}

fn take_string(
    table: &mut toml::Table,
    key: &str,
    name: &str,
    errors: &mut Vec<String>,
) -> Option<String> {
    match table.remove(key) {
        None => None,
        Some(toml::Value::String(text)) => Some(text),
        Some(_) => {
            errors.push(format!("{name}: `{key}` must be a string"));
            None
        }
    }
}
