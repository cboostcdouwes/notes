//! The machine under the names 0.0.5's clients use: its signals, the sled, the light lift and
//! the safety controller. A machine that lacks one of them has it answered as not there.

use super::diagnostics::ReadDevices;
use super::homing::HomedAxis;
use super::safety::SafetyController;
use super::sessions::{Place, Sessions};
use super::signal::FULL_SCALE_PER_MILLE;
use super::supervision_stub::CREDITED_OUTPUTS;
use crate::{LIGHT_LIFT, LIGHTS, SLED, SLED_PROFILE};
use ethercat_devices_beckhoff::Terminals;
use ethercat_frontend::{Clients, fault_code};
use ethercat_machine_file::{Machine, StatedScale};
use ethercat_port::axis_part;
use ethercat_port::{AxisState, Description, Reading, TargetId, TargetKind, Value};
use ethercat_realtime::Conversion;
use ethercat_realtime::functions::utility::MOVE_PROFILE_CHANGES;
use std::collections::BTreeMap;
use std::sync::Arc;

/// How a client of 0.0.5 reads or sets a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SignalUse {
    Input,
    Output,
    /// An output between 0 and 1000 per mille of its range.
    PerMille,
}

/// One of the machine's signals as 0.0.5 has them: a level or an amount a terminal carries.
pub(crate) struct Signal {
    pub target: TargetId,
    pub used_as: SignalUse,
    pub place: Place,
    pub group: String,
    /// The outputs an interlock keeps off while this one is on.
    pub interlocked_with: Vec<String>,
    /// A session that commands it is credited with it.
    pub credited: bool,
    /// Of an output used per mille.
    pub range: Option<CountRange>,
}

/// An analog output as 0.0.5 commands it: in per mille of the highest count its terminal takes,
/// whatever unit the machine file gives the signal.
pub(crate) struct CountRange {
    scale: StatedScale,
    highest: f64,
}

impl CountRange {
    pub fn per_mille_of(&self, value: f64) -> f64 {
        self.scale.to_device(value) / self.highest * f64::from(FULL_SCALE_PER_MILLE)
    }

    pub fn value_at(&self, per_mille: i32) -> f64 {
        self.scale.from_device(f64::from(per_mille) / f64::from(FULL_SCALE_PER_MILLE) * self.highest)
    }
}

pub(crate) struct Sled {
    pub homed: HomedAxis,
    pub position: TargetId,
    pub speed: TargetId,
    pub torque: TargetId,
    pub held: TargetId,
    pub fault_code: TargetId,
    pub safe_torque_off: TargetId,
    pub move_speed: TargetId,
    pub move_acceleration: TargetId,
    pub profile: Option<SpeedChanges>,
}

/// What a move with speed changes is sent with.
pub(crate) struct SpeedChanges {
    /// Of each change, its position and its speed.
    pub changes: [(TargetId, TargetId); MOVE_PROFILE_CHANGES],
    pub count: TargetId,
}

pub(crate) struct LightLift {
    pub homed: HomedAxis,
    pub height: TargetId,
    pub fault_codes: [TargetId; LIGHTS.len()],
    /// How much higher the second light stands, in micrometres.
    pub offset_um: i32,
}

pub(crate) struct MachineOf005 {
    pub clients: Clients,
    pub sessions: Arc<Sessions>,
    /// By name.
    pub signals: BTreeMap<String, Signal>,
    pub sled: Option<Sled>,
    pub light_lift: Option<LightLift>,
    pub safety: Option<SafetyController>,
    pub diagnostics: ReadDevices,
}

/// The channel an axis is on, for a session that is credited with it.
const AXIS_CHANNEL: u32 = 0;

fn part(machine: &Description, axis: &str, part: &str) -> Option<TargetId> {
    machine.target(&format!("{axis}.{part}"))
}

fn device_of(machine: &Description, target: TargetId) -> Option<u16> {
    machine.targets[usize::from(target)].device
}

/// The axis of this name, in the unit 0.0.5's clients command it in: they send bare numbers, so in
/// another unit it would go somewhere else than they say.
fn axis_in(machine: &Description, unit: &str, name: &str) -> Option<TargetId> {
    let axis = machine.target(name)?;
    let stated = machine.targets[usize::from(axis)].unit.as_deref();
    if stated != Some(unit) {
        tracing::error!(target = name, unit = stated, "not served to 0.0.5's clients, who command it in {unit}");
        return None;
    }
    Some(axis)
}

/// For each output, the others of its `mutually_exclusive` blocks.
fn interlocked_with(file: &Machine, output: &str) -> Vec<String> {
    let interlocks = file.functions.iter().filter(|block| block.block_type == "mutually_exclusive");
    let members = interlocks.filter_map(|block| {
        let members = block.keys.get("members")?.as_array()?;
        Some(members.iter().filter_map(|member| member.as_str()).collect::<Vec<_>>())
    });
    let with_it = members.filter(|members| members.contains(&output)).flatten();
    with_it.filter(|member| *member != output).map(str::to_owned).collect()
}

fn signals(machine: &Description, file: &Machine) -> BTreeMap<String, Signal> {
    let of = |signal: &ethercat_machine_file::Signal| {
        let target = machine.target(&signal.name)?;
        let info = &machine.targets[usize::from(target)];
        let count_range = || {
            let (_, highest) = Terminals::count_range(&file.device(signal.device)?.model)?;
            Some(CountRange { scale: signal.scale.clone()?, highest: highest.into() })
        };
        let (used_as, range) = match (info.kind, info.writable) {
            (TargetKind::Boolean, false) => (SignalUse::Input, None),
            (TargetKind::Boolean, true) => (SignalUse::Output, None),
            (TargetKind::Float, true) => (SignalUse::PerMille, Some(count_range()?)),
            _ => return None,
        };
        let channel = signal.config.get("channel")?.as_integer()?;
        let of_005 = Signal {
            target,
            used_as,
            place: (signal.device, u32::try_from(channel).ok()?),
            group: signal.group.clone().unwrap_or_default(),
            interlocked_with: interlocked_with(file, &signal.name),
            credited: CREDITED_OUTPUTS.contains(&signal.name.as_str()),
            range,
        };
        Some((signal.name.clone(), of_005))
    };
    file.signals.iter().filter_map(of).collect()
}

fn speed_changes(machine: &Description) -> Option<SpeedChanges> {
    let mut changes = [(0, 0); MOVE_PROFILE_CHANGES];
    for (number, change) in (1..).zip(&mut changes) {
        let of = |what: &str| part(machine, SLED_PROFILE, &format!("{what}_{number}"));
        *change = (of("at")?, of("speed")?);
    }
    Some(SpeedChanges { changes, count: part(machine, SLED_PROFILE, "count")? })
}

fn sled(machine: &Description) -> Option<Sled> {
    let axis = axis_in(machine, "mm", SLED)?;
    let of = |name: &str| part(machine, SLED, name);
    Some(Sled {
        homed: HomedAxis::new(axis, (device_of(machine, axis)?, AXIS_CHANNEL)),
        position: of(axis_part::POSITION)?,
        speed: of(axis_part::SPEED)?,
        torque: of(axis_part::TORQUE)?,
        held: of(axis_part::HELD)?,
        fault_code: of(axis_part::FAULT_CODE)?,
        safe_torque_off: of(axis_part::SAFE_TORQUE_OFF)?,
        move_speed: of(axis_part::MOVE_SPEED)?,
        move_acceleration: of(axis_part::MOVE_ACCELERATION)?,
        profile: speed_changes(machine),
    })
}

fn light_lift(machine: &Description, file: &Machine) -> Option<LightLift> {
    let lift = axis_in(machine, "um", LIGHT_LIFT)?;
    let [first, second] = LIGHTS;
    let axes = &file.combined_axes.iter().find(|combined| combined.name == LIGHT_LIFT)?.axes;
    let device = device_of(machine, machine.target(first)?)?;
    let fault_code = |light: &str| part(machine, light, axis_part::FAULT_CODE);
    Some(LightLift {
        homed: HomedAxis::new(lift, (device, AXIS_CHANNEL)),
        height: part(machine, LIGHT_LIFT, axis_part::POSITION)?,
        fault_codes: [fault_code(first)?, fault_code(second)?],
        offset_um: whole(axes.get(second)? - axes.get(first)?),
    })
}

impl MachineOf005 {
    pub fn new(clients: Clients, file: &Machine) -> MachineOf005 {
        let machine = clients.description().clone();
        let signals = signals(&machine, file);
        let sessions = Arc::new(Sessions::new(machine.boot_id.to_string()));
        sessions.end_at_each_control_loss(&clients);
        MachineOf005 {
            sessions,
            sled: sled(&machine),
            light_lift: light_lift(&machine, file),
            safety: SafetyController::of(&clients, file, &signals),
            diagnostics: ReadDevices::new(&machine, file, &signals),
            signals,
            clients,
        }
    }

    pub fn reading(&self, target: TargetId) -> Reading {
        let (_, readings) = super::on_change::readings(&self.clients, &[target]);
        readings[0]
    }
}

/// So many periods as milliseconds, which is how 0.0.5 tells times and ages.
pub(crate) fn milliseconds(machine: &Description, periods: u64) -> u64 {
    let milliseconds = machine.period.as_nanos() * u128::from(periods) / 1_000_000;
    u64::try_from(milliseconds).unwrap_or(u64::MAX)
}

pub(crate) fn whole(amount: f64) -> i32 {
    amount.round() as i32
}

pub(crate) fn level(reading: &Reading) -> bool {
    reading.value == Value::Boolean(true)
}

pub(crate) fn measured(reading: &Reading) -> Option<f64> {
    reading.value.float().ok()
}

/// 0.0.5 tells an integer in 32 bits: one beyond them as the last that fits.
pub(crate) fn number(reading: &Reading) -> i32 {
    let number = reading.value.integer().unwrap_or(0);
    i32::try_from(number).unwrap_or(if number < 0 { i32::MIN } else { i32::MAX })
}

/// An axis nobody can read is in error.
pub(crate) fn axis_state(reading: &Reading) -> AxisState {
    match reading.value {
        Value::Axis(state) => state,
        _ => AxisState::Error,
    }
}

/// The code an axis's `fault_code` part reads, where it is in a fault, with the drive's text.
pub(crate) fn fault(machine: &Description, part: TargetId, reading: &Reading) -> Option<(u32, String)> {
    let code = fault_code(reading.value)?;
    let text = machine.targets[usize::from(part)].meaning_of(code);
    Some((code, text.map_or_else(|| format!("unknown drive alarm 0x{code:04X}"), str::to_owned)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_port::TargetInfo;
    use std::time::Duration;

    fn machine(target: TargetInfo) -> Description {
        Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::ZERO,
            targets: vec![target],
            devices: Vec::new(),
            functions: Vec::new(),
            ring_mismatches: Vec::new(),
        }
    }

    #[test]
    fn a_fault_code_is_told_as_the_drive_reports_it_up_to_the_largest() {
        let machine = machine(TargetInfo::new("Axis.fault_code", TargetKind::Integer));
        for reported in [1 << 31, u32::MAX] {
            let reading = Reading { value: Value::Integer(reported.into()), fresh_at: Some(1) };
            let (code, text) = fault(&machine, 0, &reading).expect("a fault");
            assert_eq!(code, reported);
            assert!(text.contains(&format!("{reported:X}")), "{text}");
        }
    }

    #[test]
    fn an_integer_beyond_32_bits_is_told_as_the_last_that_fits() {
        let told = |integer| number(&Reading { value: Value::Integer(integer), fresh_at: Some(1) });
        assert_eq!([i64::MIN, -7, i64::MAX].map(told), [i32::MIN, -7, i32::MAX]);
    }

    #[test]
    fn an_analog_output_is_a_signal_of_0_0_5_with_a_scale_and_none_as_a_count() {
        let file = |scale: &str| {
            Machine::parse(&format!(
                r#"
            machine = "lamp"
            period_us = 1000
            [[device]]
            position = 0
            model = "EL4002"
            [signal.Lamp]
            device = 0
            kind = "integer"
            channel = 0
            {scale}
            "#,
            ))
            .unwrap_or_else(|error| panic!("{error}"))
        };
        let scaled = "scale = { unit = \"V\", device = 3276 }";
        let in_volts = (scaled, TargetKind::Float, Some(SignalUse::PerMille));
        for (scale, kind, used_as) in [in_volts, ("", TargetKind::Integer, None)] {
            let lamp = TargetInfo { writable: true, ..TargetInfo::new("Lamp", kind) };
            let signals = signals(&machine(lamp), &file(scale));
            assert_eq!(signals.get("Lamp").map(|signal| signal.used_as), used_as, "{scale}");
        }
    }
}
