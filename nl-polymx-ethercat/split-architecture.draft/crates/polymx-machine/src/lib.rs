//! What a machine brings to the generic server: which device models it composes
//! ([`families`]), which function block types its file may name ([`function_block_types`]),
//! and its machine file. The machine file here is not written by hand: [`translate`] builds it
//! from the 0.0.5 server's three files, so the machine is described once. The file states the
//! axes' units, scales, limits and setup, and the machine's function blocks; nothing of them
//! is in this code.
//!
//! The machine's `main` is `src/main.rs`.

#![forbid(unsafe_code)]

use ethercat_devices_beckhoff::{
    Ek1960Factory, El6224Factory, SimEk1960, SimEl6224, SimTerminal, Terminals,
};
use ethercat_devices_iolink::{Ilr1040, SimIlr1040, SimIoLinkSensor};
use ethercat_devices_axis::ecomodul::{self, EcomodulFactory, SimEcomodul};
use ethercat_devices_axis::ix7nh::{self, Ix7nhFactory, SimIx7nh};
use ethercat_machine_file::{Families, FunctionBlockTypes, Machine};
use ethercat_realtime::functions::utility::MOVE_PROFILE_CHANGES;
use ethercat_realtime::{Homing, SimDevice};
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

/// Every function block type the machine's file may name. The machine has no type of its own.
pub fn function_block_types() -> FunctionBlockTypes {
    FunctionBlockTypes::every_machines()
}

/// 0.0.5's bus period, which it keeps in code.
pub const PERIOD_US: u64 = 10_000;

/// How long a client's heartbeat may stay away, in milliseconds: 0.0.5's default lease, which
/// it keeps in code (`server/lib/src/sessions.rs`, `DEFAULT_LEASE`).
const QUIET_MS: i64 = 200;

/// The machine's hardware, simulated: one device per ring position the machine file declares.
pub fn simulated_ring(machine: &Machine) -> Result<Vec<Box<dyn SimDevice>>, String> {
    machine
        .devices
        .iter()
        .map(|device| -> Result<Box<dyn SimDevice>, String> {
            Ok(match device.model.as_str() {
                // As on the machine: the drive already holds the encoder output the file states.
                "iX7NH" => {
                    let mut drive = SimIx7nh::new();
                    if let Some(pulses) = device.config.get("encoder_output_pulses") {
                        let pulses = pulses.as_integer().ok_or("encoder_output_pulses is no number")?;
                        drive.store_encoder_output(pulses as u32);
                    }
                    Box::new(drive)
                }
                "ECOMODUL" => Box::new(SimEcomodul::new()),
                "EK1960-0000" => Box::new(SimEk1960::new()),
                "EL6224" => {
                    let fitted = device
                        .config
                        .get("sensors")
                        .and_then(Value::as_array)
                        .ok_or("no sensors")?;
                    let mut sensors = Vec::new();
                    for fitted in fitted {
                        let fitted = fitted.as_table().ok_or("a sensor is not a table")?;
                        let sensor = Box::new(SimIlr1040::new()) as Box<dyn SimIoLinkSensor>;
                        sensors.push((integer(fitted, "port")? as usize, sensor));
                    }
                    Box::new(SimEl6224::on_ports(sensors))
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
/// That sensor's own grade of its distance.
pub fn distance_quality(port: usize) -> String {
    format!("{}.quality", distance(port))
}
/// A safety block's reading as of the last stop.
pub fn at_stop(block: &str) -> String {
    format!("{block}.at_stop")
}

/// The split's machine file, and every key of the 0.0.5 files the split has no place for.
pub struct Translated {
    pub machine: String,
    pub dropped: Vec<String>,
}

/// Micrometres per millimetre: the sled is in micrometres, because its position window and its
/// slower homing speed are below a millimetre.
const UM_PER_MM: u32 = 1000;

/// The keys of 0.0.5's `axis.toml` that are the machine's and not the drive's.
const SLED_OF_THE_MACHINE: [&str; 8] = [
    "uu_per_mm",
    "axis_length_mm",
    "safety_margin_mm",
    "max_travel_mm",
    "speed_max_uu",
    "accel_max_uu",
    "pos_window_uu",
    "homing",
];

/// Pulses per motor revolution on the sled drive's encoder output, which 0.0.5 keeps in its
/// profile of the drive model.
const SLED_ENCODER_OUTPUT_PULSES: i64 = 1024;

/// The sled drive's table from 0.0.5's `axis.toml`.
fn sled_axis(axis: &Table) -> Table {
    let mut out = Table::new();
    out.insert("encoder_output_pulses".into(), SLED_ENCODER_OUTPUT_PULSES.into());
    let of_the_drive = |(key, _): &(&String, &Value)| !SLED_OF_THE_MACHINE.contains(&key.as_str());
    out.extend(axis.iter().filter(of_the_drive).map(|(key, value)| (key.clone(), value.clone())));
    // 0.0.5 names the stopper's two values beside the homing method.
    if let Some(homing) = axis.get("homing").and_then(Value::as_table) {
        let mut stopper = Table::new();
        for (key, from) in [("torque", "stopper_torque"), ("hold_ms", "stopper_hold_ms")] {
            if let Some(value) = homing.get(from) {
                stopper.insert(key.into(), value.clone());
            }
        }
        out.insert("stopper".into(), stopper.into());
    }
    out
}

/// The number 0.0.5 gives as a drive's homing method.
fn homing_number(homing: &Table) -> Result<i8, String> {
    let method = integer(homing, "method")?;
    i8::try_from(method).map_err(|_| format!("homing method {method} is no method"))
}

/// A speed, an acceleration or a distance of 0.0.5 as the unsigned number a machine states.
fn stated(amount: i64, what: &str) -> Result<u32, String> {
    u32::try_from(amount).map_err(|_| format!("{what} {amount} is not a positive 32-bit number"))
}

/// The unit the axes are shown in. The lights' file is in micrometres; the sled is given the
/// same, because its position window and its slower homing speed are below a millimetre.
const AXIS_UNIT: &str = "um";

/// `limits` of a signal's table: per quantity its lowest and highest value, where stated.
fn limits(per_quantity: &[(&str, Option<i64>, Option<i64>)]) -> Value {
    let mut limits = Table::new();
    for (quantity, min, max) in per_quantity {
        let mut bounds = Table::new();
        for (key, bound) in [("min", min), ("max", max)] {
            if let Some(bound) = bound {
                bounds.insert(key.into(), (*bound).into());
            }
        }
        limits.insert((*quantity).into(), bounds.into());
    }
    limits.into()
}

/// `scale` of a signal's table: `device` of the drive's units per `units` units, `device`
/// negative for a drive that counts the other way round.
fn scale(device: i64, units: i64) -> Value {
    let mut scale = Table::new();
    scale.insert("device".into(), device.into());
    scale.insert("units".into(), units.into());
    scale.into()
}

/// `homing` of a signal's table.
fn homing_keys(homing: Homing) -> Result<Value, String> {
    Value::try_from(homing).map_err(|error| error.to_string())
}

/// What the sled's signal states of the machine's mechanics, from 0.0.5's `axis.toml`: the
/// axis in micrometres, where that file is in millimetres and in the drive's units.
fn sled_mechanics(axis: &Table) -> Result<Vec<(&'static str, Value)>, String> {
    let uu_per_mm = integer(axis, "uu_per_mm")?;
    if uu_per_mm <= 0 {
        return Err("axis.uu_per_mm must be above 0".into());
    }
    let um_per_mm = i64::from(UM_PER_MM);
    let um = |uu: i64| uu * um_per_mm / uu_per_mm;
    // As in 0.0.5 the travel has to fit on the axis, with the margin kept at its low end also
    // kept clear of the far end stop.
    let length = integer(axis, "axis_length_mm")?;
    let (margin, max) = (integer(axis, "safety_margin_mm")?, integer(axis, "max_travel_mm")?);
    if !(0 <= margin && margin <= max && max <= length - margin) {
        return Err(format!(
            "axis: the travel {margin}..={max} mm must satisfy \
             0 <= safety_margin_mm <= max_travel_mm <= axis_length_mm - safety_margin_mm, \
             on an axis of {length} mm"
        ));
    }
    let homing = table(axis, "homing")?;
    let speed = |key: &str| stated(um(integer(homing, key)?), key);
    let method = ix7nh::homing_method(homing_number(homing)?);
    let homing = Homing::new(method, speed("switch_speed_uu")?).zero_speed(speed("zero_speed_uu")?);
    let window = stated(um(integer(axis, "pos_window_uu")?), "pos_window_uu")?;
    Ok(vec![
        ("unit", AXIS_UNIT.into()),
        ("scale", scale(uu_per_mm, um_per_mm)),
        (
            "limits",
            limits(&[
                ("position", Some(margin * um_per_mm), Some(max * um_per_mm)),
                ("speed", None, Some(um(integer(axis, "speed_max_uu")?))),
                ("acceleration", None, Some(um(integer(axis, "accel_max_uu")?))),
            ]),
        ),
        ("position_window", i64::from(window).into()),
        ("homing", homing_keys(homing)?),
    ])
}

/// What each light's signal states of the machine's mechanics, from the light lift's file,
/// which is in micrometres. Heights count upwards from the homing reference and the drive's
/// positions downwards, so the scale's `device` is negative.
fn light_mechanics(lift: &Table) -> Result<Vec<(&'static str, Value)>, String> {
    let homing = table(lift, "homing")?;
    let rate = |key: &str| -> Result<Option<u32>, String> {
        match homing.contains_key(key) {
            true => Ok(Some(stated(integer(homing, key)?, key)?)),
            false => Ok(None),
        }
    };
    let switch_speed = rate("switch_speed_um_s")?.ok_or("homing.switch_speed_um_s is missing")?;
    let mut run = Homing::new(ecomodul::homing_method(homing_number(homing)?), switch_speed);
    run.zero_speed = rate("zero_speed_um_s")?;
    run.acceleration = rate("acceleration_um_s2")?;
    let per_revolution = integer(lift, "increments_per_revolution")?;
    Ok(vec![
        ("unit", AXIS_UNIT.into()),
        ("scale", scale(-per_revolution, integer(lift, "um_per_revolution")?)),
        (
            "limits",
            limits(&[
                (
                    "position",
                    Some(integer(lift, "min_above_home_um")?),
                    Some(integer(lift, "max_above_home_um")?),
                ),
                ("speed", None, Some(integer(lift, "speed_um_s")?)),
                ("acceleration", None, Some(integer(lift, "acceleration_um_s2")?)),
            ]),
        ),
        // A light is driven through a worm screw, which nothing moves while its power stage
        // is off.
        ("keeps_reference", true.into()),
        ("homing", homing_keys(run)?),
    ])
}

/// The function block that makes the sled's moves with speed changes: what 0.0.5's
/// `Sled.MoveProfile` is served with. Its signals are named after it.
pub const SLED_PROFILE: &str = "SledProfile";

/// The function block for clients that go quiet: 0.0.5's supervision of outputs and axes. Its
/// signals are named after it.
pub const SUPERVISION: &str = "Supervision";

/// The sled's `move_profile` block. A client gives the changes with each move; until it does
/// they hold values a move can have: at the thirds of the travel, at the sled's highest speed.
fn sled_profile(axis: &Table) -> Result<Table, String> {
    let uu_per_mm = integer(axis, "uu_per_mm")?;
    let um_per_mm = i64::from(UM_PER_MM);
    let (from, to) = (integer(axis, "safety_margin_mm")?, integer(axis, "max_travel_mm")?);
    let highest = integer(axis, "speed_max_uu")? * um_per_mm / uu_per_mm.max(1);
    let first = (1..=MOVE_PROFILE_CHANGES as i64).map(|change| {
        let mut at = Table::new();
        let thirds = from + (to - from) * change / (MOVE_PROFILE_CHANGES as i64 + 1);
        at.insert("at".into(), (thirds * um_per_mm).into());
        at.insert("speed".into(), highest.into());
        Value::Table(at)
    });
    let mut block = Table::new();
    block.insert("type".into(), "move_profile".into());
    block.insert("axis".into(), SLED.into());
    block.insert("first".into(), Value::Array(first.collect()));
    Ok(block)
}

/// The `fallback` block: every output 0.0.5 marks `supervised` with its `fallback`, and the
/// axes as its `on_supervision_loss` says.
fn supervision(machine: &Table) -> Result<Table, String> {
    let mut outputs = Table::new();
    for section in ["output", "analog"] {
        for (name, output) in machine.get(section).and_then(Value::as_table).into_iter().flatten() {
            let output = output.as_table().ok_or("an output is not a table")?;
            if output.get("supervised").and_then(Value::as_bool) != Some(true) {
                continue;
            }
            // 0.0.5's fallback where none is written: a level off, an analog output at zero.
            let unwritten = if section == "analog" { Value::Integer(0) } else { Value::Boolean(false) };
            let fallback = output.get("fallback").cloned().unwrap_or(unwritten);
            // 0.0.5 gives an analog fallback in per-mille of its curve; only zero is the same
            // in counts.
            if fallback.as_integer().is_some_and(|per_mille| per_mille != 0) {
                return Err(format!("{name}: an analog fallback in per-mille has no translation"));
            }
            outputs.insert(name.clone(), fallback);
        }
    }
    let on_loss = machine.get("axis").and_then(Value::as_table).and_then(|axis| axis.get("on_supervision_loss"));
    let mut axes = Table::new();
    match on_loss.and_then(Value::as_str) {
        Some("stop") => {
            for axis in [SLED].into_iter().chain(LIGHTS) {
                axes.insert(axis.into(), "stop".into());
            }
        }
        // An axis the block does not list finishes what it does.
        Some("continue") | None => {}
        Some(other) => return Err(format!("axis.on_supervision_loss = {other:?} has no translation")),
    }
    let mut block = Table::new();
    block.insert("type".into(), "fallback".into());
    block.insert("quiet_ms".into(), QUIET_MS.into());
    block.insert("outputs".into(), outputs.into());
    block.insert("axes".into(), axes.into());
    Ok(block)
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

/// Copies the keys the split's machine file has on a signal and records the others as
/// dropped, but for those in `elsewhere`, which the translation puts in another table.
fn signal(
    name: &str,
    from: &Table,
    keep: &[&str],
    elsewhere: &[&str],
    dropped: &mut Vec<String>,
) -> Table {
    let mut signal = Table::new();
    for (key, value) in from {
        if keep.contains(&key.as_str()) {
            signal.insert(key.clone(), value.clone());
        } else if !elsewhere.contains(&key.as_str()) {
            dropped.push(format!("{name}.{key}"));
        }
    }
    signal
}

/// The ECOMODUL's per-axis tables from the light lift's file.
fn light_axes(lift: &Table) -> Result<Table, String> {
    let per_revolution = integer(lift, "increments_per_revolution")?;
    let inputs = table(lift, "inputs")?;

    let mut axes = Table::new();
    for (axis, _) in LIGHTS.iter().enumerate() {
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
            device.extend(sled_axis(&axis));
            signals.insert(SLED.into(), on_device(&sled_mechanics(&axis)?));
        } else {
            device.insert("model".into(), model.into());
        }
        match model {
            "ECOMODUL" => {
                device.insert("axis".into(), light_axes(&lift)?.into());
                for (number, name) in LIGHTS.iter().enumerate() {
                    let mut keys = vec![("axis", (number as i64 + 1).into())];
                    keys.extend(light_mechanics(&lift)?);
                    signals.insert((*name).into(), on_device(&keys));
                }
                dropped.push("light-lift.offset_um".to_owned());
            }
            // 0.0.5 fits the same sensor model to every port, in code.
            "EL6224" => {
                let mut fitted = Vec::new();
                for port in 0..integer(subdevice, "sensors")? {
                    let mut sensor = Table::new();
                    sensor.insert("port".into(), port.into());
                    sensor.insert("sensor".into(), "ILR1040".into());
                    fitted.push(Value::Table(sensor));
                    signals.insert(distance(port as usize), on_device(&[("port", port.into())]));
                }
                device.insert("sensors".into(), fitted.into());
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
            }
        }
        devices.push(device.into());
    }

    let wiring = ["device", "channel", "active_low", "group"];
    // What becomes the fallback function block.
    let supervised = ["supervised", "fallback"];
    for (name, input) in machine.get("input").and_then(Value::as_table).into_iter().flatten() {
        let input = input.as_table().ok_or("an input is not a table")?;
        let mut input = signal(name, input, &wiring, &[], &mut dropped);
        if stop_trigger == Some(name.as_str()) {
            input.insert("stop_trigger".into(), true.into());
        }
        signals.insert(name.clone(), input.into());
    }
    for (name, output) in machine.get("output").and_then(Value::as_table).into_iter().flatten() {
        let output = output.as_table().ok_or("an output is not a table")?;
        let mut out = signal(name, output, &wiring, &supervised, &mut dropped);
        // The safety controller has a channel 0 on both sides.
        if out.get("device").and_then(Value::as_integer) == safety_position {
            out.insert("output".into(), true.into());
        }
        signals.insert(name.clone(), out.into());
    }
    for (name, analog) in machine.get("analog").and_then(Value::as_table).into_iter().flatten() {
        let analog = analog.as_table().ok_or("an analog output is not a table")?;
        signals.insert(name.clone(), signal(name, analog, &wiring, &supervised, &mut dropped).into());
    }

    // In the order they run: the fallback last, so that it has the last word.
    let mut functions = Table::new();
    let declared = machine.get("interlock").and_then(Value::as_array);
    for (number, interlock) in declared.into_iter().flatten().enumerate() {
        let name = format!("Interlock{}", number + 1);
        let interlock = interlock.as_table().ok_or("an interlock is not a table")?;
        let mut block = Table::new();
        for (key, value) in interlock {
            // 0.0.5 names a function block's type `kind`.
            let key = if key == "kind" { "type" } else { key.as_str() };
            block.insert(key.into(), value.clone());
        }
        functions.insert(name, block.into());
    }
    for (key, _) in machine.get("axis").and_then(Value::as_table).into_iter().flatten() {
        // What the fallback block's axes come from.
        if key != "on_supervision_loss" {
            dropped.push(format!("axis.{key}"));
        }
    }
    functions.insert(SLED_PROFILE.into(), sled_profile(&axis)?.into());
    functions.insert(SUPERVISION.into(), supervision(&machine)?.into());

    let mut out = Table::new();
    out.insert("machine".into(), machine["machine"].clone());
    out.insert("period_us".into(), (period_us as i64).into());
    out.insert("device".into(), Value::Array(devices));
    out.insert("signal".into(), signals.into());
    out.insert("function".into(), functions.into());
    Ok(Translated {
        machine: toml::to_string(&out).map_err(|error| error.to_string())?,
        dropped,
    })
}
