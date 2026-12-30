//! The machine under the names 0.0.5's clients use: its signals, the sled, the light lift and
//! the safety controller. A machine that lacks one of them has it answered as not there.

use super::diagnostics::ReadDevices;
use super::homing::HomedAxis;
use super::safety::SafetyController;
use super::sessions::{Place, Sessions};
use super::supervision_stub::CREDITED_OUTPUTS;
use crate::light_lift::second_light_higher_by;
use crate::{LIGHT_LIFT, LIGHTS, SLED, SLED_PROFILE};
use ethercat_frontend::Clients;
use ethercat_machine_file::Machine;
use ethercat_port::axis_part;
use ethercat_port::{AxisState, Description, Reading, TargetId, TargetKind, Value};
use ethercat_realtime::functions::utility::MOVE_PROFILE_CHANGES;
use std::collections::BTreeMap;
use std::sync::Arc;

/// How a client of 0.0.5 reads or sets a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SignalUse {
    Input,
    Output,
    /// An output between 0 and 1000 per mille of its range.
    PerMille,
}

/// One of the machine's signals as 0.0.5 has them: a level or an amount a terminal carries.
pub(super) struct Signal {
    pub target: TargetId,
    pub used_as: SignalUse,
    pub place: Place,
    pub group: String,
    /// The outputs an interlock keeps off while this one is on.
    pub interlocked_with: Vec<String>,
    /// A session that commands it is credited with it.
    pub credited: bool,
}

pub(super) struct Sled {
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

/// What a move with speed changes is given with.
pub(super) struct SpeedChanges {
    /// Of each change, its position and its speed.
    pub changes: [(TargetId, TargetId); MOVE_PROFILE_CHANGES],
    pub count: TargetId,
}

pub(super) struct LightLift {
    pub homed: HomedAxis,
    pub height: TargetId,
    pub fault_codes: [TargetId; LIGHTS.len()],
    /// How much higher the second light stands, in micrometres.
    pub offset_um: i32,
}

pub(super) struct MachineOf005 {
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
        let used_as = match (info.kind, info.writable) {
            (TargetKind::Digital, false) => SignalUse::Input,
            (TargetKind::Digital, true) => SignalUse::Output,
            (TargetKind::Decimal, true) => SignalUse::PerMille,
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
    let axis = machine.target(SLED)?;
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
    let lift = machine.target(LIGHT_LIFT)?;
    let [first, second] = LIGHTS;
    let device = device_of(machine, machine.target(first)?)?;
    let fault_code = |light: &str| part(machine, light, axis_part::FAULT_CODE);
    Some(LightLift {
        homed: HomedAxis::new(lift, (device, AXIS_CHANNEL)),
        height: part(machine, LIGHT_LIFT, axis_part::POSITION)?,
        fault_codes: [fault_code(first)?, fault_code(second)?],
        offset_um: whole(second_light_higher_by(file)),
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
pub(super) fn milliseconds(machine: &Description, periods: u64) -> u64 {
    let milliseconds = machine.period.as_nanos() * u128::from(periods) / 1_000_000;
    u64::try_from(milliseconds).unwrap_or(u64::MAX)
}

pub(super) fn whole(amount: f64) -> i32 {
    amount.round() as i32
}

pub(super) fn level(reading: &Reading) -> bool {
    reading.value == Value::Digital(true)
}

pub(super) fn measured(reading: &Reading) -> Option<f64> {
    match reading.value {
        Value::Decimal(amount) => amount,
        _ => None,
    }
}

pub(super) fn number(reading: &Reading) -> i32 {
    match reading.value {
        Value::Number(number) => number,
        _ => 0,
    }
}

/// An axis nobody can read is in error.
pub(super) fn axis_state(reading: &Reading) -> AxisState {
    match reading.value {
        Value::Axis(state) => state,
        _ => AxisState::Error,
    }
}

/// The code an axis's `fault_code` part reads, where it is in a fault, with the drive's text.
pub(super) fn fault(machine: &Description, part: TargetId, reading: &Reading) -> Option<(u32, String)> {
    let code = u32::try_from(number(reading)).ok().filter(|code| *code != 0)?;
    let text = machine.targets[usize::from(part)].fault(code);
    Some((code, text.map_or_else(|| format!("unknown drive alarm 0x{code:04X}"), str::to_owned)))
}
