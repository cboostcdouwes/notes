//! The comet on the demonstrations' machine. Type `Comet on` and `Comet off`. The head stays on
//! a lamp for `--step` cycles.

use ethercat_machine_file::Machine;
use polymx_demos::comet::{self, COMET};
use polymx_demos::console::{self, Arguments, USAGE};
use polymx_demos::families;
use std::error::Error;
use std::process::ExitCode;

/// Cycles the head stays on a lamp, where the command line gives none.
const STEP: u64 = 100;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}\nusage: comet {USAGE} [--step <cycles>]");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse(&["--step"])?;
    let machine = Machine::load(&arguments.machine)?;
    let mut config = machine.config(&families());
    comet::add(&mut config, arguments.number("--step").unwrap_or(STEP));
    // The lamps go dark before the cycle stops.
    console::run(&arguments, &machine, config, &[COMET], &[(COMET, false)])
}
