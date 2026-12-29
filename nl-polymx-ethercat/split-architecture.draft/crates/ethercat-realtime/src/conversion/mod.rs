//! Conversions: what a machine attaches to a device's signal so that function blocks and clients
//! see the value with its meaning, while the device's driver keeps the value of the wire. A
//! target without a conversion is read and written as its device has it. An axis always has
//! one: where its machine attaches none its positions and speeds are the drive's, and its
//! torque is in percent like every axis's.
//!
//! What the rest of the crate uses of it:
//!
//! - The configuration takes a conversion for a signal through [`Convertible`].
//! - The start asks a [`Conversion`] for the limits on its two sides, and an axis's
//!   ([`AxisScale`]) for the conversion of each of the axis's parts.
//! - The cycle calls [`Conversion::from_device`] on every read of a converted target and
//!   [`Conversion::to_device`] on every write before it reaches the driver, and reads a whole
//!   axis for a function block through [`AxisScale::reading`].
//!
//! A level takes a conversion the machine may write itself ([`DigitalConversion`]). Every
//! numeric value takes a [`Scale`]: a device's whole number, which it makes a value with
//! decimals, a measurement, and each amount of an axis. What of an axis is not a number's is in
//! `axis`.
//!
//! A conversion is a pure function: it runs on the cycle thread, any number of times per period,
//! and must not allocate or block.

mod axis;
mod scale;

pub use axis::AxisMode;
pub(crate) use axis::{AxisScale, TORQUE_UNIT};
pub use scale::Scale;

use crate::cycle::io::{Axis, Input, Measured, Output};
use crate::device::AxisReading;
use ethercat_port::{Limits, Quantity, Reason, TargetId, Value};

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

/// A conversion as the cycle holds it, whatever the kind of its target.
pub(crate) enum Conversion {
    Level(Box<dyn DigitalConversion>),
    /// Of a measurement.
    Scale(Scale),
    /// Of a device's whole number, which function blocks and clients see as a value with
    /// decimals: one that is written where `written`, a measurement where it is only read. The
    /// device and the target's reading keep the whole number.
    Counts { scale: Scale, written: bool },
    /// Of an axis's own target: of the amounts in its commands.
    Axis(AxisScale),
    /// Of the measured position of a rotary axis.
    WithinTurn(AxisScale),
}

impl Conversion {
    /// A reading of the device, as function blocks and clients see it. An axis's own reading
    /// is its state, which no scale changes.
    pub fn from_device(&self, value: Value) -> Value {
        match (self, value) {
            (Conversion::Level(conversion), Value::Digital(level)) => {
                Value::Digital(conversion.from_device(level))
            }
            (Conversion::Counts { scale, written }, Value::Number(counts)) => {
                let shown = scale.measured_from_device(counts.into());
                match written {
                    true => Value::Decimal(shown),
                    false => Value::Measurement(Some(shown)),
                }
            }
            (Conversion::Scale(scale), Value::Measurement(Some(measured))) => {
                Value::Measurement(Some(scale.measured_from_device(measured)))
            }
            (Conversion::WithinTurn(scale), Value::Measurement(Some(measured))) => {
                Value::Measurement(Some(scale.measured_within_turn(measured)))
            }
            (_, other) => other,
        }
    }

    /// What is written to the target, as its device takes it. `now` is what the target's axis
    /// reports, in the device's values.
    pub fn to_device(&self, value: Value, now: Option<AxisReading>) -> Result<Value, Reason> {
        Ok(match (self, value, now) {
            (Conversion::Level(conversion), Value::Digital(level), _) => {
                Value::Digital(conversion.to_device(level))
            }
            (Conversion::Counts { scale, .. }, Value::Decimal(decimal), _) => {
                let device = scale.decimal_to_device(decimal);
                let holds = (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&device);
                match holds {
                    true => Value::Number(device as i32),
                    false => return Err(Reason::OutOfRange),
                }
            }
            (Conversion::Axis(scale), Value::AxisCommand(command), Some(now)) => {
                Value::AxisCommand(scale.command(command, &now)?)
            }
            (_, other, _) => other,
        })
    }

    /// The limits the description shows, from the limits the device's driver declared. A value
    /// outside them is rejected before it is converted.
    pub fn shown_limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        match self {
            Conversion::Scale(scale) | Conversion::Counts { scale, .. } => {
                let shown = device.iter().map(|(of, limits)| (*of, scale.shown_limits(*limits)));
                shown.collect()
            }
            Conversion::Axis(scale) => scale.shown_limits(device),
            Conversion::Level(_) | Conversion::WithinTurn(_) => device.to_vec(),
        }
    }

    /// The limits the device gets, from the limits the machine stated for the target. A
    /// converted value is checked against them and against the driver's own, and the driver
    /// takes its backstop from them.
    pub fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)> {
        match self {
            Conversion::Scale(scale) | Conversion::Counts { scale, .. } => {
                let device = stated.iter().map(|(of, limits)| (*of, scale.device_limits(*limits)));
                device.collect()
            }
            Conversion::Axis(scale) => scale.device_limits(stated),
            Conversion::Level(_) | Conversion::WithinTurn(_) => stated.to_vec(),
        }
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
    impl Handle for super::Measured {}
}

/// A signal's handle that takes a conversion of the type `C`: a level's takes a
/// [`DigitalConversion`], a measurement's and an axis's a [`Scale`]. A device's whole number
/// gets its scale by its name ([`Config::scale`](crate::Config::scale)), since the scale
/// makes it a signal of another kind.
pub trait Convertible<C>: sealed::Handle + Copy {
    #[doc(hidden)]
    fn attach(self, conversion: C) -> Attached;
}

/// What [`Convertible::attach`] hands the configuration.
#[doc(hidden)]
pub struct Attached {
    pub(crate) converted: Converted,
    /// The unit the description shows, where the conversion gives one.
    pub(crate) unit: Option<String>,
}

fn level(target: TargetId, conversion: impl DigitalConversion) -> Attached {
    Attached {
        converted: Converted {
            target,
            conversion: Conversion::Level(Box::new(conversion)),
        },
        unit: None,
    }
}

impl<C: DigitalConversion> Convertible<C> for Input {
    fn attach(self, conversion: C) -> Attached {
        level(self.0, conversion)
    }
}

impl<C: DigitalConversion> Convertible<C> for Output {
    fn attach(self, conversion: C) -> Attached {
        level(self.0, conversion)
    }
}

fn scaled(target: TargetId, scale: Scale, of: fn(Scale) -> Conversion) -> Attached {
    Attached {
        unit: Some(scale.unit().to_owned()),
        converted: Converted {
            target,
            conversion: of(scale),
        },
    }
}

impl Convertible<Scale> for Measured {
    fn attach(self, scale: Scale) -> Attached {
        scaled(self.0, scale, Conversion::Scale)
    }
}

impl Convertible<Scale> for Axis {
    fn attach(self, scale: Scale) -> Attached {
        scaled(self.0, scale, |scale| Conversion::Axis(AxisScale::counting(scale)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_port::{AxisState, BlockStatus};
    use std::num::{NonZeroI32, NonZeroU32};

    fn per_unit(device: i32) -> Scale {
        Scale::new(NonZeroI32::new(device).unwrap(), "mm")
    }

    fn counts(device: i32, written: bool) -> Conversion {
        Conversion::Counts { scale: per_unit(device), written }
    }

    #[test]
    fn a_devices_number_with_a_scale_is_a_value_with_decimals_written_or_measured() {
        assert_eq!(counts(1000, true).from_device(Value::Number(1500)), Value::Decimal(1.5));
        assert_eq!(counts(1000, false).from_device(Value::Number(1500)), Value::Measurement(Some(1.5)));
    }

    #[test]
    fn a_written_value_with_decimals_reaches_the_device_as_its_nearest_whole_number() {
        assert_eq!(counts(1000, true).to_device(Value::Decimal(-0.0304), None), Ok(Value::Number(-30)));
        assert_eq!(counts(1000, true).to_device(Value::Decimal(0.0305), None), Ok(Value::Number(31)));
    }

    #[test]
    fn a_value_with_decimals_the_devices_number_cannot_hold_is_out_of_range() {
        let beyond = Value::Decimal(f64::from(i32::MAX) / 1000.0 + 1.0);
        assert_eq!(counts(1000, true).to_device(beyond, None), Err(Reason::OutOfRange));
    }

    #[test]
    fn a_scaled_measurement_is_a_decimal_and_one_that_is_absent_stays_absent() {
        let scale = Conversion::Scale(per_unit(10));
        assert_eq!(scale.from_device(Value::Measurement(Some(1234.0))), Value::Measurement(Some(123.4)));
        assert_eq!(scale.from_device(Value::Measurement(None)), Value::Measurement(None));
    }

    #[test]
    fn the_measured_position_of_a_rotary_axis_is_a_place_of_the_turn() {
        let rotary = AxisScale::rotary(per_unit(1000), NonZeroU32::new(360).unwrap());
        let position = rotary.of_parts().position;
        assert_eq!(position.from_device(Value::Measurement(Some(390_500.0))), Value::Measurement(Some(30.5)));
    }

    #[test]
    fn the_settings_of_a_reversed_axis_take_the_factor_without_the_direction() {
        let reversed = AxisScale::counting(per_unit(-8));
        let of = reversed.of_parts();
        assert_eq!(of.move_setting.to_device(Value::Decimal(5.0), None), Ok(Value::Number(40)));
        assert_eq!(of.speed.from_device(Value::Measurement(Some(-16.0))), Value::Measurement(Some(2.0)));
        // A torque reads in percent with the drive's decimals, turned round with the axis.
        assert_eq!(of.torque.from_device(Value::Measurement(Some(-123.0))), Value::Measurement(Some(12.3)));
        let unturned = AxisScale::counting(per_unit(8)).of_parts().torque;
        assert_eq!(unturned.from_device(Value::Measurement(Some(-123.0))), Value::Measurement(Some(-12.3)));
    }

    #[test]
    fn a_value_that_is_no_number_passes_a_scale_as_it_is() {
        let scale = counts(1000, true);
        let block = Value::SafetyBlock(BlockStatus { state: 1, diag: 0 });
        assert_eq!(scale.from_device(block), block);
        let axis = Conversion::Axis(AxisScale::counting(per_unit(1000)));
        assert_eq!(axis.from_device(Value::Axis(AxisState::Idle)), Value::Axis(AxisState::Idle));
    }

    #[test]
    fn a_levels_conversion_leaves_limits_as_they_are() {
        let limits = [(Quantity::Value, Limits::between(0, 1))];
        let inverted = Conversion::Level(Box::new(Inverted));
        assert_eq!(inverted.shown_limits(&limits), limits);
        assert_eq!(inverted.device_limits(&limits), limits);
    }
}
