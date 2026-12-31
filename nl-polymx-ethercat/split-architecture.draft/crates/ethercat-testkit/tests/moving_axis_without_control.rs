//! What becomes of a moving axis when the server no longer controls the machine, on the simplest
//! drive.

mod common;

use common::simplest_drive::{Drive, Driver, MODEL, PERIOD, SPEED, START};
use ethercat_port::{AxisCommand, Command, Limits, Outcome, Quantity, Value};
use ethercat_realtime::{Config, RealtimeConfig, Signal, SimBus, start};
use ethercat_testkit::axis_rules::{self, DriveSeen};
use ethercat_testkit::{Rig, ring, wait_until_in_control};
use std::time::{Duration, Instant};

/// The axis on the drive at ring position 0, and that on the one at 1.
const AXES: [&str; 2] = ["Table", "Other"];
/// Where the moves end: some twenty seconds away.
const END: i32 = 20_000 * SPEED;

fn config() -> Config {
    let mut config = Config::new("simplest", PERIOD);
    for (position, name) in (0..).zip(AXES) {
        config.device(position, MODEL, Driver::default(), (), vec![Signal::new(name, ())]);
        let axis = config.axis(name);
        for quantity in [Quantity::Speed, Quantity::Acceleration] {
            config.limit(axis, quantity, Limits::between(1, 100));
        }
    }
    config
}

const MOVE: AxisCommand = AxisCommand::MoveTo { position: END as f64, direction: None };

/// The first axis is on its way.
fn moving() -> Rig {
    let mut rig = Rig::new(config(), ring![Drive::default(), Drive::default()]);
    rig.steps(2);
    for command in [AxisCommand::Enable, MOVE] {
        assert_eq!(rig.command(AXES[0], Value::AxisCommand(command)), Some(Outcome::Applied));
    }
    rig.steps(10);
    rig
}

fn drive<R>(rig: &Rig, seen: impl FnOnce(&mut Drive) -> R) -> R {
    rig.sim.with_device(0, seen)
}

#[test]
fn a_loss_of_control_brakes_a_moving_axis_and_switches_it_off_once_it_stands() {
    let seen = DriveSeen {
        position: 0,
        another: 1,
        powered: &|rig| drive(rig, |drive| drive.powered),
        started_by: &|outputs| outputs[0][0] & START != 0,
    };
    axis_rules::a_loss_of_control_ends_a_move(&moving, AXES[0], &seen);
}

#[test]
fn a_ring_is_set_up_again_once_and_not_before_its_axes_stand_and_leaves_them_off() {
    let mut rig = moving();
    let set_ups = rig.sim.set_ups();
    rig.sim.lose_supply(1);
    rig.step_until("control is lost", 1000, |rig| !rig.in_control());
    rig.sim.return_supply(1);
    rig.step_until("the ring is set up again", 3000, Rig::in_control);
    assert!(!drive(&rig, |drive| drive.was_cut_off));
    rig.steps(3000);
    assert_eq!(rig.sim.set_ups(), set_ups + 1);
    assert_eq!(rig.sim.outputs(0)[0], 0);
}

#[test]
fn a_cycle_that_is_stopped_ends_once_its_moving_axis_was_braked_and_switched_off() {
    let (bus, sim) = SimBus::with_ring(ring![Drive::default(), Drive::default()], PERIOD);
    let (mut port, cycle) = start(config(), bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    let target = port.description.target(AXES[0]).unwrap();
    for (id, command) in [(1, AxisCommand::Enable), (2, MOVE)] {
        port.commands.submit(Command { id, target, value: Value::AxisCommand(command) }).unwrap();
    }
    let until = Instant::now() + Duration::from_secs(2);
    while sim.with_device(0, |drive: &mut Drive| drive.speed) == 0 {
        assert!(Instant::now() < until, "the axis never moved");
        port.updates.wait().unwrap();
    }
    cycle.stop();
    cycle.join();
    let ended = sim.with_device(0, |drive: &mut Drive| (drive.powered, drive.was_cut_off, drive.position < END));
    assert_eq!(ended, (false, false, true));
}
