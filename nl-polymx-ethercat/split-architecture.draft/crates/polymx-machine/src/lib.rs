//! What a machine brings to the generic server: which device models it composes
//! ([`families`]), which function block types its file may name ([`function_block_types`]),
//! its abstractions ([`light_lift`]), 0.0.5's gRPC services for the clients that were written for
//! them ([`services_of_0_0_5`]), and its machine file. The machine file here is not written by hand: [`translate`] builds it
//! from the 0.0.5 server's three files, so the machine is described once. The file states the
//! axes' units, scales, limits and setup, and the machine's function blocks; nothing of them
//! is in this code.
//!
//! The machine's `main` is `src/main.rs`.

#![forbid(unsafe_code)]

pub mod interface_of_0_0_5;
mod light_lift;

pub use interface_of_0_0_5::services_of_0_0_5;
pub use light_lift::{LIGHT_LIFT, light_lift};
use light_lift::LIGHT_LIFT_SECOND_HIGHER_BY;

use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, Terminals};
use ethercat_devices_iolink::{Ilr1040, Ilr1040ByProfile};
use ethercat_devices_axis::ecomodul::{self, EcomodulFactory};
use ethercat_devices_axis::ix7nh::{self, Ix7nhFactory};
use ethercat_machine_file::{Families, FunctionBlockTypes};
use ethercat_port::AxisFeature;
use ethercat_realtime::{DisableWhileMoving, Homing};
use toml::{Table, Value};

/// Every device model the machine's file may name.
pub fn families() -> Families {
    Families::new()
        .family(Terminals)
        .family(Ek1960Factory)
        .family(El6224Factory::new().with_sensor(Ilr1040).with_sensor(Ilr1040ByProfile))
        .family(EcomodulFactory)
        .family(Ix7nhFactory)
}

/// Every function block type the machine's file may name. The machine has no type of its own.
pub fn function_block_types() -> FunctionBlockTypes {
    FunctionBlockTypes::every_machines()
}

/// 0.0.5's bus period, which it keeps in code.
pub const PERIOD_US: u64 = 10_000;

/// The folder with the copy of the 0.0.5 server's configuration that the translation is tested
/// against; its `README.md` says where the copy comes from.
pub const CONFIG_OF_0_0_5: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/config-0.0.5");

/// The machine file of the switch's first step, in which 0.0.5's clients command the new back end:
/// kept by hand, without the function blocks 0.0.5 has nothing like.
pub const MACHINE_FILE_OF_THE_FIRST_STEP: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/first-step/machine.toml");

/// How long a client's heartbeat may stay away, in milliseconds: 0.0.5's default lease, which
/// it keeps in code (`server/lib/src/sessions.rs`, `DEFAULT_LEASE`).
const QUIET_MS: u32 = 200;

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

/// The groups a display shows in what 0.0.5's file gives no group: the sled's drive with
/// everything of it, the distance sensors, and what the safety controller has beside the
/// signals 0.0.5 groups itself. The safety controller's is the group 0.0.5 gives those signals.
const SLED_GROUP: &str = "Sled";
const DISTANCE_SENSORS_GROUP: &str = "Distance sensors";
const SAFETY_GROUP: &str = "Safety";

/// The unit an analog output is commanded in, a share of the whole range of its terminal's
/// counts, with decimals. 0.0.5 commands it in per-mille of that range.
const PERCENT: &str = "%";
const PERCENT_OF_THE_RANGE: i64 = 100;
const PER_MILLE_PER_PERCENT: f64 = 10.0;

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

/// What the sled and the lights offer of what their drives can do: moves. A speed or a torque a
/// drive follows is held to no travel, and 0.0.5 gives its axes moves only.
pub const SLED_FEATURES: [AxisFeature; 2] = [AxisFeature::Positioning, AxisFeature::Hold];
pub const LIGHTS_FEATURES: [AxisFeature; 1] = [AxisFeature::Positioning];

/// What a `Disable` of a light does while the light moves: 0.0.5 refuses it. The drive cuts
/// the power at once and nothing brakes the light, and without an encoder the commanded
/// position is all there is of where it stands.
pub const LIGHTS_DISABLE_WHILE_MOVING: DisableWhileMoving = DisableWhileMoving::Refuse;

fn lights_disable_while_moving() -> Result<Value, String> {
    Value::try_from(LIGHTS_DISABLE_WHILE_MOVING).map_err(|error| error.to_string())
}

/// Features as the machine file's `features`.
fn features(of: &[AxisFeature]) -> Result<Value, String> {
    Value::try_from(of).map_err(|error| error.to_string())
}

/// The sled drive's table from 0.0.5's `axis.toml`.
fn sled_axis(axis: &Table) -> Table {
    let mut out = Table::new();
    out.insert("encoder_output_pulses".into(), SLED_ENCODER_OUTPUT_PULSES.into());
    let of_the_drive = |(key, _): &(&String, &Value)| !SLED_OF_THE_MACHINE.contains(&key.as_str());
    out.extend(axis.iter().filter(of_the_drive).map(|(key, value)| (key.clone(), value.clone())));
    out
}

/// When the sled's drive counts its stopper as found: a key the drive's driver reads from the
/// sled's signal. 0.0.5 names its two values beside the homing method, the torque in the drive's
/// steps of a tenth of a percent.
fn sled_stopper(homing: &Table) -> Result<Value, String> {
    let mut stopper = Table::new();
    let percent = integer(homing, "stopper_torque")? as f64 / STOPPER_TORQUE_STEPS_PER_PERCENT;
    stopper.insert("torque_percent".into(), percent.into());
    stopper.insert("hold_ms".into(), integer(homing, "stopper_hold_ms")?.into());
    Ok(stopper.into())
}
const STOPPER_TORQUE_STEPS_PER_PERCENT: f64 = 10.0;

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

/// The part of the sled's travel it is commanded in, in millimetres. The travel of 0.0.5's
/// `axis.toml` ends on the two stoppers, against which the drive then builds up torque; 0.0.5's
/// panel therefore moves between these two, which were found safe on the machine (2026-08-18).
/// Homing still ends at 0, outside of it.
pub const SLED_CLEAR_OF_THE_STOPPERS_MM: [i64; 2] = [5, 1206];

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
    let [clear_from, clear_to] = SLED_CLEAR_OF_THE_STOPPERS_MM;
    let homing = table(axis, "homing")?;
    let stopper = sled_stopper(homing)?;
    let speed = |key: &str| stated(um(integer(homing, key)?), key);
    let method = ix7nh::homing_method(homing_number(homing)?);
    let homing = Homing::new(method, speed("switch_speed_uu")?).zero_speed(speed("zero_speed_uu")?);
    let window = stated(um(integer(axis, "pos_window_uu")?), "pos_window_uu")?;
    Ok(vec![
        ("unit", AXIS_UNIT.into()),
        ("features", features(&SLED_FEATURES)?),
        ("scale", scale(uu_per_mm, um_per_mm)),
        (
            "limits",
            limits(&[
                ("position", Some(margin.max(clear_from) * um_per_mm), Some(max.min(clear_to) * um_per_mm)),
                ("speed", None, Some(um(integer(axis, "speed_max_uu")?))),
                ("acceleration", None, Some(um(integer(axis, "accel_max_uu")?))),
            ]),
        ),
        ("position_window", i64::from(window).into()),
        ("homing", homing_keys(homing)?),
        ("stopper", stopper),
    ])
}

/// The highest acceleration of a light's moves, and with it the ramp of its stop, in um/s²:
/// lower than the 0.0.5 file's, which stays that of its homing.
pub const LIGHTS_MOVE_ACCELERATION_UM_S2: i64 = 5000;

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
        ("features", features(&LIGHTS_FEATURES)?),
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
                ("acceleration", None, Some(LIGHTS_MOVE_ACCELERATION_UM_S2)),
            ]),
        ),
        // A light is driven through a worm screw, which nothing moves while its power stage
        // is off.
        ("keeps_reference", true.into()),
        ("disable_while_moving", lights_disable_while_moving()?),
        ("homing", homing_keys(run)?),
    ])
}

/// The function block that makes the sled's moves with speed changes: what 0.0.5's
/// `Sled.MoveProfile` is served with. Its signals are named after it.
pub const SLED_PROFILE: &str = "SledProfile";

/// The function block for clients that go quiet: 0.0.5's supervision of outputs and axes. Its
/// signals are named after it.
pub const SUPERVISION: &str = "Supervision";

/// The interlock of the sled's vacuum and release valves. 0.0.5's file cannot state it: its
/// interlocks hold between outputs of one terminal, and these two sit on two.
pub const SLED_VACUUM_INTERLOCK: &str = "SledVacuumInterlock";
const SLED_VACUUM_VALVES: [&str; 2] = ["SledVacuum", "SledRelease"];

fn sled_vacuum_interlock() -> Table {
    let mut block = Table::new();
    block.insert("type".into(), "mutually_exclusive".into());
    block.insert("members".into(), Value::Array(SLED_VACUUM_VALVES.map(Value::from).into()));
    block
}

/// The protection of the sled and the flipper against each other: the flipper is not lowered
/// onto a sled that is partly under it, and the sled does not move unless the flipper is
/// confirmed up. 0.0.5 has no such rule.
pub const SLED_FLIPPER_PROTECTION: &str = "SledFlipperProtection";
/// The sled's positions at which its carriage is partly under the lowered flipper, in
/// micrometres. Provisional, from sizes given by eye and not confirmed on the machine: a
/// carriage taken as 800 mm long, and the lowered flipper 600 mm along the rail.
const SLED_PARTLY_UNDER_FLIPPER_UM: [i64; 2] = [506_000, 1_204_000];

fn sled_flipper_protection() -> Table {
    let [from, to] = SLED_PARTLY_UNDER_FLIPPER_UM;
    let mut partly_under = Table::new();
    partly_under.insert("from".into(), from.into());
    partly_under.insert("to".into(), to.into());
    let mut block = Table::new();
    block.insert("type".into(), "collision_protection".into());
    block.insert("axis".into(), SLED.into());
    block.insert("partly_under".into(), partly_under.into());
    block.insert("lowers".into(), "FlipperDown".into());
    block.insert("confirms_clear".into(), "FlipperAtUp".into());
    block
}

/// The sled's `move_profile` block. A client gives the changes with each move.
fn sled_profile() -> Table {
    let mut block = Table::new();
    block.insert("type".into(), "move_profile".into());
    block.insert("axis".into(), SLED.into());
    block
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
            // 0.0.5's analog fallback is in per-mille; the signal is in percent.
            let fallback = match (section, &fallback) {
                ("analog", Value::Integer(per_mille)) => Value::Float(*per_mille as f64 / PER_MILLE_PER_PERCENT),
                ("analog", Value::Float(per_mille)) => Value::Float(per_mille / PER_MILLE_PER_PERCENT),
                _ => fallback,
            };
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

/// The ECOMODUL's per-axis tables from the light lift's file: how each light's channel of the
/// drive is set.
fn light_axes(lift: &Table) -> Result<Table, String> {
    let per_revolution = integer(lift, "increments_per_revolution")?;
    let mut axes = Table::new();
    for (axis, _) in LIGHTS.iter().enumerate() {
        let mut out = Table::new();
        out.insert("increments_per_revolution".into(), per_revolution.into());
        axes.insert((axis + 1).to_string(), out.into());
    }
    Ok(axes)
}

/// The switches wired to one light, by the drive's inputs, from the light lift's file, which
/// lists each function's switch per axis.
fn light_inputs(lift: &Table, axis: usize) -> Result<Table, String> {
    let mut inputs = Table::new();
    for (function, switches) in table(lift, "inputs")? {
        let switch = switches
            .as_array()
            .and_then(|per_axis| per_axis.get(axis))
            .ok_or_else(|| format!("inputs.{function} has no entry for axis {}", axis + 1))?;
        inputs.insert(function.clone(), switch.clone());
    }
    Ok(inputs)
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
    let mut abstractions = Table::new();
    let mut safety_position = None;
    let mut stop_trigger = None;

    let subdevices = machine
        .get("subdevice")
        .and_then(Value::as_array)
        .ok_or("no subdevice array")?;
    // The model at each ring position, for what a signal's translation needs of its terminal.
    let mut models = std::collections::HashMap::new();
    for subdevice in subdevices {
        let subdevice = subdevice.as_table().ok_or("a subdevice is not a table")?;
        let position = integer(subdevice, "index")?;
        let model = text(subdevice, "model")?;
        models.insert(position, model);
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
            device.insert("group".into(), SLED_GROUP.into());
            device.extend(sled_axis(&axis));
            signals.insert(SLED.into(), on_device(&sled_mechanics(&axis)?));
        } else {
            device.insert("model".into(), model.into());
        }
        match model {
            "ECOMODUL" => {
                device.insert("axis".into(), light_axes(&lift)?.into());
                for (number, name) in LIGHTS.iter().enumerate() {
                    let mut keys = vec![
                        ("axis", (number as i64 + 1).into()),
                        ("inputs", light_inputs(&lift, number)?.into()),
                    ];
                    keys.extend(light_mechanics(&lift)?);
                    signals.insert((*name).into(), on_device(&keys));
                }
                let mut lift_keys = Table::new();
                lift_keys.insert(LIGHT_LIFT_SECOND_HIGHER_BY.into(), integer(&lift, "offset_um")?.into());
                abstractions.insert(LIGHT_LIFT.into(), lift_keys.into());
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
                device.insert("group".into(), DISTANCE_SENSORS_GROUP.into());
            }
            _ => {}
        }
        if safety.is_some_and(|safety| safety.get("device").and_then(Value::as_integer) == Some(position)) {
            let safety = safety.expect("checked");
            safety_position = Some(position);
            device.insert("group".into(), SAFETY_GROUP.into());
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
        let mut out = signal(name, analog, &wiring, &supervised, &mut dropped);
        // 0.0.5 commands an analog output as a share of its terminal's range of counts. It
        // can bend that with a curve, which the split's scale cannot.
        if let Some(curve) = analog.get("curve").filter(|curve| curve.as_str() != Some("linear")) {
            return Err(format!("{name}: the curve {curve} has no translation"));
        }
        let terminal = integer(&out, "device").ok().and_then(|position| models.get(&position));
        let (lowest, highest) = terminal
            .and_then(|model| Terminals::count_range(model))
            .ok_or_else(|| format!("{name}: not on a terminal with a range of counts"))?;
        if lowest != 0 {
            return Err(format!("{name}: a range of counts that starts at {lowest} has no translation"));
        }
        out.insert("unit".into(), PERCENT.into());
        out.insert("scale".into(), scale(highest.into(), PERCENT_OF_THE_RANGE));
        signals.insert(name.clone(), out.into());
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
    functions.insert(SLED_VACUUM_INTERLOCK.into(), sled_vacuum_interlock().into());
    functions.insert(SLED_PROFILE.into(), sled_profile().into());
    // After the profile, which gives the sled moves: the protection's stop of a period holds.
    functions.insert(SLED_FLIPPER_PROTECTION.into(), sled_flipper_protection().into());
    functions.insert(SUPERVISION.into(), supervision(&machine)?.into());

    let mut out = Table::new();
    out.insert("machine".into(), machine["machine"].clone());
    out.insert("period_us".into(), (period_us as i64).into());
    out.insert("device".into(), Value::Array(devices));
    out.insert("signal".into(), signals.into());
    out.insert("function".into(), functions.into());
    out.insert("abstraction".into(), abstractions.into());
    Ok(Translated {
        machine: toml::to_string(&out).map_err(|error| error.to_string())?,
        dropped,
    })
}
