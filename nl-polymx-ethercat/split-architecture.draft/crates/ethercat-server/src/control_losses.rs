//! A line in the log when control of the machine is lost, and one when it is back. They are
//! written beside the cycle, by a task that reads the published state: the cycle thread itself
//! logs nothing.

use ethercat_frontend::Clients;
use ethercat_port::{ControlLoss, ControlLossCause, Description};
use std::time::Duration;

/// How often the last loss of control is looked at. No more than one pair of lines is written
/// in this time, however often control was lost.
const LOOKED_AT_EVERY: Duration = Duration::from_secs(1);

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
    fn to_tell(&mut self, loss: &ControlLoss) -> ToTell {
        let before = std::mem::replace(self, LastLoss { count: loss.count, over: loss.over });
        let lost = loss.count - before.count;
        ToTell { lost, back: loss.over && (lost > 0 || !before.over) }
    }
}

fn words(cause: ControlLossCause, machine: &Description) -> String {
    match cause {
        ControlLossCause::NoFrame => "no frame came back from the ring".to_owned(),
        ControlLossCause::DevicesMissing => {
            "frames came back from the ring without every device having taken part".to_owned()
        }
        ControlLossCause::ServerLate => "the server itself was late for its exchange with the ring".to_owned(),
        ControlLossCause::AskedFor(function) => {
            let block = machine.functions.get(usize::from(function));
            let name = block.map_or("one that is not described", |block| block.name.as_str());
            format!("the function block {name} asked for the start state")
        }
        ControlLossCause::ServerEnds => "the server is ending".to_owned(),
    }
}

/// Writes a line when control of the machine was lost since the last look, with the cause of
/// the last time, and one when it is back, with how long it was gone. Never completes.
pub(crate) async fn log_control_losses(clients: Clients) {
    let mut last = LastLoss::default();
    let mut looks = tokio::time::interval(LOOKED_AT_EVERY);
    loop {
        looks.tick().await;
        let Some(loss) = clients.bus_state().control_loss else {
            continue;
        };
        let ToTell { lost, back } = last.to_tell(&loss);
        if lost > 0 {
            let times = match lost {
                1 => String::new(),
                times => format!(", the last of {times} times in the {LOOKED_AT_EVERY:?} before"),
            };
            log::warn!(
                "control of the machine is lost: {}{times}; its outputs go to the values they start \
                 with, and its axes are stopped and switched off",
                words(loss.cause, clients.description())
            );
        }
        if back {
            log::warn!(
                "control of the machine is back after {:?}; its outputs and axes wait for new commands",
                loss.lasted
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loss(count: u64, over: bool) -> ControlLoss {
        ControlLoss { count, cause: ControlLossCause::NoFrame, lasted: Duration::ZERO, over }
    }

    #[test]
    fn a_loss_that_lasts_over_several_looks_is_told_once_and_so_is_its_end() {
        let mut last = LastLoss::default();
        assert_eq!(last.to_tell(&loss(1, false)), ToTell { lost: 1, back: false });
        assert_eq!(last.to_tell(&loss(1, false)), ToTell { lost: 0, back: false });
        assert_eq!(last.to_tell(&loss(1, true)), ToTell { lost: 0, back: true });
        assert_eq!(last.to_tell(&loss(1, true)), ToTell { lost: 0, back: false });
    }

    #[test]
    fn losses_that_came_and_went_between_two_looks_are_told_together() {
        let mut last = LastLoss::default();
        assert_eq!(last.to_tell(&loss(3, true)), ToTell { lost: 3, back: true });
        assert_eq!(last.to_tell(&loss(4, true)), ToTell { lost: 1, back: true });
    }

    #[test]
    fn a_loss_by_a_function_block_is_told_with_the_blocks_name() {
        let blocks = ["Interlock", "Heartbeat"].map(|name| ethercat_port::FunctionInfo { name: name.into() });
        let machine = Description {
            machine: String::new(),
            boot_id: 0,
            fingerprint: 0,
            period: Duration::ZERO,
            targets: Vec::new(),
            devices: Vec::new(),
            functions: blocks.into(),
            ring_mismatches: Vec::new(),
        };
        assert!(words(ControlLossCause::AskedFor(1), &machine).contains("Heartbeat"));
    }
}
