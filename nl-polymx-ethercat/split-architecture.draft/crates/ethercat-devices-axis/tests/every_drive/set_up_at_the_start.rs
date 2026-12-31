//! What a drive holds after the start by what its machine states, and what a start makes of a drive that
//! refuses it. Which objects those are is each drive's: the tables are in its file in `drives`.

use crate::drives::DriveUnderTest;
use crate::machine::{AT, AXIS, Change, Machine, command, commanded};
use ethercat_port::{AxisCommand, AxisRefusal, AxisState, Outcome, Reason};
use ethercat_realtime::StartError;

/// An object, by its index and subindex.
pub type Object = (u16, u8);

/// Of each object what the start wrote to it last, or `None` where it wrote nothing.
#[track_caller]
pub fn is_written<D: DriveUnderTest>(changes: &[Change], objects: &[(Object, Option<i64>)]) {
    let machine = changes.iter().fold(Machine::of::<D>(), |machine, change| machine.changed(*change));
    let (built, sim) = machine.built::<D>(D::simulated(20));
    assert!(built.is_ok(), "{built:?}");
    let writes = sim.sdo_writes();
    for (object, value) in objects {
        let to_it = writes.iter().rev().find(|(at, index, sub, ..)| *at == AT && (*index, *sub) == *object);
        let holds = |bytes: &[u8], value: i64| bytes == &value.to_le_bytes()[..bytes.len()];
        let as_stated = match (to_it, value) {
            (Some((.., bytes, _)), Some(value)) => holds(bytes, *value),
            (written, value) => written.is_none() && value.is_none(),
        };
        assert!(as_stated, "{object:x?}: {:?}, not {value:?}", to_it.map(|(.., bytes, _)| bytes));
    }
}

/// What a start makes of a drive that does not take a setting.
#[derive(Debug, Clone, Copy)]
pub enum Then {
    /// It stops, and names the drive.
    NoStart,
    /// The axis is switched on, and no command moves it.
    NoMotion,
}

#[track_caller]
pub fn a_start_with<D: DriveUnderTest>(change: Option<Change>, prepare: impl FnOnce(&mut D::Simulated), then: Then) {
    let machine = change.into_iter().fold(Machine::of::<D>(), Machine::changed);
    let mut drive = D::simulated(20);
    prepare(&mut drive);
    match (then, machine.started::<D>(drive)) {
        (Then::NoStart, Err(StartError::Bus(why))) => assert!(why.contains(&format!("position {AT}")), "{why}"),
        (Then::NoMotion, Ok(mut rig)) => {
            commanded(&mut rig, AxisCommand::Enable);
            rig.step_until("the axis is on", 100, |rig| rig.axis(AXIS).state == AxisState::NotHomed);
            let unverified = Outcome::Rejected(Reason::Axis(AxisRefusal::SetupUnverified));
            assert_eq!(command(&mut rig, AxisCommand::Home), Some(unverified));
        }
        (_, Ok(_)) => panic!("it starts"),
        (_, Err(error)) => panic!("{error}"),
    }
}
