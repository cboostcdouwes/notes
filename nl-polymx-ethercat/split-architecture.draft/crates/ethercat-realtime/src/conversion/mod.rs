//! Conversions: what a machine attaches to a device's signal so that function blocks and clients
//! see the value with its meaning, while the device's driver keeps the value of the wire. A
//! target without a conversion is read and written as its device has it. An axis always has
//! one: where its machine attaches none its positions and speeds are the drive's, and its
//! torque is in percent like every axis's.
//!
//! What the rest of the crate uses of it:
//!
//! - The configuration takes a conversion for a signal through [`Convertible`].
//! - The start asks a [`SignalConversion`], or an axis's [`AxisScale`], for the limits on its two
//!   sides.
//! - The cycle calls [`SignalConversion::from_device`] on every read of a converted target and
//!   [`SignalConversion::to_device`] on every write before it reaches the driver. An axis's commands
//!   go through [`AxisScale::command`], and its whole reading, for its parts and for a function
//!   block, through [`AxisScale::reading`].
//!
//! Every conversion is a [`Conversion`] of a level (`bool`) or of a number (`f64`). A number is a
//! float to function blocks and clients once it has one, also where the device's is an integer.
//! [`Inverted`], [`Scale`] and [`Points`] are here; a machine may write its own.
//! The amounts of an axis take a [`Scale`] only: with any other conversion one speed would be
//! another speed of the motor at every position. What of an axis is not a number's is in `axis`.
//!
//! A conversion is a pure function: it runs on the cycle thread, any number of times per period,
//! and must not allocate or block.

mod axis;
mod points;
mod scale;

pub use axis::AxisMode;
pub(crate) use axis::{AxisScale, TORQUE_UNIT};
pub use points::Points;
pub use scale::Scale;

use crate::cycle::io::{Axis, Input, Output};
use ethercat_port::{Limits, Quantity, Reason, TargetId, Value};

// Provisional names: everything in this file.

/// What a machine attaches to a device's signal that holds a `T`: a level (`bool`) or a number
/// (`f64`).
///
/// A number's either rises or falls with the device's number everywhere, at the infinities too,
/// because the limits of either side are converted as a value is. What it makes of a value to
/// set may have decimals: the cycle rounds it to the nearest integer of a device that takes one.
pub trait Conversion<T>: Send + 'static {
    /// The device's value, to what function blocks and clients see.
    fn from_device(&self, device: T) -> T;
    /// What a function block or a client sets, to the device's value.
    fn to_device(&self, value: T) -> T;
    /// The unit of what function blocks and clients see.
    fn unit(&self) -> Option<&str> {
        None
    }
}

/// A level that is true when the wire is low.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inverted;

impl Conversion<bool> for Inverted {
    fn from_device(&self, device: bool) -> bool {
        !device
    }

    fn to_device(&self, value: bool) -> bool {
        !value
    }
}

/// A value to set, as the nearest of the device's whole numbers, away from zero at a half. The
/// caller holds it to what the device's number takes.
pub(crate) fn whole_for_device(conversion: &dyn Conversion<f64>, value: f64) -> f64 {
    // Adding 0 leaves no 0 with a sign.
    conversion.to_device(value).round() + 0.0
}

/// The same as the integer a driver gets, where an `i64` holds it.
pub(crate) fn integer_for_device(conversion: &dyn Conversion<f64>, value: f64) -> Result<i64, Reason> {
    let whole = whole_for_device(conversion, value);
    // The highest `i64` is no `f64`: as one it is the next above, which is no longer held.
    let is_held = (i64::MIN as f64..i64::MAX as f64).contains(&whole);
    is_held.then_some(whole as i64).ok_or(Reason::OutOfRange)
}

/// The limits function blocks and clients see, from limits in the device's numbers.
pub(crate) fn shown_limits(conversion: &dyn Conversion<f64>, device: Limits) -> Limits {
    converted_limits(device, |bound| conversion.from_device(bound))
}

/// The limits in the device's numbers, from limits stated in the signal's unit: rounded as a
/// value is, so that a value at a stated limit is within it.
pub(crate) fn device_limits(conversion: &dyn Conversion<f64>, stated: Limits) -> Limits {
    converted_limits(stated, |bound| whole_for_device(conversion, bound))
}

/// Where the conversion falls, the lowest becomes the highest. An open side is converted as an
/// infinity, and one that comes out as an infinity is open.
fn converted_limits(limits: Limits, converted: impl Fn(f64) -> f64) -> Limits {
    let lowest = converted(limits.min.unwrap_or(f64::NEG_INFINITY));
    let highest = converted(limits.max.unwrap_or(f64::INFINITY));
    let (min, max) = if lowest > highest { (highest, lowest) } else { (lowest, highest) };
    let bound = |bound: f64| Some(bound).filter(|bound| !bound.is_infinite());
    Limits { min: bound(min), max: bound(max) }
}

/// A conversion as the cycle holds it for a signal, by the kind of the device's own value.
/// Function blocks and clients see an integer that has one as a float.
pub(crate) enum SignalConversion {
    Boolean(Box<dyn Conversion<bool>>),
    Integer(Box<dyn Conversion<f64>>),
    Float(Box<dyn Conversion<f64>>),
}

impl SignalConversion {
    /// A reading of the device, as function blocks and clients see it.
    pub fn from_device(&self, value: Value) -> Value {
        match (self, value) {
            (SignalConversion::Boolean(conversion), Value::Boolean(level)) => {
                Value::Boolean(conversion.from_device(level))
            }
            // Beyond 2^53 an `f64` holds the nearest number only.
            (SignalConversion::Integer(conversion), Value::Integer(number)) => {
                Value::Float(Some(conversion.from_device(number as f64)))
            }
            (SignalConversion::Float(conversion), Value::Float(number)) => {
                Value::Float(number.map(|number| conversion.from_device(number)))
            }
            (_, other) => other,
        }
    }

    /// What is written to the target, as its device takes it: for an integer the nearest one,
    /// which the device's driver holds to what its own number takes.
    pub fn to_device(&self, value: Value) -> Result<Value, Reason> {
        match (self, value) {
            (SignalConversion::Boolean(conversion), Value::Boolean(level)) => {
                Ok(Value::Boolean(conversion.to_device(level)))
            }
            (SignalConversion::Integer(conversion), Value::Float(Some(number))) => {
                integer_for_device(&**conversion, number).map(Value::Integer)
            }
            (SignalConversion::Float(conversion), Value::Float(Some(number))) => {
                let converted = Value::Float(Some(conversion.to_device(number)));
                converted.is_finite().then_some(converted).ok_or(Reason::OutOfRange)
            }
            _ => Err(Reason::WrongValueKind),
        }
    }

    /// The limits the description shows, from the limits the device's driver declared. A value
    /// outside them is rejected before it is converted.
    pub fn shown_limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        match self {
            SignalConversion::Boolean(_) => device.to_vec(),
            SignalConversion::Integer(conversion) | SignalConversion::Float(conversion) => {
                device.iter().map(|(of, limits)| (*of, shown_limits(&**conversion, *limits))).collect()
            }
        }
    }

    /// The limits the device gets, from the limits the machine stated for the target. A
    /// converted value is checked against them and against the driver's own, and the driver
    /// takes its backstop from them.
    pub fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        let to_device = |limits: &Limits| match self {
            SignalConversion::Boolean(_) => *limits,
            SignalConversion::Integer(conversion) => device_limits(&**conversion, *limits),
            SignalConversion::Float(conversion) => converted_limits(*limits, |bound| conversion.to_device(bound)),
        };
        stated.iter().map(|(of, limits)| (*of, to_device(limits))).collect()
    }
}

mod sealed {
    pub trait Handle {}
    impl Handle for super::Input {}
    impl Handle for super::Input<f64> {}
    impl Handle for super::Output {}
    impl Handle for super::Output<f64> {}
    impl Handle for super::Axis {}
}

/// A signal's handle that takes a conversion of the type `C`: a level's takes any
/// [`Conversion`] of a `bool`, a number's any of an `f64`, and an axis's a [`Scale`].
pub trait Convertible<C>: sealed::Handle + Copy {
    #[doc(hidden)]
    fn attach(self, conversion: C) -> Attached;
}

/// What [`Convertible::attach`] hands the configuration.
#[doc(hidden)]
pub struct Attached {
    pub(crate) target: TargetId,
    pub(crate) conversion: AttachedConversion,
}

/// A conversion by what its handle is for. The handle does not tell whether the device's own
/// number is an integer.
pub(crate) enum AttachedConversion {
    OfALevel(Box<dyn Conversion<bool>>),
    OfANumber(Box<dyn Conversion<f64>>),
    OfAnAxis(Scale),
}

impl AttachedConversion {
    /// The unit it gives the target.
    pub fn unit(&self) -> Option<&str> {
        match self {
            AttachedConversion::OfALevel(conversion) => conversion.unit(),
            AttachedConversion::OfANumber(conversion) => conversion.unit(),
            AttachedConversion::OfAnAxis(scale) => scale.unit(),
        }
    }
}

fn level(target: TargetId, conversion: impl Conversion<bool>) -> Attached {
    Attached { target, conversion: AttachedConversion::OfALevel(Box::new(conversion)) }
}

fn number(target: TargetId, conversion: impl Conversion<f64>) -> Attached {
    Attached { target, conversion: AttachedConversion::OfANumber(Box::new(conversion)) }
}

impl<C: Conversion<bool>> Convertible<C> for Input {
    fn attach(self, conversion: C) -> Attached {
        level(self.0, conversion)
    }
}

impl<C: Conversion<bool>> Convertible<C> for Output {
    fn attach(self, conversion: C) -> Attached {
        level(self.0, conversion)
    }
}

impl<C: Conversion<f64>> Convertible<C> for Input<f64> {
    fn attach(self, conversion: C) -> Attached {
        number(self.0, conversion)
    }
}

impl<C: Conversion<f64>> Convertible<C> for Output<f64> {
    fn attach(self, conversion: C) -> Attached {
        number(self.0, conversion)
    }
}

impl Convertible<Scale> for Axis {
    fn attach(self, scale: Scale) -> Attached {
        Attached { target: self.0, conversion: AttachedConversion::OfAnAxis(scale) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroI32;

    fn per_unit(device: i32) -> Scale {
        Scale::new(NonZeroI32::new(device).unwrap(), "mm")
    }

    fn counts(device: i32) -> SignalConversion {
        SignalConversion::Integer(Box::new(per_unit(device)))
    }

    fn measured(device: i32) -> SignalConversion {
        SignalConversion::Float(Box::new(per_unit(device)))
    }

    #[test]
    fn an_integer_and_a_float_of_a_device_read_as_floats_in_the_scales_unit_and_an_absent_one_stays_absent() {
        assert_eq!(counts(1000).from_device(Value::Integer(1500)), Value::Float(Some(1.5)));
        assert_eq!(measured(1000).from_device(Value::Float(Some(1500.5))), Value::Float(Some(1.5005)));
        assert_eq!(measured(1000).from_device(Value::Float(None)), Value::Float(None));
    }

    #[test]
    fn a_float_written_through_a_scale_reaches_an_integer_as_the_nearest_one_and_a_float_unrounded() {
        assert_eq!(counts(1000).to_device(Value::Float(Some(-0.0304))), Ok(Value::Integer(-30)));
        assert_eq!(counts(1000).to_device(Value::Float(Some(0.0305))), Ok(Value::Integer(31)));
        assert_eq!(measured(1000).to_device(Value::Float(Some(0.0305))), Ok(Value::Float(Some(30.5))));
    }

    #[test]
    fn a_float_whose_integer_64_bits_do_not_hold_is_out_of_range() {
        let two_to_the_63 = 9_223_372_036_854_775_808.0;
        let to_device = |value: f64| counts(1).to_device(Value::Float(Some(value)));
        assert_eq!(to_device(-two_to_the_63), Ok(Value::Integer(i64::MIN)));
        for beyond in [two_to_the_63, -two_to_the_63 * 1.001, f64::MAX] {
            assert_eq!(to_device(beyond), Err(Reason::OutOfRange), "{beyond}");
        }
        assert_eq!(counts(1000).to_device(Value::Float(Some(f64::MAX))), Err(Reason::OutOfRange));
        assert_eq!(measured(1000).to_device(Value::Float(Some(f64::MAX))), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_levels_conversion_leaves_limits_as_they_are() {
        let limits = [(Quantity::Value, Limits::between(0, 1))];
        let inverted = SignalConversion::Boolean(Box::new(Inverted));
        assert_eq!(inverted.shown_limits(&limits), limits);
        assert_eq!(inverted.device_limits(&limits), limits);
    }
}
