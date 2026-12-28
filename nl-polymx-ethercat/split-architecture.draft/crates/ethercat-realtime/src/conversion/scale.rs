//! The scale: the one conversion of a numeric value, whatever target holds it. A number, a
//! measurement and each numeric part of an axis go through the functions of this file.

use ethercat_port::Limits;
use std::num::{NonZeroI32, NonZeroU32};

/// So many of the device's units per so many units, a gear ratio included, with the unit's name.
/// A negative number of the device's units is a device that counts the other way round: its
/// positive is the unit's negative. An amount without a direction, such as the speed of a move,
/// is not turned.
///
/// A whole number is rounded to the nearest, both ways, so that with at least one of the
/// device's units per unit a value reads back as it was set. A measurement is a decimal and is
/// not rounded. A limit is rounded to the inside, so that every value within the converted
/// limits is within the device's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scale {
    /// The size of the ratio's first number.
    device: i64,
    units: i64,
    /// The ratio's first number is negative: the device counts the other way round.
    reversed: bool,
    unit: String,
}

/// `value * by / over`, rounded to the nearest and away from zero at a half.
fn scaled(value: i64, by: i64, over: i64) -> i64 {
    let product = i128::from(value) * i128::from(by);
    let nearest = (product.abs() * 2 + i128::from(over)) / (i128::from(over) * 2);
    let nearest = nearest * product.signum();
    nearest.clamp(i64::MIN.into(), i64::MAX.into()) as i64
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

    /// The name of the unit.
    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// The same factor without a direction: for an amount that has none, such as the speed or
    /// the acceleration of a move, or a distance.
    pub(crate) fn magnitude(&self) -> Scale {
        Scale {
            reversed: false,
            ..self.clone()
        }
    }

    /// `device_per_unit` of the device's units per `unit`, counted the way round this scale
    /// counts: for an amount with a sign whose factor is its own, such as a torque.
    pub(crate) fn the_same_way_round(&self, device_per_unit: NonZeroU32, unit: &str) -> Scale {
        Scale {
            device: device_per_unit.get().into(),
            units: 1,
            reversed: self.reversed,
            unit: unit.to_owned(),
        }
    }

    fn turned(&self, amount: i64) -> i64 {
        match self.reversed {
            true => amount.saturating_neg(),
            false => amount,
        }
    }

    /// One turn of `turn` units in the device's units, where that is a whole number of them.
    pub(crate) fn whole_in_device(&self, turn: i64) -> Option<i64> {
        (turn * self.device % self.units == 0).then(|| turn * self.device / self.units)
    }

    /// A whole number of units, in the device's.
    pub(crate) fn to_device(&self, amount: i64) -> i64 {
        self.turned(scaled(amount, self.device, self.units))
    }

    /// A whole number of the device's units, in units.
    pub(crate) fn from_device(&self, device: i64) -> i64 {
        self.turned(scaled(device, self.units, self.device))
    }

    /// A measured amount of the device's units, in units.
    pub(crate) fn measured_from_device(&self, device: f64) -> f64 {
        let shown = device * self.units as f64 / self.device as f64;
        match self.reversed {
            true => -shown,
            false => shown,
        }
    }

    /// The limits in units, from limits in the device's units: rounded to the inside.
    pub(crate) fn shown_limits(&self, device: Limits) -> Limits {
        let inside = |bound: i64, up: bool| {
            let product = i128::from(bound) * i128::from(self.units);
            let over = i128::from(self.device);
            let inside = match up {
                true => -(-product).div_euclid(over),
                false => product.div_euclid(over),
            };
            inside.clamp(i64::MIN.into(), i64::MAX.into()) as i64
        };
        self.turned_limits(Limits {
            min: device.min.map(|min| inside(min, true)),
            max: device.max.map(|max| inside(max, false)),
        })
    }

    /// The limits in the device's units, from limits stated in units: rounded as a value is,
    /// so that a value at a stated limit is within it.
    pub(crate) fn device_limits(&self, stated: Limits) -> Limits {
        self.turned_limits(Limits {
            min: stated.min.map(|min| scaled(min, self.device, self.units)),
            max: stated.max.map(|max| scaled(max, self.device, self.units)),
        })
    }

    /// For a device that counts the other way, the lowest is the highest turned round.
    fn turned_limits(&self, limits: Limits) -> Limits {
        match self.reversed {
            true => Limits {
                min: limits.max.map(i64::saturating_neg),
                max: limits.min.map(i64::saturating_neg),
            },
            false => limits,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn per_unit(device: i32) -> Scale {
        Scale::new(NonZeroI32::new(device).unwrap(), "mm")
    }

    /// 7 of the device's units per 3 units: no whole number either way.
    fn geared() -> Scale {
        Scale::ratio(NonZeroI32::new(7).unwrap(), NonZeroU32::new(3).unwrap(), "deg")
    }

    /// So many of the device's units per so many units, at least one per unit, either way
    /// round.
    fn ratios() -> impl Strategy<Value = Scale> {
        (1u32..=1000, 1i32..=1000, any::<bool>()).prop_map(|(units, more, reversed)| {
            let size = units as i32 * more / 7 + units as i32;
            let device = NonZeroI32::new(if reversed { -size } else { size }).unwrap();
            Scale::ratio(device, NonZeroU32::new(units).unwrap(), "deg")
        })
    }

    #[test]
    fn a_whole_number_is_rounded_to_the_nearest_both_ways() {
        assert_eq!(geared().to_device(-30), -70);
        assert_eq!(per_unit(1000).from_device(-1499), -1);
        assert_eq!(per_unit(1000).from_device(1500), 2);
    }

    #[test]
    fn a_measurement_is_not_rounded() {
        assert_eq!(per_unit(10).measured_from_device(1234.0), 123.4);
    }

    #[test]
    fn a_reversed_scale_turns_a_value_round_and_its_magnitude_does_not() {
        let reversed = per_unit(-8);
        assert_eq!(reversed.to_device(5), -40);
        assert_eq!(reversed.from_device(-40), 5);
        assert_eq!(reversed.measured_from_device(-4.0), 0.5);
        assert_eq!(reversed.magnitude().to_device(5), 40);
    }

    #[test]
    fn a_scale_made_the_same_way_round_has_its_own_factor_and_the_others_direction() {
        let ten = NonZeroU32::new(10).unwrap();
        assert_eq!(per_unit(8).the_same_way_round(ten, "%").to_device(30), 300);
        let reversed = per_unit(-8).the_same_way_round(ten, "%");
        assert_eq!(reversed.to_device(30), -300);
        assert_eq!(reversed.unit(), "%");
    }

    #[test]
    fn limits_stated_in_units_reach_the_device_multiplied_and_an_open_side_stays_open() {
        let stated = Limits { min: Some(-2), max: None };
        assert_eq!(per_unit(1000).device_limits(stated), Limits { min: Some(-2000), max: None });
    }

    #[test]
    fn the_devices_limits_are_shown_rounded_to_the_inside() {
        assert_eq!(per_unit(1000).shown_limits(Limits::between(-1500, 2500)), Limits::between(-1, 2));
    }

    #[test]
    fn a_reversed_scale_swaps_the_limits_and_turns_them_round() {
        let reversed = per_unit(-8);
        assert_eq!(reversed.shown_limits(Limits::between(-624_000, 0)), Limits::between(0, 78_000));
        assert_eq!(reversed.device_limits(Limits::between(0, 78_000)), Limits::between(-624_000, 0));
        let open = Limits { min: Some(-80), max: None };
        assert_eq!(reversed.shown_limits(open), Limits { min: None, max: Some(10) });
    }

    #[test]
    fn a_turn_is_whole_in_the_devices_units_only_where_the_ratio_gives_a_whole_number() {
        assert_eq!(per_unit(1000).whole_in_device(360), Some(360_000));
        assert_eq!(geared().whole_in_device(360), Some(840));
        assert_eq!(geared().whole_in_device(361), None);
    }

    proptest! {
        #[test]
        fn a_whole_number_set_through_a_scale_reads_back_as_set(
            scale in ratios(),
            set in -100_000i64..=100_000,
        ) {
            prop_assert_eq!(scale.from_device(scale.to_device(set)), set);
        }

        #[test]
        fn every_value_within_the_shown_limits_reaches_the_device_within_the_devices_limits(
            scale in ratios(),
            (low, high) in (-1_000_000i64..=1_000_000, 0i64..=1_000_000),
            part in 0.0f64..=1.0,
        ) {
            let device = Limits::between(low, low + high);
            let shown = scale.shown_limits(device);
            let (min, max) = (shown.min.unwrap(), shown.max.unwrap());
            prop_assume!(min <= max);
            let value = min + ((max - min) as f64 * part) as i64;
            let sent = scale.to_device(value);
            prop_assert!(device.contains(sent), "{value} reaches the device as {sent}");
        }
    }
}
