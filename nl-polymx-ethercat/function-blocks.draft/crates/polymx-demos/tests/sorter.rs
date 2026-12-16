mod common;

use common::{cycle, is_on, rig, set_input};
use ethercat_port::{Outcome, Reason, Value};
use ethercat_testkit::Rig;
use polymx_demos::sorter::{self, EJECT, SENSOR, SORTER, Timing, VALVE, VALVE_LAMP};

const ON: Value = Value::Digital(true);
const TIMING: Timing = Timing { delay: 5, blast: 3 };

fn sorter() -> Rig {
    let mut rig = rig(|config| sorter::add(config, TIMING));
    rig.step();
    rig
}

/// Lets an item pass the sensor. Returns the cycle that saw it gone.
fn pass_an_item(rig: &mut Rig) -> u64 {
    set_input(rig, SENSOR, true);
    rig.steps(2);
    set_input(rig, SENSOR, false);
    rig.step();
    cycle(rig)
}

/// Steps until the valve's output is at `level`. Returns the cycle that set it.
fn valve_at(rig: &mut Rig, level: bool) -> u64 {
    let limit = (TIMING.delay + TIMING.blast) as usize + 5;
    rig.step_until("the valve changes", limit, |rig| is_on(rig, VALVE) == level);
    cycle(rig)
}

#[test]
fn a_requested_item_opens_the_valve_the_delay_after_it_left_for_the_length_of_the_blast() {
    let mut rig = sorter();
    assert_eq!(rig.command(EJECT, ON), Some(Outcome::Applied));
    let gone = pass_an_item(&mut rig);

    let opened = valve_at(&mut rig, true);
    let closed = valve_at(&mut rig, false);
    assert_eq!(opened - gone, u64::from(TIMING.delay));
    assert_eq!(closed - opened, u64::from(TIMING.blast));
}

#[test]
fn an_item_nobody_requested_leaves_the_valve_closed() {
    let mut rig = sorter();
    pass_an_item(&mut rig);
    rig.steps((TIMING.delay + TIMING.blast) as usize + 5);
    assert_eq!(rig.edges(VALVE).0, 0);
}

#[test]
fn a_request_ends_with_the_blast_of_its_item() {
    let mut rig = sorter();
    rig.command(EJECT, ON);
    pass_an_item(&mut rig);
    valve_at(&mut rig, true);
    assert!(is_on(&rig, EJECT), "pending while the valve is open");
    valve_at(&mut rig, false);
    assert!(!is_on(&rig, EJECT));
}

#[test]
fn a_second_request_while_one_is_pending_is_refused_by_the_sorter() {
    let mut rig = sorter();
    assert_eq!(rig.command(EJECT, ON), Some(Outcome::Applied));
    let sorter = rig.function(SORTER);
    assert!(matches!(
        rig.command(EJECT, ON),
        Some(Outcome::Rejected(Reason::Refused { function, .. })) if function == sorter
    ));
}

#[test]
fn the_valve_lamp_is_on_in_exactly_the_cycles_the_valve_is_open() {
    let mut rig = sorter();
    rig.command(EJECT, ON);
    pass_an_item(&mut rig);
    for _ in 0..(TIMING.delay + TIMING.blast) as usize + 5 {
        rig.step();
        assert_eq!(is_on(&rig, VALVE_LAMP), is_on(&rig, VALVE), "cycle {}", cycle(&rig));
    }
    assert_eq!(rig.edges(VALVE_LAMP).0, 1);
}
