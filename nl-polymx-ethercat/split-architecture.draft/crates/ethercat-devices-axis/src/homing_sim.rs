//! A homing run as the simulated drives make it, from CiA 402 and not from the drivers: at the
//! speed to the switch first, then at the speed to the reference, and what it cannot do without.
//!
//! Assumed: a method whose switch no input has ends in the homing error, and so does one that
//! searches a home switch without the limit switch it would turn around at. A real axis may run
//! into the end of its travel.

/// What an input of a drive can be told to be, among other things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Switch {
    NegativeLimit,
    PositiveLimit,
    Home,
}

/// The switches CiA 402's method `number` uses, 1 to 14 with the index pulse and 17 to 30 without.
pub(crate) fn switches_of(number: i8) -> &'static [Switch] {
    use Switch::{Home, NegativeLimit, PositiveLimit};
    match number {
        1 | 17 => &[NegativeLimit],
        2 | 18 => &[PositiveLimit],
        3..=6 | 19..=22 => &[Home],
        7..=10 | 23..=26 => &[Home, PositiveLimit],
        11..=14 | 27..=30 => &[Home, NegativeLimit],
        _ => &[],
    }
}

/// In the drive's position units, per second and per second squared.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HomingRun {
    pub switch_speed: f64,
    pub zero_speed: f64,
    /// `None` for a drive that goes to a speed at once.
    pub acceleration: Option<f64>,
    /// The method takes the reference where the axis stands.
    pub stands: bool,
    /// Everything the method uses is there.
    pub possible: bool,
}

impl HomingRun {
    /// The speed after `seconds` more, with `left` of the run's `periods` to go. The last quarter
    /// is the search for the reference.
    pub fn speed(&self, speed: f64, left: u32, periods: u32, seconds: f64) -> f64 {
        let wanted = match left > periods / 4 {
            _ if self.stands => 0.0,
            true => self.switch_speed,
            false => self.zero_speed,
        };
        towards(speed, wanted, self.acceleration.map_or(f64::INFINITY, |acceleration| acceleration * seconds))
    }
}

/// `speed`, brought towards `wanted` by at most `step`.
pub(crate) fn towards(speed: f64, wanted: f64, step: f64) -> f64 {
    speed + (wanted - speed).clamp(-step, step)
}
