//! What the machine states of speeds, accelerations and the homing, the same behind every drive:
//! the axis moves by it in the machine's units, or the machine does not start.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use crate::machine::{AXIS, Machine, PERIOD};
use ethercat_port::{AxisCommand, AxisState, Outcome, Value, axis_part};
use ethercat_realtime::{Homing, HomingMethod, StartError};
use ethercat_testkit::{Rig, ring};
use proptest::prelude::*;
use rstest::rstest;
use std::cell::RefCell;
use std::collections::HashSet;
use std::mem::discriminant;

/// Enough for the axis to come to every speed of the run.
const HOMING_PERIODS: u32 = 200;
const TRAVEL: f64 = 1_000_000.0;
/// What a drive's own steps of a speed and an acceleration, and whole numbers, may make of a speed.
const ROUNDING: f64 = 2.0;

/// The machine with its axis switched on, or why it is refused before the ring is touched.
fn switched_on<D: DriveUnderTest>(machine: &Machine) -> Result<Rig, String> {
    let travel = format!("signal.Axis.limits.position = {{ min = -{TRAVEL}, max = {TRAVEL} }}");
    let machine = machine.clone().with(&travel);
    let mut rig = match machine.started::<D>(ring![D::simulated(HOMING_PERIODS)]) {
        Ok(rig) => rig,
        Err(StartError::Config(problems)) => return Err(problems.join("; ")),
        Err(error) => panic!("the drive refuses what the driver does not: {error}"),
    };
    commanded(&mut rig, AxisCommand::Enable);
    rig.step_until("the axis is on", 100, |rig| rig.axis(AXIS).state == AxisState::NotHomed);
    Ok(rig)
}

fn commanded(rig: &mut Rig, command: AxisCommand) {
    assert_eq!(rig.command(AXIS, Value::AxisCommand(command)), Some(Outcome::Applied), "{command:?}");
}

/// The speed in each period until the axis stands, from the last before it moves.
fn speeds_until_it_stands(rig: &mut Rig) -> Vec<f64> {
    let speed = |rig: &Rig| f64::from(rig.axis(AXIS).speed).abs();
    let mut last = speed(rig);
    for _ in 0..20 {
        if speed(rig) == 0.0 {
            last = 0.0;
            rig.step();
        }
    }
    let mut speeds = vec![last];
    while speed(rig) > 0.0 {
        speeds.push(speed(rig));
        assert!(speeds.len() < 3000, "the axis does not come to stand");
        rig.step();
    }
    speeds
}

fn is_speed(shown: f64, stated: f64) -> bool {
    (shown - stated).abs() <= ROUNDING
}

fn is_acceleration(shown: f64, stated: f64) -> bool {
    is_speed(shown * PERIOD.as_secs_f64(), stated * PERIOD.as_secs_f64())
}

/// The speeds that last.
fn kept(speeds: &[f64]) -> Vec<f64> {
    let lasts = |of: &&[f64]| of[0] > 0.0 && of[0] == of[1] && of[1] == of[2];
    let mut kept: Vec<f64> = speeds.windows(3).filter(lasts).map(|of| of[0]).collect();
    kept.dedup();
    kept
}

/// The most the speed changes, per second squared.
fn steepest(speeds: &[f64]) -> f64 {
    speeds.windows(2).map(|of| (of[1] - of[0]).abs()).fold(0.0, f64::max) / PERIOD.as_secs_f64()
}

fn any_side() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["negative", "positive"])
}

fn any_reference() -> impl Strategy<Value = String> {
    (prop::sample::select(vec!["index_pulse", "passing"]), any_side())
        .prop_map(|(kind, side)| format!("{{ {kind} = '{side}' }}"))
}

/// As the machine file states it.
fn any_method() -> impl Strategy<Value = String> {
    let at_an_end = |method: &'static str| {
        (any_side(), any::<bool>())
            .prop_map(move |(at, pulse)| format!("{{ {method} = {{ at = '{at}', at_index_pulse = {pulse} }} }}"))
    };
    prop_oneof![
        1 => Just("'here'".to_owned()),
        1 => any_side().prop_map(|towards| format!("{{ index_pulse = {{ towards = '{towards}' }} }}")),
        2 => at_an_end("limit_switch"),
        2 => at_an_end("stop"),
        2 => (any_side(), any_reference()).prop_map(|(on_side, reference)| {
            format!("{{ home_switch_to_end = {{ on_side = '{on_side}', reference = {reference} }} }}")
        }),
        4 => (any_side(), any_side(), any_reference()).prop_map(|(towards, end, reference)| {
            let ends = format!("search_towards = '{towards}', stretch_end = '{end}'");
            format!("{{ home_switch_in_travel = {{ {ends}, reference = {reference} }} }}")
        }),
        4 => (-20i8..0).prop_map(|number| format!("{{ drive_specific = {number} }}")),
    ]
}

prop_compose! {
    /// As the machine file states it.
    fn any_homing()(
        method in any_method(),
        switch_speed in 20_000u32..=100_000,
        zero_speed in prop::option::of(1_000u32..=10_000),
        acceleration in prop::option::weighted(0.8, prop_oneof![1 => 1u32..=40, 4 => 400_000u32..=900_000]),
    ) -> toml::Table {
        let zero_speed = zero_speed.map(|speed| format!("zero_speed = {speed}"));
        let acceleration = acceleration.map(|acceleration| format!("acceleration = {acceleration}"));
        let needed = format!("method = {method}\nswitch_speed = {switch_speed}");
        let lines = [Some(needed), zero_speed, acceleration].into_iter().flatten().collect::<Vec<_>>();
        lines.join("\n").parse().expect("a homing in the file's form")
    }
}

/// Whatever homing the machine states, and whatever it states is wired: it does not start, or the
/// axis homes at the stated speeds and acceleration and has its reference. The drive makes every kind it has.
#[rstest]
fn a_homing_is_made_as_stated_or_refused_before_the_start<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let config = ProptestConfig { cases: 3000, failure_persistence: None, ..ProptestConfig::default() };
    let made = RefCell::new(HashSet::new());
    let used = D::USED_BY_HOMINGS;
    let machine = Machine::of::<D>().with("signal.Axis.limits.acceleration.max = 1_000_000");
    let machine =
        used.iter().fold(machine, |machine, line| machine.with(line).without(line.split(" = ").next().unwrap()));
    proptest!(config, |(in_the_file in any_homing(), stated in prop::sample::subsequence(used, 0..=used.len()))| {
        let machine = machine.clone().stating("signal.Axis.homing", &in_the_file);
        let machine = stated.into_iter().fold(machine, |machine, line| machine.with(line));
        let Ok(mut rig) = switched_on::<D>(&machine) else { return Ok(()) };
        let homing: Homing = in_the_file.try_into().expect("a homing that a machine started with");
        made.borrow_mut().insert(discriminant(&homing.method));
        commanded(&mut rig, AxisCommand::Home);
        rig.step_until("the homing begins", 20, |rig| rig.axis(AXIS).state == AxisState::Homing);
        let speeds = speeds_until_it_stands(&mut rig);
        rig.steps(HOMING_PERIODS as usize + 20);
        prop_assert!(rig.axis(AXIS).referenced, "no reference");
        if homing.method == HomingMethod::Here {
            prop_assert_eq!(speeds, [0.0]);
        } else if homing.acceleration.is_none_or(|acceleration| acceleration > 1_000.0) {
            let kept = kept(&speeds);
            prop_assert!(is_speed(kept[0], homing.switch_speed), "the switch is searched at {}", kept[0]);
            if let Some(stated) = homing.zero_speed {
                prop_assert!(is_speed(kept[kept.len() - 1], stated), "the reference is searched at {kept:?}");
            }
            if let Some(stated) = homing.acceleration {
                prop_assert!(is_acceleration(steepest(&speeds), stated), "gains {}", steepest(&speeds));
            }
        }
    });
    assert_eq!(made.borrow().len(), D::KINDS_OF_HOMING, "a kind of method the drive has is always refused");
}

/// A move has the speed and the acceleration that are set for it. A stop brakes a move at that
/// acceleration, and any other motion at the highest.
#[rstest]
fn an_axis_moves_and_brakes_at_the_stated_rates<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let config = ProptestConfig { cases: 100, failure_persistence: None, ..ProptestConfig::default() };
    proptest!(config, |(
        speed in 20_000u32..=100_000,
        highest_acceleration in 400_000u32..=900_000,
        part in 0.3f64..=1.0,
    )| {
        let (speed, highest) = (f64::from(speed), f64::from(highest_acceleration));
        let acceleration = (highest * part).floor();
        let machine = Machine::of::<D>().stating("signal.Axis.limits.acceleration.max", highest);
        let mut rig = switched_on::<D>(&machine).expect("the machine starts");
        commanded(&mut rig, AxisCommand::Home);
        rig.step_until("the axis is homed", 400, |rig| rig.axis(AXIS).state == AxisState::Idle);
        for (setting, rate) in [(axis_part::MOVE_SPEED, speed), (axis_part::MOVE_ACCELERATION, acceleration)] {
            rig.send(&format!("{AXIS}.{setting}"), Value::Float(Some(rate)));
        }
        for (motion, brakes_at) in [
            (AxisCommand::MoveTo { position: TRAVEL, direction: None }, acceleration),
            (AxisCommand::Home, highest),
        ] {
            commanded(&mut rig, motion);
            let mut speeds = Vec::new();
            for _ in 0..120 {
                speeds.push(f64::from(rig.axis(AXIS).speed).abs());
                rig.step();
            }
            if motion != AxisCommand::Home {
                prop_assert!(is_speed(kept(&speeds)[0], speed), "moves at {}", kept(&speeds)[0]);
                prop_assert!(is_acceleration(steepest(&speeds), acceleration), "gains {}", steepest(&speeds));
            }
            commanded(&mut rig, AxisCommand::Stop);
            let braking = speeds_until_it_stands(&mut rig);
            prop_assert!(is_acceleration(steepest(&braking), brakes_at), "{motion:?}: brakes at {}", steepest(&braking));
            rig.steps(5);
        }
    });
}
