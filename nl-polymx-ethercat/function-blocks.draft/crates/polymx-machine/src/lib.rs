//! What a machine brings to the generic realtime part: which device models it composes, its
//! machine file and its function blocks. The machine file here is not written by hand:
//! [`translate`] builds it from the 0.0.5 server's three files, so the machine is described once.
//!
//! A machine's `main` loads its file with [`families`], adds [`function_blocks`] and starts;
//! `ethercat-machine-file`'s `examples/clamp.rs` is one in full.

use ethercat_devices_beckhoff::{
    Ek1960Factory, El6224Factory, SimEk1960, SimEl6224, SimIoLinkSensor, SimTerminal, Terminals,
};
use ethercat_devices_jat::{EcomodulFactory, SimEcomodul};
use ethercat_devices_ls::{Ix7nhFactory, SimIx7nh};
use ethercat_devices_micro_epsilon::{Ilr1040, SimIlr1040};
use ethercat_machine_file::{Families, Machine};
use ethercat_port::{Limits, Quantity};
use ethercat_realtime::{Config, Linear, SimDevice, mutually_exclusive};
use std::num::NonZeroU32;
use toml::{Table, Value};

/// Every device model the machine's file may name.
pub fn families() -> Families {
    Families::new()
        .family(Terminals)
        .family(Ek1960Factory)
        .family(El6224Factory::new().with_sensor(Ilr1040))
        .family(EcomodulFactory)
        .family(Ix7nhFactory)
}

/// 0.0.5's bus period, which it keeps in code.
pub const PERIOD_US: u64 = 10_000;

/// The machine's hardware, simulated: one device per ring position the machine file declares.
pub fn simulated_ring(machine: &Machine) -> Result<Vec<Box<dyn SimDevice>>, String> {
    machine
        .devices
        .iter()
        .map(|device| -> Result<Box<dyn SimDevice>, String> {
            Ok(match device.model.as_str() {
                "iX7NH" => Box::new(SimIx7nh::new()),
                "ECOMODUL" => Box::new(SimEcomodul::new()),
                "EK1960-0000" => Box::new(SimEk1960::new()),
                "EL6224" => {
                    let sensors = integer(&device.config, "sensors")?;
                    Box::new(SimEl6224::new(
                        (0..sensors)
                            .map(|_| Box::new(SimIlr1040::new()) as Box<dyn SimIoLinkSensor>)
                            .collect(),
                    ))
                }
                terminal => Box::new(SimTerminal::new(terminal)),
            })
        })
        .collect()
}

/// The names this translation gives to what 0.0.5 reaches through a service of its own.
pub const SLED: &str = "Sled";
pub const LIGHTS: [&str; 2] = ["Light1", "Light2"];
/// The distance sensor on `port`.
pub fn distance(port: usize) -> String {
    format!("Distance{port}")
}
/// A safety block's reading as of the last stop.
pub fn at_stop(block: &str) -> String {
    format!("{block}_AtStop")
}

/// The split's machine file, what of the 0.0.5 files is a function block in the split, and
/// every key of those files the split has no place for.
pub struct Translated {
    pub machine: String,
    pub interlocks: Vec<Interlock>,
    /// The sled drive's units per millimetre: 0.0.5's `uu_per_mm`.
    pub sled_uu_per_mm: NonZeroU32,
    /// The sled's travel in millimetres: 0.0.5's `safety_margin_mm` and `max_travel_mm`.
    pub sled_travel_mm: Limits,
    /// Each light's travel in the drive's increments, from 0.0.5's heights above home.
    pub light_travel: Limits,
    pub dropped: Vec<String>,
}

/// One `[[interlock]]` of 0.0.5's machine file: outputs of which at most one is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interlock {
    pub name: String,
    pub members: Vec<String>,
}

/// Attaches the machine's conversions to its configuration and states its axes' travel: the
/// sled is commanded, read and limited in millimetres, the lights in their drive's increments.
pub fn conversions(config: &mut Config, translated: &Translated) {
    let sled = config.axis(SLED);
    config.convert(sled, Linear::new(translated.sled_uu_per_mm, "mm"));
    config.limit(sled, Quantity::Position, translated.sled_travel_mm);
    for light in LIGHTS {
        let light = config.axis(light);
        config.limit(light, Quantity::Position, translated.light_travel);
    }
}

/// The keys of 0.0.5's `axis.toml` that are the machine's and not the drive's.
const SLED_OF_THE_MACHINE: [&str; 3] = ["uu_per_mm", "safety_margin_mm", "max_travel_mm"];

/// The sled drive's table, in the drive's units, from 0.0.5's `axis.toml`, which gives the
/// axis's length in millimetres.
fn sled_axis(axis: &Table, uu_per_mm: i64) -> Result<Table, String> {
    let mut out = Table::new();
    let of_the_drive = |(key, _): &(&String, &Value)| !SLED_OF_THE_MACHINE.contains(&key.as_str());
    for (key, value) in axis.iter().filter(of_the_drive) {
        match key.strip_suffix("_mm") {
            Some(length) => {
                out.insert(format!("{length}_uu"), (integer(axis, key)? * uu_per_mm).into())
            }
            None => out.insert(key.clone(), value.clone()),
        };
    }
    Ok(out)
}

/// Adds the machine's function blocks to its configuration.
pub fn function_blocks(config: &mut Config, interlocks: &[Interlock]) {
    for interlock in interlocks {
        let members: Vec<&str> = interlock.members.iter().map(String::as_str).collect();
        mutually_exclusive(config, &interlock.name, &members);
    }
}

fn table<'a>(from: &'a Table, key: &str) -> Result<&'a Table, String> {
    from.get(key)
        .and_then(Value::as_table)
        .ok_or_else(|| format!("no table {key}"))
}

fn integer(from: &Table, key: &str) -> Result<i64, String> {
    from.get(key)
        .and_then(Value::as_integer)
        .ok_or_else(|| format!("no integer {key}"))
}

fn text<'a>(from: &'a Table, key: &str) -> Result<&'a str, String> {
    from.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("no string {key}"))
}

/// Copies the keys the split's machine file knows and records the others as dropped.
fn signal(name: &str, from: &Table, keep: &[&str], dropped: &mut Vec<String>) -> Table {
    let mut signal = Table::new();
    for (key, value) in from {
        if keep.contains(&key.as_str()) {
            signal.insert(key.clone(), value.clone());
        } else {
            dropped.push(format!("{name}.{key}"));
        }
    }
    signal
}

/// Each light's travel in the drive's increments, from the light lift's file in µm. Heights
/// count upwards from the homing reference, the drive's positions downwards.
fn light_travel(lift: &Table) -> Result<Limits, String> {
    let per_revolution = integer(lift, "increments_per_revolution")?;
    let um_per_revolution = integer(lift, "um_per_revolution")?;
    let increments = |um: i64| um * per_revolution / um_per_revolution;
    Ok(Limits::between(
        -increments(integer(lift, "max_above_home_um")?),
        -increments(integer(lift, "min_above_home_um")?),
    ))
}

/// The ECOMODUL's per-axis tables, in increments, from the light lift's file in µm.
fn light_axes(lift: &Table) -> Result<Table, String> {
    let per_revolution = integer(lift, "increments_per_revolution")?;
    let um_per_revolution = integer(lift, "um_per_revolution")?;
    let increments = |um: i64| um * per_revolution / um_per_revolution;
    let homing = table(lift, "homing")?;
    let inputs = table(lift, "inputs")?;

    let mut axes = Table::new();
    for (axis, _) in LIGHTS.iter().enumerate() {
        let mut homing_out = Table::new();
        homing_out.insert("method".into(), homing["method"].clone());
        for (key, from) in [
            ("switch_speed", "switch_speed_um_s"),
            ("zero_speed", "zero_speed_um_s"),
            ("acceleration", "acceleration_um_s2"),
        ] {
            if homing.contains_key(from) {
                homing_out.insert(key.into(), increments(integer(homing, from)?).into());
            }
        }
        let mut inputs_out = Table::new();
        for (function, switches) in inputs {
            let switch = switches
                .as_array()
                .and_then(|per_axis| per_axis.get(axis))
                .ok_or_else(|| format!("inputs.{function} has no entry for axis {}", axis + 1))?;
            inputs_out.insert(function.clone(), switch.clone());
        }
        let mut out = Table::new();
        out.insert("increments_per_revolution".into(), per_revolution.into());
        out.insert("speed".into(), increments(integer(lift, "speed_um_s")?).into());
        out.insert(
            "acceleration".into(),
            increments(integer(lift, "acceleration_um_s2")?).into(),
        );
        out.insert("homing".into(), homing_out.into());
        out.insert("inputs".into(), inputs_out.into());
        axes.insert((axis + 1).to_string(), out.into());
    }
    Ok(axes)
}

/// Builds the split's machine file from 0.0.5's `machine.toml`, `axis.toml` and
/// `light-lift.toml`. `period_us` is the bus period, which 0.0.5 keeps in code.
pub fn translate(
    machine: &str,
    axis: &str,
    light_lift: &str,
    period_us: u64,
) -> Result<Translated, String> {
    let parse = |text: &str| text.parse::<Table>().map_err(|error| error.to_string());
    let (machine, axis, lift) = (parse(machine)?, parse(axis)?, parse(light_lift)?);
    let mut dropped = Vec::new();
    let safety = machine.get("safety").and_then(Value::as_table);

    // 0.0.5 leaves the coupler at position 0 undeclared.
    let mut coupler = Table::new();
    coupler.insert("position".into(), 0.into());
    coupler.insert("model".into(), "EK1100".into());
    let mut devices = vec![Value::Table(coupler)];
    let mut signals = Table::new();
    let mut safety_position = None;
    let mut stop_trigger = None;
    let uu_per_mm = integer(&axis, "uu_per_mm")?;
    let sled_uu_per_mm = u32::try_from(uu_per_mm).ok().and_then(NonZeroU32::new);
    let sled_uu_per_mm = sled_uu_per_mm.ok_or("axis.uu_per_mm must be above 0")?;

    let subdevices = machine
        .get("subdevice")
        .and_then(Value::as_array)
        .ok_or("no subdevice array")?;
    for subdevice in subdevices {
        let subdevice = subdevice.as_table().ok_or("a subdevice is not a table")?;
        let position = integer(subdevice, "index")?;
        let model = text(subdevice, "model")?;
        let mut device = Table::new();
        device.insert("position".into(), position.into());
        for (key, value) in subdevice {
            if key != "index" && key != "model" {
                device.insert(key.clone(), value.clone());
            }
        }
        let on_device = |extra: &[(&str, Value)]| {
            let mut signal = Table::new();
            signal.insert("device".into(), position.into());
            for (key, value) in extra {
                signal.insert((*key).into(), value.clone());
            }
            Value::Table(signal)
        };
        // 0.0.5 names the drive by what it reports on the ring.
        if model.starts_with("iX7NH") {
            device.insert("model".into(), "iX7NH".into());
            device.extend(sled_axis(&axis, uu_per_mm)?);
            signals.insert(SLED.into(), on_device(&[]));
        } else {
            device.insert("model".into(), model.into());
        }
        match model {
            "ECOMODUL" => {
                device.insert("axis".into(), light_axes(&lift)?.into());
                for (number, name) in LIGHTS.iter().enumerate() {
                    signals.insert(
                        (*name).into(),
                        on_device(&[("axis", (number as i64 + 1).into())]),
                    );
                }
                for key in ["offset_um", "um_per_revolution"] {
                    dropped.push(format!("light-lift.{key}"));
                }
            }
            // 0.0.5 fits the same sensor model to every port, in code.
            "EL6224" => {
                device.insert("sensor".into(), "ILR1040".into());
                for port in 0..integer(subdevice, "sensors")? {
                    signals.insert(distance(port as usize), on_device(&[("port", port.into())]));
                }
            }
            _ => {}
        }
        if safety.is_some_and(|safety| safety.get("device").and_then(Value::as_integer) == Some(position)) {
            let safety = safety.expect("checked");
            safety_position = Some(position);
            stop_trigger = safety["trigger"].as_str();
            let blocks = safety.get("block").and_then(Value::as_array).ok_or("no safety blocks")?;
            for block in blocks {
                let block = block.as_table().ok_or("a safety block is not a table")?;
                let name = text(block, "name")?;
                let entries = [("state", block["state"].clone()), ("diag", block["diag"].clone())];
                signals.insert(name.into(), on_device(&entries));
                let mut latched = entries.to_vec();
                latched.push(("at_stop", true.into()));
                signals.insert(at_stop(name), on_device(&latched));
            }
        }
        devices.push(device.into());
    }

    let wiring = ["device", "channel", "active_low", "group"];
    for (name, input) in machine.get("input").and_then(Value::as_table).into_iter().flatten() {
        let input = input.as_table().ok_or("an input is not a table")?;
        let mut input = signal(name, input, &wiring, &mut dropped);
        if stop_trigger == Some(name.as_str()) {
            input.insert("stop_trigger".into(), true.into());
        }
        signals.insert(name.clone(), input.into());
    }
    for (name, output) in machine.get("output").and_then(Value::as_table).into_iter().flatten() {
        let output = output.as_table().ok_or("an output is not a table")?;
        let mut out = signal(name, output, &wiring, &mut dropped);
        // The safety controller has a channel 0 on both sides.
        if out.get("device").and_then(Value::as_integer) == safety_position {
            out.insert("output".into(), true.into());
        }
        signals.insert(name.clone(), out.into());
    }
    for (name, analog) in machine.get("analog").and_then(Value::as_table).into_iter().flatten() {
        let analog = analog.as_table().ok_or("an analog output is not a table")?;
        signals.insert(name.clone(), signal(name, analog, &wiring, &mut dropped).into());
    }

    let mut interlocks = Vec::new();
    let declared = machine.get("interlock").and_then(Value::as_array);
    for (number, interlock) in declared.into_iter().flatten().enumerate() {
        let name = format!("Interlock{}", number + 1);
        let interlock = interlock.as_table().ok_or("an interlock is not a table")?;
        let kind = text(interlock, "kind")?;
        if kind != "mutually_exclusive" {
            return Err(format!("{name}: no function block for the kind {kind}"));
        }
        let members = interlock.get("members").and_then(Value::as_array);
        let members = members
            .ok_or_else(|| format!("{name}: no members"))?
            .iter()
            .map(|member| member.as_str().map(str::to_owned))
            .collect::<Option<Vec<String>>>()
            .ok_or_else(|| format!("{name}: a member is not a string"))?;
        interlocks.push(Interlock { name, members });
    }
    for (key, _) in machine.get("axis").and_then(Value::as_table).into_iter().flatten() {
        dropped.push(format!("axis.{key}"));
    }

    let mut out = Table::new();
    out.insert("machine".into(), machine["machine"].clone());
    out.insert("period_us".into(), (period_us as i64).into());
    out.insert("device".into(), Value::Array(devices));
    out.insert("signal".into(), signals.into());
    Ok(Translated {
        machine: toml::to_string(&out).map_err(|error| error.to_string())?,
        interlocks,
        sled_uu_per_mm,
        sled_travel_mm: Limits::between(
            integer(&axis, "safety_margin_mm")?,
            integer(&axis, "max_travel_mm")?,
        ),
        light_travel: light_travel(&lift)?,
        dropped,
    })
}
