//! What an axis reports and how it is described.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use crate::machine::{AT, AXIS, Machine, OneDrive, comes_to_rest, commanded, homes, move_to};
use ethercat_port::axis_part::*;
use ethercat_port::{AxisCommand, AxisState, Limits, Quantity, TargetInfo, TargetKind, Value, axis_condition};
use ethercat_testkit::Rig;
use proptest::prelude::*;
use rstest::rstest;

/// Of the drive's units in a millimetre.
const PER_MM: f64 = 1000.0;
/// What the machine file states in the axis's unit, where it states it.
const IN_THE_AXIS_UNIT: [&str; 8] = [
    "limits.position.min",
    "limits.position.max",
    "limits.speed.max",
    "limits.acceleration.max",
    "position_window",
    "homing.switch_speed",
    "homing.zero_speed",
    "homing.acceleration",
];

/// The same machine, stated in millimetres.
fn in_millimetres(machine: &Machine) -> Machine {
    let scaled = machine.clone().with("signal.Axis.scale = { unit = \"mm\", device = 1000 }");
    IN_THE_AXIS_UNIT.iter().fold(scaled, |scaled, key| {
        let path = format!("signal.Axis.{key}");
        match machine.number(&path) {
            Some(number) => scaled.stating(&path, number / PER_MM),
            None => scaled,
        }
    })
}

fn described<'a>(rig: &'a Rig, name: &str) -> &'a TargetInfo {
    let description = &rig.port.description;
    &description.targets[usize::from(description.target(name).expect("the axis has it"))]
}

fn part(name: &str) -> String {
    format!("{AXIS}.{name}")
}

fn number(rig: &Rig, name: &str) -> f64 {
    match rig.reading(&part(name)).value {
        Value::Float(Some(number)) => number,
        other => panic!("{name} reads {other:?}"),
    }
}

/// An axis in millimetres is the same axis: its drive is sent the same from the start on, and its parts
/// read the same with their decimals; the axis itself reads whole numbers.
#[test]
fn a_scale_changes_the_numbers_of_an_axis_and_nothing_else() {
    let config = ProptestConfig { cases: 60, ..ProptestConfig::default() };
    proptest!(config, |(
        lowest in -9_999i32..=0,
        homing_speed in 10_001i32..=49_999,
        position in 0i32..=500_000,
        rates in (10_000i32..=99_999, 100_000i32..=499_999),
        follow in -99_999i32..=99_999,
        until in 1usize..=100,
    )| {
        let machine = Machine::of::<OneDrive>()
            .stating("signal.Axis.limits.position.min", lowest)
            .stating("signal.Axis.homing.switch_speed", homing_speed);
        let mut rigs = [&machine, &in_millimetres(&machine)]
            .map(|machine| machine.started::<OneDrive>(OneDrive::simulated(20)).expect("the machine starts"));
        let [writes, writes_in_mm] = rigs.each_ref().map(|rig| rig.sim.sdo_writes());
        prop_assert_eq!(writes, writes_in_mm);

        rigs.iter_mut().for_each(homes);
        for (rig, per_unit) in rigs.iter_mut().zip([1.0, PER_MM]) {
            for (setting, rate) in [(MOVE_SPEED, rates.0), (MOVE_ACCELERATION, rates.1)] {
                rig.send(&part(setting), Value::Float(Some(f64::from(rate) / per_unit)));
            }
        }
        let same = |rigs: &mut [Rig; 2]| {
            rigs.iter_mut().for_each(Rig::step);
            let [device, in_mm] = rigs;
            prop_assert_eq!(device.sim.outputs(AT), in_mm.sim.outputs(AT));
            for name in [POSITION, SPEED] {
                let (device, in_mm) = (number(device, name), number(in_mm, name));
                prop_assert!((in_mm * PER_MM - device).abs() < 1e-6, "{name} reads {device} and {in_mm} mm");
            }
            let position = number(in_mm, POSITION);
            prop_assert!((f64::from(in_mm.axis(AXIS).position) - position).abs() <= 0.5);
            Ok(())
        };
        let to = |per_unit| AxisCommand::MoveTo { position: f64::from(position) / per_unit, direction: None };
        let speed = |per_unit| AxisCommand::Speed { speed: f64::from(follow) / per_unit };
        let motions: [(&dyn Fn(f64) -> AxisCommand, usize); 2] = [(&to, 6000), (&speed, until)];
        for (motion, periods) in motions {
            for (rig, per_unit) in rigs.iter_mut().zip([1.0, PER_MM]) {
                commanded(rig, motion(per_unit));
            }
            for _ in 0..periods {
                same(&mut rigs)?;
                if rigs[0].axis(AXIS).state != AxisState::Moving {
                    break;
                }
            }
        }
    });
}

/// How a part is described: whether its unit is the axis's, one per time, or another.
#[derive(Debug, PartialEq)]
enum Unit {
    OfTheAxis,
    PerTime,
    Percent,
    None,
}

#[rstest]
#[case::position(POSITION, TargetKind::Float, false, Unit::OfTheAxis, Some((Some(0.0), Some(500.0))))]
#[case::move_end(MOVE_END, TargetKind::Float, false, Unit::OfTheAxis, None)]
#[case::speed(SPEED, TargetKind::Float, false, Unit::PerTime, None)]
#[case::torque(TORQUE, TargetKind::Float, false, Unit::Percent, None)]
#[case::move_speed(MOVE_SPEED, TargetKind::Float, true, Unit::PerTime, Some((None, Some(100.0))))]
#[case::move_acceleration(MOVE_ACCELERATION, TargetKind::Float, true, Unit::PerTime, Some((None, Some(500.0))))]
#[case::held(HELD, TargetKind::Boolean, false, Unit::None, None)]
#[case::fault_code(FAULT_CODE, TargetKind::Integer, false, Unit::None, None)]
#[case::safe_torque_off(SAFE_TORQUE_OFF, TargetKind::Boolean, false, Unit::None, None)]
#[case::referenced(REFERENCED, TargetKind::Boolean, false, Unit::None, None)]
fn a_part_of_an_axis_is_described(
    #[case] name: &str,
    #[case] kind: TargetKind,
    #[case] writable: bool,
    #[case] unit: Unit,
    #[case] limits: Option<(Option<f64>, Option<f64>)>,
) {
    let rig = in_millimetres(&Machine::of::<OneDrive>())
        .started::<OneDrive>(OneDrive::simulated(20))
        .expect("the machine starts");
    let info = described(&rig, &part(name));
    assert_eq!((info.kind, info.writable), (kind, writable));
    assert_eq!(info.part_of, rig.port.description.target(AXIS));
    let described_in = match info.unit.as_deref() {
        None => Unit::None,
        Some("mm") => Unit::OfTheAxis,
        Some(other) if other.starts_with("mm") => Unit::PerTime,
        Some(other) if other.starts_with('%') => Unit::Percent,
        Some(other) => panic!("{name} is in {other}"),
    };
    assert_eq!(described_in, unit);
    if let Some((min, max)) = limits {
        let has = info.limits_of(Quantity::Value).expect("it has limits");
        assert_eq!(has.max, max);
        assert!(min.is_none() || has.min == min, "{has:?}");
        if writable {
            assert_eq!(Some(number(&rig, name)), max, "it holds the highest before it is written");
        }
    }
}

#[test]
fn an_axis_is_described_with_the_limits_the_machine_states() {
    let rig = in_millimetres(&Machine::of::<OneDrive>())
        .started::<OneDrive>(OneDrive::simulated(20))
        .expect("the machine starts");
    let axis = described(&rig, AXIS);
    let has = |quantity| axis.limits_of(quantity).expect("the axis has limits");
    assert_eq!(axis.unit.as_deref(), Some("mm"));
    assert_eq!(has(Quantity::Position), Limits::between(0, 500));
    assert_eq!((has(Quantity::Speed).max, has(Quantity::Acceleration).max), (Some(100.0), Some(500.0)));
}

/// What the axis told since `from`, in the order of its targets where it is told in one period.
fn told_since(rig: &Rig, from: usize) -> Vec<(String, Value)> {
    let targets = &rig.port.description.targets;
    rig.changes[from..].iter().map(|(target, value, _)| (targets[usize::from(*target)].name.clone(), *value)).collect()
}

/// A change of what an axis is comes as one event each; where it is and how fast it goes is read.
#[rstest]
fn an_axis_tells_of_each_change_once_and_not_of_its_position<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let mut rig = Machine::of::<D>().homed::<D>();
    let from = rig.changes.len();
    commanded(&mut rig, move_to(20_000));
    comes_to_rest(&mut rig);
    let state = |state| (AXIS.to_owned(), Value::Axis(state));
    let end = (part(MOVE_END), Value::Float(Some(20_000.0)));
    assert_eq!(told_since(&rig, from), [state(AxisState::Moving), end, state(AxisState::Idle)]);

    let from = rig.changes.len();
    rig.sim.with_device(AT, |drive: &mut D::Simulated| D::fault(drive));
    rig.steps(5);
    let code = rig.axis(AXIS).fault_code.expect("the fault has a code");
    let mut told = told_since(&rig, from);
    let mut expected = vec![
        state(AxisState::Error),
        (part(FAULT_CODE), Value::Integer(code.into())),
        (part(axis_condition::DRIVE_FAULT), Value::Boolean(true)),
        (part(MOVE_END), Value::Float(None)),
        (part(REFERENCED), Value::Boolean(false)),
    ];
    told.sort_by(|one, other| one.0.cmp(&other.0));
    expected.sort_by(|one, other| one.0.cmp(&other.0));
    assert_eq!(told, expected);
    let codes = described(&rig, &part(FAULT_CODE));
    assert!(codes.meaning_of(code).is_some_and(|text| !text.is_empty()));
    assert_eq!(codes.meaning_of(u32::MAX), None);
}

#[rstest]
fn an_axis_tells_of_its_safety_circuit_where_its_drive_does<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let rig = Machine::of::<D>().started::<D>(D::simulated(20)).expect("the machine starts");
    let read = rig.reading(&part(SAFE_TORQUE_OFF)).fresh_at;
    assert_eq!(read.is_some(), D::OPEN_CIRCUIT.is_some());
}
