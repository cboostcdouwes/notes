//! A function block repeats the signal `Sent` in the signal `Returned` where a wire would lead
//! from an output to an input: what `client_latency` measures through. Both are virtual, so it
//! runs on a ring without a single terminal.

use ethercat_server::{Arguments, Parser};
use polymx_demos::{repeater, serve};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    serve(&Arguments::parse(), repeater)
}

#[cfg(test)]
#[path = "../testing.rs"]
mod testing;

#[cfg(test)]
mod tests {
    use super::testing::{is_on, rig};
    use super::*;
    use ethercat_port::{Outcome, Value};
    use polymx_demos::{RETURNED, SENT};

    #[test]
    fn the_repeater_follows_in_the_cycle_that_applies_the_command() {
        let mut rig = rig(include_str!("../../config/bench.toml"), repeater);
        rig.step();
        for level in [true, false] {
            assert_eq!(rig.command(SENT, Value::Boolean(level)), Some(Outcome::Applied));
            assert_eq!(is_on(&rig, RETURNED), level);
        }
    }
}
