//! A line in the log when control of the machine is lost, and one when it is back. They are
//! written beside the cycle, by a task that follows `bus.control_loss` as any client does: the
//! cycle thread itself logs nothing.

use crate::falling_behind::LOOKED_AT_EVERY;
use ethercat_frontend::{Clients, LogAllowance, fault_code};
use ethercat_port::{TargetId, Value, bus_target};
use std::time::{Duration, Instant};

/// Whether the server controls the machine, as its target was read last.
#[derive(Clone, Copy)]
enum Control {
    /// Not since the start, which is no loss.
    NotYet,
    /// `lost_for`: how long it was lost just before, where it was.
    Held { lost_for: Option<Duration> },
    /// For the cause of this code.
    Lost { code: u32, since: Instant },
}

struct ControlLosses {
    clients: Clients,
    target: TargetId,
    control: Control,
    lines: LogAllowance,
}

impl ControlLosses {
    /// `None` where the machine has no such target.
    fn of(clients: Clients) -> Option<ControlLosses> {
        let target = clients.description().target(bus_target::CONTROL_LOSS)?;
        Some(ControlLosses { clients, target, control: Control::NotYet, lines: LogAllowance::default() })
    }

    /// Takes what the target reads, and writes its line where that is news.
    fn read(&mut self, value: Value, now: Instant) {
        self.control = match (self.control, fault_code(value)) {
            (Control::NotYet, None) => Control::Held { lost_for: None },
            (Control::Lost { since, .. }, None) => Control::Held { lost_for: Some(now - since) },
            (Control::Held { .. }, Some(code)) => Control::Lost { code, since: now },
            // Another cause than before, in the same loss.
            (Control::Lost { code: before, since }, Some(code)) if code != before => Control::Lost { code, since },
            _ => return,
        };
        self.write(now);
    }

    /// Writes how it is now where the last lines were held back, once it may.
    fn write_held_back(&mut self, now: Instant) {
        if self.lines.owes_a_line(now) {
            self.write(now);
        }
    }

    /// Writes the line of how it is now, or holds it back.
    fn write(&mut self, now: Instant) {
        let Some(held_back) = self.lines.line(now) else { return };
        let held_back = (held_back > 0).then_some(held_back);
        match self.control {
            Control::NotYet => {}
            Control::Held { lost_for: None } => tracing::info!("the server controls the machine"),
            Control::Held { lost_for: Some(lost_for) } => {
                tracing::warn!(
                    ?lost_for,
                    held_back,
                    "control of the machine is back; its outputs and axes wait for new commands"
                )
            }
            Control::Lost { code, .. } => {
                let cause = self.clients.description().targets[usize::from(self.target)].meaning_of(code);
                let not_answering = not_answering(&self.clients).join(", ");
                let not_answering = (!not_answering.is_empty()).then_some(not_answering);
                tracing::warn!(
                    cause,
                    not_answering,
                    held_back,
                    "control of the machine is lost; its outputs go to the values they start with, \
                     and its axes are stopped and switched off"
                );
            }
        }
    }
}

/// The declared devices that do not answer now, as `<model>@<position>`.
fn not_answering(clients: &Clients) -> Vec<&str> {
    let targets = (0..).zip(&clients.description().targets);
    let (conditions, devices): (Vec<TargetId>, Vec<&str>) =
        targets.filter_map(|(id, target)| Some((id, target.not_answering_device()?))).unzip();
    let (_, readings) = clients.readings(&conditions);
    let raised = devices
        .into_iter()
        .zip(readings)
        .filter(|(_, reading)| reading.is_some_and(|reading| reading.value == Value::Boolean(true)));
    raised.map(|(device, _)| device).collect()
}

/// Writes a line for every loss of control, down to one that lasts a single period, for every
/// other cause it gets and for its end, until the realtime part ends. Where control comes and
/// goes without end the lines are held back, as [`LogAllowance`] says.
pub(crate) async fn log_control_losses(clients: Clients) {
    let Some(mut losses) = ControlLosses::of(clients.clone()) else { return };
    loop {
        let mut readings = clients.follow(&[losses.target], Duration::ZERO);
        let mut looks = tokio::time::interval(LOOKED_AT_EVERY);
        loop {
            tokio::select! {
                told = readings.next() => match told {
                    Some(told) => losses.read(told.reading.value, Instant::now()),
                    None => break,
                },
                _ = looks.tick() => losses.write_held_back(Instant::now()),
            }
        }
        // The first reading of the next round tells how it is now.
        if !readings.fell_behind() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_frontend::ClientLimits;
    use ethercat_port::{Capacities, CycleEnd, Description, Reading, State, TargetInfo, TargetKind, device_condition};
    use ethercat_testkit::log_lines::ReadLog;
    use rstest::rstest;
    use std::sync::Arc;
    use tracing::Level;

    const HELD: Value = Value::Integer(0);
    const MISSING: (u32, &str) = (4, "a device is missing");
    const ASKED: (u32, &str) = (8, "Heartbeat: it asks for the start state");

    fn lost_for((code, _): (u32, &str)) -> Value {
        Value::Integer(code.into())
    }

    /// The front end over a machine of which one device answers and two do not, and the end its
    /// cycle would have.
    fn machine() -> (Clients, CycleEnd) {
        let device = |name: &str, position| TargetInfo {
            device: Some(position),
            ..TargetInfo::new(format!("{name}.{}", device_condition::NOT_ANSWERING), TargetKind::Boolean)
        };
        let codes = [MISSING, ASKED].map(|(code, cause)| (code, cause.to_owned())).into();
        let control = TargetInfo { codes, ..TargetInfo::new(bus_target::CONTROL_LOSS, TargetKind::Integer) };
        let description = Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::from_millis(1),
            targets: vec![device("EL2008@3", 3), device("EL1008@4", 4), device("EL2008@5", 5), control],
            devices: Vec::new(),
            functions: Vec::new(),
            ring_mismatches: Vec::new(),
        };
        let first = [Value::Boolean(false), Value::Boolean(true), Value::Boolean(true), lost_for(MISSING)];
        let readings = first.map(|value| Reading { value, fresh_at: Some(0) });
        let initial = State { period: 0, at: Instant::now(), readings: readings.into() };
        let (port, cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
        (ethercat_frontend::start(port, Vec::new(), ClientLimits::default()).unwrap(), cycle)
    }

    const IN_CONTROL: (Level, Option<&str>) = (Level::INFO, None);
    const BACK: (Level, Option<&str>) = (Level::WARN, None);

    const fn lost(cause: (u32, &'static str)) -> (Level, Option<&'static str>) {
        (Level::WARN, Some(cause.1))
    }

    /// What the target reads one after the other, and each line of the log with the cause it names.
    #[rstest]
    #[case::a_start(&[lost_for(MISSING), lost_for(ASKED), HELD, HELD], &[IN_CONTROL])]
    #[case::a_loss(&[HELD, lost_for(MISSING), lost_for(MISSING)], &[IN_CONTROL, lost(MISSING)])]
    #[case::another_cause(
        &[HELD, lost_for(MISSING), lost_for(ASKED)], &[IN_CONTROL, lost(MISSING), lost(ASKED)])]
    #[case::the_return(&[HELD, lost_for(MISSING), HELD, HELD], &[IN_CONTROL, lost(MISSING), BACK])]
    fn every_loss_each_other_cause_of_it_and_its_end_are_told_and_a_start_is_no_loss(
        #[case] read: &[Value],
        #[case] told: &[(Level, Option<&str>)],
    ) {
        let log = ReadLog::start();
        let mut losses = ControlLosses::of(machine().0).unwrap();
        let now = Instant::now();
        for value in read {
            losses.read(*value, now);
        }
        let lines = log.lines();
        assert_eq!(lines.iter().map(|line| (line.level, line.field("cause"))).collect::<Vec<_>>(), told);
        for line in &lines {
            let not_answering = line.field("cause").map(|_| "EL1008@4, EL2008@5");
            assert_eq!(line.field("not_answering"), not_answering);
        }
    }

    #[test]
    fn the_return_of_control_tells_how_long_the_whole_loss_lasted() {
        const LASTED: Duration = Duration::from_millis(250);
        let log = ReadLog::start();
        let mut losses = ControlLosses::of(machine().0).unwrap();
        let start = Instant::now();
        losses.read(HELD, start);
        losses.read(lost_for(MISSING), start);
        losses.read(lost_for(ASKED), start + LASTED / 2);
        losses.read(HELD, start + LASTED);
        let back = log.lines().pop().unwrap();
        assert_eq!(back.field("lost_for"), Some(format!("{LASTED:?}").as_str()));
    }

    #[test]
    fn control_that_comes_and_goes_without_end_does_not_fill_the_log_and_the_last_line_tells_how_it_is() {
        const LOSSES: usize = 500;
        let log = ReadLog::start();
        let mut losses = ControlLosses::of(machine().0).unwrap();
        let start = Instant::now();
        for _ in 0..LOSSES {
            losses.read(HELD, start);
            losses.read(lost_for(MISSING), start);
        }
        let at_once = log.lines().len();
        assert!(at_once > 0 && at_once < LOSSES / 10, "{at_once} lines");
        losses.write_held_back(start + Duration::from_secs(3600));
        let last = log.lines().pop().unwrap();
        assert_eq!(last.field("cause"), Some(MISSING.1));
        assert_eq!(last.field("held_back"), Some((2 * LOSSES - at_once).to_string().as_str()));
    }

    #[tokio::test]
    async fn a_loss_that_lasts_a_single_period_is_told() {
        let log = ReadLog::start();
        let (clients, mut cycle) = machine();
        let control = clients.description().target(bus_target::CONTROL_LOSS).unwrap();
        tokio::spawn(log_control_losses(clients.clone()));
        // It asks for its target before the first period.
        tokio::task::yield_now().await;
        let until = Instant::now() + Duration::from_secs(20);
        for (period, value) in (1..).zip([HELD, lost_for(MISSING), HELD]) {
            cycle.changed(control, value, period);
            let state = cycle.state_mut();
            state.period = period;
            state.readings[usize::from(control)].value = value;
            cycle.publish();
            while clients.readings(&[]).0 < period {
                assert!(Instant::now() < until, "the front end reads the period");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        while log.lines().len() < 3 {
            assert!(Instant::now() < until, "{:?}", log.lines());
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(log.lines()[1].field("cause"), Some(MISSING.1));
    }
}
