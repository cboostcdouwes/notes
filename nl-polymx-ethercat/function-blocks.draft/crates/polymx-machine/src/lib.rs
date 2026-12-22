//! What a machine brings to the generic realtime part: which device models it composes, its
//! machine file and its function blocks. The machine file here is not written by hand:
//! [`translate`] builds it from the 0.0.5 server's three files, so the machine is described once.
//!
//! A machine's `main` loads its file with [`families`], adds [`function_blocks`] and starts;
//! `ethercat-machine-file`'s `examples/clamp.rs` is one in full.

#![forbid(unsafe_code)]

use ethercat_devices_beckhoff::{
    Ek1960Factory, El6224Factory, SimEk1960, SimEl6224, SimTerminal, Terminals,
};
use ethercat_devices_iolink::{Ilr1040, SimIlr1040, SimIoLinkSensor};
use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_devices_axis::ix7nh::{Ix7nhFactory, SimIx7nh};
use ethercat_machine_file::{Families, Machine};
use ethercat_port::{Limits, Quantity};
use ethercat_realtime::{
    AxisSetup, Config, Homing, HomingMethod, Linear, SimDevice, functions,
};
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
    format!("Distance{port}Quality")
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
    /// The sled's travel in micrometres: 0.0.5's `safety_margin_mm` and `max_travel_mm`.
    pub sled_travel_um: Limits,
    /// The sled's highest speed and acceleration in micrometres per second and per second
    /// squared: 0.0.5's `speed_max_uu` and `accel_max_uu`, which are in the drive's units.
    pub sled_speed_um: Limits,
    pub sled_acceleration_um: Limits,
    /// How the sled finds its reference, in micrometres per second: 0.0.5's homing method and
    /// speeds, which are in the drive's units.
    pub sled_homing: Homing,
    /// How close to its target the sled counts as there, in micrometres: 0.0.5's
    /// `pos_window_uu`.
    pub sled_position_window_um: u32,
    /// Each light's travel in the drive's increments, from 0.0.5's heights above home.
    pub light_travel: Limits,
    /// Each light's speed and acceleration in the drive's increments per second and per second
    /// squared, from 0.0.5's `speed_um_s` and `acceleration_um_s2`.
    pub light_speed: Limits,
    pub light_acceleration: Limits,
    /// How each light finds its reference, in the drive's increments, from 0.0.5's homing in
    /// micrometres.
    pub light_homing: Homing,
    pub dropped: Vec<String>,
}

/// One `[[interlock]]` of 0.0.5's machine file: outputs of which at most one is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interlock {
    pub name: String,
    pub members: Vec<String>,
}

/// Micrometres per millimetre: the sled is in micrometres, because its position window and its
/// slower homing speed are below a millimetre.
const UM_PER_MM: u32 = 1000;

/// Attaches the machine's conversions to its configuration and states its axes' limits and
/// setup: the sled is commanded, read and limited in micrometres, the lights in their
/// drive's increments.
pub fn conversions(config: &mut Config, translated: &Translated) {
    let sled = config.axis(SLED);
    let per_mm = NonZeroU32::new(UM_PER_MM).expect("above zero");
    config.convert(sled, Linear::ratio(translated.sled_uu_per_mm, per_mm, "um"));
    config.limit(sled, Quantity::Position, translated.sled_travel_um);
    config.limit(sled, Quantity::Speed, translated.sled_speed_um);
    config.limit(sled, Quantity::Acceleration, translated.sled_acceleration_um);
    let reference = AxisSetup {
        homing: Some(translated.sled_homing),
        position_window: Some(translated.sled_position_window_um),
        ..Default::default()
    };
    config.configure(sled, reference);
    for light in LIGHTS {
        let light = config.axis(light);
        config.limit(light, Quantity::Position, translated.light_travel);
        config.limit(light, Quantity::Speed, translated.light_speed);
        config.limit(light, Quantity::Acceleration, translated.light_acceleration);
        // A light is driven through a worm screw, which nothing moves while its power stage
        // is off.
        let setup = AxisSetup {
            keeps_reference: true,
            homing: Some(translated.light_homing),
            ..Default::default()
        };
        config.configure(light, setup);
    }
}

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

/// The name of the sled drive's homing method `number` (iX7NH).
fn sled_homing_method(number: i8) -> HomingMethod {
    match number {
        35 => HomingMethod::Here,
        -1 => HomingMethod::NegativeStop { index: true },
        -2 => HomingMethod::PositiveStop { index: true },
        -3 => HomingMethod::NegativeStop { index: false },
        -4 => HomingMethod::PositiveStop { index: false },
        1.. => HomingMethod::Standard(number.unsigned_abs()),
        _ => HomingMethod::DriveSpecific(number),
    }
}

/// The name of the light drive's homing method `number` (ECOMODUL), whose numbers from 32 up
/// are one below CiA 402's.
fn light_homing_method(number: i8) -> HomingMethod {
    match number {
        34 => HomingMethod::Here,
        -1 => HomingMethod::NegativeStop { index: true },
        -2 => HomingMethod::PositiveStop { index: true },
        -17 => HomingMethod::NegativeStop { index: false },
        -18 => HomingMethod::PositiveStop { index: false },
        32.. => HomingMethod::Standard(number.unsigned_abs() + 1),
        1.. => HomingMethod::Standard(number.unsigned_abs()),
        _ => HomingMethod::DriveSpecific(number),
    }
}

/// A speed, an acceleration or a distance of 0.0.5 as the unsigned number a machine states.
fn stated(amount: i64, what: &str) -> Result<u32, String> {
    u32::try_from(amount).map_err(|_| format!("{what} {amount} is not a positive 32-bit number"))
}

/// The sled's homing in micrometres per second, from 0.0.5's in the drive's units.
fn sled_homing(axis: &Table, uu_per_mm: i64) -> Result<Homing, String> {
    let homing = table(axis, "homing")?;
    let um = |key: &str| -> Result<u32, String> {
        stated(integer(homing, key)? * i64::from(UM_PER_MM) / uu_per_mm, key)
    };
    Ok(Homing {
        method: sled_homing_method(homing_number(homing)?),
        switch_speed: um("switch_speed_uu")?,
        zero_speed: Some(um("zero_speed_uu")?),
        acceleration: None,
    })
}

/// The lights' homing in the drive's increments, from 0.0.5's in micrometres.
fn light_homing(lift: &Table) -> Result<Homing, String> {
    let homing = table(lift, "homing")?;
    let increments = |key: &str| -> Result<Option<u32>, String> {
        match homing.contains_key(key) {
            true => Ok(Some(stated(light_increments(lift, integer(homing, key)?)?, key)?)),
            false => Ok(None),
        }
    };
    let switch_speed = increments("switch_speed_um_s")?;
    Ok(Homing {
        method: light_homing_method(homing_number(homing)?),
        switch_speed: switch_speed.ok_or("homing.switch_speed_um_s is missing")?,
        zero_speed: increments("zero_speed_um_s")?,
        acceleration: increments("acceleration_um_s2")?,
    })
}

/// The sled's travel in millimetres, from 0.0.5's `axis.toml`. As in 0.0.5 it has to fit on the
/// axis, with the margin kept at its low end also kept clear of the far end stop.
fn sled_travel(axis: &Table) -> Result<Limits, String> {
    let length = integer(axis, "axis_length_mm")?;
    let (margin, max) = (integer(axis, "safety_margin_mm")?, integer(axis, "max_travel_mm")?);
    if !(0 <= margin && margin <= max && max <= length - margin) {
        return Err(format!(
            "axis: the travel {margin}..={max} mm must satisfy \
             0 <= safety_margin_mm <= max_travel_mm <= axis_length_mm - safety_margin_mm, \
             on an axis of {length} mm"
        ));
    }
    let um = i64::from(UM_PER_MM);
    Ok(Limits::between(margin * um, max * um))
}

/// Limits without a lowest value.
fn up_to(max: i64) -> Limits {
    Limits {
        min: None,
        max: Some(max),
    }
}

/// Adds the machine's function blocks to its configuration.
pub fn function_blocks(config: &mut Config, interlocks: &[Interlock]) {
    for interlock in interlocks {
        let members: Vec<&str> = interlock.members.iter().map(String::as_str).collect();
        functions::mutually_exclusive(config, &interlock.name, &members);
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

/// A length of the light lift's file, which is in µm, in the drive's increments.
fn light_increments(lift: &Table, um: i64) -> Result<i64, String> {
    Ok(um * integer(lift, "increments_per_revolution")? / integer(lift, "um_per_revolution")?)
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
    let uu_per_mm = integer(&axis, "uu_per_mm")?;
    let um_per_mm = i64::from(UM_PER_MM);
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
            device.extend(sled_axis(&axis));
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
                let mut fitted = Vec::new();
                for port in 0..integer(subdevice, "sensors")? {
                    let mut sensor = Table::new();
                    sensor.insert("port".into(), port.into());
                    sensor.insert("sensor".into(), "ILR1040".into());
                    fitted.push(Value::Table(sensor));
                    for (name, signal) in [
                        (distance(port as usize), "distance"),
                        (distance_quality(port as usize), "quality"),
                    ] {
                        let wiring = [("port", port.into()), ("signal", signal.into())];
                        signals.insert(name, on_device(&wiring));
                    }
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
        sled_travel_um: sled_travel(&axis)?,
        sled_speed_um: up_to(integer(&axis, "speed_max_uu")? * um_per_mm / uu_per_mm),
        sled_acceleration_um: up_to(integer(&axis, "accel_max_uu")? * um_per_mm / uu_per_mm),
        sled_homing: sled_homing(&axis, uu_per_mm)?,
        sled_position_window_um: stated(
            integer(&axis, "pos_window_uu")? * um_per_mm / uu_per_mm,
            "pos_window_uu",
        )?,
        light_homing: light_homing(&lift)?,
        light_travel: light_travel(&lift)?,
        light_speed: up_to(light_increments(&lift, integer(&lift, "speed_um_s")?)?),
        light_acceleration: up_to(light_increments(&lift, integer(&lift, "acceleration_um_s2")?)?),
        dropped,
    })
}
