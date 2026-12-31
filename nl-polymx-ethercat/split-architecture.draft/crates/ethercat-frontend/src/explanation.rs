//! A rejection in a sentence for a person. The port has the sentence of every reason, and only
//! the machine's description the name of a function block.

use ethercat_port::{Description, FunctionId, NotReached, Reason};

/// The function block's name; its place where the machine describes no block there.
pub fn block_name(function: FunctionId, machine: &Description) -> String {
    let described = machine.functions.get(usize::from(function));
    described.map_or_else(|| function.to_string(), |block| block.name.clone())
}

/// The name of the function block that rejected a command, where one did.
pub(crate) fn rejecting_block(reason: Reason, machine: &Description) -> Option<String> {
    match reason {
        Reason::Refused { function, .. } | Reason::DevicesNotReached(NotReached::AskedFor(function)) => {
            Some(block_name(function, machine))
        }
        _ => None,
    }
}

/// Why a command was rejected, with the name of the function block where one rejected it.
/// `machine` is the description of the machine that rejected it.
pub fn explanation(reason: Reason, machine: &Description) -> String {
    match rejecting_block(reason, machine) {
        Some(block) => format!("{block}: {reason}"),
        None => reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_port::{AxisRefusal, FunctionInfo};
    use std::time::Duration;

    const BLOCKS: [&str; 2] = ["Interlock", "Guard"];

    fn machine() -> Description {
        Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::from_millis(1),
            targets: Vec::new(),
            devices: Vec::new(),
            functions: BLOCKS.map(|name| FunctionInfo { name: name.to_owned() }).into(),
            ring_mismatches: Vec::new(),
        }
    }

    #[test]
    fn a_rejection_by_a_function_block_is_explained_with_the_blocks_name_and_its_reason() {
        for (function, name) in (0..).zip(BLOCKS) {
            for reason in [
                Reason::Refused { function, why: "not now" },
                Reason::DevicesNotReached(NotReached::AskedFor(function)),
            ] {
                let explained = explanation(reason, &machine());
                assert!(explained.contains(name) && explained.contains(&reason.to_string()), "{explained}");
            }
        }
    }

    #[test]
    fn a_rejection_no_function_block_made_is_explained_by_its_reason_alone() {
        for reason in
            [Reason::ReadOnly, Reason::Axis(AxisRefusal::Busy), Reason::DevicesNotReached(NotReached::NoFrame)]
        {
            assert_eq!(explanation(reason, &machine()), reason.to_string());
        }
    }
}
