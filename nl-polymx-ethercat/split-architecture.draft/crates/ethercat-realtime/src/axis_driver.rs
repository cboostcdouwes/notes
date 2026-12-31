//! What the driver of an axis uses beside [`Device`]'s other calls: what the machine states about
//! an axis ([`Device::configure_axis`]), the commands it is given and what it reports. A driver
//! without an axis needs none of it.

#[cfg(doc)]
use crate::device::Device;
use crate::device::{DeviceIo, Local};
use derive_setters::Setters;
use ethercat_port::{AxisCommand, AxisFeature, AxisState, Limits, Quantity, Reason, Value};
use std::num::NonZeroU32;

/// A side of the travel, or the direction towards it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
pub enum Side {
    Negative,
    Positive,
}

/// Where the reference is, at a point where a home switch changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
pub enum SwitchReference {
    /// The first index pulse on this side of the point.
    IndexPulse(Side),
    /// The point itself, as the axis passes it in this direction.
    Passing(Side),
}

/// What an axis takes as its reference when it homes: the same name on every drive, whatever
/// number the drive has for it. A drive that has no such method stops the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumCount)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
pub enum HomingMethod {
    /// Where the axis stands. Nothing moves.
    Here,
    /// The motor's next index pulse in this direction.
    IndexPulse { towards: Side },
    /// The limit switch at this end of the travel.
    LimitSwitch {
        at: Side,
        /// The first index pulse back from the switch, not the switch itself.
        at_index_pulse: bool,
    },
    /// The mechanical stop at this end of the travel, which the axis drives into.
    Stop {
        at: Side,
        /// The first index pulse back from the stop, not the stop itself.
        at_index_pulse: bool,
    },
    /// A home switch that changes at one point of the travel: on everywhere on one side of
    /// that point, off on the other.
    HomeSwitchToEnd {
        /// The side of the switching point at which the switch is on.
        on_side: Side,
        reference: SwitchReference,
    },
    /// A home switch that is on over a short stretch of the travel. The reference is at one
    /// end of that stretch.
    HomeSwitchInTravel {
        /// The way the axis sets off to find the switch. It turns around at that end's limit
        /// switch.
        search_towards: Side,
        /// Which end of the stretch.
        stretch_end: Side,
        reference: SwitchReference,
    },
    /// A method only this drive has, by the drive's own number.
    DriveSpecific(i8),
}

impl HomingMethod {
    /// How many kinds of method there are, for a test that has to see every one.
    pub const KINDS: usize = <HomingMethod as strum::EnumCount>::COUNT;
}

/// How an axis finds its reference, as its machine states it: the same for every drive. The
/// speeds and the acceleration are in the axis's unit, per second and per second squared. A
/// drive is told them as `Homing<u32>`, in its own units.
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Setters)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
#[setters(strip_option)]
#[non_exhaustive]
pub struct Homing<Rate = f64> {
    #[setters(skip)]
    pub method: HomingMethod,
    /// The speed while the axis searches the switch or the stop.
    #[setters(skip)]
    pub switch_speed: Rate,
    /// The speed while it searches the reference point after that, for a method that does.
    pub zero_speed: Option<Rate>,
    /// The acceleration of the homing run, for a drive that takes one.
    pub acceleration: Option<Rate>,
}

impl<Rate> Homing<Rate> {
    /// A homing with what every one needs. The rest is stated with the setter of its field.
    pub fn new(method: HomingMethod, switch_speed: Rate) -> Homing<Rate> {
        Homing { method, switch_speed, zero_speed: None, acceleration: None }
    }
}

/// What the machine states about an axis, in the drive's values.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct AxisTargetSetup<'a> {
    /// As [`TargetSetup::limits`](crate::TargetSetup).
    pub limits: &'a [(Quantity, Limits)],
    /// One turn, for an axis the machine states as rotary
    /// ([`AxisMode::Rotary`](crate::AxisMode)). No axis has one yet: a rotary axis is not built.
    pub turn: Option<NonZeroU32>,
    /// Its reference still holds after its power stage was off, unless it had not stopped then
    /// ([`AxisSetup::keeps_reference`](crate::AxisSetup)).
    pub keeps_reference: bool,
    /// How it finds its reference ([`AxisSetup::homing`](crate::AxisSetup)).
    pub homing: Option<Homing<u32>>,
    /// How close to its target it counts as there
    /// ([`AxisSetup::position_window`](crate::AxisSetup)).
    pub position_window: Option<u32>,
}

/// What a driver can do itself of what the machine states about an axis.
/// `Capabilities::default()` is nothing of it.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct Capabilities {
    /// The drive starts its own position over after every stated turn, reads from zero up to
    /// the turn, and accepts a move to a position beyond the turn or below zero as a move that
    /// far on from where it stands. Left false, the drive has no rotary axis: a counted
    /// position ends where the drive's counter is full. Nothing reads it yet: a rotary axis is
    /// not built.
    pub wraps: bool,
    /// The driver keeps the axis's reference while the power stage is off. Left false where
    /// the machine states a kept reference, the start reports a problem of the configuration:
    /// a drive that loses its position by itself is not overruled.
    pub keeps_reference: bool,
    /// What the driver can do with an axis beyond what every axis accepts. The cycle rejects every
    /// command of another feature before it reaches the driver, and the start reports a problem
    /// of the configuration where the machine states one for the axis that is missing. A
    /// driver states [`AxisFeature::RelativePositioning`] only where its drive moves by a
    /// distance itself, from where its last move ends or from where it stands: it then gets
    /// the distance in the drive's units, and the cycle has held the move's end to the
    /// axis's positions.
    pub features: &'static [AxisFeature],
}

/// What an axis's driver is told: an axis command whose amounts are whole numbers of the
/// drive's units. The cycle makes it of the command a client or a function block sent in the
/// axis's unit.
pub type DriveCommand = AxisCommand<i32>;

/// The command in a value the cycle hands an axis's driver ([`Device::apply`]), in the drive's
/// units. The cycle rounded its amount to a whole one of them that a drive's number holds.
pub fn drive_command(value: Value) -> Result<DriveCommand, Reason> {
    let whole = |counts: f64| {
        let holds = counts.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&counts);
        holds.then_some(counts as i32).ok_or(Reason::OutOfRange)
    };
    value.axis_command()?.try_map(whole)
}

/// What an axis reports in one exchange. From its driver it is in the drive's values, each
/// amount a whole number (`Amount` is `i32`). The cycle keeps that whole for the function
/// blocks, which read it in the axis's unit with decimals (`Amount` is `f64`), and publishes it
/// as the axis's state and its parts ([`ethercat_port::axis_part`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisReading<Amount = i32> {
    pub state: AxisState,
    pub position: Amount,
    /// Per second.
    pub speed: Amount,
    /// Where the last move the axis accepted ends, while the axis moves there or stands there.
    /// `None` once the axis was stopped, homed, switched off or in a fault, and before its
    /// first move. The cycle keeps it, not the drive's driver, which tells
    /// when the move ended without a command ([`DeviceIo::drop_move_end`]).
    pub target: Option<Amount>,
    /// From a driver in 0.1% of rated torque, `None` when the drive doesn't report it; to a
    /// function block in percent, with the drive's decimals.
    pub torque: Option<Amount>,
    /// A hold was asked for; true while decelerating and while standing held.
    pub held: bool,
    /// The drive's alarm code while it reports a fault; `None` without a fault, or when the
    /// drive doesn't put the code on the wire.
    pub fault_code: Option<u32>,
    /// Whether the safe-torque-off input is open; `None` means unknown, never closed.
    pub safe_torque_off: Option<bool>,
    /// The axis has its reference: its position counts from where its homing put it. Also
    /// while the power stage is off or the drive is in a fault, where the driver still holds
    /// the reference then.
    pub referenced: bool,
}

impl<Amount: Copy> AxisReading<Amount> {
    /// Where a move by a distance starts from: where the axis's last move ends, or its
    /// position where it has no such end.
    pub fn move_by_starts_at(&self) -> Amount {
        self.target.unwrap_or(self.position)
    }
}

impl AxisReading<f64> {
    /// Where `command` would have the axis's move end, in the axis's unit: for an `on_command`
    /// function that holds an axis to positions, whichever way the move is sent. The position
    /// of a move to one; for a move by a distance, that far from
    /// [where it starts](Self::move_by_starts_at). `None` for a command that is no such move, and
    /// for an end that is no finite number, which the cycle rejects. An `on_command` function is
    /// asked before the cycle looks whether the axis accepts a move by a distance at all.
    pub fn move_end(&self, command: AxisCommand) -> Option<f64> {
        let end = match command {
            AxisCommand::MoveTo { position, .. } => position,
            AxisCommand::MoveBy { distance } => self.move_by_starts_at() + distance,
            _ => return None,
        };
        Some(end).filter(|end| end.is_finite())
    }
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
        referenced: false,
    };
}

/// The speed and the acceleration an axis's driver makes a move with, in the drive's values:
/// what the axis's two settings ([`ethercat_port::axis_part`]) hold when the move is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveRates {
    pub speed: u32,
    pub acceleration: u32,
}

impl DeviceIo<'_> {
    /// Sets what an axis reports: its state as the axis's own reading, and the whole for the
    /// cycle to keep. Marks it as arrived as [`set`](Self::set) does.
    pub fn set_axis(&mut self, axis: Local, reading: AxisReading) {
        self.set(axis, Value::Axis(reading.state));
        if let Some(record) = &mut self.targets[usize::from(self.own[usize::from(axis)])].axis {
            record.report(reading);
        }
    }

    /// Forgets where the axis's last move ends: a move by a distance then starts from where the
    /// axis stands. For a driver whose axis neither goes to that end nor stands there although no
    /// command ended the move: after a fault, without power, or where the drive braked by itself.
    /// Calling it every period is fine.
    pub fn drop_move_end(&mut self, axis: Local) {
        if let Some(record) = &mut self.targets[usize::from(self.own[usize::from(axis)])].axis {
            record.drop_move_end();
        }
    }

    /// In [`Device::apply`] of an axis's move, to a position or by a distance: the speed and
    /// the acceleration to make the move with. `None` in every other call.
    pub fn move_rates(&self) -> Option<MoveRates> {
        self.move_rates
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// The axis stands at 4, and its last move ends where the row says, if it has an end.
    #[rstest]
    #[case::to_a_position(Some(9.0), AxisCommand::MoveTo { position: 2.5, direction: None }, Some(2.5))]
    #[case::from_where_the_last_move_ends(Some(9.0), AxisCommand::MoveBy { distance: -1.5 }, Some(7.5))]
    #[case::from_where_the_axis_stands(None, AxisCommand::MoveBy { distance: -1.5 }, Some(2.5))]
    #[case::at_no_number(None, AxisCommand::MoveBy { distance: f64::INFINITY }, None)]
    #[case::no_move(Some(9.0), AxisCommand::Stop, None)]
    fn a_move_ends_at_its_position_or_its_distance_further_on(
        #[case] target: Option<f64>,
        #[case] command: AxisCommand,
        #[case] end: Option<f64>,
    ) {
        let axis = AxisReading {
            state: AxisState::Idle,
            position: 4.0,
            speed: 0.0,
            target,
            torque: None,
            held: false,
            fault_code: None,
            safe_torque_off: None,
            referenced: true,
        };
        assert_eq!(axis.move_end(command), end);
    }
}
