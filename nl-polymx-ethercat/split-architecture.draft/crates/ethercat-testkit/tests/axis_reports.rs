//! What the cycle makes of what an axis's driver reports, where that reports nothing before its axis
//! was commanded.

use ethercat_port::axis_part::{MOVE_END, POSITION, REFERENCED};
use ethercat_port::{AxisCommand, AxisFeature, AxisState, Limits, Outcome, Quantity, Reading, Value};
use ethercat_realtime::{AxisReading, Config};
use ethercat_testkit::stated_axis::StatedAxis;
use ethercat_testkit::{Rig, ring};
use std::time::Duration;

const AXIS: &str = "Table";

fn moving_at(position: i32) -> AxisReading {
    AxisReading { state: AxisState::Moving, position, referenced: true, ..AxisReading::INITIAL }
}

fn started() -> (Rig, StatedAxis) {
    let driver = StatedAxis::with(&[AxisFeature::Positioning, AxisFeature::RelativePositioning]);
    let mut config = Config::new("commanded", Duration::from_millis(1));
    driver.add_to(&mut config, 0, &[AXIS]);
    let axis = config.axis(AXIS);
    for quantity in [Quantity::Speed, Quantity::Acceleration] {
        config.limit(axis, quantity, Limits::between(1, 100));
    }
    let mut rig = Rig::new(config, ring![driver.clone()]);
    rig.step();
    (rig, driver)
}

fn part(rig: &Rig, part: &str) -> Reading {
    rig.reading(&format!("{AXIS}.{part}"))
}

fn applied(rig: &mut Rig, command: AxisCommand) {
    assert_eq!(rig.command(AXIS, Value::AxisCommand(command)), Some(Outcome::Applied), "{command:?}");
}

#[test]
fn a_measured_part_holds_no_amount_until_an_exchange_carried_one() {
    let (mut rig, driver) = started();
    assert_eq!(part(&rig, POSITION), Reading { value: Value::Float(None), fresh_at: None });
    driver.reads(moving_at(3));
    rig.step();
    assert_eq!(part(&rig, POSITION).value, Value::Float(Some(3.0)));
}

#[test]
fn a_move_by_a_distance_ends_that_far_from_where_the_axis_stood_when_it_was_sent() {
    let (mut rig, driver) = started();
    // As far as it goes at once.
    driver.reads_once_commanded(moving_at(3));
    applied(&mut rig, AxisCommand::MoveBy { distance: 3.0 });
    assert_eq!(part(&rig, POSITION).value, Value::Float(Some(3.0)));
    assert_eq!(part(&rig, MOVE_END).value, Value::Float(Some(3.0)));
}

#[test]
fn after_a_set_up_of_the_ring_an_axis_reads_as_after_a_start_until_its_driver_reports() {
    let (mut rig, driver) = started();
    let after_a_start = [rig.reading(AXIS), part(&rig, REFERENCED), part(&rig, POSITION)];
    driver.reads(moving_at(5));
    rig.step();
    assert_eq!(part(&rig, REFERENCED).value, Value::Boolean(true));

    let set_ups = rig.sim.set_ups();
    rig.sim.lose_supply(0);
    rig.step_until("control is lost", 1000, |rig| !rig.in_control());
    driver.reports_nothing();
    rig.sim.return_supply(0);
    rig.step_until("the ring is set up again", 3000, Rig::in_control);
    assert_eq!(rig.sim.set_ups(), set_ups + 1);
    rig.steps(2);
    assert_eq!([rig.reading(AXIS), part(&rig, REFERENCED), part(&rig, POSITION)], after_a_start);
}
