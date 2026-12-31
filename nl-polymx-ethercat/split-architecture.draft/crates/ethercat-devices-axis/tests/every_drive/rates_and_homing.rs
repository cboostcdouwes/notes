//! What the machine states of speeds, accelerations and the homing, the same behind every drive:
//! the axis moves by it in the machine's units, or the machine does not start.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use ethercat_port::{AxisCommand, AxisState, Limits, Outcome, Quantity, Value, axis_part};
use ethercat_realtime::SwitchReference::{self, IndexPulse, Passing};
use ethercat_realtime::{AxisSetup, Homing, HomingMethod, Side, StartError};
use ethercat_testkit::{Rig, ring};
use proptest::prelude::*;
use rstest::rstest;
use std::cell::RefCell;
use std::collections::HashSet;
use std::mem::discriminant;

const AXIS: &str = "Axis";
const PERIOD: f64 = 0.01;
/// Enough for the axis to come to every speed of the run.
const HOMING_PERIODS: u32 = 200;
const TRAVEL: f64 = 1_000_000.0;
/// What a drive's own steps of a speed and an acceleration, and whole numbers, may make of a speed.
const ROUNDING: f64 = 2.0;

struct Stated<'a> {
    of_device: &'a [&'a str],
    of_signal: &'a [&'a str],
    setup: AxisSetup,
    highest_speed: f64,
    highest_acceleration: f64,
}

/// The machine with one axis, switched on, or why it is refused before the ring is touched.
fn started<D: DriveUnderTest>(stated: Stated) -> Result<Rig, String> {
    let machine = format!(
        "machine = \"one axis\"\nperiod_us = {}\n\n[[device]]\nposition = 0\n{}\n{}\n\n\
         [signal.{AXIS}]\ndevice = 0\nkind = \"axis\"\n{}\n",
        PERIOD * 1e6,
        D::DEVICE,
        stated.of_device.join("\n"),
        stated.of_signal.join("\n"),
    );
    let mut config = ethercat_machine_file::config(&machine, &D::families()).map_err(|error| error.to_string())?;
    let axis = config.axis(AXIS);
    config.configure(axis, stated.setup);
    let up_to = |max| Limits { min: None, max: Some(max) };
    config.limit(axis, Quantity::Position, Limits { min: Some(-TRAVEL), max: Some(TRAVEL) });
    config.limit(axis, Quantity::Speed, up_to(stated.highest_speed));
    config.limit(axis, Quantity::Acceleration, up_to(stated.highest_acceleration));
    let mut rig = match Rig::start(config, ring![D::simulated(HOMING_PERIODS)]) {
        Ok(rig) => rig,
        Err(StartError::Config(problems)) => return Err(problems.join("; ")),
        Err(error) => panic!("the drive refuses what the driver does not: {error}"),
    };
    rig.steps(2);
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
    is_speed(shown * PERIOD, stated * PERIOD)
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
    speeds.windows(2).map(|of| (of[1] - of[0]).abs()).fold(0.0, f64::max) / PERIOD
}

fn any_side() -> impl Strategy<Value = Side> {
    prop::sample::select(vec![Side::Negative, Side::Positive])
}

fn any_reference() -> impl Strategy<Value = SwitchReference> {
    (any_side(), any::<bool>()).prop_map(|(side, at_pulse)| if at_pulse { IndexPulse(side) } else { Passing(side) })
}

fn any_method() -> impl Strategy<Value = HomingMethod> {
    prop_oneof![
        1 => Just(HomingMethod::Here),
        1 => any_side().prop_map(|towards| HomingMethod::IndexPulse { towards }),
        2 => (any_side(), any::<bool>()).prop_map(|(at, at_index_pulse)| HomingMethod::LimitSwitch { at, at_index_pulse }),
        2 => (any_side(), any::<bool>()).prop_map(|(at, at_index_pulse)| HomingMethod::Stop { at, at_index_pulse }),
        2 => (any_side(), any_reference())
            .prop_map(|(on_side, reference)| HomingMethod::HomeSwitchToEnd { on_side, reference }),
        4 => (any_side(), any_side(), any_reference()).prop_map(|(search_towards, stretch_end, reference)| {
            HomingMethod::HomeSwitchInTravel { search_towards, stretch_end, reference }
        }),
        4 => (-20i8..0).prop_map(HomingMethod::DriveSpecific),
    ]
}

prop_compose! {
    fn any_homing()(
        method in any_method(),
        switch_speed in 20_000u32..=100_000,
        zero_speed in prop::option::of(1_000u32..=10_000),
        acceleration in prop::option::weighted(0.8, prop_oneof![1 => 1u32..=40, 4 => 400_000u32..=900_000]),
    ) -> Homing {
        let mut homing = Homing::new(method, switch_speed.into());
        homing.zero_speed = zero_speed.map(f64::from);
        homing.acceleration = acceleration.map(f64::from);
        homing
    }
}

/// Whatever homing the machine states, and whatever it states is wired: it does not start, or the
/// axis homes at the stated speeds and acceleration and has its reference. The drive makes every kind it has.
#[rstest]
fn a_homing_is_made_as_stated_or_refused_before_the_start<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let config = ProptestConfig { cases: 3000, failure_persistence: None, ..ProptestConfig::default() };
    let made = RefCell::new(HashSet::new());
    let any_of = |lines: &'static [&'static str]| prop::sample::subsequence(lines, 0..=lines.len());
    proptest!(config, |(homing in any_homing(), of_device in any_of(D::WIRED), of_signal in any_of(D::SIGNAL))| {
        let stated = Stated {
            of_device: &of_device,
            of_signal: &of_signal,
            setup: D::setup().homing(homing),
            highest_speed: 100_000.0,
            highest_acceleration: 1_000_000.0,
        };
        let Ok(mut rig) = started::<D>(stated) else { return Ok(()) };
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
        let stated = Stated {
            of_device: &[],
            of_signal: D::SIGNAL_OF_ITS_HOMING,
            setup: D::setup(),
            highest_speed: 100_000.0,
            highest_acceleration: highest,
        };
        let mut rig = started::<D>(stated).expect("the machine starts");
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
