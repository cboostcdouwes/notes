//! What an axis does while exchanges fail, and what its drive is sent first once they work again.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use crate::machine::{
    AT, AXIS, BESIDE, Machine, OneDrive, comes_to_rest, command, commanded, controlword, goes, move_to,
};
use ethercat_port::axis_part::*;
use ethercat_port::{AxisCommand, NotReached, Outcome, Reason, Value};
use ethercat_realtime::DisableWhileMoving::AtOnce;
use ethercat_testkit::Rig;
use rstest::rstest;

const NOT_REACHED: Outcome = Outcome::Rejected(Reason::DevicesNotReached(NotReached::NoFrame));

/// A stop or a disable is accepted while exchanges fail, and the first that works carries it: the drive
/// is not started by it any more, however far the motion had come.
#[rstest]
fn a_stop_or_a_disable_overtakes_what_the_drive_was_not_sent<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
    #[values(move_to(400_000), AxisCommand::Home)] starts: AxisCommand,
    #[values(AxisCommand::Stop, AxisCommand::Disable)] ends: AxisCommand,
) {
    const START: u16 = 1 << 4;
    /// Without the bits that switch the power stage on or keep it on.
    const OFF: [u16; 2] = [0x00, 0x06];
    // Until long after the drive began.
    for later in 1..15 {
        let mut rig = Machine::of::<D>().disabling_in_motion(AtOnce).homed::<D>();
        rig.send(AXIS, Value::AxisCommand(starts));
        rig.steps(later);
        rig.sim.set_failing(true);
        rig.step();
        let moves = rig.axis(AXIS).speed != 0;
        assert_eq!(command(&mut rig, move_to(100_000)), Some(NOT_REACHED), "{later}");
        let ended = rig.send(AXIS, Value::AxisCommand(ends));
        rig.steps(3);
        assert_eq!(rig.outcome(ended), None, "{later}");
        rig.sim.record();
        rig.sim.set_failing(false);
        rig.steps(15);
        assert_eq!(rig.outcome(ended), Some(Outcome::Applied), "{later}");
        let sent: Vec<u16> = rig.sim.recorded().iter().map(|images| controlword(&images[usize::from(AT)])).collect();
        assert!(sent.iter().all(|word| word & START == 0), "{later}: {sent:04x?}");
        match ends {
            AxisCommand::Disable => assert!(OFF.contains(&sent[0]), "{later}: {sent:04x?}"),
            _ => assert!(!moves || D::asks_to_stand(sent[0]), "{later}: {sent:04x?}"),
        }
        let powered = rig.sim.with_device(AT, |drive: &mut D::Simulated| D::powered(drive));
        assert_eq!(powered, ends == AxisCommand::Stop, "{later}");
        comes_to_rest(&mut rig);
        let stands_at = rig.axis(AXIS).position;
        rig.steps(50);
        assert_eq!(rig.axis(AXIS).position, stands_at, "{later}");
    }
}

/// Of stops sent in every period one waits, until control is lost, and then one more: other commands
/// are still answered.
#[test]
fn stops_sent_again_and_again_while_exchanges_fail_keep_no_other_command_waiting() {
    let mut rig = Machine::of::<OneDrive>().homed::<OneDrive>();
    rig.sim.set_failing(true);
    rig.step();
    let first = rig.send(AXIS, Value::AxisCommand(AxisCommand::Stop));
    rig.step();
    let mut waiting = Vec::new();
    for _ in 0..5_000 {
        let again = rig.send(AXIS, Value::AxisCommand(AxisCommand::Stop));
        rig.step();
        match rig.outcome(again) {
            None => waiting.push(again),
            refused => assert_eq!(refused, Some(NOT_REACHED)),
        }
    }
    assert_eq!(rig.command(BESIDE, Value::Boolean(true)), Some(Outcome::Applied));
    assert_eq!(rig.outcome(first), Some(NOT_REACHED));
    let [last] = waiting[..] else { panic!("{} wait", waiting.len()) };
    rig.sim.set_failing(false);
    rig.steps(2);
    assert_eq!(rig.outcome(last), Some(Outcome::Applied));
}

/// What an axis reads stays as it was, and as old as it was; so does what the drive is sent.
#[rstest]
fn failed_exchanges_leave_the_readings_and_the_outputs_as_they_were<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
) {
    let mut rig = Machine::of::<D>().homed::<D>();
    commanded(&mut rig, AxisCommand::Speed { speed: 50_000.0 });
    goes(&mut rig, 50_000);
    rig.steps(5);
    let readings = |rig: &Rig| {
        let parts = [POSITION, SPEED, TORQUE, MOVE_END, HELD, FAULT_CODE, SAFE_TORQUE_OFF, REFERENCED];
        (rig.reading(AXIS), parts.map(|part| rig.reading(&format!("{AXIS}.{part}"))))
    };
    let (before, sent) = (readings(&rig), rig.sim.outputs(AT));
    rig.sim.set_failing(true);
    rig.steps(4);
    assert_eq!(readings(&rig), before);
    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(rig.sim.outputs(AT), sent);
}
