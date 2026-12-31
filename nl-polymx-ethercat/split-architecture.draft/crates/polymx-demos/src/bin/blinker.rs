//! The blinker: a signal that changes level every fixed number of cycles while a client has it
//! switched on. It uses virtual signals only, so it runs on a ring without a single terminal,
//! such as the bench of `config/bench.toml`.
//!
//! A client sets `Blink`. `Lamp` changes every `--half` cycles.

use clap::Parser;
use ethercat_realtime::Config;
use polymx_demos::serve;
use std::error::Error;
use std::num::NonZeroU64;

/// The function block's name.
const BLINKER: &str = "Blinker";
/// The client-writable signal that switches the blinking on.
const BLINK: &str = "Blink";
/// The signal that blinks. Only the function block sets it.
const LAMP: &str = "Lamp";
/// Cycles `Lamp` stays at a level, where the command line gives no number.
const HALF: NonZeroU64 = NonZeroU64::new(500).unwrap();

/// Adds the blinker to the machine. `half` is how many cycles the lamp stays at a level.
fn blinker(config: &mut Config, half: NonZeroU64) {
    let blink = config.virtual_signal(BLINK, false).client_writable();
    let lamp = config.virtual_signal(LAMP, false).read_only();
    // Cycles since the blinking was switched on.
    let mut cycles = 0;
    config.on_cycle(BLINKER, move |io| {
        if !io.read(blink) {
            cycles = 0;
            io.set(lamp, false);
            return;
        }
        io.set(lamp, (cycles / half) % 2 == 0);
        cycles += 1;
    });
}

#[derive(Parser)]
struct Arguments {
    #[command(flatten)]
    server: ethercat_server::Arguments,
    /// Cycles the lamp stays at a level.
    #[arg(long, default_value_t = HALF)]
    half: NonZeroU64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse();
    serve(&arguments.server, |config| blinker(config, arguments.half))
}

#[cfg(test)]
#[path = "../testing.rs"]
mod testing;

#[cfg(test)]
mod tests {
    use super::testing::{is_on, rig};
    use super::*;
    use ethercat_port::{Outcome, Reason, Value};
    use ethercat_testkit::Rig;

    const MACHINE: &str = include_str!("../../config/bench.toml");
    const ON: Value = Value::Boolean(true);
    const OFF: Value = Value::Boolean(false);
    const HALF: NonZeroU64 = NonZeroU64::new(4).unwrap();

    fn blinker() -> Rig {
        let mut rig = rig(MACHINE, |config| super::blinker(config, HALF));
        rig.step();
        rig
    }

    #[test]
    fn the_lamp_stays_off_until_the_blinking_is_switched_on() {
        let mut rig = blinker();
        rig.steps(3 * HALF.get() as usize);
        assert_eq!(rig.edges(LAMP).0, 0);
    }

    #[test]
    fn the_lamp_goes_on_in_the_cycle_that_switches_the_blinking_on() {
        let mut rig = blinker();
        assert_eq!(rig.command(BLINK, ON), Some(Outcome::Applied));
        assert!(is_on(&rig, LAMP));
    }

    #[test]
    fn while_blinking_the_lamp_changes_level_every_half_period() {
        let mut rig = blinker();
        rig.command(BLINK, ON);
        // Per cycle whether the lamp is on, from the cycle that switched the blinking on.
        let mut levels = vec![is_on(&rig, LAMP)];
        for _ in 1..4 * HALF.get() {
            rig.step();
            levels.push(is_on(&rig, LAMP));
        }
        let expected: Vec<bool> = (0..4 * HALF.get()).map(|cycle| (cycle / HALF) % 2 == 0).collect();
        assert_eq!(levels, expected);
    }

    #[test]
    fn switching_the_blinking_off_turns_the_lamp_off_in_that_cycle() {
        let mut rig = blinker();
        rig.command(BLINK, ON);
        assert_eq!(rig.command(BLINK, OFF), Some(Outcome::Applied));
        assert!(!is_on(&rig, LAMP));
        let (_, falling) = rig.edges(LAMP);
        rig.steps(3 * HALF.get() as usize);
        assert_eq!(rig.edges(LAMP).1, falling, "it stays off");
    }

    #[test]
    fn a_client_cannot_set_the_lamp() {
        let mut rig = blinker();
        assert!(matches!(rig.command(LAMP, ON), Some(Outcome::Rejected(Reason::ReadOnly))));
    }
}
