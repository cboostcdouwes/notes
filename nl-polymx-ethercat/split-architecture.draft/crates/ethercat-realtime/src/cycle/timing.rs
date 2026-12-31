//! The cycle's own times, each told as what the last period took and as the longest of the last
//! second.

use super::io::Core;
use ethercat_port::Value;
use std::collections::VecDeque;
use std::time::Duration;

/// One of them.
pub(super) struct Timing {
    /// The target that tells what the last period took.
    last: usize,
    /// The target that tells the longest of the last second.
    longest: usize,
    /// How many periods a second has.
    periods: u64,
    /// The periods of the last second that can still be the longest, with their times: each
    /// time is longer than every one after it, so the first is the longest.
    candidates: VecDeque<(u64, Duration)>,
}

impl Timing {
    /// Room for every period of a second, so that noting a time never allocates.
    pub fn new(last: usize, longest: usize, period: Duration) -> Timing {
        let periods = Duration::from_secs(1).as_nanos().div_ceil(period.as_nanos().max(1));
        let periods = usize::try_from(periods).unwrap_or(usize::MAX).max(1);
        Timing { last, longest, periods: periods as u64, candidates: VecDeque::with_capacity(periods) }
    }

    /// Has the two targets tell a period that took this long.
    pub fn note(&mut self, core: &mut Core, took: Duration) {
        // A time that is not longer than this one, and older, can no longer be the longest.
        while self.candidates.back().is_some_and(|(_, time)| *time <= took) {
            self.candidates.pop_back();
        }
        if self.candidates.front().is_some_and(|(at, _)| at + self.periods <= core.period) {
            self.candidates.pop_front();
        }
        self.candidates.push_back((core.period, took));
        let longest = self.candidates.front().map_or(took, |(_, time)| *time);
        for (target, time) in [(self.last, took), (self.longest, longest)] {
            core.targets[target].reading.value = Value::Float(Some(time.as_micros() as f64));
        }
    }
}
