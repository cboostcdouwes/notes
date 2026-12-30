//! The points of a measured curve: the conversion of a number that no single ratio gives.

use super::Conversion;

/// Pairs of the device's number and the value it stands for, straight between two points: a
/// calibration. Below the first point and above the last, the nearest two go on.
#[derive(Debug, Clone, PartialEq)]
pub struct Points {
    /// At least two. The device's numbers rise, and the values only rise or only fall.
    points: Vec<Point>,
    unit: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    device: f64,
    value: f64,
}

impl Points {
    /// From pairs of the device's number and the value, in the order of the device's numbers.
    /// Values that rise in one place and fall in another are no conversion: one value would
    /// stand for two of the device's numbers.
    pub fn new(points: &[[f64; 2]], unit: &str) -> Result<Points, String> {
        if points.len() < 2 {
            return Err("it needs two points or more".to_owned());
        }
        if points.iter().flatten().any(|number| !number.is_finite()) {
            return Err("a number of a point is not finite".to_owned());
        }
        let rises = |of: usize| points.windows(2).all(|pair| pair[0][of] < pair[1][of]);
        let falls = |of: usize| points.windows(2).all(|pair| pair[0][of] > pair[1][of]);
        if !rises(0) {
            return Err("the device's number has to rise from each point to the next".to_owned());
        }
        if !rises(1) && !falls(1) {
            return Err("the value has to rise from each point to the next, or fall at each".to_owned());
        }
        let points = points.iter().map(|&[device, value]| Point { device, value });
        Ok(Points { points: points.collect(), unit: unit.to_owned() })
    }

    /// The two points around the first place that is `behind` no more points, or the two
    /// nearest to it.
    fn around(&self, behind: impl Fn(&Point) -> bool) -> (Point, Point) {
        let inner = &self.points[1..self.points.len() - 1];
        let first = inner.iter().take_while(|point| behind(point)).count();
        (self.points[first], self.points[first + 1])
    }

    fn falls(&self) -> bool {
        self.points[0].value > self.points[1].value
    }
}

/// Where the straight line through two places on it is at `x`.
fn line((x0, y0): (f64, f64), (x1, y1): (f64, f64), x: f64) -> f64 {
    y0 + (x - x0) * (y1 - y0) / (x1 - x0)
}

impl Conversion<f64> for Points {
    fn from_device(&self, device: f64) -> f64 {
        let (a, b) = self.around(|point| device > point.device);
        line((a.device, a.value), (b.device, b.value), device)
    }

    fn to_device(&self, value: f64) -> f64 {
        let falls = self.falls();
        let (a, b) = self.around(|point| if falls { value < point.value } else { value > point.value });
        line((a.value, a.device), (b.value, b.device), value)
    }

    fn unit(&self) -> Option<&str> {
        Some(&self.unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversion::{device_limits, shown_limits, whole_for_device};
    use ethercat_port::Limits;
    use proptest::prelude::*;

    /// Falls slowly first and fast after that.
    fn falling() -> Points {
        Points::new(&[[0.0, 100.0], [1000.0, 90.0], [2000.0, 40.0]], "%").unwrap()
    }

    #[test]
    fn a_number_between_two_points_is_on_the_straight_line_between_them() {
        assert_eq!(falling().from_device(500.0), 95.0);
        assert_eq!(falling().from_device(1500.0), 65.0);
        assert_eq!(whole_for_device(&falling(), 65.0), 1500.0);
    }

    #[test]
    fn beyond_the_points_the_two_nearest_go_on() {
        assert_eq!(falling().from_device(-100.0), 101.0);
        assert_eq!(whole_for_device(&falling(), 35.0), 2100.0);
    }

    #[test]
    fn where_the_values_fall_the_lowest_limit_is_the_highest_of_the_other_side() {
        assert_eq!(shown_limits(&falling(), Limits::between(0, 2000)), Limits::between(40, 100));
        assert_eq!(device_limits(&falling(), Limits::between(40, 90)), Limits::between(1000, 2000));
        let from_90 = Limits { min: Some(90.0), max: None };
        assert_eq!(device_limits(&falling(), from_90), Limits { min: None, max: Some(1000.0) });
    }

    #[test]
    fn points_that_give_no_one_value_for_every_number_and_back_are_refused() {
        let refused: [&[[f64; 2]]; 6] = [
            &[],
            &[[0.0, 1.0]],
            &[[0.0, 1.0], [0.0, 2.0]],
            &[[0.0, 1.0], [1.0, 1.0]],
            &[[0.0, 1.0], [1.0, 2.0], [2.0, 1.0]],
            &[[0.0, 1.0], [f64::NAN, 2.0]],
        ];
        for points in refused {
            assert!(Points::new(points, "%").is_err(), "{points:?}");
        }
    }

    /// Two to five points over the numbers of a 16-bit output, rising or falling.
    fn curves() -> impl Strategy<Value = Points> {
        let steps = prop::collection::vec((1u16..8000, 0.01f64..50.0), 1..5);
        (-100.0f64..100.0, any::<bool>(), steps).prop_map(|(first, falls, steps)| {
            let mut points = vec![[0.0, first]];
            for (device, value) in steps {
                let [last_device, last_value] = points[points.len() - 1];
                let value = if falls { last_value - value } else { last_value + value };
                points.push([last_device + f64::from(device), value]);
            }
            Points::new(&points, "%").unwrap()
        })
    }

    proptest! {
        #[test]
        fn every_number_of_the_device_reads_as_a_value_that_sets_the_same_number(
            curve in curves(),
            device in 0i32..=32767,
        ) {
            let device = f64::from(device);
            prop_assert_eq!(whole_for_device(&curve, curve.from_device(device)), device);
        }

        #[test]
        fn every_value_within_the_shown_limits_reaches_the_device_within_the_devices_limits(
            curve in curves(),
            (low, more) in (0i32..=16000, 0i32..=16000),
            part in 0.0f64..=1.0,
        ) {
            let device = Limits::between(low, low + more);
            let shown = shown_limits(&curve, device);
            let (min, max) = (shown.min.unwrap(), shown.max.unwrap());
            // To the highest itself, where the last step of the sum may round past it.
            let sent = whole_for_device(&curve, (min + (max - min) * part).min(max));
            prop_assert!(device.contains(sent), "{sent}");
        }
    }
}
