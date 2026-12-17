//! Conversions: what a machine attaches to a device's signal so that function blocks and clients
//! see the value with its meaning, while the device's driver keeps the value of the wire. The
//! cycle applies a conversion wherever a value crosses between the two: on every read of the
//! signal, and on every write before it reaches the driver.
//!
//! A conversion is a pure function: it runs on the cycle thread, any number of times per period,
//! and must not allocate or block.

use crate::io::{Axis, Input, Output};
use ethercat_port::{
    AxisCommand, AxisReading, Limits, Quantity, Reason, SpeedChange, TargetId, Value,
};
use std::num::NonZeroU32;

// Provisional names: everything in this file.

/// The conversion of a digital signal.
pub trait DigitalConversion: Send + 'static {
    /// The level on the wire, to what function blocks and clients see.
    fn from_device(&self, level: bool) -> bool;
    /// What a function block or a client sets, to the level on the wire.
    fn to_device(&self, level: bool) -> bool;
}

/// The conversion of an axis.
pub trait AxisConversion: Send + 'static {
    /// The unit of the converted positions; speeds are that per second.
    fn unit(&self) -> &'static str;

    /// The drive's reading, to what function blocks and clients see.
    fn reading(&self, device: AxisReading) -> AxisReading;

    /// A move as a function block or a client gives it, to the move the drive gets. `now` is
    /// the drive's last reading, in the drive's values. Called for `MoveTo` and `MoveProfile`
    /// only: every other command reaches the drive as given.
    fn command(&self, command: AxisCommand, now: &AxisReading) -> Result<AxisCommand, Reason>;

    /// The limits the description shows, from the limits the drive's driver declared. A move
    /// outside them is rejected before `command` sees it.
    fn limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)>;

    /// The limits the drive gets, from the limits the machine stated for the axis in the
    /// conversion's unit. A move `command` returns is checked against them and against the
    /// driver's own, and the driver takes its backstop from them.
    fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)>;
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

/// An axis whose position is proportional to the drive's: a whole number of the drive's units
/// per unit. A reading is rounded towards zero; a limit is rounded to the inside, so that every
/// value within the converted limits is within the drive's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Linear {
    device_per_unit: i64,
    unit: &'static str,
}

impl Linear {
    pub fn new(device_per_unit: NonZeroU32, unit: &'static str) -> Linear {
        Linear {
            device_per_unit: device_per_unit.get().into(),
            unit,
        }
    }

    fn position(&self, position: i32) -> Result<i32, Reason> {
        let device = i64::from(position) * self.device_per_unit;
        i32::try_from(device).map_err(|_| Reason::OutOfRange)
    }

    fn rate(&self, rate: u32) -> Result<u32, Reason> {
        let device = i64::from(rate) * self.device_per_unit;
        u32::try_from(device).map_err(|_| Reason::OutOfRange)
    }
}

impl AxisConversion for Linear {
    fn unit(&self) -> &'static str {
        self.unit
    }

    fn reading(&self, device: AxisReading) -> AxisReading {
        AxisReading {
            position: (i64::from(device.position) / self.device_per_unit) as i32,
            speed: (i64::from(device.speed) / self.device_per_unit) as i32,
            ..device
        }
    }

    fn command(&self, command: AxisCommand, _now: &AxisReading) -> Result<AxisCommand, Reason> {
        Ok(match command {
            AxisCommand::MoveTo {
                position,
                speed,
                acceleration,
            } => AxisCommand::MoveTo {
                position: self.position(position)?,
                speed: speed.map(|speed| self.rate(speed)).transpose()?,
                acceleration: acceleration.map(|rate| self.rate(rate)).transpose()?,
            },
            AxisCommand::MoveProfile {
                position,
                speed,
                acceleration,
                mut changes,
                changes_len,
            } => {
                for change in changes.iter_mut().take(usize::from(changes_len)) {
                    *change = SpeedChange {
                        position: self.position(change.position)?,
                        speed: self.rate(change.speed)?,
                    };
                }
                AxisCommand::MoveProfile {
                    position: self.position(position)?,
                    speed: self.rate(speed)?,
                    acceleration: self.rate(acceleration)?,
                    changes,
                    changes_len,
                }
            }
            other => other,
        })
    }

    fn limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let per = self.device_per_unit;
        let converted = device.iter().map(|(quantity, limits)| {
            let limits = Limits {
                min: limits.min.map(|min| -(-min).div_euclid(per)),
                max: limits.max.map(|max| max.div_euclid(per)),
            };
            (*quantity, limits)
        });
        converted.collect()
    }

    fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let per = self.device_per_unit;
        let converted = stated.iter().map(|(quantity, limits)| {
            let limits = Limits {
                min: limits.min.map(|min| min.saturating_mul(per)),
                max: limits.max.map(|max| max.saturating_mul(per)),
            };
            (*quantity, limits)
        });
        converted.collect()
    }
}

/// A conversion as the cycle holds it, whatever the kind of its signal.
pub(crate) enum Conversion {
    Digital(Box<dyn DigitalConversion>),
    Axis(Box<dyn AxisConversion>),
}

impl Conversion {
    /// A reading of the device, as function blocks and clients see it.
    pub fn from_device(&self, value: Value) -> Value {
        match (self, value) {
            (Conversion::Digital(conversion), Value::Digital(level)) => {
                Value::Digital(conversion.from_device(level))
            }
            (Conversion::Axis(conversion), Value::Axis(reading)) => {
                Value::Axis(conversion.reading(reading))
            }
            (_, other) => other,
        }
    }

    /// What is written to the signal, as its device takes it. `now` is the device's reading.
    pub fn to_device(&self, value: Value, now: Value) -> Result<Value, Reason> {
        Ok(match (self, value, now) {
            (Conversion::Digital(conversion), Value::Digital(level), _) => {
                Value::Digital(conversion.to_device(level))
            }
            (
                Conversion::Axis(conversion),
                Value::AxisCommand(
                    command @ (AxisCommand::MoveTo { .. } | AxisCommand::MoveProfile { .. }),
                ),
                Value::Axis(now),
            ) => Value::AxisCommand(conversion.command(command, &now)?),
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

impl<C: AxisConversion> Convertible<C> for Axis {
    fn attach(self, conversion: C) -> Attached {
        Attached {
            unit: Some(conversion.unit()),
            converted: Converted {
                target: self.0,
                conversion: Conversion::Axis(Box::new(conversion)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(device_per_unit: u32) -> Linear {
        Linear::new(NonZeroU32::new(device_per_unit).unwrap(), "mm")
    }

    fn move_to(position: i32, speed: u32) -> AxisCommand {
        AxisCommand::MoveTo {
            position,
            speed: Some(speed),
            acceleration: None,
        }
    }

    #[test]
    fn a_linear_move_reaches_the_drive_multiplied_and_keeps_what_it_leaves_open() {
        let converted = linear(1000).command(move_to(-3, 20), &AxisReading::INITIAL);
        assert_eq!(converted, Ok(move_to(-3000, 20_000)));
    }

    #[test]
    fn a_linear_move_the_drives_numbers_cannot_hold_is_out_of_range() {
        let conversion = linear(1000);
        for beyond in [move_to(i32::MAX / 1000 + 1, 1), move_to(1, u32::MAX / 1000 + 1)] {
            let converted = conversion.command(beyond, &AxisReading::INITIAL);
            assert_eq!(converted, Err(Reason::OutOfRange));
        }
    }

    #[test]
    fn a_linear_reading_is_rounded_towards_zero() {
        let device = AxisReading {
            position: -1999,
            speed: 1999,
            ..AxisReading::INITIAL
        };
        let shown = linear(1000).reading(device);
        assert_eq!((shown.position, shown.speed), (-1, 1));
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
}
