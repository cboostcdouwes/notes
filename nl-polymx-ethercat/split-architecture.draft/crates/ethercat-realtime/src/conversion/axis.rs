//! What of a conversion is an axis's own. An axis's amounts take the same [`Scale`] as any
//! number: a value with decimals in the axis's unit, a whole number of the drive's units. What
//! is not a number's is the amount inside a command.

use super::scale::Scale;
use super::{Conversion, device_limits, shown_limits, whole_for_device};
use crate::axis_driver::AxisReading;
use ethercat_port::{AxisCommand, Limits, Quantity, Reason};
use std::num::{NonZeroI32, NonZeroU32};

// Provisional names: everything in this file.

/// How an axis's positions run, as its machine states it in the axis's
/// [`AxisSetup`](crate::AxisSetup).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case", deny_unknown_fields))]
pub enum AxisMode {
    /// Positions that keep counting: along a travel, or without limits where the machine states
    /// no travel.
    #[default]
    Linear,
    /// The axis's position starts over after every turn, so a position is one place of the
    /// turn: a rotary table. Its position reads from zero up to the turn; a move to a position goes there the
    /// way round the move says ([`AxisCommand::MoveTo`]), and a move by a distance, where the
    /// axis takes one, goes that far, however many turns that is. `turn` is one turn in the unit the axis is shown in: 360
    /// where that is a degree.
    ///
    /// Only a drive that starts its own position over after every turn has one: its driver
    /// tells it to ([`Capabilities::wraps`](crate::Capabilities)).
    ///
    /// Not built yet: the start of a machine that states one panics before it touches the bus.
    Rotary { turn: NonZeroU32 },
}

/// The unit an axis's torque is shown in.
pub(crate) const TORQUE_UNIT: &str = "% of rated torque";
/// The steps of a torque at the device interface in one percent: a driver reports and takes a
/// torque in 0.1 % of rated torque ([`AxisReading::torque`]).
const TORQUE_STEPS_PER_PERCENT: NonZeroU32 = NonZeroU32::new(10).expect("not 0");

/// An axis's two scales: the one of its amounts, and the one of its torque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxisScale {
    scale: Scale,
    /// A torque is in percent on every axis, its sign the way round the axis counts.
    torque: Scale,
}

impl AxisScale {
    /// Of an axis whose positions keep counting.
    pub fn counting(scale: Scale) -> AxisScale {
        let torque = scale.the_same_way_round(TORQUE_STEPS_PER_PERCENT, TORQUE_UNIT);
        AxisScale { scale, torque }
    }

    /// Of an axis whose machine states no scale: its positions and speeds are the drive's.
    pub fn in_the_drives_units() -> AxisScale {
        AxisScale::counting(Scale::new(NonZeroI32::new(1).expect("not 0"), ""))
    }

    pub fn scale(&self) -> &Scale {
        &self.scale
    }

    /// An amount in units as the drive takes it through `scale`: the nearest whole number of
    /// the drive's units, where a drive's number holds it.
    fn counts(scale: &Scale, amount: f64) -> Result<f64, Reason> {
        let device = whole_for_device(scale, amount);
        let holds = (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&device);
        holds.then_some(device).ok_or(Reason::OutOfRange)
    }

    /// A position or a speed of the drive, in units.
    fn shown(&self, device: i32) -> f64 {
        self.scale.from_device(device.into())
    }

    /// The drive's whole reading, as a function block reads it: each amount in the axis's
    /// unit with its decimals, the torque in percent.
    pub fn reading(&self, device: AxisReading) -> AxisReading<f64> {
        AxisReading {
            state: device.state,
            position: self.shown(device.position),
            speed: self.shown(device.speed),
            target: device.target.map(|target| self.shown(target)),
            torque: device.torque.map(|torque| self.torque.from_device(torque.into())),
            held: device.held,
            fault_code: device.fault_code,
            safe_torque_off: device.safe_torque_off,
            referenced: device.referenced,
        }
    }

    /// A command with an amount in it, as the drive takes it: the amount rounded to the
    /// nearest whole number of the drive's units. Every other command as it is.
    pub fn command(&self, command: AxisCommand) -> Result<AxisCommand, Reason> {
        let scale = match command {
            AxisCommand::Torque { .. } => &self.torque,
            _ => &self.scale,
        };
        command.try_map(|amount| Self::counts(scale, amount))
    }

    /// The scale a quantity of the axis takes.
    fn of(&self, quantity: Quantity) -> Scale {
        match quantity {
            Quantity::Speed | Quantity::Acceleration => self.scale.magnitude(),
            Quantity::Torque => self.torque.clone(),
            _ => self.scale.clone(),
        }
    }

    /// The limits the description shows, from the limits the drive's driver declared.
    pub fn shown_limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let shown = device.iter().map(|(quantity, limits)| (*quantity, shown_limits(&self.of(*quantity), *limits)));
        shown.collect()
    }

    /// The limits the drive gets, from the limits the machine stated for the axis.
    pub fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let device = stated.iter().map(|(quantity, limits)| (*quantity, device_limits(&self.of(*quantity), *limits)));
        device.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// An axis whose drive counts so many units to the millimetre.
    fn counting(device_per_unit: i32) -> AxisScale {
        AxisScale::counting(Scale::new(NonZeroI32::new(device_per_unit).unwrap(), "mm"))
    }

    fn geared() -> AxisScale {
        AxisScale::counting(Scale::ratio(NonZeroI32::new(7).unwrap(), NonZeroU32::new(3).unwrap(), "deg"))
    }

    fn unscaled() -> AxisScale {
        AxisScale::in_the_drives_units()
    }

    fn move_to(position: f64) -> AxisCommand {
        AxisCommand::MoveTo { position, direction: None }
    }

    fn move_by(distance: f64) -> AxisCommand {
        AxisCommand::MoveBy { distance }
    }

    fn follow(speed: f64) -> AxisCommand {
        AxisCommand::Speed { speed }
    }

    fn push(torque: f64) -> AxisCommand {
        AxisCommand::Torque { torque }
    }

    const HIGHEST: f64 = i32::MAX as f64;
    const LOWEST: f64 = i32::MIN as f64;

    /// Each row is an axis, a command in its unit and the command its drive gets, in the drive's
    /// whole units, or none where the drive's numbers do not hold it. A torque is in percent on
    /// every axis, and in tenths of a percent to the drive.
    #[rstest]
    #[case::position(counting(1000), move_to(-3.0), Some(move_to(-3000.0)))]
    #[case::position_rounded(counting(1000), move_to(0.0304), Some(move_to(30.0)))]
    #[case::position_rounded_below_zero(counting(1000), move_to(-0.0305), Some(move_to(-31.0)))]
    #[case::position_reversed(counting(-8), move_to(5.0), Some(move_to(-40.0)))]
    #[case::position_unscaled(unscaled(), move_to(-3.0), Some(move_to(-3.0)))]
    #[case::position_unscaled_rounded(unscaled(), move_to(2.4), Some(move_to(2.0)))]
    #[case::position_too_large(counting(1000), move_to(HIGHEST / 1000.0 + 1.0), None)]
    #[case::distance(counting(1000), move_by(-3.0), Some(move_by(-3000.0)))]
    #[case::distance_reversed(counting(-8), move_by(5.0), Some(move_by(-40.0)))]
    #[case::distance_too_large(counting(1000), move_by(HIGHEST / 1000.0 + 1.0), None)]
    #[case::speed_geared(geared(), follow(-30.0), Some(follow(-70.0)))]
    #[case::speed_reversed(counting(-8), follow(5.0), Some(follow(-40.0)))]
    #[case::speed_unscaled(unscaled(), follow(7.0), Some(follow(7.0)))]
    #[case::speed_too_low(counting(1000), follow(LOWEST / 1000.0 - 1.0), None)]
    #[case::torque(counting(1000), push(30.0), Some(push(300.0)))]
    #[case::torque_rounded(counting(1000), push(12.34), Some(push(123.0)))]
    #[case::torque_unscaled(unscaled(), push(30.0), Some(push(300.0)))]
    #[case::torque_reversed(counting(-8), push(30.0), Some(push(-300.0)))]
    #[case::torque_too_large(counting(1000), push(HIGHEST / 10.0 + 1.0), None)]
    #[case::stop(counting(1000), AxisCommand::Stop, Some(AxisCommand::Stop))]
    #[case::home(counting(1000), AxisCommand::Home, Some(AxisCommand::Home))]
    #[case::enable(counting(1000), AxisCommand::Enable, Some(AxisCommand::Enable))]
    fn a_command_reaches_the_drive_with_its_amount_in_the_drives_whole_units(
        #[case] axis: AxisScale,
        #[case] command: AxisCommand,
        #[case] to_the_drive: Option<AxisCommand>,
    ) {
        assert_eq!(axis.command(command), to_the_drive.ok_or(Reason::OutOfRange));
    }

    /// Each row is an axis, and a position, speed, target and torque of its drive and as shown.
    #[rstest]
    #[case::unscaled(unscaled(), (41, -9, 5, -126), (41.0, -9.0, 5.0, -12.6))]
    #[case::with_decimals(counting(1000), (-1499, 1500, 1, -126), (-1.499, 1.5, 0.001, -12.6))]
    #[case::reversed(counting(-8), (-40, -16, -80, -300), (5.0, 2.0, 10.0, 30.0))]
    fn an_axis_is_read_with_the_decimals_of_its_unit(
        #[case] axis: AxisScale,
        #[case] (position, speed, target, torque): (i32, i32, i32, i32),
        #[case] shown: (f64, f64, f64, f64),
    ) {
        let drive = AxisReading {
            position,
            speed,
            target: Some(target),
            torque: Some(torque.try_into().unwrap()),
            ..AxisReading::INITIAL
        };
        let read = axis.reading(drive);
        assert_eq!((read.position, read.speed, read.target.unwrap(), read.torque.unwrap()), shown);
    }

    /// Each row is an axis, and limits of one of its quantities in the drive's units and as shown.
    /// A speed has no direction, so its limits keep their sides on a reversed axis.
    #[rstest]
    #[case::position(counting(1000), Quantity::Position, Limits::between(-1500, 2500), Limits::between(-1.5, 2.5))]
    #[case::position_reversed(
        counting(-8),
        Quantity::Position,
        Limits::between(-624_000, 0),
        Limits::between(0, 78_000)
    )]
    #[case::speed(counting(1000), Quantity::Speed, Limits::between(1, 2000), Limits::between(0.001, 2))]
    #[case::speed_reversed(counting(-8), Quantity::Speed, Limits::between(8, 40_000), Limits::between(1, 5000))]
    #[case::acceleration_reversed(counting(-8), Quantity::Acceleration, Limits::between(8, 80), Limits::between(1, 10))]
    #[case::torque(counting(1000), Quantity::Torque, Limits::between(-3000, 5000), Limits::between(-300, 500))]
    #[case::torque_unscaled(unscaled(), Quantity::Torque, Limits::between(-3000, 5000), Limits::between(-300, 500))]
    #[case::torque_reversed(counting(-8), Quantity::Torque, Limits::between(-300, 100), Limits::between(-10, 30))]
    fn each_quantity_has_its_limits_in_the_axis_unit(
        #[case] axis: AxisScale,
        #[case] quantity: Quantity,
        #[case] drive: Limits,
        #[case] shown: Limits,
    ) {
        assert_eq!(axis.shown_limits(&[(quantity, drive)]), [(quantity, shown)]);
        assert_eq!(axis.device_limits(&[(quantity, shown)]), [(quantity, drive)]);
    }
}
