//! What a combined axis makes of the commands and readings of any number of axes, without a machine.

use ethercat_frontend::combined_axis::{AxisWithOffset, combined_axis};
use ethercat_frontend::targets::FrontTarget;
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Description, Direction, Limits, Quantity, Reading, Reason,
    TargetId, TargetInfo, TargetKind, Value,
};
use proptest::prelude::*;
use proptest::sample::select;
use rstest::rstest;
use std::time::Duration;

/// One of the axes: its offset, the lowest position of its travel, how long that is, and where the axis
/// stands.
type Stated = (i32, i32, i32, i32);

/// An axis, its position and the two settings of its moves.
const TARGETS_PER_AXIS: usize = 4;
/// The places of the two settings among them.
const MOVE_SETTINGS: [usize; 2] = [2, 3];

/// Every state of an axis, the one furthest from standing ready first.
const READY_LAST: [AxisState; 6] =
    [AxisState::Error, AxisState::Homing, AxisState::Moving, AxisState::Disabled, AxisState::NotHomed, AxisState::Idle];

fn description(axes: &[Stated]) -> Description {
    let mut targets = Vec::new();
    for (number, (_, lowest, length, _)) in axes.iter().enumerate() {
        let travel = Limits::between(*lowest, lowest + length);
        let limits = vec![(Quantity::Position, travel)];
        targets.push(TargetInfo { limits, ..TargetInfo::new(format!("{number}"), TargetKind::Axis) });
        for part in ["position", "move_speed", "move_acceleration"] {
            targets.push(TargetInfo::new(format!("{number}.{part}"), TargetKind::Float));
        }
    }
    Description {
        machine: String::new(),
        simulated: true,
        boot_id: 0,
        fingerprint: 0,
        period: Duration::ZERO,
        targets,
        devices: Vec::new(),
        functions: Vec::new(),
        ring_mismatches: Vec::new(),
    }
}

fn combined(axes: &[Stated]) -> Vec<Box<dyn FrontTarget>> {
    let with_its_parts = |(number, (offset, ..)): (usize, &Stated)| {
        let axis = (number * TARGETS_PER_AXIS) as TargetId;
        let (position, move_speed, move_acceleration) = (axis + 1, axis + 2, axis + 3);
        AxisWithOffset { axis, offset: f64::from(*offset), position, move_speed, move_acceleration }
    };
    let axes: Vec<AxisWithOffset> = axes.iter().enumerate().map(with_its_parts).collect();
    let place = (axes.len() * TARGETS_PER_AXIS) as TargetId;
    combined_axis("Combined", None, &axes, place)
}

/// The readings of the axes' targets: the states, the positions, and nothing of the settings.
fn readings(axes: &[Stated], states: &[AxisState]) -> Vec<Reading> {
    let mut readings = Vec::new();
    for ((.., stands_at), state) in axes.iter().zip(states) {
        let (axis, position) = (Value::Axis(*state), Value::Float(Some(f64::from(*stands_at))));
        for value in [axis, position, Value::Float(None), Value::Float(None)] {
            readings.push(Reading { value, fresh_at: Some(1) });
        }
    }
    readings
}

fn axes() -> impl Strategy<Value = Vec<Stated>> {
    prop::collection::vec((-50..50, -100..100, 0..300, -100..100), 2..5)
}

proptest! {
    #[test]
    fn a_move_sends_every_axis_as_much_further_as_its_offset_or_none_where_one_cannot_get_there(
        axes in axes(),
        position in -200..500,
    ) {
        let to = |position: i32| {
            Value::AxisCommand(AxisCommand::MoveTo { position: position.into(), direction: None })
        };
        let machine = description(&axes);
        let lift = &combined(&axes)[0];
        let sent = lift.commands(to(position), &[], &machine);
        prop_assert_eq!(lift.info(&machine).features, [AxisFeature::Positioning]);
        let described = lift.info(&machine).limits_of(Quantity::Position).unwrap();
        prop_assert_eq!(described.contains(position.into()), sent.is_ok());
        let reaches = |(offset, lowest, length, _): &Stated| {
            (*lowest..=lowest + length).contains(&(position + offset))
        };
        let expected = match axes.iter().all(reaches) {
            true => Ok(axes
                .iter()
                .enumerate()
                .map(|(number, (offset, ..))| ((number * TARGETS_PER_AXIS) as TargetId, to(position + offset)))
                .collect()),
            false => Err(Reason::OutOfRange),
        };
        prop_assert_eq!(sent, expected);
    }

    #[test]
    fn where_every_axis_stands_at_its_offset_the_position_is_the_combined_ones(
        axes in axes(),
        position in -100..100,
    ) {
        let there: Vec<Stated> = axes.iter().map(|(offset, a, b, _)| (*offset, *a, *b, position + offset)).collect();
        let read = combined(&there)[1].reading(&readings(&there, &vec![AxisState::Idle; there.len()]));
        prop_assert_eq!(read.value, Value::Float(Some(f64::from(position))));
    }

    #[test]
    fn it_reads_the_state_furthest_from_ready_as_old_as_the_oldest_reading_and_resets_the_axes_in_a_fault(
        axes in prop::collection::vec((select(&READY_LAST), prop::option::of(0..5u64)), 2..5),
    ) {
        let (states, fresh_at): (Vec<_>, Vec<_>) = axes.into_iter().unzip();
        let axes = vec![(0, 0, 0, 0); states.len()];
        let mut readings = readings(&axes, &states);
        for (axis, fresh_at) in readings.iter_mut().step_by(TARGETS_PER_AXIS).zip(&fresh_at) {
            axis.fresh_at = *fresh_at;
        }
        let lift = &combined(&axes)[0];

        let furthest = READY_LAST.into_iter().find(|state| states.contains(state)).unwrap();
        // A reading that never was is the oldest.
        let oldest = fresh_at.into_iter().min().unwrap();
        prop_assert_eq!(lift.reading(&readings), Reading { value: Value::Axis(furthest), fresh_at: oldest });

        let reset = Value::AxisCommand(AxisCommand::ResetFault);
        let sent = lift.commands(reset, &readings, &description(&axes));
        let in_a_fault = (0..states.len()).filter(|axis| states[*axis] == AxisState::Error);
        let expected: Vec<_> = in_a_fault.map(|axis| ((axis * TARGETS_PER_AXIS) as TargetId, reset)).collect();
        match expected.is_empty() {
            true => prop_assert_eq!(sent, Err(Reason::Axis(AxisRefusal::NotFaulted))),
            false => prop_assert_eq!(sent, Ok(expected)),
        }
    }

    #[test]
    fn a_move_setting_is_written_to_every_axis_or_to_none_where_one_does_not_take_it(
        highest in prop::collection::vec(0..100i32, 2..5),
        written in 0..100i32,
    ) {
        let axes = vec![(0, 0, 0, 0); highest.len()];
        for setting in MOVE_SETTINGS {
            let of_axes: Vec<usize> = (0..axes.len()).map(|axis| axis * TARGETS_PER_AXIS + setting).collect();
            let mut machine = description(&axes);
            for (of_axis, highest) in of_axes.iter().zip(&highest) {
                machine.targets[*of_axis].limits = vec![(Quantity::Value, Limits::between(0, *highest))];
            }
            let value = Value::Float(Some(written.into()));
            let of_lift = &combined(&axes)[setting];
            let expected = match highest.iter().all(|highest| written <= *highest) {
                true => Ok(of_axes.iter().map(|of_axis| (*of_axis as TargetId, value)).collect()),
                false => Err(Reason::OutOfRange),
            };
            let described = of_lift.info(&machine).limits_of(Quantity::Value).unwrap();
            prop_assert_eq!(described.contains(written.into()), expected.is_ok());
            prop_assert_eq!(of_lift.commands(value, &[], &machine), expected);
        }
    }
}

/// The commands whose answer is the same in every state and at every position.
#[rstest]
#[case::enable(AxisCommand::Enable, true)]
#[case::disable(AxisCommand::Disable, true)]
#[case::home(AxisCommand::Home, true)]
#[case::stop(AxisCommand::Stop, true)]
#[case::a_way_round(AxisCommand::MoveTo { position: 0.0, direction: Some(Direction::Shortest) }, false)]
#[case::by_a_distance(AxisCommand::MoveBy { distance: 0.0 }, false)]
#[case::a_speed_to_follow(AxisCommand::Speed { speed: 0.0 }, false)]
#[case::a_torque_to_follow(AxisCommand::Torque { torque: 0.0 }, false)]
#[case::hold(AxisCommand::Hold, false)]
#[case::resume(AxisCommand::Resume, false)]
fn a_command_goes_to_every_axis_or_is_none_of_a_combined_axis(#[case] command: AxisCommand, #[case] is_one: bool) {
    let value = Value::AxisCommand(command);
    for number in 2..5 {
        let axes = vec![(0, 0, 0, 0); number];
        let machine = description(&axes);
        let lift = &combined(&axes)[0];
        let to_every_axis = (0..number).map(|axis| ((axis * TARGETS_PER_AXIS) as TargetId, value)).collect();
        for state in READY_LAST {
            let sent = lift.commands(value, &readings(&axes, &vec![state; number]), &machine);
            let expected = if is_one { Ok(&to_every_axis) } else { Err(&Reason::NoSuchCommand) };
            assert_eq!(sent.as_ref(), expected, "{number} axes, {state:?}");
        }
    }
}
