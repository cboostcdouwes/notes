//! What of a conversion is an axis's own. An axis's amounts take the same [`Scale`] as any
//! number. Two things are not a number's: the amount inside a command, and the position of a
//! rotary axis, which starts over after every turn.

use super::Conversion;
use super::scale::Scale;
use crate::device::AxisReading;
use ethercat_port::{AxisCommand, Direction, Limits, Quantity, Reason};
use std::num::NonZeroU32;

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
    /// way round the move says ([`AxisCommand::MoveTo`]), and a move by a distance goes that far,
    /// however many turns that is. `turn` is one turn in the unit the axis is shown in: 360
    /// where that is a degree.
    ///
    /// Only a drive that starts its own position over after every turn has one: its driver
    /// tells it to ([`Capabilities::wraps`](crate::Capabilities)). On any other drive the start reports a
    /// problem of the configuration.
    Rotary { turn: NonZeroU32 },
}

/// An axis's scale with how its positions run: the scale of its amounts, and one turn in the
/// scale's unit where the axis is rotary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxisScale {
    scale: Scale,
    turn: Option<i64>,
}

/// The conversion of each part of an axis ([`ethercat_port::axis_part`]) that has one.
pub(crate) struct OfParts {
    pub position: Conversion,
    pub move_end: Conversion,
    pub speed: Conversion,
    pub torque: Option<Conversion>,
    /// Of the speed and of the acceleration of the axis's moves.
    pub move_setting: Conversion,
}

impl AxisScale {
    /// Of an axis whose positions keep counting.
    pub fn counting(scale: Scale) -> AxisScale {
        AxisScale { scale, turn: None }
    }

    /// Of a rotary axis; `turn` is one turn in the scale's unit.
    pub fn rotary(scale: Scale, turn: NonZeroU32) -> AxisScale {
        AxisScale {
            scale,
            turn: Some(turn.get().into()),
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
            torque: self.scale.direction().map(Conversion::Scale),
            move_setting: Conversion::Scale(self.scale.magnitude()),
        }
    }

    /// A position in units, as the drive takes it.
    fn position(&self, position: i64) -> Result<i32, Reason> {
        i32::try_from(self.scale.to_device(position)).map_err(|_| Reason::OutOfRange)
    }

    /// A position or a speed of the drive, in units; beyond what the number holds it stops at
    /// the end.
    fn shown(&self, device: i32) -> i32 {
        let shown = self.scale.from_device(device.into());
        shown.clamp(i32::MIN.into(), i32::MAX.into()) as i32
    }

    fn within_turn(&self, position: i32) -> i32 {
        match self.turn {
            Some(turn) => i64::from(position).rem_euclid(turn) as i32,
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

    /// The drive's whole reading, as a function block reads it.
    pub fn reading(&self, device: AxisReading) -> AxisReading {
        let turned = self.scale.direction();
        AxisReading {
            position: self.within_turn(self.shown(device.position)),
            speed: self.shown(device.speed),
            target: device.target.map(|target| self.within_turn(self.shown(target))),
            torque: device.torque.map(|torque| match &turned {
                Some(direction) => direction.from_device(torque.into()) as i32,
                None => torque,
            }),
            ..device
        }
    }

    /// A command with an amount in it, as the drive takes it; every other command as it is.
    /// `now` is the drive's last reading, in the drive's values: a move by a distance and a
    /// rotary move start from there.
    pub fn command(&self, command: AxisCommand, now: &AxisReading) -> Result<AxisCommand, Reason> {
        let to = |position: i64| -> Result<AxisCommand, Reason> {
            Ok(AxisCommand::MoveTo {
                position: self.position(position)?,
                // A rotary drive gets the way round as the position it is to count to.
                direction: None,
            })
        };
        // Where the drive counts to, in units: not within a turn.
        let counted = |device: i32| i64::from(self.shown(device));
        match command {
            AxisCommand::MoveTo { position, direction } => match self.turn {
                None => Ok(AxisCommand::MoveTo {
                    position: self.position(position.into())?,
                    direction,
                }),
                Some(turn) => {
                    let from = counted(now.position);
                    let ahead = (i64::from(position) - from).rem_euclid(turn);
                    let back = ahead - turn;
                    let distance = match direction.unwrap_or(Direction::Shortest) {
                        _ if ahead == 0 => 0,
                        Direction::Positive => ahead,
                        Direction::Negative => back,
                        Direction::Shortest if ahead <= -back => ahead,
                        Direction::Shortest => back,
                    };
                    to(from + distance)
                }
            },
            // From where the axis's last move ends, or from its position.
            AxisCommand::MoveBy { distance } => {
                to(counted(now.target.unwrap_or(now.position)) + i64::from(distance))
            }
            AxisCommand::Speed { speed } => Ok(AxisCommand::Speed {
                speed: self.position(speed.into())?,
            }),
            AxisCommand::Torque { torque } => Ok(AxisCommand::Torque {
                torque: match self.scale.direction() {
                    Some(direction) => direction.to_device(torque.into()) as i32,
                    None => torque,
                },
            }),
            other => Ok(other),
        }
    }

    /// The scale a quantity of the axis takes.
    fn of(&self, quantity: Quantity) -> Option<Scale> {
        match quantity {
            Quantity::Speed | Quantity::Acceleration => Some(self.scale.magnitude()),
            // A torque is the drive's on either side.
            Quantity::Torque => self.scale.direction(),
            _ => Some(self.scale.clone()),
        }
    }

    /// The limits the description shows, from the limits the drive's driver declared. A rotary
    /// axis shows one turn as its positions.
    pub fn shown_limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let mut shown: Vec<(Quantity, Limits)> = device
            .iter()
            .map(|(quantity, limits)| {
                let scale = self.of(*quantity);
                (*quantity, scale.map_or(*limits, |scale| scale.shown_limits(*limits)))
            })
            .collect();
        if let Some(turn) = self.turn {
            shown.retain(|(quantity, _)| *quantity != Quantity::Position);
            shown.push((Quantity::Position, Limits::between(0, turn - 1)));
        }
        shown
    }

    /// The limits the drive gets, from the limits the machine stated for the axis. A range of
    /// positions within the turn is no range of a rotary drive's counted position.
    pub fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let device = stated.iter().map(|(quantity, limits)| {
            let limits = match (quantity, self.turn, self.of(*quantity)) {
                (Quantity::Position, Some(_), _) => Limits::UNBOUNDED,
                (_, _, Some(scale)) => scale.device_limits(*limits),
                (_, _, None) => *limits,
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

    fn move_to(position: i32) -> AxisCommand {
        AxisCommand::MoveTo {
            position,
            direction: None,
        }
    }

    fn standing_at(position: i32, target: Option<i32>) -> AxisReading {
        AxisReading {
            position,
            target,
            ..AxisReading::INITIAL
        }
    }

    const ANYWHERE: AxisReading = AxisReading::INITIAL;

    fn position_of(command: Result<AxisCommand, Reason>) -> i32 {
        match command {
            Ok(AxisCommand::MoveTo { position, .. }) => position,
            other => panic!("not a move to a position: {other:?}"),
        }
    }

    #[test]
    fn a_move_reaches_the_drive_multiplied() {
        assert_eq!(counting(1000).command(move_to(-3), &ANYWHERE), Ok(move_to(-3000)));
    }

    #[test]
    fn a_move_the_drives_numbers_cannot_hold_is_out_of_range() {
        let beyond = move_to(i32::MAX / 1000 + 1);
        assert_eq!(counting(1000).command(beyond, &ANYWHERE), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_speed_to_follow_reaches_the_drive_scaled_with_its_sign() {
        let geared = Scale::ratio(NonZeroI32::new(7).unwrap(), NonZeroU32::new(3).unwrap(), "deg");
        let follow = |speed| AxisCommand::Speed { speed };
        assert_eq!(AxisScale::counting(geared).command(follow(-30), &ANYWHERE), Ok(follow(-70)));
        let beyond = counting(1000).command(follow(i32::MIN / 1000 - 1), &ANYWHERE);
        assert_eq!(beyond, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_torque_and_its_limits_are_the_drives_on_both_sides_of_a_scale() {
        let torque = [(Quantity::Torque, Limits::between(-300, 500))];
        assert_eq!(counting(1000).shown_limits(&torque), torque);
        assert_eq!(counting(1000).device_limits(&torque), torque);
        let push = AxisCommand::Torque { torque: 300 };
        assert_eq!(counting(1000).command(push, &ANYWHERE), Ok(push));
    }

    #[test]
    fn a_reversed_axis_turns_positions_speeds_and_torques_round_and_no_rate_of_a_move() {
        let reversed = AxisScale::counting(per_unit(-8));
        assert_eq!(reversed.command(move_to(5), &ANYWHERE), Ok(move_to(-40)));
        let follow = reversed.command(AxisCommand::Speed { speed: 5 }, &ANYWHERE);
        assert_eq!(follow, Ok(AxisCommand::Speed { speed: -40 }));
        let push = reversed.command(AxisCommand::Torque { torque: 300 }, &ANYWHERE);
        assert_eq!(push, Ok(AxisCommand::Torque { torque: -300 }));

        let device = AxisReading {
            position: -40,
            speed: -16,
            target: Some(-80),
            torque: Some(-300),
            ..AxisReading::INITIAL
        };
        let shown = reversed.reading(device);
        assert_eq!((shown.position, shown.speed, shown.target, shown.torque), (5, 2, Some(10), Some(300)));

        let stated = [
            (Quantity::Position, Limits::between(0, 78_000)),
            (Quantity::Speed, Limits { min: None, max: Some(5000) }),
            (Quantity::Torque, Limits::between(-100, 300)),
        ];
        assert_eq!(
            reversed.device_limits(&stated),
            [
                (Quantity::Position, Limits::between(-624_000, 0)),
                (Quantity::Speed, Limits { min: None, max: Some(40_000) }),
                (Quantity::Torque, Limits::between(-300, 100)),
            ]
        );
    }

    #[test]
    fn a_reading_is_rounded_to_the_nearest() {
        let device = AxisReading {
            position: -1499,
            speed: 1500,
            ..AxisReading::INITIAL
        };
        let shown = counting(1000).reading(device);
        assert_eq!((shown.position, shown.speed), (-1, 2));
    }

    #[test]
    fn the_limits_of_an_axis_are_scaled_per_quantity_and_an_open_side_stays_open() {
        let device = [
            (Quantity::Position, Limits::between(-1500, 2500)),
            (Quantity::Speed, Limits { min: Some(1), max: None }),
        ];
        assert_eq!(
            counting(1000).shown_limits(&device),
            [
                (Quantity::Position, Limits::between(-1, 2)),
                (Quantity::Speed, Limits { min: Some(1), max: None }),
            ]
        );
    }

    #[test]
    fn a_move_by_a_distance_starts_from_the_position_where_no_move_ended() {
        let now = standing_at(2500, None);
        let by = counting(1000).command(AxisCommand::MoveBy { distance: 4 }, &now);
        // 2500 of the drive's units read as 3.
        assert_eq!(position_of(by), 7000);
    }

    fn rotary() -> AxisScale {
        AxisScale::rotary(per_unit(1000), NonZeroU32::new(360).unwrap())
    }

    fn round(direction: Option<Direction>, position: i32) -> AxisCommand {
        AxisCommand::MoveTo { position, direction }
    }

    fn directions() -> impl Strategy<Value = Direction> {
        prop::sample::select(vec![Direction::Shortest, Direction::Positive, Direction::Negative])
    }

    /// So many of the drive's units per so many units, at least one per unit.
    fn ratios() -> impl Strategy<Value = AxisScale> {
        (1u32..=1000, 1i32..=1000).prop_map(|(units, more)| {
            let device = NonZeroI32::new(units as i32 * more / 7 + units as i32).unwrap();
            AxisScale::counting(Scale::ratio(device, NonZeroU32::new(units).unwrap(), "deg"))
        })
    }

    proptest! {
        #[test]
        fn a_position_set_through_a_ratio_reads_back_as_set(
            scale in ratios(),
            set in -100_000i32..=100_000,
        ) {
            let device = position_of(scale.command(move_to(set), &ANYWHERE));
            prop_assert_eq!(scale.reading(standing_at(device, None)).position, set);
        }

        #[test]
        fn moves_by_a_distance_through_a_ratio_end_where_their_sum_does(
            scale in ratios(),
            distances in prop::collection::vec(-1000i32..=1000, 1..40),
        ) {
            let mut end = None;
            for distance in &distances {
                let now = standing_at(end.unwrap_or(0), end);
                end = Some(position_of(scale.command(AxisCommand::MoveBy { distance: *distance }, &now)));
            }
            let at_once = scale.command(move_to(distances.iter().sum()), &ANYWHERE);
            prop_assert_eq!(end, Some(position_of(at_once)));
        }

        #[test]
        fn a_rotary_reading_is_within_one_turn_wherever_the_drive_stands(
            device in any::<i32>(),
            target in any::<i32>(),
        ) {
            let shown = rotary().reading(standing_at(device, Some(target)));
            prop_assert!((0..360).contains(&shown.position), "{}", shown.position);
            prop_assert!((0..360).contains(&shown.target.unwrap()));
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
            let sent = position_of(rotary().command(round(Some(direction), position), &now));
            prop_assert_eq!(rotary().reading(standing_at(sent, None)).position, position);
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
            let to = |direction| position_of(rotary().command(round(direction, position), &now));
            prop_assert_eq!(to(None), to(Some(Direction::Shortest)));
        }
    }

    #[test]
    fn the_drive_gets_a_rotary_move_without_a_direction() {
        let now = standing_at(390_000, None);
        let command = rotary().command(round(Some(Direction::Negative), 40), &now);
        assert!(matches!(command, Ok(AxisCommand::MoveTo { direction: None, .. })), "{command:?}");
    }

    #[test]
    fn a_rotary_move_by_a_distance_turns_that_far() {
        let now = standing_at(390_000, Some(390_000));
        let by = |distance| position_of(rotary().command(AxisCommand::MoveBy { distance }, &now));
        assert_eq!(by(-400), -10_000);
        assert_eq!(by(725), 1_115_000);
    }

    #[test]
    fn a_rotary_move_the_drives_position_cannot_hold_any_more_is_out_of_range() {
        let turns = i32::MAX / 360_000;
        let now = standing_at(turns * 360_000, None);
        let on = round(Some(Direction::Positive), 359);
        assert_eq!(rotary().command(on, &now), Err(Reason::OutOfRange));
        let by = rotary().command(AxisCommand::MoveBy { distance: 360 }, &now);
        assert_eq!(by, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_rotary_axis_shows_one_turn_as_its_positions_and_gives_the_drive_no_range_of_them() {
        let speed = (Quantity::Speed, Limits::between(1000, 9000));
        let shown = rotary().shown_limits(&[speed, (Quantity::Position, Limits::between(0, 5))]);
        assert!(shown.contains(&(Quantity::Position, Limits::between(0, 359))));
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
