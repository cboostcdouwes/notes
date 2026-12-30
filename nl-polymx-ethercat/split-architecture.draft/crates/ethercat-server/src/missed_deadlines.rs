//! A line in the log when the cycle missed deadlines. It is written beside the cycle, by a task
//! that reads what clients read: the cycle thread itself logs nothing.

use ethercat_frontend::Clients;
use ethercat_port::{Reading, TargetId, Value, bus_target};
use std::time::Duration;

/// How often the cycle's count of missed deadlines and its last loss of control are looked at.
/// No more than one line is written of the deadlines in this time, however many were missed.
pub(crate) const LOOKED_AT_EVERY: Duration = Duration::from_secs(1);

/// The cycle's count of missed deadlines as it was last looked at.
#[derive(Default)]
struct LastCount(i64);

impl LastCount {
    /// How many deadlines were missed since the last look, where any were.
    fn missed_since(&mut self, counted: i64) -> Option<i64> {
        let missed = counted - std::mem::replace(&mut self.0, counted);
        (missed > 0).then_some(missed)
    }
}

/// Writes a line whenever the cycle missed deadlines since the last look, with the cycle's own
/// times as they then read: the longest of a second hold the periods around the miss. Never
/// completes.
pub(crate) async fn log_missed_deadlines(clients: Clients) {
    let description = clients.description().clone();
    let Some(overruns) = description.target(bus_target::OVERRUNS) else {
        return std::future::pending().await;
    };
    let read: Vec<TargetId> = std::iter::once(overruns).chain(description.cycle_times()).collect();
    let mut last = LastCount::default();
    let mut looks = tokio::time::interval(LOOKED_AT_EVERY);
    loop {
        looks.tick().await;
        let (period, readings) = clients.readings(&read);
        let Some(Some(Reading { value: Value::Number(counted), .. })) = readings.first() else {
            continue;
        };
        let Some(missed) = last.missed_since((*counted).into()) else {
            continue;
        };
        let time = |(target, reading): (&TargetId, &Option<Reading>)| {
            let of = &description.targets[usize::from(*target)];
            let Some(Reading { value: Value::Decimal(Some(time)), .. }) = reading else {
                return None;
            };
            Some(format!("{} {time} {}", of.name, of.unit.as_deref().unwrap_or_default()))
        };
        let times: Vec<String> = read.iter().zip(&readings).filter_map(time).collect();
        tracing::warn!(
            "the cycle missed {missed} deadlines in the {LOOKED_AT_EVERY:?} before period {period} \
             ({counted} since the start); {}",
            times.join(", ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::LastCount;

    #[test]
    fn missed_deadlines_are_told_once_as_the_count_since_the_last_look() {
        let mut last = LastCount::default();
        assert_eq!(last.missed_since(0), None);
        assert_eq!(last.missed_since(3), Some(3));
        assert_eq!(last.missed_since(3), None);
        assert_eq!(last.missed_since(5), Some(2));
    }
}
