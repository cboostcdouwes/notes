//! Durations collected over a run, summarised at its end.

use std::time::Duration;

pub struct Samples(Vec<u32>);

pub struct Summary {
    pub count: usize,
    pub min: Duration,
    pub median: Duration,
    pub p99: Duration,
    pub p999: Duration,
    pub max: Duration,
}

impl Samples {
    /// Room for `capacity` samples before a push allocates.
    pub fn with_capacity(capacity: usize) -> Samples {
        Samples(Vec::with_capacity(capacity))
    }

    pub fn push(&mut self, duration: Duration) {
        self.0
            .push(u32::try_from(duration.as_nanos()).unwrap_or(u32::MAX));
    }

    pub fn summary(&mut self) -> Option<Summary> {
        self.0.sort_unstable();
        let at = |fraction: f64| {
            let rank = ((self.0.len() - 1) as f64 * fraction).round() as usize;
            Duration::from_nanos(u64::from(self.0[rank]))
        };
        (!self.0.is_empty()).then(|| Summary {
            count: self.0.len(),
            min: at(0.0),
            median: at(0.5),
            p99: at(0.99),
            p999: at(0.999),
            max: at(1.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percentile_is_the_sample_at_that_rank_of_the_sorted_run() {
        let mut samples = Samples::with_capacity(0);
        for micros in (1..=1001).rev() {
            samples.push(Duration::from_micros(micros));
        }
        let summary = samples.summary().unwrap();
        assert_eq!(summary.min, Duration::from_micros(1));
        assert_eq!(summary.median, Duration::from_micros(501));
        assert_eq!(summary.p99, Duration::from_micros(991));
        assert_eq!(summary.max, Duration::from_micros(1001));
    }

    #[test]
    fn a_run_without_samples_has_no_summary() {
        assert!(Samples::with_capacity(0).summary().is_none());
    }
}
