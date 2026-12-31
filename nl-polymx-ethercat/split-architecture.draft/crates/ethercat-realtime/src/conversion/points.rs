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
    use super::Points;
    use rstest::rstest;

    #[rstest]
    #[case::none(&[])]
    #[case::one(&[[0.0, 1.0]])]
    #[case::two_values_of_one_number(&[[0.0, 1.0], [0.0, 2.0]])]
    #[case::one_value_of_two_numbers(&[[0.0, 1.0], [1.0, 1.0]])]
    #[case::values_that_turn_back(&[[0.0, 1.0], [1.0, 2.0], [2.0, 1.0]])]
    #[case::no_number(&[[0.0, 1.0], [f64::NAN, 2.0]])]
    fn points_that_give_no_one_value_for_every_number_and_back_are_refused(#[case] points: &[[f64; 2]]) {
        assert!(Points::new(points, "%").is_err());
    }
}
