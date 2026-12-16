mod common;

use common::{is_on, rig};
use ethercat_port::{Outcome, Value};
use ethercat_testkit::Rig;
use polymx_demos::comet::{self, COMET, FRAME, LAMPS};

const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);
/// Cycles the head stays on a lamp: two brightness frames.
const STEP: u64 = 2 * FRAME;

fn comet() -> Rig {
    let mut rig = rig(|config| comet::add(config, STEP));
    rig.step();
    rig
}

/// Switches the comet on and runs it for `steps` steps. Returns, per step and per lamp, in how
/// many of the step's cycles the lamp was on.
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
