//! What the machine states of speeds, accelerations and the homing, the same behind every drive:
//! the axis moves by it in the machine's units, or the machine does not start.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use crate::machine::{AXIS, Machine, PERIOD, comes_to_rest, commanded};
use ethercat_port::{AxisCommand, AxisState, Outcome, Value, axis_part};
use ethercat_realtime::{Homing, HomingMethod, StartError};
use ethercat_testkit::Rig;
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
    let mut rig = match machine.started::<D>(D::simulated(HOMING_PERIODS)) {
        Ok(rig) => rig,
        Err(StartError::Config(problems)) => return Err(problems.join("; ")),
        Err(error) => panic!("the drive refuses what the driver does not: {error}"),
    };
    commanded(&mut rig, AxisCommand::Enable);
    rig.step_until("the axis is on", 100, |rig| rig.axis(AXIS).state == AxisState::NotHomed);
    Ok(rig)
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
    let config = ProptestConfig { cases: 3000, ..ProptestConfig::default() };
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

prop_compose! {
    /// The speed and the acceleration written for a move.
    fn any_rates()(speed in 20_000u32..=100_000, acceleration in 150_000u32..=400_000) -> (f64, f64) {
        (speed.into(), acceleration.into())
    }
}

/// A move has the speed and the acceleration last written before it, and the highest there are
/// before anything is written, also in place of a move under way. A stop brakes a move at that acceleration,
/// and any other motion at the highest.
#[rstest]
fn an_axis_moves_and_brakes_at_the_stated_rates<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    const FOLLOWED: f64 = 60_000.0;
    let to_the_end = AxisCommand::MoveTo { position: TRAVEL, direction: None };
    let motions =
        prop::sample::select(vec![to_the_end, to_the_end, AxisCommand::Home, AxisCommand::Speed { speed: FOLLOWED }]);
    let config = ProptestConfig { cases: 100, ..ProptestConfig::default() };
    proptest!(config, |(
        highest_acceleration in 400_000u32..=900_000,
        motions in prop::collection::vec((motions, any_rates(), any::<bool>()), 1..=3),
    )| {
        let highest = f64::from(highest_acceleration);
        let machine = Machine::of::<D>().stating("signal.Axis.limits.acceleration.max", highest);
        let mut rig = switched_on::<D>(&machine).expect("the machine starts");
        commanded(&mut rig, AxisCommand::Home);
        comes_to_rest(&mut rig);
        let (mut speed, mut acceleration) = (100_000.0, highest);
        for (motion, next, replaced) in motions {
            commanded(&mut rig, motion);
            let mut speeds = Vec::new();
            for period in 0..120 {
                speeds.push(f64::from(rig.axis(AXIS).speed).abs());
                if period == 10 {
                    for (setting, rate) in [(axis_part::MOVE_SPEED, next.0), (axis_part::MOVE_ACCELERATION, next.1)] {
                        rig.send(&format!("{AXIS}.{setting}"), Value::Float(Some(rate)));
                    }
                }
                rig.step();
            }
            if motion == to_the_end {
                prop_assert!(kept(&speeds).iter().all(|kept| is_speed(*kept, speed)), "moves at {:?}", kept(&speeds));
                prop_assert!(is_acceleration(steepest(&speeds), acceleration), "gains {}", steepest(&speeds));
                if replaced {
                    commanded(&mut rig, motion);
                    rig.steps(AT_ITS_SPEED_WITHIN);
                    prop_assert!(is_speed(f64::from(rig.axis(AXIS).speed).abs(), next.0), "goes on at the speed before");
                    acceleration = next.1;
                }
            }
            commanded(&mut rig, AxisCommand::Stop);
            let braking = speeds_until_it_stands(&mut rig);
            let brakes_at = if motion == to_the_end { acceleration } else { highest };
            prop_assert!(is_acceleration(steepest(&braking), brakes_at), "{motion:?}: brakes at {}", steepest(&braking));
            rig.steps(5);
            (speed, acceleration) = next;
            if motion == AxisCommand::Home {
                commanded(&mut rig, AxisCommand::Home);
                comes_to_rest(&mut rig);
            }
        }
    });
}

/// More periods than an axis takes from one speed to any other.
const AT_ITS_SPEED_WITHIN: usize = 80;

fn any_followed() -> impl Strategy<Value = AxisCommand> {
    prop_oneof![
        4 => (-100_000i32..=100_000).prop_map(|speed| AxisCommand::Speed { speed: speed.into() }),
        1 => Just(AxisCommand::Speed { speed: 0.0 }),
        2 => (20i32..=50, any::<bool>())
            .prop_map(|(torque, back)| AxisCommand::Torque { torque: f64::from(if back { -torque } else { torque }) }),
    ]
}

/// An axis goes straight from what it followed to the next, without braking in between, and follows that until
/// another comes, also a speed of zero, and also where one comes in every period.
#[rstest]
fn an_axis_follows_the_last_speed_or_torque<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let config = ProptestConfig { cases: 100, ..ProptestConfig::default() };
    let machine = Machine::of::<D>().without("signal.Axis.limits.position");
    proptest!(config, |(followed in prop::collection::vec((any_followed(), any::<bool>()), 1..=6))| {
        let mut rig = machine.homed::<D>();
        let mut pushed = false;
        for (follow, for_a_period) in followed {
            let speed = |rig: &Rig| f64::from(rig.axis(AXIS).speed);
            let from = speed(&rig);
            let sent = rig.send(AXIS, Value::AxisCommand(follow));
            rig.step();
            if for_a_period {
                pushed = true;
                continue;
            }
            rig.step();
            prop_assert_eq!(rig.outcome(sent), Some(Outcome::Applied));
            match follow {
                AxisCommand::Speed { speed: wanted } => {
                    // A torque goes on for some periods more.
                    let room = if pushed { 20_000.0 } else { ROUNDING };
                    let between = from.min(wanted) - room..=from.max(wanted) + room;
                    for period in 0.. {
                        prop_assert!(between.contains(&speed(&rig)), "from {from} to {wanted} by {}", speed(&rig));
                        prop_assert!(period < AT_ITS_SPEED_WITHIN, "goes at {}", speed(&rig));
                        if is_speed(speed(&rig), wanted) {
                            break;
                        }
                        rig.step();
                    }
                    rig.steps(10);
                    prop_assert!(is_speed(speed(&rig), wanted), "goes on at {}", speed(&rig));
                }
                AxisCommand::Torque { torque } => {
                    rig.steps(8);
                    for _ in 0..10 {
                        let before = speed(&rig);
                        rig.step();
                        prop_assert!((speed(&rig) - before) * torque > 0.0, "from {before} to {}", speed(&rig));
                    }
                    let shown = rig.axis(AXIS).torque;
                    prop_assert!(shown.is_none_or(|shown| f64::from(shown) == torque), "{shown:?}");
                }
                _ => unreachable!("neither a speed nor a torque"),
            }
            pushed = matches!(follow, AxisCommand::Torque { .. });
            prop_assert_eq!(rig.axis(AXIS).state, AxisState::Moving);
            prop_assert_eq!(rig.axis(AXIS).target, None);
        }
        commanded(&mut rig, AxisCommand::Stop);
        comes_to_rest(&mut rig);
        prop_assert_eq!(rig.axis(AXIS).state, AxisState::Idle);
    });
}
