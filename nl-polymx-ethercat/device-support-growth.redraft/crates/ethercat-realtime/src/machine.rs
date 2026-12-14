//! The machine file: which devices sit where on the ring, the named signals wired to them, and
//! the machine's protection rules. What a device's table and a signal's table hold beyond the
//! fields below is read by the device's factory.

use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::time::Duration;

/// A machine file, checked as far as it can be without knowing any device model.
#[derive(Debug, Clone)]
pub struct Machine {
    pub name: String,
    pub period: Duration,
    /// In ring order. Every device on the ring is declared, couplers included.
    pub devices: Vec<DeviceEntry>,
    /// In file order.
    pub signals: Vec<Signal>,
    /// In file order, which is also the order rules are asked.
    pub rules: Vec<RuleEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceEntry {
    pub position: u16,
    pub model: String,
    /// The rest of the `[[device]]` table, read by the model's factory.
    pub config: toml::Table,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub name: String,
    pub device: u16,
    /// Optional in the file; when given it must be the kind the device declares for the signal.
    pub kind: Option<String>,
    pub group: Option<String>,
    /// The rest of the `[signal.<name>]` table, read by the device's factory.
    pub config: toml::Table,
}

impl Signal {
    /// The signal's table without `device`, `kind` and `group`. Use
    /// `#[serde(deny_unknown_fields)]`.
    pub fn config<C: DeserializeOwned>(&self) -> Result<C, String> {
        toml::Value::Table(self.config.clone())
            .try_into()
            .map_err(|error: toml::de::Error| format!("{}: {error}", self.name))
    }
}

#[derive(Debug, Clone)]
pub struct RuleEntry {
    pub name: String,
    pub kind: String,
    /// The rest of the `[rule.<name>]` table, read by the rule's kind.
    pub config: toml::Table,
}

/// Every problem found in a machine file, so one edit fixes them all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError(pub Vec<String>);

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "machine file has {} problem(s): {}",
            self.0.len(),
            self.0.join("; ")
        )
    }
}

impl std::error::Error for LoadError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    machine: String,
    period_us: u64,
    #[serde(default, rename = "device")]
    devices: Vec<toml::Table>,
    #[serde(default)]
    signal: IndexMap<String, toml::Table>,
    #[serde(default)]
    rule: IndexMap<String, toml::Table>,
}

impl Machine {
    pub fn load(path: &std::path::Path) -> Result<Machine, LoadError> {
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
        for (expected, device) in devices.iter().enumerate() {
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
                config,
            });
        }

        let mut rules = Vec::new();
        for (name, mut config) in file.rule {
            match config.remove("kind") {
                Some(toml::Value::String(kind)) => rules.push(RuleEntry { name, kind, config }),
                _ => errors.push(format!("rule {name}: needs `kind = \"...\"`")),
            }
        }

        let mut names: BTreeMap<&str, usize> = BTreeMap::new();
        for name in signals
            .iter()
            .map(|s| s.name.as_str())
            .chain(rules.iter().map(|r| r.name.as_str()))
        {
            *names.entry(name).or_default() += 1;
        }
        for (name, count) in names {
            if count > 1 {
                errors.push(format!(
                    "the name {name} is used {count} times; signal and rule names must be unique"
                ));
            }
        }

        if !errors.is_empty() {
            return Err(LoadError(errors));
        }
        Ok(Machine {
            name: file.machine,
            period: Duration::from_micros(file.period_us),
            devices,
            signals,
            rules,
        })
    }

    pub fn device(&self, position: u16) -> Option<&DeviceEntry> {
        self.devices
            .iter()
            .find(|device| device.position == position)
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
