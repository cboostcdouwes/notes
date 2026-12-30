//! A line in the log when control of the machine is lost, and one when it is back. They are
//! written beside the cycle, by a task that reads the published state: the cycle thread itself
//! logs nothing.

use crate::missed_deadlines::LOOKED_AT_EVERY;
use ethercat_frontend::{Clients, explanation};
use ethercat_port::{ControlLoss, Description, NotReached, Reason, TargetId, Value};

/// The last loss of control as it was last looked at.
#[derive(Default)]
struct LastLoss {
    count: u64,
    over: bool,
}

/// What there is to tell since the last look.
#[derive(Debug, PartialEq, Eq)]
struct ToTell {
    /// How often control was lost.
    lost: u64,
    /// It is back, and that was not told of this loss yet.
    back: bool,
}

impl LastLoss {
    fn look_at(&mut self, loss: &ControlLoss) -> ToTell {
        let before = std::mem::replace(self, LastLoss { count: loss.count, over: loss.over });
        let lost = loss.count - before.count;
        ToTell { lost, back: loss.over && (lost > 0 || !before.over) }
    }
}

/// The declared devices that do not answer now, as `<model>@<position>`.
fn not_answering(clients: &Clients) -> Vec<&str> {
    let targets = (0..).zip(&clients.description().targets);
    let (conditions, devices): (Vec<TargetId>, Vec<&str>) =
        targets.filter_map(|(id, target)| Some((id, target.not_answering_device()?))).unzip();
    let (_, readings) = clients.readings(&conditions);
    let raised = devices.into_iter().zip(readings).filter(|(_, reading)| {
        reading.is_some_and(|reading| reading.value == Value::Digital(true))
    });
    raised.map(|(device, _)| device).collect()
}

/// The cause as a rejected command tells it, with the devices that do not answer where they are
/// the cause.
fn words(cause: NotReached, machine: &Description, not_answering: &[&str]) -> String {
    let explained = explanation(Reason::DevicesNotReached(cause), machine);
    match cause {
        NotReached::DevicesMissing if !not_answering.is_empty() => {
            format!("{explained}: {}", not_answering.join(", "))
        }
        _ => explained,
    }
}

/// Writes a line when control of the machine was lost since the last look, with the cause of
/// the last time, and one when it is back, with how long it was gone: one pair of lines per
/// look at most, however often control was lost. Never completes.
pub(crate) async fn log_control_losses(clients: Clients) {
    let mut last = LastLoss::default();
    let mut looks = tokio::time::interval(LOOKED_AT_EVERY);
    loop {
        looks.tick().await;
        let Some(loss) = clients.control_loss() else {
            continue;
        };
        let ToTell { lost, back } = last.look_at(&loss);
        if lost > 0 {
            let times = match lost {
                1 => String::new(),
                times => format!(", the last of {times} times in the {LOOKED_AT_EVERY:?} before"),
            };
            tracing::warn!(
                "control of the machine is lost: {}{times}; its outputs go to the values they start \
                 with, and its axes are stopped and switched off",
                words(loss.cause, clients.description(), &not_answering(&clients))
            );
        }
        if back {
            tracing::warn!(
                "control of the machine is back after {} ms; its outputs and axes wait for new commands",
                loss.lasted.as_millis()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_frontend::ClientLimits;
    use ethercat_port::{Capacities, Reading, State, TargetInfo, TargetKind, device_condition};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn loss(count: u64, over: bool) -> ControlLoss {
        ControlLoss { count, cause: NotReached::NoFrame, lasted: Duration::ZERO, over }
    }

    #[test]
    fn a_loss_that_lasts_over_several_looks_is_told_once_and_so_is_its_end() {
        let mut last = LastLoss::default();
        assert_eq!(last.look_at(&loss(1, false)), ToTell { lost: 1, back: false });
        assert_eq!(last.look_at(&loss(1, false)), ToTell { lost: 0, back: false });
        assert_eq!(last.look_at(&loss(1, true)), ToTell { lost: 0, back: true });
        assert_eq!(last.look_at(&loss(1, true)), ToTell { lost: 0, back: false });
    }

    #[test]
    fn losses_that_came_and_went_between_two_looks_are_told_together() {
        let mut last = LastLoss::default();
        assert_eq!(last.look_at(&loss(3, true)), ToTell { lost: 3, back: true });
        assert_eq!(last.look_at(&loss(4, true)), ToTell { lost: 1, back: true });
    }

    #[test]
    fn a_loss_is_told_with_the_function_block_or_the_devices_that_caused_it() {
        let blocks = ["Interlock", "Heartbeat"].map(|name| ethercat_port::FunctionInfo { name: name.into() });
        let machine = Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::ZERO,
            targets: Vec::new(),
            devices: Vec::new(),
            functions: blocks.into(),
            ring_mismatches: Vec::new(),
        };
        assert!(words(NotReached::AskedFor(1), &machine, &[]).contains("Heartbeat"));
        let missing = words(NotReached::DevicesMissing, &machine, &["EL2008@3", "EL1008@4"]);
        assert!(missing.contains("EL2008@3") && missing.contains("EL1008@4"));
    }

    #[test]
    fn the_devices_that_do_not_answer_are_those_whose_condition_is_raised() {
        let of_a_device = |device: &str, position| TargetInfo {
            device: Some(position),
            ..TargetInfo::new(format!("{device}.{}", device_condition::NOT_ANSWERING), TargetKind::Digital)
        };
        let description = Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::from_millis(1),
            targets: vec![of_a_device("EL2008@3", 3), of_a_device("EL1008@4", 4), TargetInfo::new("Alive", TargetKind::Digital)],
            devices: Vec::new(),
            functions: Vec::new(),
            ring_mismatches: Vec::new(),
        };
        let readings = [false, true, true].map(|level| Reading { value: Value::Digital(level), fresh_at: Some(0) });
        let initial = State { period: 0, at: Instant::now(), control_loss: None, readings: readings.into() };
        let (port, mut cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
        let clients = ethercat_frontend::start(port, Vec::new(), ClientLimits::default()).unwrap();
        let state = cycle.state_mut();
        state.period = 1;
        state.readings.copy_from_slice(&readings);
        cycle.publish();
        let until = Instant::now() + Duration::from_secs(20);
        while clients.readings(&[]).0 < 1 {
            assert!(Instant::now() < until, "the front end reads the period");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(not_answering(&clients), ["EL1008@4"]);
    }
}
