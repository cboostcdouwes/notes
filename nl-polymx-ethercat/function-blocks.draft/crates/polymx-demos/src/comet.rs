//! The comet: a bright spot that runs along the lamps to the last one and back, with a tail
//! that fades. A lamp is a plain digital output; its brightness is the share of cycles it is on,
//! so the cycle function switches the lamps in every cycle.
//!
//! The client switches the comet on and off. Everything else happens in the cycle.

use ethercat_realtime::Config;

/// The function block's name, and the client-writable signal that switches the comet on.
pub const COMET: &str = "Comet";
/// In the order the comet runs along them.
pub const LAMPS: [&str; 5] = ["Red", "Yellow", "Green", "StartButtonLight", "ResetButtonLight"];
/// The cycles of one brightness frame. A lamp at level `n` is on for the first `n` of them.
pub const FRAME: u64 = 10;
/// The level of the lamp the head is on, then of the lamps it left one and two steps ago.
const LEVELS: [u64; 3] = [FRAME, 4, 1];

/// Adds the comet to the machine. `step` is how many cycles the head stays on a lamp.
pub fn add(config: &mut Config, step: u64) {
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
