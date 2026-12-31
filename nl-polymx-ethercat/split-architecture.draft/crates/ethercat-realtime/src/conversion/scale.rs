//! The scale: the conversion of a number by a ratio, and of each amount of an axis.

use super::Conversion;
use std::num::{NonZeroI32, NonZeroU32};

/// So many of the device's units per so many units, a gear ratio included, with the unit's name.
/// A negative number of the device's units is a device that counts the other way round: its
/// positive is the unit's negative. An amount without a direction, such as the speed of a move,
/// is not turned.
///
/// What the device holds is a whole number of its units; what function blocks and clients see
/// is a value with decimals. A value that is set is rounded to the nearest of the device's
/// units, so it reads back within half of one of them of what was set. A limit is
/// converted as a value is, so every value within the shown limits is within the device's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scale {
    /// The size of the ratio's first number.
    device: i64,
    units: i64,
    /// The ratio's first number is negative: the device counts the other way round.
    reversed: bool,
    unit: String,
}

impl Scale {
    /// `device_per_unit` of the device's units per unit; negative for a device that counts the
    /// other way round.
    pub fn new(device_per_unit: NonZeroI32, unit: &str) -> Scale {
        Scale::ratio(device_per_unit, NonZeroU32::MIN, unit)
    }

    /// `device` of the device's units per `units` units: an encoder's counts per turn times the
    /// gear's ratio, per 360 degrees. A negative `device` is a device that counts the other way
    /// round.
    pub fn ratio(device: NonZeroI32, units: NonZeroU32, unit: &str) -> Scale {
        Scale {
            device: i64::from(device.get()).abs(),
            units: units.get().into(),
            reversed: device.get() < 0,
            unit: unit.to_owned(),
        }
    }

    /// The same factor without a direction: for an amount that has none, such as the speed or
    /// the acceleration of a move, or a distance.
    pub(crate) fn magnitude(&self) -> Scale {
        Scale { reversed: false, ..self.clone() }
    }

    /// `device_per_unit` of the device's units per `unit`, counted the way round this scale
    /// counts: for an amount with a sign whose factor is its own, such as a torque.
    pub(crate) fn the_same_way_round(&self, device_per_unit: NonZeroU32, unit: &str) -> Scale {
        Scale { device: device_per_unit.get().into(), units: 1, reversed: self.reversed, unit: unit.to_owned() }
    }

    /// An amount as the device counts it; 0 stays the 0 without a sign.
    fn turned(&self, amount: f64) -> f64 {
        match self.reversed {
            true => 0.0 - amount,
            false => amount,
        }
    }
}

impl Conversion<f64> for Scale {
    fn from_device(&self, device: f64) -> f64 {
        self.turned(device * self.units as f64 / self.device as f64)
    }

    fn to_device(&self, value: f64) -> f64 {
        self.turned(value * self.device as f64 / self.units as f64)
    }

    fn unit(&self) -> Option<&str> {
        Some(&self.unit)
    }
}
