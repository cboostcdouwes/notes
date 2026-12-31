//! The function block by which a move changes its speed on its way: it sends the drive the same move again.

use crate::drives::{DriveUnderTest, Ecomodul, Ix7nh};
use crate::machine::{AT, AXIS, Machine, OneDrive, comes_to_rest, command, commanded, goes, move_to, refused_by, set};
use Meanwhile::*;
use ethercat_port::{AxisCommand, AxisFeature, AxisRefusal, AxisState, Outcome, Reason, Value, axis_part};
use ethercat_realtime::{Config, OUTPUTS_LET_GO_AFTER};
use ethercat_testkit::Rig;
use proptest::prelude::*;
use rstest::rstest;

const BLOCK: &str = "SpeedChanges";
/// The level by which the block of the test takes the axis elsewhere.
const DIVERTS: &str = "Diverts";
const DIVERTED_TO: i32 = 250_000;
const TRAVEL: i32 = 500_000;
const FASTEST: f64 = 100_000.0;

fn part(name: &str) -> String {
    format!("{BLOCK}.{name}")
}

fn diverts(config: &mut Config) {
    let diverts = config.virtual_signal(DIVERTS, false).client_writable();
    let axis = config.axis(AXIS);
    let mut diverted = false;
    config.on_cycle("Diverts", move |io| {
        let on_its_way = io.read(axis).is_some_and(|axis| axis.target.is_some() && axis.state == AxisState::Moving);
        if io.read(diverts) && !diverted && on_its_way {
            // Busy until the drive acts on the move before.
            diverted = io.set(axis, move_to(DIVERTED_TO)).is_ok();
        }
    });
}

fn with_speed_changes<D: DriveUnderTest>() -> Rig {
    let block = format!("function.{BLOCK} = {{ type = \"move_profile\", axis = \"{AXIS}\" }}");
    Machine::of::<D>().with(&block).with("signal.Axis.limits.acceleration.max = 1_000_000").homed_with::<D>(diverts)
}

/// Sends a move with its changes as a client does: in one group. The outcome of the move.
fn sent_with(rig: &mut Rig, sent: AxisCommand, changes: &[(i32, i32)]) -> Option<Outcome> {
    for (change, (at, speed)) in changes.iter().enumerate() {
        rig.send(&part(&format!("at_{}", change + 1)), Value::Float(Some((*at).into())));
        rig.send(&part(&format!("speed_{}", change + 1)), Value::Float(Some((*speed).into())));
    }
    rig.send(&part("count"), Value::Integer(changes.len() as i64));
    command(rig, sent)
}

fn count(rig: &Rig) -> Value {
    rig.reading(&part("count")).value
}

fn failed(rig: &Rig) -> bool {
    rig.reading(&part("failed")).value == Value::Boolean(true)
}

fn move_speed(rig: &Rig) -> Value {
    rig.reading(&format!("{AXIS}.{}", axis_part::MOVE_SPEED)).value
}

/// What happens while the axis is on its way.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Meanwhile {
    Nothing,
    /// Held until it stands, and resumed.
    Held,
    Commanded(AxisCommand),
    /// Another function block takes the axis elsewhere.
    Diverted,
    /// Somebody writes to the move and its changes, while so many exchanges fail.
    WrittenTo(usize),
    Fault,
    PowerLost,
    ControlLost,
}

#[derive(Debug, Clone)]
struct ChangingMove {
    from: i32,
    end: i32,
    speed: i32,
    acceleration: i32,
    /// Where the axis changes its speed, and to what, in the order it passes them.
    changes: Vec<(i32, i32)>,
    /// Whether it is so close from one to the next that the drive may not follow.
    crowded: bool,
}

prop_compose! {
    fn any_changing_move()(
        up: bool,
        stretches in prop::collection::vec(prop_oneof![1 => 1..=1_500, 7 => 25_000..=150_000], 2..=3),
        speeds in prop::array::uniform3(10_000..=FASTEST as i32),
        acceleration in prop::sample::select(vec![200_000, 1_000_000]),
    ) -> ChangingMove {
        let place = |along: i32| if up { along } else { TRAVEL - along };
        const FROM: i32 = 10_000;
        let passed = stretches.iter().scan(FROM, |at, stretch| { *at += stretch; Some(place(*at)) });
        let mut passed: Vec<i32> = passed.collect();
        ChangingMove {
            from: place(FROM),
            end: passed.pop().unwrap(),
            speed: speeds[2],
            acceleration,
            changes: passed.into_iter().zip(speeds).collect(),
            crowded: stretches.iter().any(|stretch| *stretch < 25_000),
        }
    }
}

fn any_meanwhile() -> impl Strategy<Value = Meanwhile> {
    prop_oneof![
        3 => Just(Nothing),
        4 => Just(Held),
        2 => (0usize..=3).prop_map(WrittenTo),
        4 => prop::sample::select(vec![
            Commanded(AxisCommand::Enable), Commanded(AxisCommand::Stop), Commanded(AxisCommand::Disable),
            Diverted, Fault, PowerLost, ControlLost,
        ]),
    ]
}

/// More periods than any of these moves takes.
const ENDS_WITHIN: usize = 6000;
/// More periods than the drive takes to act on a change once the axis has passed it.
const ACTED_ON_WITHIN: f64 = 8.0;

/// The axis goes at the speed of the last change it passed, once it had the time to get there; or a
/// change could not be made in time, and the block stops it and tells. However the move ends, its changes
/// are gone then, and the speed setting holds what it held before.
#[rstest]
fn a_move_goes_at_the_speed_of_the_last_change_it_passed<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let config = ProptestConfig { cases: 200, ..ProptestConfig::default() };
    proptest!(config, |(changing in any_changing_move(), meanwhile in any_meanwhile(), later in 1usize..=250)| {
        let ChangingMove { from, end, speed, acceleration, ref changes, mut crowded } = changing;
        let mut rig = with_speed_changes::<D>();
        commanded(&mut rig, move_to(from));
        comes_to_rest(&mut rig);
        set(&mut rig, axis_part::MOVE_SPEED, speed.into());
        set(&mut rig, axis_part::MOVE_ACCELERATION, acceleration.into());
        prop_assert_eq!(sent_with(&mut rig, move_to(end), changes), Some(Outcome::Applied));

        let period = rig.port.description.period.as_secs_f64();
        let to_any_speed = (FASTEST / f64::from(acceleration) / period + ACTED_ON_WITHIN) as usize;
        let passed = |position: i32, at: i32| if end > from { position >= at } else { position <= at };
        let (mut made, mut since, mut goes_to, mut allocations) = (0, 0, Some(end), 0);
        let ends = |rig: &Rig| !matches!(rig.axis(AXIS).state, AxisState::Moving) && !rig.axis(AXIS).held;
        for now in 0.. {
            if ends(&rig) {
                break;
            }
            prop_assert!(now < ENDS_WITHIN, "the move never ends");
            if now == later {
                since = 0;
                happens::<D>(&mut rig, meanwhile, &changing).map_err(TestCaseError::fail)?;
                let ended = matches!(meanwhile, Commanded(AxisCommand::Stop | AxisCommand::Disable) | Fault | PowerLost | ControlLost);
                goes_to = goes_to.filter(|_| !ended);
                let stands_at = rig.axis(AXIS).position;
                crowded |= meanwhile == Held && changes.iter().any(|(at, _)| (at - stands_at).abs() < 1_500);
                continue;
            }
            let axis = rig.axis(AXIS);
            let made_by_now = changes.iter().filter(|(at, _)| passed(axis.position, *at)).count();
            since = if made_by_now == made { since + 1 } else { 0 };
            made = made_by_now;
            goes_to = goes_to.map(|end| if axis.target == Some(DIVERTED_TO) { DIVERTED_TO } else { end });
            if goes_to != Some(end) || failed(&rig) {
                rig.step();
                continue;
            }
            let wanted = if made == 0 { speed } else { changes[made - 1].1 };
            let brakes_from = f64::from(wanted).powi(2) / f64::from(2 * acceleration) + 4.0 * f64::from(wanted) * period;
            if since > to_any_speed && f64::from((end - axis.position).abs()) > brakes_from {
                let goes = axis.speed.abs();
                prop_assert!((goes - wanted).abs() <= 2, "goes at {goes} at {} past {made}", axis.position);
            }
            allocations += rig.step_counting_allocations();
        }
        prop_assert_eq!(allocations, 0);

        rig.steps(2);
        prop_assert!(crowded || !failed(&rig), "a change was not made in time");
        prop_assert_eq!(count(&rig), Value::Integer(0));
        prop_assert_eq!(move_speed(&rig), Value::Float(Some(speed.into())));
        if failed(&rig) {
            prop_assert_eq!(rig.axis(AXIS).target, None);
            let refused = command(&mut rig, move_to(from));
            prop_assert!(refused_by(&rig, BLOCK, refused), "{refused:?}");
        } else if let Some(goes_to) = goes_to {
            prop_assert_eq!(rig.axis(AXIS).position, goes_to);
        }
    });
}

fn happens<D: DriveUnderTest>(rig: &mut Rig, meanwhile: Meanwhile, moved: &ChangingMove) -> Result<(), String> {
    let drive = |rig: &Rig, does: fn(&mut D::Simulated)| rig.sim.with_device(AT, does);
    match meanwhile {
        Nothing => {}
        Held => {
            let description = &rig.port.description;
            let axis = &description.targets[usize::from(description.target(AXIS).expect("the axis"))];
            if axis.features.contains(&AxisFeature::Hold) && command(rig, AxisCommand::Hold) == Some(Outcome::Applied) {
                rig.step_until("the axis stands held", 500, |rig| {
                    rig.axis(AXIS).held && rig.axis(AXIS).state != AxisState::Moving
                });
                commanded(rig, AxisCommand::Resume);
            }
        }
        Commanded(sent) => commanded(rig, sent),
        Diverted => assert_eq!(rig.command(DIVERTS, Value::Boolean(true)), Some(Outcome::Applied)),
        WrittenTo(failing) => {
            rig.sim.set_failing(failing > 0);
            rig.step();
            // The end of the move, which lets everything through again, is not to come between.
            let goes_on = (rig.axis(AXIS).position - moved.end).abs() > 5_000;
            if goes_on && !failed(rig) && count(rig) != Value::Integer(0) {
                let number = Value::Float(Some(moved.from.into()));
                let slower = Value::Float(Some(10_000.0));
                let speed = format!("{AXIS}.{}", axis_part::MOVE_SPEED);
                let sent = [
                    (part("count"), Value::Integer(0)),
                    (part("at_1"), number),
                    (part("speed_1"), slower),
                    (speed, slower),
                    (AXIS.to_owned(), Value::AxisCommand(move_to(moved.from))),
                ];
                let sent = sent.map(|(name, value)| (rig.send(&name, value), name));
                rig.step();
                for (id, name) in sent {
                    let answer = rig.outcome(id);
                    let not_reached =
                        failing > 0 && matches!(answer, Some(Outcome::Rejected(Reason::DevicesNotReached(_))));
                    if !refused_by(rig, BLOCK, answer) && !(not_reached && name == AXIS) {
                        return Err(format!("{name}: {answer:?}"));
                    }
                }
            }
            rig.steps(failing.saturating_sub(2));
            rig.sim.set_failing(false);
            rig.step();
        }
        Fault => drive(rig, D::fault),
        PowerLost => drive(rig, D::lose_power),
        ControlLost => rig.stall(OUTPUTS_LET_GO_AFTER),
    }
    rig.step();
    Ok(())
}

/// A move from 100 000 to 300 000, or its mirror image, comes with changes it cannot make: it is refused,
/// and they are gone.
#[rstest]
#[case::past_its_end(&[(350_000, 10_000)])]
#[case::at_its_end(&[(300_000, 10_000)])]
#[case::where_it_stands(&[(100_000, 10_000)])]
#[case::behind_it(&[(50_000, 10_000)])]
#[case::the_other_way_round(&[(250_000, 10_000), (150_000, 10_000)])]
#[case::without_a_speed(&[(200_000, 0)])]
#[case::beyond_the_travel(&[(TRAVEL + 1, 10_000)])]
#[case::beyond_the_highest_speed(&[(200_000, FASTEST as i32 + 1)])]
fn a_move_is_refused_with_changes_it_cannot_make(
    #[case] changes: &[(i32, i32)],
    // One that is rejected keeps what the move before had.
    #[values(false, true)] after_another_move: bool,
    #[values(false, true)] mirrored: bool,
) {
    let place = |at: i32| if mirrored { TRAVEL - at } else { at };
    let changes: Vec<_> = changes.iter().map(|(at, speed)| (place(*at), *speed)).collect();
    let mut rig = with_speed_changes::<OneDrive>();
    for name in ["at_1", "speed_1", "at_2", "speed_2"] {
        assert_eq!(rig.reading(&part(name)).value, Value::Float(Some(0.0)), "{name}");
    }
    if after_another_move {
        assert_eq!(
            sent_with(&mut rig, move_to(place(300_000)), &[(place(300_000) / 2, 50_000)]),
            Some(Outcome::Applied)
        );
        comes_to_rest(&mut rig);
        rig.step();
    }
    commanded(&mut rig, move_to(place(100_000)));
    comes_to_rest(&mut rig);
    let answer = sent_with(&mut rig, move_to(place(300_000)), &changes);
    assert!(refused_by(&rig, BLOCK, answer), "{answer:?}");
    assert_eq!((rig.axis(AXIS).state, count(&rig)), (AxisState::Idle, Value::Integer(0)));
    commanded(&mut rig, move_to(place(300_000)));
}

/// The changes are sent with their move: not alone, not during one, and no more than it can have.
#[test]
fn changes_without_their_move_are_none() {
    let mut rig = with_speed_changes::<OneDrive>();
    for (name, value) in [("at_1", 200_000.0), ("speed_1", 50_000.0)] {
        assert_eq!(rig.command(&part(name), Value::Float(Some(value))), Some(Outcome::Applied));
    }
    assert_eq!(rig.command(&part("count"), Value::Integer(3)), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(rig.command(&part("count"), Value::Integer(1)), Some(Outcome::Applied));
    rig.step();
    assert_eq!(count(&rig), Value::Integer(0));
    commanded(&mut rig, move_to(300_000));
    let during_a_move = rig.command(&part("count"), Value::Integer(1));
    assert!(refused_by(&rig, BLOCK, during_a_move), "{during_a_move:?}");
}

/// A move by a distance is judged by where it would end, also where the axis has no such command.
#[test]
fn changes_fit_a_move_by_a_distance_by_its_end() {
    let mut rig = with_speed_changes::<OneDrive>();
    commanded(&mut rig, move_to(100_000));
    comes_to_rest(&mut rig);
    let short = sent_with(&mut rig, AxisCommand::MoveBy { distance: 90_000.0 }, &[(200_000, 50_000)]);
    assert!(refused_by(&rig, BLOCK, short), "{short:?}");
    let past_it = sent_with(&mut rig, AxisCommand::MoveBy { distance: 110_000.0 }, &[(200_000, 50_000)]);
    assert_eq!(past_it, Some(Outcome::Rejected(Reason::NoSuchCommand)));
}

#[rstest]
#[case::two_in_one_period(&[(200_000, 10_000), (200_001, 50_000)])]
#[case::one_before_the_drive_acted_on_the_other(&[(200_000, 90_000), (201_500, 50_000)])]
fn an_axis_that_passes_a_change_it_can_no_longer_make_is_stopped(#[case] changes: &[(i32, i32)]) {
    let mut rig = with_speed_changes::<OneDrive>();
    set(&mut rig, axis_part::MOVE_ACCELERATION, 200_000.0);
    assert_eq!(sent_with(&mut rig, move_to(300_000), changes), Some(Outcome::Applied));
    comes_to_rest(&mut rig);
    rig.steps(2);
    assert!(failed(&rig));
    assert_eq!(rig.axis(AXIS).target, None);
}

#[test]
fn an_axis_that_is_past_its_end_with_a_change_left_is_stopped() {
    let mut rig = with_speed_changes::<OneDrive>();
    assert_eq!(sent_with(&mut rig, move_to(300_000), &[(200_000, 50_000)]), Some(Outcome::Applied));
    goes(&mut rig, 50_000);
    rig.sim.with_device(AT, |drive| OneDrive::is_pushed_to(drive, 302_000));
    comes_to_rest(&mut rig);
    rig.steps(2);
    assert!(failed(&rig));
}

/// The last of the changes counts that it passed while it braked for the hold.
#[test]
fn an_axis_that_is_held_brakes_past_changes_and_goes_on_at_the_speed_of_the_last() {
    let mut rig = with_speed_changes::<OneDrive>();
    set(&mut rig, axis_part::MOVE_ACCELERATION, 200_000.0);
    assert_eq!(sent_with(&mut rig, move_to(400_000), &[(200_000, 20_000), (205_000, 50_000)]), Some(Outcome::Applied));
    rig.step_until("it is just before them", 1000, |rig| rig.axis(AXIS).position > 195_000);
    commanded(&mut rig, AxisCommand::Hold);
    rig.step_until("the axis stands held", 500, |rig| rig.axis(AXIS).held && rig.axis(AXIS).state != AxisState::Moving);
    assert!((205_000..400_000).contains(&rig.axis(AXIS).position));
    commanded(&mut rig, AxisCommand::Resume);
    rig.steps(60);
    assert_eq!((rig.axis(AXIS).speed, failed(&rig)), (50_000, false));
    comes_to_rest(&mut rig);
    assert_eq!(rig.axis(AXIS).position, 400_000);
}

/// After a change it could not make, the axis moves again once it is homed: a home that was refused or
/// stopped is none.
#[test]
fn an_axis_that_missed_a_change_moves_once_it_is_homed() {
    let mut rig = with_speed_changes::<OneDrive>();
    let too_close = [(100_000, 10_000), (100_001, 50_000)];
    set(&mut rig, axis_part::MOVE_ACCELERATION, 200_000.0);
    assert_eq!(sent_with(&mut rig, move_to(300_000), &too_close), Some(Outcome::Applied));
    rig.step_until("a change is missed", 1000, failed);
    let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
    assert_eq!(command(&mut rig, AxisCommand::Home), Some(busy));
    comes_to_rest(&mut rig);
    rig.steps(2);
    assert!(failed(&rig));
    commanded(&mut rig, AxisCommand::Home);
    rig.steps(5);
    commanded(&mut rig, AxisCommand::Stop);
    comes_to_rest(&mut rig);
    rig.steps(2);
    let refused = command(&mut rig, move_to(300_000));
    assert!(failed(&rig) && refused_by(&rig, BLOCK, refused), "{refused:?}");
    commanded(&mut rig, AxisCommand::Home);
    comes_to_rest(&mut rig);
    rig.steps(2);
    assert!(!failed(&rig));
    commanded(&mut rig, move_to(300_000));
}
