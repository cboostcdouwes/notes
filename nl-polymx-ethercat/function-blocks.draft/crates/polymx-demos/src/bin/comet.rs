//! The comet on the demonstrations' machine: a bright spot that runs along the lamps to the
//! last one and back, with a tail that fades. A lamp is a plain digital output; its brightness
//! is the share of cycles it is on, so the cycle function switches the lamps in every cycle.
//! The client switches the comet on and off. Everything else happens in the cycle.
//!
//! Type `Comet on` and `Comet off`. The head stays on a lamp for `--step` cycles.

use ethercat_machine_file::Machine;
use ethercat_realtime::Config;
use polymx_demos::console::{self, Arguments, USAGE};
use polymx_demos::families;
use std::error::Error;
use std::process::ExitCode;

/// The function block's name, and the client-writable signal that switches the comet on.
const COMET: &str = "Comet";
/// In the order the comet runs along them.
const LAMPS: [&str; 5] = ["Red", "Yellow", "Green", "StartButtonLight", "ResetButtonLight"];
/// The cycles of one brightness frame. A lamp at level `n` is on for the first `n` of them.
const FRAME: u64 = 10;
/// The level of the lamp the head is on, then of the lamps it left one and two steps ago.
const LEVELS: [u64; 3] = [FRAME, 4, 1];
/// Cycles the head stays on a lamp, where the command line gives none.
const STEP: u64 = 100;

/// Adds the comet to the machine. `step` is how many cycles the head stays on a lamp.
fn comet(config: &mut Config, step: u64) {
    if step == 0 {
        config.problem("the comet's step must be above 0 cycles");
        return;
    }
    let lamps = LAMPS.map(|lamp| config.output(lamp));
    let on = config.virtual_signal(COMET, false).client_writable();
    // Cycles since the comet was switched on.
    let mut cycles = 0;
    config.on_cycle(COMET, move |io| {
        if !io.read(on) {
            cycles = 0;
            lamps.iter().for_each(|lamp| io.set(*lamp, false));
            return;
        }
        for (index, lamp) in lamps.iter().enumerate() {
            io.set(*lamp, cycles % FRAME < level(cycles / step, index));
        }
        cycles += 1;
    });
}

/// The lamp the head is on at a step.
fn head(step: u64) -> usize {
    let last = LAMPS.len() as u64 - 1;
    let along = step % (2 * last);
    last.abs_diff(along).abs_diff(last) as usize
}

/// A lamp's level at a step: the head's, or that of a lamp the head left a step or two ago.
fn level(step: u64, lamp: usize) -> u64 {
    let ago = (0..LEVELS.len()).find(|ago| {
        let earlier = step.checked_sub(*ago as u64);
        earlier.is_some_and(|earlier| head(earlier) == lamp)
    });
    ago.map_or(0, |ago| LEVELS[ago])
}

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
    comet(&mut config, arguments.number("--step").unwrap_or(STEP));
    // The lamps go dark before the cycle stops.
    console::run(&arguments, &machine, config, &[COMET], &[(COMET, false)])
}

#[cfg(test)]
#[path = "../testing.rs"]
mod testing;

#[cfg(test)]
mod tests {
    use super::testing::{is_on, rig};
    use super::*;
    use ethercat_port::{Outcome, Value};
    use ethercat_testkit::Rig;

    const MACHINE: &str = include_str!("../../config/machine.toml");
    const ON: Value = Value::Digital(true);
    const OFF: Value = Value::Digital(false);
    /// Cycles the head stays on a lamp: two brightness frames.
    const STEP: u64 = 2 * FRAME;

    fn comet() -> Rig {
        let mut rig = rig(MACHINE, |config| super::comet(config, STEP));
        rig.step();
        rig
    }

    /// Switches the comet on and runs it for `steps` steps. Returns, per step and per lamp, in
    /// how many of the step's cycles the lamp was on.
    fn run(rig: &mut Rig, steps: usize) -> Vec<[u64; LAMPS.len()]> {
        // The cycle that applies the command is the comet's first.
        assert_eq!(rig.command(COMET, ON), Some(Outcome::Applied));
        let mut on = vec![[0; LAMPS.len()]; steps];
        for cycle in 0..steps as u64 * STEP {
            if cycle > 0 {
                rig.step();
            }
            for (lamp, name) in LAMPS.iter().enumerate() {
                on[(cycle / STEP) as usize][lamp] += u64::from(is_on(rig, name));
            }
        }
        on
    }

    #[test]
    fn every_lamp_stays_off_until_the_comet_is_switched_on() {
        let mut rig = comet();
        rig.steps(3 * STEP as usize);
        for lamp in LAMPS {
            assert_eq!(rig.edges(lamp).0, 0, "{lamp}");
        }
    }

    #[test]
    fn the_head_moves_one_lamp_per_step_to_the_last_lamp_and_back() {
        let mut rig = comet();
        let there = 0..LAMPS.len();
        let and_back = (0..LAMPS.len() - 1).rev();
        let expected: Vec<usize> = there.chain(and_back).collect();

        let on = run(&mut rig, expected.len());
        let heads: Vec<Vec<usize>> = on
            .iter()
            .map(|step| (0..LAMPS.len()).filter(|lamp| step[*lamp] == STEP).collect())
            .collect();
        let expected: Vec<Vec<usize>> = expected.into_iter().map(|head| vec![head]).collect();
        assert_eq!(heads, expected, "the lamps that are on for a whole step, per step");
    }

    #[test]
    fn a_lamp_the_head_left_is_dimmer_the_longer_ago_it_left() {
        let mut rig = comet();
        let on = run(&mut rig, 4);
        // In the fourth step the head is on the fourth lamp.
        let [third_ago, second_ago, first_ago, head, ahead] = on[3];
        assert_eq!(third_ago, 0);
        assert!(0 < second_ago && second_ago < first_ago && first_ago < head);
        assert_eq!(ahead, 0);
    }

    #[test]
    fn switching_the_comet_off_turns_every_lamp_off_in_that_cycle() {
        let mut rig = comet();
        run(&mut rig, 2);
        assert_eq!(rig.command(COMET, OFF), Some(Outcome::Applied));
        for lamp in LAMPS {
            assert!(!is_on(&rig, lamp), "{lamp}");
        }
    }
}
