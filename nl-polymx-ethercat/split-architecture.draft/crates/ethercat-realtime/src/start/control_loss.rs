//! The codes [`bus_target::CONTROL_LOSS`](ethercat_port::bus_target::CONTROL_LOSS) tells the
//! causes of a loss of control by, and their names.

use ethercat_port::{FunctionInfo, NotReached};

/// The code of a cause: never 0, which tells that the server controls the machine. Each
/// function block has one of its own.
pub(crate) fn code_of(cause: NotReached) -> u32 {
    match cause {
        NotReached::RingMismatch => 1,
        NotReached::NoExchangeYet => 2,
        NotReached::NoFrame => 3,
        NotReached::DevicesMissing => 4,
        NotReached::ServerLate => 5,
        NotReached::ServerEnds => 6,
        // Above every other code: there are as many as there are function blocks.
        NotReached::AskedFor(block) => 7 + u32::from(block),
    }
}

/// Every cause there can be on a machine with these function blocks: its code, and its own
/// sentence, which for a function block that asks for the start state names the block.
pub(crate) fn causes(blocks: &[FunctionInfo]) -> Vec<(u32, String)> {
    let mut causes = Vec::new();
    for cause in NotReached::ONE_OF_EACH {
        let NotReached::AskedFor(_) = cause else {
            causes.push((code_of(cause), cause.to_string()));
            continue;
        };
        for (id, block) in (0..).zip(blocks) {
            causes.push((code_of(NotReached::AskedFor(id)), format!("{}: {cause}", block.name)));
        }
    }
    causes
}
