//! A line in the log when the cycle missed deadlines, and one when the front end fell behind the
//! cycle. A task beside both writes them, from counts: the cycle thread itself logs nothing.

use ethercat_frontend::Clients;
use ethercat_port::{Description, Reading, TargetId, bus_target};
use std::time::Duration;

/// How often the counts are looked at, and whether a line that was held back may be written. No
/// more than one line is written of each count in this time, however much it grew.
pub(crate) const LOOKED_AT_EVERY: Duration = Duration::from_secs(1);

/// A count since the start, as it was last looked at.
#[derive(Default)]
struct LastCount(u64);

impl LastCount {
    /// How much it grew since the last look, where it did.
    fn grown_since(&mut self, counted: u64) -> Option<u64> {
        let more = counted - std::mem::replace(&mut self.0, counted);
        (more > 0).then_some(more)
    }
}

/// The cycle's own times: those of its targets ([`bus_target::ALL`]) that are measurements.
fn cycle_times(machine: &Description) -> impl Iterator<Item = TargetId> + '_ {
    let own = bus_target::ALL.iter().filter_map(|name| machine.target(name));
    own.filter(|target| machine.targets[usize::from(*target)].is_measurement())
}

/// Writes a line whenever changes were dropped or deadlines missed since the last look. That of
/// the deadlines has the cycle's own times as they then read: the longest of a second hold the
/// periods around the miss. Never completes.
pub(crate) async fn log_falling_behind(clients: Clients) {
    let description = clients.description().clone();
    let Some(overruns) = description.target(bus_target::OVERRUNS) else {
        return std::future::pending().await;
    };
    let read: Vec<TargetId> = std::iter::once(overruns).chain(cycle_times(&description)).collect();
    let (mut last_missed, mut last_dropped) = (LastCount::default(), LastCount::default());
    let mut looks = tokio::time::interval(LOOKED_AT_EVERY);
    loop {
        looks.tick().await;
        let (period, readings) = clients.readings(&read);
        if let Some(dropped) = last_dropped.grown_since(clients.dropped_changes()) {
            tracing::warn!(
                dropped,
                "the front end fell behind the cycle: changes were dropped before it read them, up to period {period}"
            );
        }
        let counted = readings.first().copied().flatten().and_then(|reading| reading.value.integer().ok());
        let Some(counted) = counted.and_then(|counted| u64::try_from(counted).ok()) else {
            continue;
        };
        let Some(missed) = last_missed.grown_since(counted) else {
            continue;
        };
        let time = |(target, reading): (&TargetId, &Option<Reading>)| {
            let of = &description.targets[usize::from(*target)];
            let time = reading.as_ref()?.value.float().ok()?;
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
    use super::*;
    use ethercat_frontend::ClientLimits;
    use ethercat_port::{Capacities, State, TargetInfo, TargetKind, Value};
    use ethercat_testkit::log_lines::ReadLog;
    use std::sync::Arc;
    use std::time::Instant;

    fn machine_of(targets: Vec<TargetInfo>) -> Description {
        Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::ZERO,
            targets,
            devices: Vec::new(),
            functions: Vec::new(),
            ring_mismatches: Vec::new(),
        }
    }

    #[test]
    fn what_a_count_grew_by_is_told_once() {
        let mut last = LastCount::default();
        assert_eq!(last.grown_since(0), None);
        assert_eq!(last.grown_since(3), Some(3));
        assert_eq!(last.grown_since(3), None);
        assert_eq!(last.grown_since(5), Some(2));
    }

    #[test]
    fn the_cycles_times_are_its_own_measurements_and_no_count_and_no_other_target() {
        let times = [bus_target::CYCLE_TIME, bus_target::WAKE_LATE_LONGEST];
        let measured = |name| TargetInfo::new(name, TargetKind::Float);
        let mut targets = times.map(measured).to_vec();
        targets.push(TargetInfo::new(bus_target::OVERRUNS, TargetKind::Integer));
        targets.push(measured("Furnace"));
        let machine = machine_of(targets);
        let told: Vec<&str> =
            cycle_times(&machine).map(|time| machine.targets[usize::from(time)].name.as_str()).collect();
        assert_eq!(told, times);
    }

    #[tokio::test]
    async fn changes_the_front_end_was_too_late_for_are_logged_with_their_number() {
        const ROOM: usize = 2;
        const CHANGES: u64 = 5;
        let machine = machine_of(vec![TargetInfo::new(bus_target::OVERRUNS, TargetKind::Integer)]);
        let first = Reading { value: Value::Integer(0), fresh_at: Some(0) };
        let initial = State { period: 0, at: Instant::now(), readings: [first].into() };
        let capacities = Capacities { commands: 1, events: ROOM, ..Capacities::default() };
        let (port, mut cycle, _mailbox) = ethercat_port::port(Arc::new(machine), initial, capacities);
        let clients = ethercat_frontend::start(port, Vec::new(), ClientLimits::default()).unwrap();
        for _ in 0..CHANGES {
            cycle.changed(0, first.value, 1);
        }
        cycle.state_mut().period = 1;
        cycle.publish();

        let log = ReadLog::start();
        tokio::spawn(log_falling_behind(clients));
        let until = Instant::now() + Duration::from_secs(20);
        while log.lines().is_empty() {
            assert!(Instant::now() < until, "a line in the log");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let dropped = (CHANGES - ROOM as u64).to_string();
        assert_eq!(log.lines()[0].field("dropped"), Some(dropped.as_str()));
    }
}
