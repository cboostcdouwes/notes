//! What of a conversion is an axis's own. An axis's amounts take the same [`Scale`] as any
//! number: a value with decimals in the axis's unit, a whole number of the drive's units. Two
//! things are not a number's: the amount inside a command, and the position of a rotary axis,
//! which starts over after every turn.

use super::Conversion;
use super::scale::Scale;
use crate::device::AxisReading;
use ethercat_port::{AxisCommand, Direction, Limits, Quantity, Reason};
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
    /// tells it to ([`Capabilities::wraps`](crate::Capabilities)). On any other drive the start reports a
    /// problem of the configuration.
    Rotary { turn: NonZeroU32 },
}

/// The unit an axis's torque is shown in.
pub(crate) const TORQUE_UNIT: &str = "% of rated torque";
/// The steps of a torque at the device interface in one percent: a driver reports and takes a
/// torque in 0.1 % of rated torque ([`AxisReading::torque`]).
const TORQUE_STEPS_PER_PERCENT: NonZeroU32 = NonZeroU32::new(10).expect("not 0");

/// An axis's scale with how its positions run: the scale of its amounts, one turn in the
/// scale's unit where the axis is rotary, and the scale of its torque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxisScale {
    scale: Scale,
    turn: Option<i64>,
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
        AxisScale { scale, turn: None, torque }
    }

    /// Of an axis whose machine states no scale: its positions and speeds are the drive's.
    pub fn in_the_drives_units() -> AxisScale {
        AxisScale::counting(Scale::new(NonZeroI32::new(1).expect("not 0"), ""))
    }

    /// Of a rotary axis; `turn` is one turn in the scale's unit.
    pub fn rotary(scale: Scale, turn: NonZeroU32) -> AxisScale {
        AxisScale {
            turn: Some(turn.get().into()),
            ..AxisScale::counting(scale)
        }
    }

    pub fn scale(&self) -> &Scale {
        &self.scale
    }

    /// One turn in the drive's units, where the axis is rotary and that is a whole number of
    /// them a position holds.
    pub fn device_turn(&self) -> Option<NonZeroU32> {
        let turn = self.scale.whole_in_device(self.turn?)?;
        NonZeroU32::new(u32::try_from(turn).ok()?).filter(|turn| i32::try_from(turn.get()).is_ok())
    }

    /// What each part of the axis takes of the scale.
    pub fn of_parts(&self) -> OfParts {
        let position = || match self.turn {
            Some(_) => Conversion::WithinTurn(self.clone()),
            None => Conversion::Scale(self.scale.clone()),
        };
        OfParts {
            position: position(),
            move_end: position(),
            speed: Conversion::Scale(self.scale.clone()),
            torque: Conversion::Scale(self.torque.clone()),
            move_setting: Conversion::Counts { scale: self.scale.magnitude(), written: true },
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

    /// A position in units as a place of the turn, where the axis is rotary.
    pub fn within_turn(&self, position: f64) -> f64 {
        match self.turn {
            Some(turn) => position.rem_euclid(turn as f64),
            None => position,
        }
    }

    /// A rotary axis's measured position in the drive's units, as a place of the turn.
    pub fn measured_within_turn(&self, device: f64) -> f64 {
        let counted = self.scale.measured_from_device(device);
        match self.turn {
            Some(turn) => counted.rem_euclid(turn as f64),
            None => counted,
        }
    }

    /// The drive's whole reading, as a function block reads it: each amount in the axis's
    /// unit with its decimals, the torque in percent.
    pub fn reading(&self, device: AxisReading) -> AxisReading<f64> {
        AxisReading {
            state: device.state,
            position: self.within_turn(self.shown(device.position)),
            speed: self.shown(device.speed),
            target: device.target.map(|target| self.within_turn(self.shown(target))),
            torque: device.torque.map(|torque| self.torque.measured_from_device(torque.into())),
            held: device.held,
            fault_code: device.fault_code,
            safe_torque_off: device.safe_torque_off,
            referenced: device.referenced,
        }
    }

    /// A command with an amount in it, as the drive takes it: the amount rounded to the
    /// nearest whole number of the drive's units. Every other command as it is. `now` is the
    /// drive's last reading, in the drive's values: a rotary move starts from there.
    pub fn command(&self, command: AxisCommand, now: &AxisReading) -> Result<AxisCommand, Reason> {
        let AxisCommand::MoveTo { position, direction } = command else {
            let scale = match command {
                AxisCommand::Torque { .. } => &self.torque,
                _ => &self.scale,
            };
            return command.try_map(|amount| Self::counts(scale, amount));
        };
        let Some(turn) = self.turn else {
            return command.try_map(|position| Self::counts(&self.scale, position));
        };
        // Where the drive counts to, in units: not within a turn.
        let (from, turn) = (self.shown(now.position), turn as f64);
        let ahead = (position - from).rem_euclid(turn);
        let back = ahead - turn;
        let distance = match direction.unwrap_or(Direction::Shortest) {
            _ if ahead == 0.0 => 0.0,
            Direction::Positive => ahead,
            Direction::Negative => back,
            Direction::Shortest if ahead <= -back => ahead,
            Direction::Shortest => back,
        };
        Ok(AxisCommand::MoveTo {
            position: Self::counts(&self.scale, from + distance)?,
            // A rotary drive gets the way round as the position it is to count to.
            direction: None,
        })
    }

    /// The scale a quantity of the axis takes.
    fn of(&self, quantity: Quantity) -> Scale {
        match quantity {
            Quantity::Speed | Quantity::Acceleration => self.scale.magnitude(),
            Quantity::Torque => self.torque.clone(),
            _ => self.scale.clone(),
        }
    }

    /// The limits the description shows, from the limits the drive's driver declared. A rotary
    /// axis shows one turn as its positions; the whole turn is the same place as 0.
    pub fn shown_limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let mut shown: Vec<(Quantity, Limits)> = device
            .iter()
            .map(|(quantity, limits)| (*quantity, self.of(*quantity).shown_limits(*limits)))
            .collect();
        if let Some(turn) = self.turn {
            shown.retain(|(quantity, _)| *quantity != Quantity::Position);
            shown.push((Quantity::Position, Limits::between(0, turn as f64)));
        }
        shown
    }

    /// The limits the drive gets, from the limits the machine stated for the axis. A range of
    /// positions within the turn is no range of a rotary drive's counted position.
    pub fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let device = stated.iter().map(|(quantity, limits)| {
            let limits = match (quantity, self.turn) {
                (Quantity::Position, Some(_)) => Limits::UNBOUNDED,
                _ => self.of(*quantity).device_limits(*limits),
            };
            (*quantity, limits)
        });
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

    /// What a drive reports, in its own units.
    fn standing_at(position: i32, target: Option<i32>) -> AxisReading {
        AxisReading {
            position,
            target,
            ..AxisReading::INITIAL
        }
    }

    const ANYWHERE: AxisReading = AxisReading::INITIAL;

    /// The position a move reaches the drive with, in the drive's units.
    fn position_of(command: Result<AxisCommand, Reason>) -> f64 {
        match command {
            Ok(AxisCommand::MoveTo { position, .. }) => position,
            other => panic!("not a move to a position: {other:?}"),
        }
    }

    #[test]
    fn a_move_reaches_the_drive_multiplied_and_rounded_to_a_whole_number_of_its_units() {
        assert_eq!(counting(1000).command(move_to(-3.0), &ANYWHERE), Ok(move_to(-3000.0)));
        assert_eq!(counting(1000).command(move_to(0.0304), &ANYWHERE), Ok(move_to(30.0)));
        assert_eq!(counting(1000).command(move_to(-0.0305), &ANYWHERE), Ok(move_to(-31.0)));
    }

    #[test]
    fn a_move_the_drives_numbers_cannot_hold_is_out_of_range() {
        let beyond = move_to(f64::from(i32::MAX) / 1000.0 + 1.0);
        assert_eq!(counting(1000).command(beyond, &ANYWHERE), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_speed_to_follow_reaches_the_drive_scaled_with_its_sign() {
        let geared = Scale::ratio(NonZeroI32::new(7).unwrap(), NonZeroU32::new(3).unwrap(), "deg");
        let follow = |speed| AxisCommand::Speed { speed };
        assert_eq!(AxisScale::counting(geared).command(follow(-30.0), &ANYWHERE), Ok(follow(-70.0)));
        let beyond = counting(1000).command(follow(f64::from(i32::MIN) / 1000.0 - 1.0), &ANYWHERE);
        assert_eq!(beyond, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_torque_and_its_limits_are_in_percent_whatever_the_scale_of_the_axis() {
        let steps = [(Quantity::Torque, Limits::between(-3000, 5000))];
        let percent = [(Quantity::Torque, Limits::between(-300, 500))];
        for axis in [counting(1000), AxisScale::in_the_drives_units()] {
            assert_eq!(axis.shown_limits(&steps), percent);
            assert_eq!(axis.device_limits(&percent), steps);
            let push = axis.command(AxisCommand::Torque { torque: 30.0 }, &ANYWHERE);
            assert_eq!(push, Ok(AxisCommand::Torque { torque: 300.0 }));
            // As fine as the drive resolves a torque.
            let push = axis.command(AxisCommand::Torque { torque: 12.34 }, &ANYWHERE);
            assert_eq!(push, Ok(AxisCommand::Torque { torque: 123.0 }));
            let device = AxisReading { torque: Some(-126), ..AxisReading::INITIAL };
            assert_eq!(axis.reading(device).torque, Some(-12.6));
        }
    }

    #[test]
    fn a_torque_the_drives_number_cannot_hold_is_out_of_range() {
        let beyond = AxisCommand::Torque { torque: f64::from(i32::MAX) / 10.0 + 1.0 };
        assert_eq!(counting(1000).command(beyond, &ANYWHERE), Err(Reason::OutOfRange));
    }

    #[test]
    fn an_axis_in_its_drives_units_takes_whole_positions_and_speeds_and_reads_them_as_they_are() {
        let axis = AxisScale::in_the_drives_units();
        assert_eq!(axis.command(move_to(-3.0), &ANYWHERE), Ok(move_to(-3.0)));
        assert_eq!(axis.command(move_to(2.4), &ANYWHERE), Ok(move_to(2.0)));
        let follow = AxisCommand::Speed { speed: 7.0 };
        assert_eq!(axis.command(follow, &ANYWHERE), Ok(follow));
        let device = AxisReading { position: 41, speed: -9, target: Some(5), ..AxisReading::INITIAL };
        let shown = axis.reading(device);
        assert_eq!((shown.position, shown.speed, shown.target), (41.0, -9.0, Some(5.0)));
    }

    #[test]
    fn a_distance_to_move_by_reaches_the_drive_scaled_with_its_sign_and_no_position_is_made_of_it() {
        let by = |distance| AxisCommand::MoveBy { distance };
        let now = standing_at(1040, Some(1000));
        assert_eq!(counting(1000).command(by(-3.0), &now), Ok(by(-3000.0)));
        assert_eq!(AxisScale::counting(per_unit(-8)).command(by(5.0), &now), Ok(by(-40.0)));
        assert_eq!(rotary().command(by(725.0), &now), Ok(by(725_000.0)));
        let beyond = counting(1000).command(by(f64::from(i32::MAX) / 1000.0 + 1.0), &now);
        assert_eq!(beyond, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_command_without_an_amount_stays_as_it_is() {
        for command in [AxisCommand::Stop, AxisCommand::Home, AxisCommand::Enable] {
            assert_eq!(counting(1000).command(command, &ANYWHERE), Ok(command));
        }
    }

    #[test]
    fn a_reversed_axis_turns_positions_speeds_and_torques_round_and_no_rate_of_a_move() {
        let reversed = AxisScale::counting(per_unit(-8));
        assert_eq!(reversed.command(move_to(5.0), &ANYWHERE), Ok(move_to(-40.0)));
        let follow = reversed.command(AxisCommand::Speed { speed: 5.0 }, &ANYWHERE);
        assert_eq!(follow, Ok(AxisCommand::Speed { speed: -40.0 }));
        let push = reversed.command(AxisCommand::Torque { torque: 30.0 }, &ANYWHERE);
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

    fn rotary() -> AxisScale {
        AxisScale::rotary(per_unit(1000), NonZeroU32::new(360).unwrap())
    }

    fn round(direction: Option<Direction>, position: f64) -> AxisCommand {
        AxisCommand::MoveTo { position, direction }
    }

    fn directions() -> impl Strategy<Value = Direction> {
        prop::sample::select(vec![Direction::Shortest, Direction::Positive, Direction::Negative])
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
            let device = position_of(scale.command(move_to(set), &ANYWHERE));
            prop_assert_eq!(device.fract(), 0.0);
            let read_back = scale.reading(standing_at(device as i32, None)).position;
            prop_assert!((read_back - set).abs() <= half_a_device_unit * 1.000_001, "{set} reads back as {read_back}");
        }

        #[test]
        fn a_rotary_reading_is_within_one_turn_wherever_the_drive_stands(
            device in any::<i32>(),
            target in any::<i32>(),
        ) {
            let shown = rotary().reading(standing_at(device, Some(target)));
            prop_assert!((0.0..360.0).contains(&shown.position), "{}", shown.position);
            prop_assert!((0.0..360.0).contains(&shown.target.unwrap()));
            let measured = rotary().measured_within_turn(device.into());
            prop_assert!((0.0..360.0).contains(&measured), "{measured}");
        }

        /// From any whole position, any number of turns on.
        #[test]
        fn a_rotary_move_ends_at_its_position_and_goes_round_the_way_its_direction_says(
            from in -3600i32..=3600,
            position in 0i32..360,
            direction in directions(),
        ) {
            let now = standing_at(from * 1000, None);
            let sent = position_of(rotary().command(round(Some(direction), position.into()), &now)) as i32;
            prop_assert_eq!(rotary().reading(standing_at(sent, None)).position, f64::from(position));
            let turned = sent / 1000 - from;
            let allowed = match direction {
                Direction::Positive => 0..=359,
                Direction::Negative => -359..=0,
                // As long both ways: the positive.
                Direction::Shortest => -179..=180,
            };
            prop_assert!(allowed.contains(&turned), "turned {turned}");
        }

        #[test]
        fn a_rotary_move_without_a_direction_goes_the_shorter_way(
            from in -3600i32..=3600,
            position in 0i32..360,
        ) {
            let now = standing_at(from * 1000, None);
            let to = |direction| position_of(rotary().command(round(direction, position.into()), &now));
            prop_assert_eq!(to(None), to(Some(Direction::Shortest)));
        }
    }

    #[test]
    fn a_rotary_move_to_a_place_between_two_whole_ones_goes_there_the_shorter_way() {
        let now = standing_at(0, None);
        assert_eq!(position_of(rotary().command(round(None, 359.5), &now)), -500.0);
        assert_eq!(position_of(rotary().command(round(None, 0.25), &now)), 250.0);
    }

    #[test]
    fn the_drive_gets_a_rotary_move_without_a_direction() {
        let now = standing_at(390_000, None);
        let command = rotary().command(round(Some(Direction::Negative), 40.0), &now);
        assert!(matches!(command, Ok(AxisCommand::MoveTo { direction: None, .. })), "{command:?}");
    }

    #[test]
    fn a_rotary_move_the_drives_position_cannot_hold_any_more_is_out_of_range() {
        let turns = i32::MAX / 360_000;
        let now = standing_at(turns * 360_000, None);
        let on = round(Some(Direction::Positive), 359.0);
        assert_eq!(rotary().command(on, &now), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_rotary_axis_shows_one_turn_as_its_positions_and_gives_the_drive_no_range_of_them() {
        let speed = (Quantity::Speed, Limits::between(1000, 9000));
        let shown = rotary().shown_limits(&[speed, (Quantity::Position, Limits::between(0, 5))]);
        // The whole turn is the place 0 again, and every place before it has decimals.
        assert!(shown.contains(&(Quantity::Position, Limits::between(0, 360))));
        assert!(shown.contains(&(Quantity::Speed, Limits::between(1, 9))));
        assert_eq!(shown.len(), 2);

        let stated = [(Quantity::Position, Limits::between(0, 90))];
        assert_eq!(rotary().device_limits(&stated), [(Quantity::Position, Limits::UNBOUNDED)]);
    }

    #[test]
    fn one_turn_of_a_rotary_axis_is_a_whole_number_of_the_drives_units_or_none() {
        assert_eq!(rotary().device_turn(), NonZeroU32::new(360_000));
        let odd = Scale::ratio(NonZeroI32::new(7).unwrap(), NonZeroU32::new(3).unwrap(), "deg");
        assert_eq!(AxisScale::rotary(odd, NonZeroU32::new(361).unwrap()).device_turn(), None);
        assert_eq!(counting(1000).device_turn(), None);
    }
}
