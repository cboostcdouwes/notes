use std::time::{Duration, Instant};

/// Index into [`Description::targets`].
pub type TargetId = u16;
/// Index into [`Description::functions`].
pub type FunctionId = u16;
/// Chosen by the sender, echoed in the command's outcome.
pub type CommandId = u64;

/// Fixed for the life of the process.
#[derive(Debug, Clone)]
pub struct Description {
    pub machine: String,
    /// New on every start, so a client can tell that every virtual signal is back at its initial
    /// value and every pending outcome is gone.
    pub boot_id: u64,
    /// Hash of the interface (target names, kinds and units), not of calibration values.
    pub fingerprint: u64,
    pub period: Duration,
    pub targets: Vec<TargetInfo>,
    /// The function blocks running in the realtime part, in the order they were added.
    pub functions: Vec<FunctionInfo>,
    /// Every difference between the ring and the configuration. Not empty means the bus stays in
    /// PRE-OP and every command is rejected.
    pub ring_mismatches: Vec<String>,
}

impl Description {
    pub fn target(&self, name: &str) -> Option<TargetId> {
        let index = self.targets.iter().position(|target| target.name == name)?;
        Some(index as TargetId)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetInfo {
    pub name: String,
    pub kind: TargetKind,
    pub origin: Origin,
    /// Ring position of the device that declared it; `None` for a virtual signal of the
    /// configuration and for the cycle's own.
    pub device: Option<u16>,
    pub group: Option<String>,
    /// The accepted command range, for analog outputs.
    pub range: Option<(i16, i16)>,
    /// The unit of the target's values where its kind doesn't fix one: an axis's length unit
    /// (speeds are that per second), a measurement's unit.
    pub unit: Option<&'static str>,
}

/// Where a target's value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// An exchange with a device carries it: an input is not known until one did, and stale
    /// after one failed.
    Wired,
    /// The server's own state, which no terminal backs: always known, never stale.
    Virtual,
}

/// The closed set of capabilities a target can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetKind {
    DigitalIn,
    DigitalOut,
    AnalogOut,
    /// A positioning axis: reads as [`Value::Axis`], takes [`Value::AxisCommand`].
    Axis,
    /// A measured quantity with the sensor's own grading of it. Read-only.
    Measurement,
    /// One function block of a safety controller's logic. Read-only.
    SafetyBlock,
}

impl TargetKind {
    pub fn writable(self) -> bool {
        matches!(
            self,
            TargetKind::DigitalOut | TargetKind::AnalogOut | TargetKind::Axis
        )
    }

    /// Whether a command with this value can be meant for a target of this kind.
    pub fn takes(self, value: &Value) -> bool {
        matches!(
            (self, value),
            (TargetKind::DigitalOut, Value::Digital(_))
                | (TargetKind::AnalogOut, Value::Analog(_))
                | (TargetKind::Axis, Value::AxisCommand(_))
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            TargetKind::DigitalIn => "digital_in",
            TargetKind::DigitalOut => "digital_out",
            TargetKind::AnalogOut => "analog_out",
            TargetKind::Axis => "axis",
            TargetKind::Measurement => "measurement",
            TargetKind::SafetyBlock => "safety_block",
        }
    }
}

/// A function block: the functions the configuration added under one name.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionInfo {
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Digital(bool),
    /// Terminal counts.
    Analog(i16),
    /// What an axis reports.
    Axis(AxisReading),
    /// What an axis is told to do. Never a reading.
    AxisCommand(AxisCommand),
    /// `None` while the sensor exchanges but has no measurement.
    Measurement(Option<Measurement>),
    SafetyBlock(BlockStatus),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measurement {
    /// In the target's unit.
    pub value: i32,
    pub quality: Quality,
}

/// How usable the sensor itself considers a measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Insufficient,
    Acceptable,
    Good,
    Excellent,
    Unknown,
}

/// A safety function block as the safety logic reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockStatus {
    /// 0 undefined (no data), 1 RUN, 2 STOP, 3 SAFE, 4 ERROR, 5 RESET, 6 START.
    pub state: u8,
    /// The block's diagnosis word.
    pub diag: u16,
}

impl Value {
    /// Whether going from `before` to this value is reported as an [`Event::Changed`]. Levels,
    /// states and codes are; a quantity that moves every period (a position, a speed, a
    /// measured value) is not, and is read from the state.
    pub fn changed(&self, before: &Value) -> bool {
        match (self, before) {
            (Value::Axis(now), Value::Axis(before)) => {
                (now.state, now.held, now.fault_code, now.safe_torque_off)
                    != (
                        before.state,
                        before.held,
                        before.fault_code,
                        before.safe_torque_off,
                    )
            }
            (Value::Measurement(now), Value::Measurement(before)) => {
                now.map(|m| m.quality) != before.map(|m| m.quality)
            }
            _ => self != before,
        }
    }

    pub fn digital(self) -> Result<bool, Reason> {
        match self {
            Value::Digital(level) => Ok(level),
            _ => Err(Reason::WrongValueKind),
        }
    }

    pub fn analog(self) -> Result<i16, Reason> {
        match self {
            Value::Analog(counts) => Ok(counts),
            _ => Err(Reason::WrongValueKind),
        }
    }

    pub fn axis_command(self) -> Result<AxisCommand, Reason> {
        match self {
            Value::AxisCommand(command) => Ok(command),
            _ => Err(Reason::WrongValueKind),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisState {
    /// The power stage is off and stays off until it is enabled.
    Disabled,
    NotHomed,
    Idle,
    Homing,
    Moving,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisReading {
    pub state: AxisState,
    /// In the target's unit.
    pub position: i32,
    /// In the target's unit per second.
    pub speed: i32,
    /// In 0.1% of rated torque; `None` when the drive doesn't report it.
    pub torque: Option<i32>,
    /// A hold was asked for; true while decelerating and while standing held.
    pub held: bool,
    /// The drive's alarm code while it reports a fault; `None` without a fault, or when the
    /// drive doesn't put the code on the wire.
    pub fault_code: Option<u32>,
    /// Whether the safe-torque-off input is open; `None` means unknown, never closed.
    pub safe_torque_off: Option<bool>,
}

impl AxisReading {
    pub const INITIAL: AxisReading = AxisReading {
        state: AxisState::NotHomed,
        position: 0,
        speed: 0,
        torque: None,
        held: false,
        fault_code: None,
        safe_torque_off: None,
    };
}

/// A speed change at an absolute position on the way to the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpeedChange {
    pub position: i32,
    pub speed: u32,
}

pub const MAX_SPEED_CHANGES: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisCommand {
    /// Switch the power stage on, for a drive that doesn't do so by itself.
    Enable,
    /// Switch the power stage off.
    Disable,
    Home,
    /// Position in the target's unit, speed and acceleration in that unit per second and per
    /// second squared. `None` asks for the speed or acceleration the drive is configured with.
    MoveTo {
        position: i32,
        speed: Option<u32>,
        acceleration: Option<u32>,
    },
    /// One final target with speed changes on the way; the first `changes_len` entries count.
    MoveProfile {
        position: i32,
        speed: u32,
        acceleration: u32,
        changes: [SpeedChange; MAX_SPEED_CHANGES],
        changes_len: u8,
    },
    Stop,
    Hold,
    Resume,
    ResetFault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub id: CommandId,
    pub target: TargetId,
    pub value: Value,
}

/// The latest period, as the cycle thread published it.
#[derive(Debug, Clone)]
pub struct State {
    /// Counts periods since start.
    pub period: u64,
    /// Monotonic time at the start of this period.
    pub at: Instant,
    pub bus: BusState,
    /// One per target, in [`Description::targets`] order.
    pub readings: Box<[Reading]>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BusState {
    /// False while the ring mismatches the description or the last exchange failed.
    pub exchanging: bool,
    pub failed_exchanges: u64,
    /// Periods whose deadline passed before the cycle got to them.
    pub overruns: u64,
    /// Longest time the cycle functions took in one period, since start.
    pub functions_max: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// For an input the last decoded level, for an output what the next exchange carries, for a
    /// virtual signal its value.
    pub value: Value,
    /// Period of the last valid exchange that carried it; for a target of [`Origin::Virtual`]
    /// the period of the state. `None` means never: the value is not a reading and must not be
    /// shown as one.
    pub fresh_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Outcome {
        id: CommandId,
        outcome: Outcome,
        period: u64,
    },
    /// A target's value changed in this period, as [`Value::changed`] defines a change.
    Changed {
        target: TargetId,
        value: Value,
        period: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Carried by an exchange the devices acknowledged; for a virtual signal, written.
    Applied,
    /// Never reached the outputs.
    Rejected(Reason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// A function called for every command refused it, with the function's own reason.
    Refused {
        function: FunctionId,
        why: &'static str,
    },
    /// It was taken, and a function then set its target to another value in the same period,
    /// so the command's value never reached the outputs.
    Overridden { function: FunctionId },
    RingMismatch,
    NotExchanging,
    UnknownTarget,
    ReadOnly,
    WrongValueKind,
    OutOfRange,
    /// The device refused it, with the device's own reason.
    Device(&'static str),
}
