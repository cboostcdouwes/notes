//! What of a conversion is an axis's own. An axis's amounts take the same [`Scale`] as any
//! number: a value with decimals in the axis's unit, a whole number of the drive's units. What
//! is not a number's is the amount inside a command.

use super::Conversion;
use super::scale::Scale;
use crate::device::AxisReading;
use ethercat_port::{AxisCommand, Limits, Quantity, Reason};
use std::num::{NonZeroI32, NonZeroU32};

// Provisional names: everything in this file.

/// How an axis's positions run, as its machine states it in the axis's
/// [`AxisSetup`](crate::AxisSetup).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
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

/// The conversion of each part of an axis ([`ethercat_port::axis_part`]) that has one.
pub(crate) struct OfParts {
    pub position: Conversion,
    pub move_end: Conversion,
    pub speed: Conversion,
    pub torque: Conversion,
    /// Of the speed and of the acceleration of the axis's moves.
    pub move_setting: Conversion,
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

    /// What each part of the axis takes of the scale.
    pub fn of_parts(&self) -> OfParts {
        OfParts {
            position: Conversion::Scale(self.scale.clone()),
            move_end: Conversion::Scale(self.scale.clone()),
            speed: Conversion::Scale(self.scale.clone()),
            torque: Conversion::Scale(self.torque.clone()),
            move_setting: Conversion::Scale(self.scale.magnitude()),
        }
    }

    /// An amount in units as the drive takes it through `scale`: the nearest whole number of
    /// the drive's units, where a drive's number holds it.
    fn counts(scale: &Scale, amount: f64) -> Result<f64, Reason> {
        let device = scale.decimal_to_device(amount);
        let holds = (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&device);
        holds.then_some(device).ok_or(Reason::OutOfRange)
    }

    /// A position or a speed of the drive, in units.
    fn shown(&self, device: i32) -> f64 {
        self.scale.measured_from_device(device.into())
    }

    /// The drive's whole reading, as a function block reads it: each amount in the axis's
    /// unit with its decimals, the torque in percent.
    pub fn reading(&self, device: AxisReading) -> AxisReading<f64> {
        AxisReading {
            state: device.state,
            position: self.shown(device.position),
            speed: self.shown(device.speed),
            target: device.target.map(|target| self.shown(target)),
            torque: device.torque.map(|torque| self.torque.measured_from_device(torque.into())),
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
        let shown = device
            .iter()
            .map(|(quantity, limits)| (*quantity, self.of(*quantity).shown_limits(*limits)));
        shown.collect()
    }

    /// The limits the drive gets, from the limits the machine stated for the axis.
    pub fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let device = stated
            .iter()
            .map(|(quantity, limits)| (*quantity, self.of(*quantity).device_limits(*limits)));
        device.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::num::NonZeroI32;

    fn per_unit(device: i32) -> Scale {
        Scale::new(NonZeroI32::new(device).unwrap(), "mm")
    }

    fn counting(device_per_unit: i32) -> AxisScale {
        AxisScale::counting(per_unit(device_per_unit))
    }

    fn move_to(position: f64) -> AxisCommand {
        AxisCommand::MoveTo {
            position,
            direction: None,
        }
    }

    /// The position a move reaches the drive with, in the drive's units.
    fn position_of(command: Result<AxisCommand, Reason>) -> f64 {
        match command {
            Ok(AxisCommand::MoveTo { position, .. }) => position,
            other => panic!("not a move to a position: {other:?}"),
        }
    }

    #[test]
    fn a_move_reaches_the_drive_multiplied_and_rounded_to_a_whole_number_of_its_units() {
        assert_eq!(counting(1000).command(move_to(-3.0)), Ok(move_to(-3000.0)));
        assert_eq!(counting(1000).command(move_to(0.0304)), Ok(move_to(30.0)));
        assert_eq!(counting(1000).command(move_to(-0.0305)), Ok(move_to(-31.0)));
    }

    #[test]
    fn a_move_the_drives_numbers_cannot_hold_is_out_of_range() {
        let beyond = move_to(f64::from(i32::MAX) / 1000.0 + 1.0);
        assert_eq!(counting(1000).command(beyond), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_speed_to_follow_reaches_the_drive_scaled_with_its_sign() {
        let geared = Scale::ratio(NonZeroI32::new(7).unwrap(), NonZeroU32::new(3).unwrap(), "deg");
        let follow = |speed| AxisCommand::Speed { speed };
        assert_eq!(AxisScale::counting(geared).command(follow(-30.0)), Ok(follow(-70.0)));
        let beyond = counting(1000).command(follow(f64::from(i32::MIN) / 1000.0 - 1.0));
        assert_eq!(beyond, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_torque_and_its_limits_are_in_percent_whatever_the_scale_of_the_axis() {
        let steps = [(Quantity::Torque, Limits::between(-3000, 5000))];
        let percent = [(Quantity::Torque, Limits::between(-300, 500))];
        for axis in [counting(1000), AxisScale::in_the_drives_units()] {
            assert_eq!(axis.shown_limits(&steps), percent);
            assert_eq!(axis.device_limits(&percent), steps);
            let push = axis.command(AxisCommand::Torque { torque: 30.0 });
            assert_eq!(push, Ok(AxisCommand::Torque { torque: 300.0 }));
            // As fine as the drive resolves a torque.
            let push = axis.command(AxisCommand::Torque { torque: 12.34 });
            assert_eq!(push, Ok(AxisCommand::Torque { torque: 123.0 }));
            let device = AxisReading { torque: Some(-126), ..AxisReading::INITIAL };
            assert_eq!(axis.reading(device).torque, Some(-12.6));
        }
    }

    #[test]
    fn a_torque_the_drives_number_cannot_hold_is_out_of_range() {
        let beyond = AxisCommand::Torque { torque: f64::from(i32::MAX) / 10.0 + 1.0 };
        assert_eq!(counting(1000).command(beyond), Err(Reason::OutOfRange));
    }

    #[test]
    fn an_axis_in_its_drives_units_takes_whole_positions_and_speeds_and_reads_them_as_they_are() {
        let axis = AxisScale::in_the_drives_units();
        assert_eq!(axis.command(move_to(-3.0)), Ok(move_to(-3.0)));
        assert_eq!(axis.command(move_to(2.4)), Ok(move_to(2.0)));
        let follow = AxisCommand::Speed { speed: 7.0 };
        assert_eq!(axis.command(follow), Ok(follow));
        let device = AxisReading { position: 41, speed: -9, target: Some(5), ..AxisReading::INITIAL };
        let shown = axis.reading(device);
        assert_eq!((shown.position, shown.speed, shown.target), (41.0, -9.0, Some(5.0)));
    }

    #[test]
    fn a_distance_to_move_by_reaches_the_drive_scaled_with_its_sign_and_no_position_is_made_of_it() {
        let by = |distance| AxisCommand::MoveBy { distance };
        assert_eq!(counting(1000).command(by(-3.0)), Ok(by(-3000.0)));
        assert_eq!(AxisScale::counting(per_unit(-8)).command(by(5.0)), Ok(by(-40.0)));
        let beyond = counting(1000).command(by(f64::from(i32::MAX) / 1000.0 + 1.0));
        assert_eq!(beyond, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_command_without_an_amount_stays_as_it_is() {
        for command in [AxisCommand::Stop, AxisCommand::Home, AxisCommand::Enable] {
            assert_eq!(counting(1000).command(command), Ok(command));
        }
    }

    #[test]
    fn a_reversed_axis_turns_positions_speeds_and_torques_round_and_no_rate_of_a_move() {
        let reversed = AxisScale::counting(per_unit(-8));
        assert_eq!(reversed.command(move_to(5.0)), Ok(move_to(-40.0)));
        let follow = reversed.command(AxisCommand::Speed { speed: 5.0 });
        assert_eq!(follow, Ok(AxisCommand::Speed { speed: -40.0 }));
        let push = reversed.command(AxisCommand::Torque { torque: 30.0 });
        assert_eq!(push, Ok(AxisCommand::Torque { torque: -300.0 }));

        let device = AxisReading {
            position: -40,
            speed: -16,
            target: Some(-80),
            torque: Some(-300),
            ..AxisReading::INITIAL
        };
        let shown = reversed.reading(device);
        assert_eq!((shown.position, shown.speed, shown.target, shown.torque), (5.0, 2.0, Some(10.0), Some(30.0)));

        let stated = [
            (Quantity::Position, Limits::between(0, 78_000)),
            (Quantity::Speed, Limits { min: None, max: Some(5000.0) }),
            (Quantity::Torque, Limits::between(-10, 30)),
        ];
        assert_eq!(
            reversed.device_limits(&stated),
            [
                (Quantity::Position, Limits::between(-624_000, 0)),
                (Quantity::Speed, Limits { min: None, max: Some(40_000.0) }),
                (Quantity::Torque, Limits::between(-300, 100)),
            ]
        );
    }

    #[test]
    fn a_function_block_reads_an_axis_with_the_decimals_of_its_unit() {
        let device = AxisReading {
            position: -1499,
            speed: 1500,
            ..AxisReading::INITIAL
        };
        let shown = counting(1000).reading(device);
        assert_eq!((shown.position, shown.speed), (-1.499, 1.5));
    }

    #[test]
    fn the_limits_of_an_axis_are_scaled_per_quantity_and_an_open_side_stays_open() {
        let device = [
            (Quantity::Position, Limits::between(-1500, 2500)),
            (Quantity::Speed, Limits { min: Some(1.0), max: None }),
        ];
        assert_eq!(
            counting(1000).shown_limits(&device),
            [
                (Quantity::Position, Limits::between(-1.5, 2.5)),
                (Quantity::Speed, Limits { min: Some(0.001), max: None }),
            ]
        );
    }

    /// So many of the drive's units per so many units, at least one per unit, with how much of
    /// a unit half of one of the drive's is.
    fn ratios() -> impl Strategy<Value = (AxisScale, f64)> {
        (1u32..=1000, 1i32..=1000).prop_map(|(units, more)| {
            let device = units as i32 * more / 7 + units as i32;
            let half_a_device_unit = f64::from(units) / f64::from(device) / 2.0;
            let device = NonZeroI32::new(device).unwrap();
            let scale = Scale::ratio(device, NonZeroU32::new(units).unwrap(), "deg");
            (AxisScale::counting(scale), half_a_device_unit)
        })
    }

    proptest! {
        #[test]
        fn a_position_set_through_a_ratio_reads_back_within_what_the_drive_resolves(
            (scale, half_a_device_unit) in ratios(),
            set in -100_000.0f64..=100_000.0,
        ) {
            let device = position_of(scale.command(move_to(set)));
            prop_assert_eq!(device.fract(), 0.0);
            let standing_there = AxisReading { position: device as i32, ..AxisReading::INITIAL };
            let read_back = scale.reading(standing_there).position;
            prop_assert!((read_back - set).abs() <= half_a_device_unit * 1.000_001, "{set} reads back as {read_back}");
        }
    }
}
