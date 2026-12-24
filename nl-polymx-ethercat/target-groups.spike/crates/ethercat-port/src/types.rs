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
    /// Every device found on the ring, by ring position, whether the configuration declares it
    /// or not.
    pub devices: Vec<Identity>,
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

/// What a device on the ring says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub vendor: u32,
    pub product: u32,
    pub revision: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetInfo {
    pub name: String,
    pub kind: TargetKind,
    pub origin: Origin,
    /// Ring position of the device that declared it; `None` for a virtual signal of the
    /// configuration and for the cycle's own.
    pub device: Option<u16>,
    /// What an axis can be used for beyond what every axis takes; a command of another feature
    /// is rejected. Empty for a target of another kind.
    pub features: Vec<AxisFeature>,
    /// The limits of the target's quantities. A quantity that is not listed has none, as the
    /// position of a rotary axis.
    pub limits: Vec<(Quantity, Limits)>,
    /// The unit of the target's values where its kind doesn't fix one: an axis's length unit
    /// (speeds are that per second), a measurement's unit.
    pub unit: Option<&'static str>,
    /// What the fault codes of the target's device mean, by code: of an axis, those its
    /// reading carries as `fault_code`. Empty where the device's driver has none.
    pub fault_codes: &'static [(u32, &'static str)],
}

impl TargetInfo {
    /// What a fault code of the target means; `None` for a code its driver doesn't know.
    pub fn fault(&self, code: u32) -> Option<&'static str> {
        let found = self.fault_codes.iter().find(|(of, _)| *of == code);
        found.map(|(_, text)| *text)
    }

    pub fn limits_of(&self, quantity: Quantity) -> Option<Limits> {
        let found = self.limits.iter().find(|(of, _)| *of == quantity);
        found.map(|(_, limits)| *limits)
    }
}

/// What of a target's value a limit bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Quantity {
    /// The value itself, where a target has one number: an analog output's counts.
    Value,
    /// An axis's position, in the target's unit.
    Position,
    /// An axis's speed, in the target's unit per second.
    Speed,
    /// An axis's acceleration, in the target's unit per second squared.
    Acceleration,
    /// An axis's torque, in 0.1% of rated torque.
    Torque,
}

/// The bounds of one quantity, both included. A side that is `None` is not bounded.
///
/// On a target that takes commands they bound what is commanded: the cycle rejects a value
/// outside them as [`Reason::OutOfRange`] before it reaches the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub min: Option<i64>,
    pub max: Option<i64>,
}

impl Limits {
    /// No bound on either side. Stating it says that a quantity has no limits, as the position
    /// of a rotary axis.
    pub const UNBOUNDED: Limits = Limits {
        min: None,
        max: None,
    };

    pub fn between(min: i64, max: i64) -> Limits {
        Limits {
            min: Some(min),
            max: Some(max),
        }
    }

    pub fn contains(&self, amount: i64) -> bool {
        self.min.is_none_or(|min| amount >= min) && self.max.is_none_or(|max| amount <= max)
    }

    /// The limits that hold what both hold.
    pub fn within(self, other: Limits) -> Limits {
        let narrower = |a: Option<i64>, b: Option<i64>, pick: fn(i64, i64) -> i64| match (a, b) {
            (Some(a), Some(b)) => Some(pick(a, b)),
            (one, other) => one.or(other),
        };
        Limits {
            min: narrower(self.min, other.min, i64::max),
            max: narrower(self.max, other.max, i64::min),
        }
    }

    /// Whether no value is within them.
    pub fn is_empty(&self) -> bool {
        matches!((self.min, self.max), (Some(min), Some(max)) if min > max)
    }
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
#[non_exhaustive]
pub enum TargetKind {
    DigitalIn,
    DigitalOut,
    /// Terminal counts, read. Read-only.
    AnalogIn,
    AnalogOut,
    /// A positioning axis: reads as [`Value::Axis`], takes [`Value::AxisCommand`].
    Axis,
    /// A measured quantity. Read-only.
    Measurement,
    /// One function block of a safety controller's logic. Read-only.
    SafetyBlock,
    /// A number a function block keeps or a device reports. Read-only.
    NumberIn,
    /// A number a client gives the function blocks.
    NumberOut,
}

impl TargetKind {
    pub fn writable(self) -> bool {
        matches!(
            self,
            TargetKind::DigitalOut
                | TargetKind::AnalogOut
                | TargetKind::Axis
                | TargetKind::NumberOut
        )
    }

    /// Whether a change of the target's value is an event. An analog input's is not: its
    /// counts move with noise in every period, and a client reads them from the state.
    pub fn reports_changes(self) -> bool {
        self != TargetKind::AnalogIn
    }

    /// Whether a command with this value can be meant for a target of this kind.
    pub fn takes(self, value: &Value) -> bool {
        matches!(
            (self, value),
            (TargetKind::DigitalOut, Value::Digital(_))
                | (TargetKind::AnalogOut, Value::Analog(_))
                | (TargetKind::Axis, Value::AxisCommand(_))
                | (TargetKind::NumberOut, Value::Number(_))
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            TargetKind::DigitalIn => "digital_in",
            TargetKind::DigitalOut => "digital_out",
            TargetKind::AnalogIn => "analog_in",
            TargetKind::AnalogOut => "analog_out",
            TargetKind::Axis => "axis",
            TargetKind::Measurement => "measurement",
            TargetKind::SafetyBlock => "safety_block",
            TargetKind::NumberIn => "number_in",
            TargetKind::NumberOut => "number_out",
        }
    }
}

/// A function block: the functions the configuration added under one name.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionInfo {
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Value {
    Digital(bool),
    /// Terminal counts.
    Analog(i16),
    /// What an axis reports.
    Axis(AxisReading),
    /// What an axis is told to do. Never a reading.
    AxisCommand(AxisCommand),
    /// In the target's unit, always a finite number. `None` while the sensor exchanges but
    /// has no measurement.
    Measurement(Option<f64>),
    SafetyBlock(BlockStatus),
    /// A number of a function block's or a device's own meaning.
    Number(i32),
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
    /// states, codes and numbers are, and a measurement that starts or stops being there; a
    /// quantity that moves every period (a position, a speed, a measured value) is not, and is
    /// read from the state.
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
                now.is_some() != before.is_some()
            }
            _ => self != before,
        }
    }

    /// Calls `each` for every quantity this value commands: an analog output's counts, a
    /// number, and of an axis's move its position, speed and acceleration, with those of its
    /// speed changes. A move by a distance commands no position until the cycle has worked it
    /// out. A speed the axis is to follow counts by its size, either way round.
    pub fn quantities(&self, mut each: impl FnMut(Quantity, i64)) {
        match *self {
            Value::Analog(counts) => each(Quantity::Value, counts.into()),
            Value::AxisCommand(AxisCommand::MoveTo {
                position,
                speed,
                acceleration,
                ..
            }) => {
                each(Quantity::Position, position.into());
                if let Some(speed) = speed {
                    each(Quantity::Speed, speed.into());
                }
                if let Some(acceleration) = acceleration {
                    each(Quantity::Acceleration, acceleration.into());
                }
            }
            // Standing still is within any limits of a speed.
            Value::AxisCommand(AxisCommand::Speed { speed }) if speed != 0 => {
                each(Quantity::Speed, i64::from(speed).abs());
            }
            Value::AxisCommand(AxisCommand::Torque { torque }) => {
                each(Quantity::Torque, torque.into());
            }
            Value::Number(number) => each(Quantity::Value, number.into()),
            Value::AxisCommand(AxisCommand::MoveBy {
                speed,
                acceleration,
                ..
            }) => {
                if let Some(speed) = speed {
                    each(Quantity::Speed, speed.into());
                }
                if let Some(acceleration) = acceleration {
                    each(Quantity::Acceleration, acceleration.into());
                }
            }
            Value::AxisCommand(AxisCommand::MoveProfile {
                position,
                speed,
                acceleration,
                changes,
                changes_len,
            }) => {
                each(Quantity::Position, position.into());
                each(Quantity::Speed, speed.into());
                each(Quantity::Acceleration, acceleration.into());
                for change in changes.iter().take(changes_len.into()) {
                    each(Quantity::Position, change.position.into());
                    each(Quantity::Speed, change.speed.into());
                }
            }
            _ => {}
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
#[non_exhaustive]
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
    /// Where the last move the axis took ends, in the target's unit, while the axis moves there
    /// or stands there. `None` once the axis was stopped, homed, switched off or in a fault,
    /// and before its first move. The cycle keeps it, not the drive's driver.
    pub target: Option<i32>,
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
        target: None,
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

/// Which way round a rotary axis goes to a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The shorter way; the positive one where both are as long.
    Shortest,
    Positive,
    Negative,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisCommand {
    /// Switch the power stage on. It is off from the start, and after a `Disable`, a fault or a
    /// loss of power, until this. While it is off the axis reads as disabled and takes nothing
    /// that would move it.
    Enable,
    /// Switch the power stage off.
    Disable,
    Home,
    /// Position in the target's unit, speed and acceleration in that unit per second and per
    /// second squared. `None` asks for the highest speed or acceleration the machine states for
    /// the axis. `direction` is for a rotary axis: which way round it goes
    /// there, the shorter way where none is given. On any other axis a direction is refused.
    MoveTo {
        position: i32,
        speed: Option<u32>,
        acceleration: Option<u32>,
        direction: Option<Direction>,
    },
    /// A move by a distance in the target's unit, from where the axis's last move ends
    /// ([`AxisReading::target`]), or from its position where it has no such end. Speed and
    /// acceleration as in `MoveTo`. The cycle works out the position; a drive's driver gets a
    /// `MoveTo`.
    MoveBy {
        distance: i32,
        speed: Option<u32>,
        acceleration: Option<u32>,
    },
    /// Go at a speed, in the target's unit per second, its sign the direction, until another
    /// command. Made to be given anew in any period: the axis follows the last one given, and
    /// only a `Stop` ends it. Zero stands still without ending it.
    Speed { speed: i32 },
    /// Push with a torque, in 0.1% of rated torque, its sign the direction, until another
    /// command. Given and ended as `Speed`.
    Torque { torque: i32 },
    /// One final target with speed changes on the way; the first `changes_len` entries count.
    MoveProfile {
        position: i32,
        speed: u32,
        acceleration: u32,
        changes: [SpeedChange; MAX_SPEED_CHANGES],
        changes_len: u8,
    },
    Stop,
    /// Brake to a standstill and keep the `MoveTo`, `MoveBy` or `MoveProfile` under way for a
    /// `Resume`. A `Stop` drops it.
    Hold,
    /// Go on with the held move, to the target it had.
    Resume,
    ResetFault,
}

/// What an axis can be used for beyond what every axis takes: an enable, a disable, a home, a
/// stop, a fault reset, and the hold and resume of a move.
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case"))]
#[non_exhaustive]
pub enum AxisFeature {
    /// A move to a position or by a distance.
    Positioning,
    /// A move that changes its speed at positions on its way.
    MoveProfile,
    /// Following a speed.
    Speed,
    /// Following a torque.
    Torque,
}

impl AxisCommand {
    /// The feature an axis needs for this command, or `None` where every axis takes it.
    pub fn feature(&self) -> Option<AxisFeature> {
        match self {
            AxisCommand::Enable
            | AxisCommand::Disable
            | AxisCommand::Home
            | AxisCommand::Stop
            | AxisCommand::Hold
            | AxisCommand::Resume
            | AxisCommand::ResetFault => None,
            AxisCommand::MoveTo { .. } | AxisCommand::MoveBy { .. } => {
                Some(AxisFeature::Positioning)
            }
            AxisCommand::MoveProfile { .. } => Some(AxisFeature::MoveProfile),
            AxisCommand::Speed { .. } => Some(AxisFeature::Speed),
            AxisCommand::Torque { .. } => Some(AxisFeature::Torque),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// For an input the last decoded level, for an output what the next exchange carries, for a
    /// virtual signal its value.
    pub value: Value,
    /// Period of the last valid exchange that carried it; for a target of [`Origin::Virtual`]
    /// the period of the state. `None` means never: the value is not a reading and must not be
    /// shown as one.
    pub fresh_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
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
#[non_exhaustive]
pub enum Reason {
    /// A function called for every command refused it, with the function's own reason.
    Refused {
        function: FunctionId,
        why: &'static str,
    },
    RingMismatch,
    NotExchanging,
    UnknownTarget,
    ReadOnly,
    WrongValueKind,
    OutOfRange,
    /// The axis does not have this command: its driver does not take it, or the machine states
    /// the commands the axis is used with and this is not one of them.
    NoSuchCommand,
    /// The axis has the command and does not take it now.
    Axis(AxisRefusal),
    /// The device refused it, with the device's own reason.
    Device(&'static str),
}

/// Why an axis does not take a command now. The same on every drive: a driver gives a reason
/// of its own ([`Reason::Device`]) only for what no other drive has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AxisRefusal {
    /// The power stage is off or still coming on.
    NotEnabled,
    /// The axis has no reference.
    NotHomed,
    /// The drive is in a fault, or a move that failed left the axis in error.
    Faulted,
    /// A fault reset where the drive reports no fault.
    NotFaulted,
    /// Something is queued, running or held.
    Busy,
    /// A hold where no move is queued or under way.
    NoMove,
    /// A resume where no move is held.
    NotHeld,
    /// The safety circuit keeps the torque off.
    SafeTorqueOff,
    /// A move names no speed and the machine states no highest speed for the axis.
    SpeedNotStated,
    /// A move with speed changes that do not lie in order between its start and its target.
    InvalidProfile,
    /// A move names a direction and the axis is not rotary.
    // Provisional name.
    NotRotary,
    /// The driver could not verify at the start how the drive is set up, so nothing that
    /// moves the axis is taken.
    SetupUnverified,
}

/// The codes of the conditions an axis can have, the same on every drive: an axis's condition
/// is the signal named `<axis>.<code>`. A driver declares those it can tell, and codes of its
/// own only for what no other drive has.
pub mod axis_condition {
    /// The drive is in a fault.
    pub const DRIVE_FAULT: &str = "drive_fault";
    /// The power stage went off without a `Disable` and without a fault; lasts until the next
    /// `Enable`.
    pub const POWER_LOST: &str = "power_lost";
    /// The last homing run failed; lasts until the next one starts.
    pub const HOMING_FAILED: &str = "homing_failed";
    /// A move with speed changes was given up because the axis passed several of them in one
    /// period. Like the next two it lasts until the axis is homed.
    pub const SPEED_CHANGES_SKIPPED: &str = "speed_changes_skipped";
    /// Given up because the axis passed a change before the drive had taken the one before it.
    pub const SPEED_CHANGE_TOO_EARLY: &str = "speed_change_too_early";
    /// Given up because the axis reached its target with changes still to make.
    pub const TARGET_BEFORE_SPEED_CHANGES: &str = "target_before_speed_changes";
    /// The drive did not take a command in time, so the axis gave it up: a home, a move or a
    /// followed setpoint until the axis is homed, an `Enable` until the next one.
    pub const COMMAND_NOT_TAKEN: &str = "command_not_taken";
    /// The safety circuit keeps the torque off.
    pub const SAFE_TORQUE_OFF: &str = "safe_torque_off";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_within_others_hold_what_both_hold_and_an_open_side_takes_the_others_bound() {
        let stated = Limits { min: Some(0), max: None };
        let declared = Limits::between(-10, 10);
        assert_eq!(stated.within(declared), Limits::between(0, 10));
        assert_eq!(declared.within(stated), Limits::between(0, 10));
    }

    #[test]
    fn limits_whose_lower_bound_is_above_the_upper_are_empty() {
        assert!(Limits::between(5, 10).within(Limits::between(11, 20)).is_empty());
        assert!(!Limits::between(5, 5).is_empty());
        assert!(!Limits { min: Some(5), max: None }.is_empty());
    }

    #[test]
    fn a_side_without_a_bound_takes_every_amount() {
        let at_least = Limits {
            min: Some(10),
            max: None,
        };
        assert!(!at_least.contains(9));
        assert!(at_least.contains(10));
        assert!(at_least.contains(i64::MAX));
    }

    #[test]
    fn both_bounds_are_included() {
        let limits = Limits::between(-5, 5);
        assert!(limits.contains(-5) && limits.contains(5));
        assert!(!limits.contains(-6) && !limits.contains(6));
    }

    #[test]
    fn a_move_commands_its_position_and_the_speed_and_acceleration_it_gives() {
        let quantities = |value: Value| {
            let mut found = Vec::new();
            value.quantities(|quantity, amount| found.push((quantity, amount)));
            found
        };
        let given = Value::AxisCommand(AxisCommand::MoveTo {
            position: 20,
            speed: Some(100),
            acceleration: None,
            direction: None,
        });
        assert_eq!(
            quantities(given),
            [(Quantity::Position, 20), (Quantity::Speed, 100)]
        );
        assert_eq!(quantities(Value::AxisCommand(AxisCommand::Stop)), []);
    }
}
