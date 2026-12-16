//! The sorter on the demonstrations' machine. Type `Eject on`, then pass something through the
//! sensor: the valve's output opens `--delay` cycles after the item left, for `--blast` cycles.

use ethercat_machine_file::Machine;
use polymx_demos::console::{self, Arguments, USAGE};
use polymx_demos::sorter::{self, EJECT, SENSOR, Timing, VALVE};
use polymx_demos::families;
use std::error::Error;
use std::process::ExitCode;

/// In cycles, where the command line gives none.
const TIMING: Timing = Timing {
    delay: 500,
    blast: 100,
};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}\nusage: sorter {USAGE} [--delay <cycles>] [--blast <cycles>]");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse(&["--delay", "--blast"])?;
    let cycles = |option: &str, default: u32| match arguments.number(option) {
        Some(cycles) => u32::try_from(cycles).map_err(|_| format!("{option} is too large")),
        None => Ok(default),
    };
    let timing = Timing {
        delay: cycles("--delay", TIMING.delay)?,
        blast: cycles("--blast", TIMING.blast)?,
    };

    let machine = Machine::load(&arguments.machine)?;
    let mut config = machine.config(&families());
    sorter::add(&mut config, timing);
    console::run(&arguments, &machine, config, &[SENSOR, EJECT, VALVE, "LoopIn"], &[])
}
