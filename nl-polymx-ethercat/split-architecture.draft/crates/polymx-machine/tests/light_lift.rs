//! What the light lift makes of the commands and readings of its two lights, without a machine.

use ethercat_frontend::targets::FrontTarget;
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Description, Direction, Limits, Outcome, Quantity, Reading,
    Reason, TargetId, TargetInfo, TargetKind, Value,
};
use polymx_machine::light_lift::{Light, light_lift_of};
use proptest::prelude::*;
use proptest::sample::select;
use rstest::rstest;
use std::time::Duration;

/// The numbers of the lights' own targets, before the lift's.
const LIGHTS: [Light; 2] = [
    Light { axis: 0, position: 1, move_speed: 2, move_acceleration: 3 },
    Light { axis: 4, position: 5, move_speed: 6, move_acceleration: 7 },
];
const TARGETS_OF_THE_LIGHTS: usize = 8;

/// Every state of an axis, the one furthest from standing ready first.
const READY_LAST: [AxisState; 6] =
    [AxisState::Error, AxisState::Homing, AxisState::Moving, AxisState::Disabled, AxisState::NotHomed, AxisState::Idle];

/// The lift's own targets: the axis, its height, its speed and its acceleration.
fn lift(second_higher_by: i32) -> Vec<Box<dyn FrontTarget>> {
    light_lift_of(LIGHTS, second_higher_by.into(), TARGETS_OF_THE_LIGHTS as TargetId)
}

/// The lights as the machine describes them, with these limits on these targets.
fn description(limited: &[(TargetId, Quantity, Limits)]) -> Description {
    let mut targets: Vec<TargetInfo> =
        (0..TARGETS_OF_THE_LIGHTS).map(|number| TargetInfo::new(format!("{number}"), TargetKind::Float)).collect();
    for (target, quantity, limits) in limited {
        targets[usize::from(*target)].limits = vec![(*quantity, *limits)];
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

/// The readings of the lights' targets: the states, each with its age, and the positions.
fn readings(states: [(AxisState, Option<u64>); 2], positions: [f64; 2]) -> Vec<Reading> {
    let mut readings = vec![Reading { value: Value::Float(None), fresh_at: Some(1) }; TARGETS_OF_THE_LIGHTS];
    for ((light, (state, fresh_at)), position) in LIGHTS.iter().zip(states).zip(positions) {
        readings[usize::from(light.axis)] = Reading { value: Value::Axis(state), fresh_at };
        readings[usize::from(light.position)].value = Value::Float(Some(position));
    }
    readings
}

fn to(position: i32) -> Value {
    Value::AxisCommand(AxisCommand::MoveTo { position: position.into(), direction: None })
}

proptest! {
    #[test]
    fn a_move_sends_the_second_light_higher_or_neither_where_one_cannot_get_there(
        travels in prop::array::uniform2((-100..100, 0..300)),
        second_higher_by in -50..50,
        height in -200..500,
    ) {
        let limits = |(lowest, length)| Limits::between(lowest, lowest + length);
        let limited = |light: usize| (LIGHTS[light].axis, Quantity::Position, limits(travels[light]));
        let machine = description(&[limited(0), limited(1)]);
        let axis = &lift(second_higher_by)[0];
        let sent = axis.commands(to(height), &[], &machine);

        let heights = [height, height + second_higher_by];
        let reaches = |((lowest, length), height): ((i32, i32), i32)| (lowest..=lowest + length).contains(&height);
        let expected = match travels.into_iter().zip(heights).all(reaches) {
            true => Ok(LIGHTS.iter().zip(heights).map(|(light, height)| (light.axis, to(height))).collect()),
            false => Err(Reason::OutOfRange),
        };
        prop_assert_eq!(axis.info(&machine).features, [AxisFeature::Positioning]);
        let described = axis.info(&machine).limits_of(Quantity::Position).unwrap();
        prop_assert_eq!(described.contains(height.into()), expected.is_ok());
        prop_assert_eq!(sent, expected);
    }

    #[test]
    fn it_reads_the_first_lights_height_and_the_state_furthest_from_ready_as_old_as_the_oldest_reading(
        states in prop::array::uniform2((select(&READY_LAST), prop::option::of(0..5u64))),
        positions in prop::array::uniform2(-100.0..100.0),
        second_higher_by in -50..50,
    ) {
        let readings = readings(states, positions);
        let lift = lift(second_higher_by);
        prop_assert_eq!(lift[1].reading(&readings).value, Value::Float(Some(positions[0])));

        let furthest = READY_LAST.into_iter().find(|state| states.iter().any(|(of, _)| of == state)).unwrap();
        // A reading that never was is the oldest.
        let oldest = states[0].1.min(states[1].1);
        prop_assert_eq!(lift[0].reading(&readings), Reading { value: Value::Axis(furthest), fresh_at: oldest });

        let reset = Value::AxisCommand(AxisCommand::ResetFault);
        let faulted = LIGHTS.iter().zip(states).filter(|(_, (state, _))| *state == AxisState::Error);
        let expected: Vec<_> = faulted.map(|(light, _)| (light.axis, reset)).collect();
        let sent = lift[0].commands(reset, &readings, &description(&[]));
        match expected.is_empty() {
            true => prop_assert_eq!(sent, Err(Reason::Axis(AxisRefusal::NotFaulted))),
            false => prop_assert_eq!(sent, Ok(expected)),
        }
    }

    #[test]
    fn the_light_that_accepted_a_command_the_other_refused_is_stopped_and_no_other_is(
        accepted in prop::array::uniform2(any::<bool>()),
    ) {
        let outcome = |accepted| match accepted {
            true => Outcome::Applied,
            false => Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)),
        };
        let came_of: Vec<_> = LIGHTS.iter().zip(accepted).map(|(light, accepted)| (light.axis, outcome(accepted))).collect();
        let stop = Value::AxisCommand(AxisCommand::Stop);
        let expected: Vec<_> =
            LIGHTS.iter().zip(accepted).filter(|(_, accepted)| *accepted).map(|(light, _)| (light.axis, stop)).collect();
        prop_assert_eq!(lift(0)[0].after_a_rejection(to(0), &came_of), expected);
    }

    #[test]
    fn a_move_setting_is_written_to_both_lights_or_to_neither_where_one_does_not_take_it(
        highest in prop::array::uniform2(0..100i32),
        written in 0..100i32,
    ) {
        let settings = [LIGHTS.map(|light| light.move_speed), LIGHTS.map(|light| light.move_acceleration)];
        for (of_lift, of_lights) in lift(0)[2..].iter().zip(settings) {
            let limited = |light: usize| (of_lights[light], Quantity::Value, Limits::between(0, highest[light]));
            let machine = description(&[limited(0), limited(1)]);
            let value = Value::Float(Some(written.into()));
            let expected = match highest.iter().all(|highest| written <= *highest) {
                true => Ok(of_lights.map(|setting| (setting, value)).into()),
                false => Err(Reason::OutOfRange),
            };
            let described = of_lift.info(&machine).limits_of(Quantity::Value).unwrap();
            prop_assert_eq!(described.contains(written.into()), expected.is_ok());
            prop_assert_eq!(of_lift.commands(value, &[], &machine), expected);
        }
    }
}

/// The commands whose answer is the same in every state and at every height.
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
fn a_command_goes_to_both_lights_or_is_none_of_a_lift(#[case] command: AxisCommand, #[case] is_one: bool) {
    let value = Value::AxisCommand(command);
    let expected = match is_one {
        true => Ok(LIGHTS.map(|light| (light.axis, value)).into()),
        false => Err(Reason::NoSuchCommand),
    };
    for state in READY_LAST {
        let sent = lift(0)[0].commands(value, &readings([(state, Some(1)); 2], [0.0; 2]), &description(&[]));
        assert_eq!(sent, expected, "{state:?}");
    }
}
