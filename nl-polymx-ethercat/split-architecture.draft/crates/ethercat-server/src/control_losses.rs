//! A line in the log when control of the machine is lost, and one when it is back. They are
//! written beside the cycle, by a task that reads the published state: the cycle thread itself
//! logs nothing.

use crate::missed_deadlines::LOOKED_AT_EVERY;
use ethercat_frontend::Clients;
use ethercat_port::{ControlLoss, Description, NotReached, TargetId, Value};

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
    let conditions: Vec<TargetId> = clients.description().not_answering().collect();
    let (_, readings) = clients.readings(&conditions);
    let raised = conditions.iter().zip(readings).filter(|(_, reading)| {
        reading.is_some_and(|reading| reading.value == Value::Digital(true))
    });
    let targets = &clients.description().targets;
    raised.filter_map(|(id, _)| targets[usize::from(*id)].not_answering_device()).collect()
}

fn words(cause: NotReached, machine: &Description, not_answering: &[&str]) -> String {
    match cause {
        NotReached::RingMismatch => "the ring is not the machine's".to_owned(),
        NotReached::NoExchangeYet => "no exchange with the ring was whole since the start".to_owned(),
        NotReached::NoFrame => "no frame came back from the ring".to_owned(),
        NotReached::DevicesMissing if !not_answering.is_empty() => {
            format!("frames came back from the ring, but {} did not answer", not_answering.join(", "))
        }
        NotReached::DevicesMissing => {
            "frames came back from the ring without every device having taken part".to_owned()
        }
        NotReached::ServerLate => "the server itself was late for its exchange with the ring".to_owned(),
        NotReached::AskedFor(function) => {
            let block = machine.functions.get(usize::from(function));
            let name = block.map_or("one that is not described", |block| block.name.as_str());
            format!("the function block {name} asked for the start state")
        }
        NotReached::ServerEnds => "the server is ending".to_owned(),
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
    use std::time::Duration;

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
}
