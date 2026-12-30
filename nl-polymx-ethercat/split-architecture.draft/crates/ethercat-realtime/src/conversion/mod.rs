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
//! Every conversion is a [`Conversion`] of the type of value it converts: a level (`bool`) or a
//! number (`f64`). [`Inverted`], [`Scale`] and [`Points`] are here; a machine may write its own.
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
use ethercat_port::{Limits, Quantity, TargetId, Value};

// Provisional names: everything in this file.

/// What a machine attaches to a device's signal that holds a `T`: a level (`bool`) or a number
/// (`f64`).
///
/// A number's either rises or falls with the device's number everywhere, at the infinities too,
/// because the limits of either side are converted as a value is. What it makes of a value to
/// set may have decimals: the cycle rounds it to the device's nearest whole number.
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

/// A digital signal that is true when the wire is low.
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

/// A conversion as the cycle holds it for a signal, by the kind of the signal's value.
pub(crate) enum SignalConversion {
    Level(Box<dyn Conversion<bool>>),
    Number(Box<dyn Conversion<f64>>),
}

impl SignalConversion {
    /// The unit it gives the signal.
    pub fn unit(&self) -> Option<&str> {
        match self {
            SignalConversion::Level(conversion) => conversion.unit(),
            SignalConversion::Number(conversion) => conversion.unit(),
        }
    }

    /// A reading of the device, as function blocks and clients see it.
    pub fn from_device(&self, value: Value) -> Value {
        match (self, value) {
            (SignalConversion::Level(conversion), Value::Digital(level)) => {
                Value::Digital(conversion.from_device(level))
            }
            (SignalConversion::Number(conversion), Value::Number(Some(number))) => {
                Value::Number(Some(conversion.from_device(number)))
            }
            (_, other) => other,
        }
    }

    /// What is written to the target, as its device takes it: a number as the nearest whole one,
    /// which the device's driver holds to what its own number takes.
    pub fn to_device(&self, value: Value) -> Value {
        match (self, value) {
            (SignalConversion::Level(conversion), Value::Digital(level)) => {
                Value::Digital(conversion.to_device(level))
            }
            (SignalConversion::Number(conversion), Value::Number(Some(number))) => {
                Value::Number(Some(whole_for_device(&**conversion, number)))
            }
            (_, other) => other,
        }
    }

    /// The limits the description shows, from the limits the device's driver declared. A value
    /// outside them is rejected before it is converted.
    pub fn shown_limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        self.converted_limits(device, shown_limits)
    }

    /// The limits the device gets, from the limits the machine stated for the target. A
    /// converted value is checked against them and against the driver's own, and the driver
    /// takes its backstop from them.
    pub fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        self.converted_limits(stated, device_limits)
    }

    fn converted_limits(
        &self,
        limits: &[(Quantity, Limits)],
        converted: fn(&dyn Conversion<f64>, Limits) -> Limits,
    ) -> Vec<(Quantity, Limits)> {
        match self {
            SignalConversion::Number(conversion) => {
                limits.iter().map(|(of, limits)| (*of, converted(&**conversion, *limits))).collect()
            }
            SignalConversion::Level(_) => limits.to_vec(),
        }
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

pub(crate) enum AttachedConversion {
    OfASignal(SignalConversion),
    OfAnAxis(Scale),
}

fn level(target: TargetId, conversion: impl Conversion<bool>) -> Attached {
    let conversion = AttachedConversion::OfASignal(SignalConversion::Level(Box::new(conversion)));
    Attached { target, conversion }
}

fn number(target: TargetId, conversion: impl Conversion<f64>) -> Attached {
    let conversion = AttachedConversion::OfASignal(SignalConversion::Number(Box::new(conversion)));
    Attached { target, conversion }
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
    use ethercat_port::BlockStatus;
    use std::num::NonZeroI32;

    fn per_unit(device: i32) -> Scale {
        Scale::new(NonZeroI32::new(device).unwrap(), "mm")
    }

    fn counts(device: i32) -> SignalConversion {
        SignalConversion::Number(Box::new(per_unit(device)))
    }

    #[test]
    fn a_devices_number_reads_in_the_scales_unit_and_one_that_is_absent_stays_absent() {
        assert_eq!(counts(1000).from_device(Value::whole(1500)), Value::Number(Some(1.5)));
        assert_eq!(counts(1000).from_device(Value::Number(None)), Value::Number(None));
    }

    #[test]
    fn a_number_written_through_a_scale_reaches_the_device_as_the_nearest_whole_number() {
        assert_eq!(counts(1000).to_device(Value::Number(Some(-0.0304))), Value::whole(-30));
        assert_eq!(counts(1000).to_device(Value::Number(Some(0.0305))), Value::whole(31));
    }

    #[test]
    fn a_value_that_is_no_number_passes_a_scale_as_it_is() {
        let scale = counts(1000);
        let block = Value::SafetyBlock(BlockStatus { state: 1, diag: 0 });
        assert_eq!(scale.from_device(block), block);
    }

    #[test]
    fn a_levels_conversion_leaves_limits_as_they_are() {
        let limits = [(Quantity::Value, Limits::between(0, 1))];
        let inverted = SignalConversion::Level(Box::new(Inverted));
        assert_eq!(inverted.shown_limits(&limits), limits);
        assert_eq!(inverted.device_limits(&limits), limits);
    }
}
