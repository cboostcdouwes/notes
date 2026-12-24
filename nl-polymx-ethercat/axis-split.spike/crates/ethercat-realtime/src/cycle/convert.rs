//! Conversions: what a machine attaches to a device's signal so that function blocks and clients
//! see the value with its meaning, while the device's driver keeps the value of the wire. The
//! cycle applies a conversion wherever a value crosses between the two: on every read of the
//! signal, and on every write before it reaches the driver.
//!
//! A level takes a conversion the machine may write itself. An axis takes a scale, [`Linear`],
//! and nothing else: every amount of the axis is the drive's times one factor.
//!
//! A conversion is a pure function: it runs on the cycle thread, any number of times per period,
//! and must not allocate or block.

use super::io::{Axis, Input, Output};
use crate::device::AxisReading;
use ethercat_port::{AxisCommand, Direction, Limits, Quantity, Reason, TargetId, Value};
use std::num::NonZeroU32;

// Provisional names: everything in this file.

/// The conversion of a digital signal.
pub trait DigitalConversion: Send + 'static {
    /// The level on the wire, to what function blocks and clients see.
    fn from_device(&self, level: bool) -> bool;
    /// What a function block or a client sets, to the level on the wire.
    fn to_device(&self, level: bool) -> bool;
}

/// A digital signal that is true when the wire is low.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inverted;

impl DigitalConversion for Inverted {
    fn from_device(&self, level: bool) -> bool {
        !level
    }

    fn to_device(&self, level: bool) -> bool {
        !level
    }
}

/// An axis's scale: so many of the drive's units per so many units, a gear ratio included. A position and a speed are rounded to the nearest, both
/// ways, so that with at least one drive unit per unit a position reads back as it was set. A
/// limit is rounded to the inside, so that every value within the converted limits is within
/// the drive's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Linear {
    device: i64,
    units: i64,
    unit: &'static str,
}

/// `value * by / over`, rounded to the nearest and away from zero at a half.
fn scaled(value: i64, by: i64, over: i64) -> i64 {
    let product = i128::from(value) * i128::from(by);
    let nearest = (product.abs() * 2 + i128::from(over)) / (i128::from(over) * 2);
    let nearest = nearest * product.signum();
    nearest.clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

impl Linear {
    /// `device_per_unit` of the drive's units per unit.
    pub fn new(device_per_unit: NonZeroU32, unit: &'static str) -> Linear {
        Linear::ratio(device_per_unit, NonZeroU32::MIN, unit)
    }

    /// `device` of the drive's units per `units` units: an encoder's counts per turn times the
    /// gear's ratio, per 360 degrees.
    pub fn ratio(device: NonZeroU32, units: NonZeroU32, unit: &'static str) -> Linear {
        Linear {
            device: device.get().into(),
            units: units.get().into(),
            unit,
        }
    }

    fn position(&self, position: i64) -> Result<i32, Reason> {
        i32::try_from(scaled(position, self.device, self.units)).map_err(|_| Reason::OutOfRange)
    }

    /// A position or a speed of the drive, in units. Its size is at most the drive's value's
    /// wherever there is at least one drive unit per unit; beyond an `i32` it stops at the end.
    fn shown(&self, device: i32) -> i32 {
        let shown = scaled(device.into(), self.units, self.device);
        shown.clamp(i32::MIN.into(), i32::MAX.into()) as i32
    }
}

impl Linear {
    /// The drive's reading, to what function blocks and clients see.
    fn reading(&self, device: AxisReading) -> AxisReading {
        AxisReading {
            position: self.shown(device.position),
            speed: self.shown(device.speed),
            target: device.target.map(|target| self.shown(target)),
            ..device
        }
    }

    /// A speed the axis is to follow, in units per second, to the drive's.
    fn speed(&self, speed: i32) -> Result<i32, Reason> {
        self.position(speed.into())
    }

    /// A move to a position as a function block or a client gives it, to the move the drive
    /// gets.
    fn command(&self, command: AxisCommand) -> Result<AxisCommand, Reason> {
        Ok(match command {
            AxisCommand::MoveTo { position, direction } => AxisCommand::MoveTo {
                position: self.position(position.into())?,
                direction,
            },
            other => other,
        })
    }

    /// The speed or the acceleration a move is made with, in units per second or per second
    /// squared, to the drive's.
    fn rate(&self, rate: u32) -> Result<u32, Reason> {
        let device = scaled(rate.into(), self.device, self.units);
        u32::try_from(device).map_err(|_| Reason::OutOfRange)
    }

    /// A move by a distance in units, to the `MoveTo` the drive gets: it ends the distance from
    /// where `now` shows the axis's last move to end, or from its position.
    fn command_by(&self, distance: i32, now: &AxisReading) -> Result<AxisCommand, Reason> {
        let shown = self.reading(*now);
        let from = shown.target.unwrap_or(shown.position);
        self.command(AxisCommand::MoveTo {
            position: from.checked_add(distance).ok_or(Reason::OutOfRange)?,
            direction: None,
        })
    }

    /// The limits the description shows, from the limits the drive's driver declared.
    fn limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let inside = |bound: i64, up: bool| {
            let product = i128::from(bound) * i128::from(self.units);
            let over = i128::from(self.device);
            let inside = match up {
                true => -(-product).div_euclid(over),
                false => product.div_euclid(over),
            };
            inside.clamp(i64::MIN.into(), i64::MAX.into()) as i64
        };
        let converted = device.iter().map(|(quantity, limits)| {
            let limits = match quantity {
                // A torque is the drive's on either side.
                Quantity::Torque => *limits,
                _ => Limits {
                    min: limits.min.map(|min| inside(min, true)),
                    max: limits.max.map(|max| inside(max, false)),
                },
            };
            (*quantity, limits)
        });
        converted.collect()
    }

    /// The limits the drive gets, from the limits the machine stated for the axis in units. A
    /// homing's speeds and acceleration and the position window reach the driver the same way:
    /// each as the upper limit of its quantity.
    fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        // Rounded as a move's own values are, so that a move at a stated limit is within it.
        let converted = stated.iter().map(|(quantity, limits)| {
            let limits = match quantity {
                Quantity::Torque => *limits,
                _ => Limits {
                    min: limits.min.map(|min| scaled(min, self.device, self.units)),
                    max: limits.max.map(|max| scaled(max, self.device, self.units)),
                },
            };
            (*quantity, limits)
        });
        converted.collect()
    }
}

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

/// A rotary axis's scale: its factor, and the position within one turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rotary {
    scale: Linear,
    turn: i64,
}

impl Rotary {
    /// `turn` is one turn in `scale`'s unit: 360 where that is a degree.
    pub fn new(scale: Linear, turn: NonZeroU32) -> Rotary {
        Rotary {
            scale,
            turn: turn.get().into(),
        }
    }

    /// One turn in the drive's units, where that is a whole number of them a position holds.
    pub fn device_turn(&self) -> Option<NonZeroU32> {
        let exact = self.turn * self.scale.device % self.scale.units == 0;
        let turn = self.scale.position(self.turn).ok()?;
        NonZeroU32::new(u32::try_from(turn).ok()?).filter(|_| exact)
    }

    fn within_turn(&self, position: i32) -> i32 {
        i64::from(position).rem_euclid(self.turn) as i32
    }
}

impl Rotary {
    fn reading(&self, device: AxisReading) -> AxisReading {
        let counted = self.scale.reading(device);
        AxisReading {
            position: self.within_turn(counted.position),
            target: counted.target.map(|target| self.within_turn(target)),
            ..counted
        }
    }

    fn command(&self, command: AxisCommand, now: &AxisReading) -> Result<AxisCommand, Reason> {
        match command {
            AxisCommand::MoveTo { position, direction } => {
                let counted = i64::from(self.scale.reading(*now).position);
                let ahead = (i64::from(position) - counted).rem_euclid(self.turn);
                let back = ahead - self.turn;
                let distance = match direction.unwrap_or(Direction::Shortest) {
                    _ if ahead == 0 => 0,
                    Direction::Positive => ahead,
                    Direction::Negative => back,
                    Direction::Shortest if ahead <= -back => ahead,
                    Direction::Shortest => back,
                };
                Ok(AxisCommand::MoveTo {
                    position: self.scale.position(counted + distance)?,
                    // The drive gets the way round as the position it is to count to.
                    direction: None,
                })
            }
            other => Ok(other),
        }
    }

    fn limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let mut shown = self.scale.limits(device);
        shown.retain(|(quantity, _)| *quantity != Quantity::Position);
        shown.push((Quantity::Position, Limits::between(0, self.turn - 1)));
        shown
    }

    fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let mut device = self.scale.device_limits(stated);
        for (quantity, limits) in &mut device {
            // A range of positions within the turn is no range of the drive's counted position.
            if *quantity == Quantity::Position {
                *limits = Limits::UNBOUNDED;
            }
        }
        device
    }
}

/// The scale of an axis as the cycle holds it: of an axis whose positions keep counting, or of
/// a rotary one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AxisScale {
    Linear(Linear),
    Rotary(Rotary),
}

impl AxisScale {
    /// The drive's reading, to what function blocks and clients see.
    pub fn reading(&self, device: AxisReading) -> AxisReading {
        match self {
            AxisScale::Linear(scale) => scale.reading(device),
            AxisScale::Rotary(scale) => scale.reading(device),
        }
    }

    /// The factor alone.
    pub fn linear(&self) -> Linear {
        match self {
            AxisScale::Linear(scale) => *scale,
            AxisScale::Rotary(rotary) => rotary.scale,
        }
    }

    /// A move to a position, to the move the drive gets. `now` is the drive's last reading, in
    /// the drive's values: a rotary axis goes round from there.
    fn command(&self, command: AxisCommand, now: &AxisReading) -> Result<AxisCommand, Reason> {
        match self {
            AxisScale::Linear(scale) => scale.command(command),
            AxisScale::Rotary(scale) => scale.command(command, now),
        }
    }

    /// The speed or the acceleration a move is made with, to the drive's.
    pub fn rate(&self, rate: u32) -> Result<u32, Reason> {
        self.linear().rate(rate)
    }

    /// The limits the description shows, from the limits the drive's driver declared. A move
    /// outside them is rejected before it is converted.
    pub fn limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        match self {
            AxisScale::Linear(scale) => scale.limits(device),
            AxisScale::Rotary(scale) => scale.limits(device),
        }
    }

    /// The limits the drive gets, from the limits the machine stated for the axis. A converted
    /// move is checked against them and against the driver's own, and the driver takes its
    /// backstop from them.
    pub fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        match self {
            AxisScale::Linear(scale) => scale.device_limits(stated),
            AxisScale::Rotary(scale) => scale.device_limits(stated),
        }
    }
}

/// A conversion as the cycle holds it, whatever the kind of its signal.
pub(crate) enum Conversion {
    Digital(Box<dyn DigitalConversion>),
    Axis(AxisScale),
}

impl Conversion {
    /// A reading of the device, as function blocks and clients see it. An axis's own reading is
    /// its state, which no scale changes; its amounts are scaled where the cycle splits them.
    pub fn from_device(&self, value: Value) -> Value {
        match (self, value) {
            (Conversion::Digital(conversion), Value::Digital(level)) => {
                Value::Digital(conversion.from_device(level))
            }
            (_, other) => other,
        }
    }

    /// What is written to the signal, as its device takes it. `now` is what the signal's axis
    /// reports, in the device's values.
    pub fn to_device(&self, value: Value, now: Option<AxisReading>) -> Result<Value, Reason> {
        Ok(match (self, value, now) {
            (Conversion::Digital(conversion), Value::Digital(level), _) => {
                Value::Digital(conversion.to_device(level))
            }
            (
                Conversion::Axis(scale),
                Value::AxisCommand(command @ AxisCommand::MoveTo { .. }),
                Some(now),
            ) => Value::AxisCommand(scale.command(command, &now)?),
            (
                Conversion::Axis(scale),
                Value::AxisCommand(AxisCommand::MoveBy { distance }),
                Some(now),
            ) => Value::AxisCommand(scale.linear().command_by(distance, &now)?),
            (Conversion::Axis(scale), Value::AxisCommand(AxisCommand::Speed { speed }), _) => {
                Value::AxisCommand(AxisCommand::Speed {
                    speed: scale.linear().speed(speed)?,
                })
            }
            (_, other, _) => other,
        })
    }
}

/// A conversion attached to a target, as the configuration holds it until the start.
pub(crate) struct Converted {
    pub target: TargetId,
    pub conversion: Conversion,
}

mod sealed {
    pub trait Handle {}
    impl Handle for super::Input {}
    impl Handle for super::Output {}
    impl Handle for super::Axis {}
}

/// A signal's handle that takes a conversion of the type `C`.
pub trait Convertible<C>: sealed::Handle + Copy {
    #[doc(hidden)]
    fn attach(self, conversion: C) -> Attached;
}

/// What [`Convertible::attach`] hands the configuration.
#[doc(hidden)]
pub struct Attached {
    pub(crate) converted: Converted,
    /// The unit the description shows, where the conversion gives one.
    pub(crate) unit: Option<&'static str>,
}

impl<C: DigitalConversion> Convertible<C> for Input {
    fn attach(self, conversion: C) -> Attached {
        digital(self.0, conversion)
    }
}

impl<C: DigitalConversion> Convertible<C> for Output {
    fn attach(self, conversion: C) -> Attached {
        digital(self.0, conversion)
    }
}

fn digital(target: TargetId, conversion: impl DigitalConversion) -> Attached {
    Attached {
        converted: Converted {
            target,
            conversion: Conversion::Digital(Box::new(conversion)),
        },
        unit: None,
    }
}

impl Convertible<Linear> for Axis {
    fn attach(self, scale: Linear) -> Attached {
        Attached {
            unit: Some(scale.unit),
            converted: Converted {
                target: self.0,
                conversion: Conversion::Axis(AxisScale::Linear(scale)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn linear(device_per_unit: u32) -> Linear {
        Linear::new(NonZeroU32::new(device_per_unit).unwrap(), "mm")
    }

    fn move_to(position: i32) -> AxisCommand {
        AxisCommand::MoveTo {
            position,
            direction: None,
        }
    }

    #[test]
    fn a_linear_move_reaches_the_drive_multiplied() {
        let converted = linear(1000).command(move_to(-3));
        assert_eq!(converted, Ok(move_to(-3000)));
    }

    #[test]
    fn a_linear_move_the_drives_numbers_cannot_hold_is_out_of_range() {
        let beyond = move_to(i32::MAX / 1000 + 1);
        let converted = linear(1000).command(beyond);
        assert_eq!(converted, Err(Reason::OutOfRange));
    }

    #[test]
    fn the_speed_or_acceleration_of_a_move_reaches_the_drive_multiplied() {
        let conversion = linear(1000);
        assert_eq!(conversion.rate(20), Ok(20_000));
        let beyond = conversion.rate(u32::MAX / 1000 + 1);
        assert_eq!(beyond, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_torque_limit_is_the_same_on_both_sides_of_a_linear_conversion() {
        let torque = [(Quantity::Torque, Limits::between(-300, 300))];
        assert_eq!(linear(1000).limits(&torque), torque);
        assert_eq!(linear(1000).device_limits(&torque), torque);
    }

    #[test]
    fn a_speed_to_follow_reaches_the_drive_scaled_with_its_sign() {
        let conversion = geared();
        assert_eq!(conversion.speed(-30), Ok(-70));
        let beyond = linear(1000).speed(i32::MIN / 1000 - 1);
        assert_eq!(beyond, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_linear_reading_is_rounded_to_the_nearest() {
        let device = AxisReading {
            position: -1499,
            speed: 1500,
            ..AxisReading::INITIAL
        };
        let shown = linear(1000).reading(device);
        assert_eq!((shown.position, shown.speed), (-1, 2));
    }

    #[test]
    fn linear_limits_stated_in_the_unit_reach_the_drive_multiplied() {
        let stated = [(Quantity::Position, Limits { min: Some(-2), max: None })];
        let device = linear(1000).device_limits(&stated);
        assert_eq!(device, [(Quantity::Position, Limits { min: Some(-2000), max: None })]);
    }

    #[test]
    fn linear_limits_are_rounded_to_the_inside_and_an_open_side_stays_open() {
        let device = [
            (Quantity::Position, Limits::between(-1500, 2500)),
            (Quantity::Speed, Limits { min: Some(1), max: None }),
        ];
        let shown = linear(1000).limits(&device);
        assert_eq!(
            shown,
            [
                (Quantity::Position, Limits::between(-1, 2)),
                (Quantity::Speed, Limits { min: Some(1), max: None }),
            ]
        );
    }

    /// 7 of the drive's units per 3 units: no whole number either way.
    fn geared() -> Linear {
        Linear::ratio(NonZeroU32::new(7).unwrap(), NonZeroU32::new(3).unwrap(), "deg")
    }

    fn standing_at(position: i32, target: Option<i32>) -> AxisReading {
        AxisReading {
            position,
            target,
            ..AxisReading::INITIAL
        }
    }

    fn position_of(command: Result<AxisCommand, Reason>) -> i32 {
        match command {
            Ok(AxisCommand::MoveTo { position, .. }) => position,
            other => panic!("not a move to a position: {other:?}"),
        }
    }

    /// So many of the drive's units per so many units, at least one per unit.
    fn ratios() -> impl Strategy<Value = Linear> {
        (1u32..=1000, 1u32..=1000).prop_map(|(units, more)| {
            let device = NonZeroU32::new(units.saturating_mul(more) / 7 + units).unwrap();
            Linear::ratio(device, NonZeroU32::new(units).unwrap(), "deg")
        })
    }

    proptest! {
        #[test]
        fn a_position_set_through_a_ratio_reads_back_as_set(
            conversion in ratios(),
            set in -100_000i32..=100_000,
        ) {
            let device = conversion.command(move_to(set));
            prop_assert_eq!(conversion.reading(standing_at(position_of(device), None)).position, set);
        }

        #[test]
        fn moves_by_a_distance_through_a_ratio_end_where_their_sum_does(
            conversion in ratios(),
            distances in prop::collection::vec(-1000i32..=1000, 1..40),
        ) {
            let mut end = None;
            for distance in &distances {
                let now = standing_at(end.unwrap_or(0), end);
                end = Some(position_of(conversion.command_by(*distance, &now)));
            }
            let sum = distances.iter().sum();
            let at_once = conversion.command(move_to(sum));
            prop_assert_eq!(end, Some(position_of(at_once)));
        }

        #[test]
        fn every_position_within_the_shown_limits_reaches_the_drive_within_the_drives_limits(
            conversion in ratios(),
            (low, high) in (-1_000_000i64..=1_000_000, 0i64..=1_000_000),
            part in 0.0f64..=1.0,
        ) {
            let device = Limits::between(low, low + high);
            let shown = conversion.limits(&[(Quantity::Position, device)])[0].1;
            let (min, max) = (shown.min.unwrap(), shown.max.unwrap());
            prop_assume!(min <= max);
            let position = min + ((max - min) as f64 * part) as i64;
            let sent = conversion.position(position).unwrap();
            prop_assert!(device.contains(sent.into()), "{position} reaches the drive as {sent}");
        }
    }

    #[test]
    fn a_move_by_a_distance_starts_from_the_position_where_no_move_ended() {
        let now = standing_at(2500, None);
        let converted = linear(1000).command_by(4, &now);
        // 2500 of the drive's units read as 3.
        assert_eq!(position_of(converted), 7000);
    }

    fn rotary() -> Rotary {
        Rotary::new(linear(1000), NonZeroU32::new(360).unwrap())
    }

    fn round(direction: Option<Direction>, position: i32) -> AxisCommand {
        AxisCommand::MoveTo { position, direction }
    }

    fn directions() -> impl Strategy<Value = Direction> {
        prop::sample::select(vec![Direction::Shortest, Direction::Positive, Direction::Negative])
    }

    proptest! {
        #[test]
        fn a_rotary_reading_is_within_one_turn_wherever_the_drive_stands(
            device in any::<i32>(),
            target in any::<i32>(),
        ) {
            let shown = rotary().reading(standing_at(device, Some(target)));
            prop_assert!((0..360).contains(&shown.position), "{}", shown.position);
            prop_assert!((0..360).contains(&shown.target.unwrap()));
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
        let conversion = rotary();
        let by = |distance| position_of(conversion.scale.command_by(distance, &now));
        assert_eq!(by(-400), -10_000);
        assert_eq!(by(725), 1_115_000);
    }

    #[test]
    fn a_rotary_move_the_drives_position_cannot_hold_any_more_is_out_of_range() {
        let turns = i32::MAX / 360_000;
        let now = standing_at(turns * 360_000, None);
        let conversion = rotary();
        let on = round(Some(Direction::Positive), 359);
        assert_eq!(conversion.command(on, &now), Err(Reason::OutOfRange));
        assert_eq!(conversion.scale.command_by(360, &now), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_rotary_axis_shows_one_turn_as_its_positions_and_gives_the_drive_no_range_of_them() {
        let conversion = rotary();
        let speed = (Quantity::Speed, Limits::between(1000, 9000));
        let shown = conversion.limits(&[speed, (Quantity::Position, Limits::between(0, 5))]);
        assert!(shown.contains(&(Quantity::Position, Limits::between(0, 359))));
        assert!(shown.contains(&(Quantity::Speed, Limits::between(1, 9))));
        assert_eq!(shown.len(), 2);

        let stated = [(Quantity::Position, Limits::between(0, 90))];
        let device = conversion.device_limits(&stated);
        assert_eq!(device, [(Quantity::Position, Limits::UNBOUNDED)]);
    }
}
