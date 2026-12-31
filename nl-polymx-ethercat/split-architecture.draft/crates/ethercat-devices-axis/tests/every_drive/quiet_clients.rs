//! What becomes of an axis while the clients are quiet, whatever its drive.

use crate::drives::DriveUnderTest;
use crate::machine::{AXIS, Machine, OneDrive, comes_to_rest, command, move_to, refused_by};
use ethercat_port::{AxisCommand, AxisState, Outcome, Value};
use ethercat_realtime::functions::utility::fallback;
use ethercat_testkit::Rig;
use rstest::rstest;
use std::time::Duration;

/// Clients that go quiet: an axis the fallback block lists is stopped and accepts no command until they
/// are back; any other finishes its move.
#[rstest]
#[case::listed(&[AXIS])]
#[case::not_listed(&[])]
fn an_axis_a_fallback_lists_stands_while_the_clients_are_quiet(#[case] listed: &'static [&'static str]) {
    const END: i32 = 400_000;
    let mut rig = Machine::of::<OneDrive>()
        .started_with::<OneDrive>(OneDrive::simulated(20), |config| {
            fallback(config, "Clients", Duration::from_millis(100), &[], &[], listed);
        })
        .expect("the machine starts");
    let heartbeat = |rig: &mut Rig| {
        let level = rig.reading("Clients.heartbeat").value == Value::Boolean(false);
        rig.send("Clients.heartbeat", Value::Boolean(level));
    };
    let alive_until = |rig: &mut Rig, done: fn(&Rig) -> bool| {
        for _ in 0..1000 {
            heartbeat(rig);
            rig.step();
            if done(rig) {
                return;
            }
        }
        panic!("does not come to it");
    };
    rig.send(AXIS, Value::AxisCommand(AxisCommand::Enable));
    alive_until(&mut rig, |rig| rig.axis(AXIS).state == AxisState::NotHomed);
    rig.send(AXIS, Value::AxisCommand(AxisCommand::Home));
    alive_until(&mut rig, |rig| rig.axis(AXIS).state == AxisState::Idle);
    rig.send(AXIS, Value::AxisCommand(move_to(END)));
    alive_until(&mut rig, |rig| rig.axis(AXIS).speed == 100_000);

    comes_to_rest(&mut rig);
    assert_eq!(rig.reading("Clients.alive").value, Value::Boolean(false));
    assert_eq!(rig.axis(AXIS).position == END, listed.is_empty());
    if !listed.is_empty() {
        assert_eq!(rig.axis(AXIS).target, None);
        let while_quiet = command(&mut rig, move_to(END));
        assert!(refused_by(&rig, "Clients", while_quiet), "{while_quiet:?}");
        heartbeat(&mut rig);
        let back = rig.send(AXIS, Value::AxisCommand(move_to(END)));
        alive_until(&mut rig, |rig| rig.axis(AXIS).position == END);
        assert_eq!(rig.outcome(back), Some(Outcome::Applied));
    }
}
