//! What an axis answers and does, the same behind every drive:
//!
//! - the table at [`every_command_is_answered`] says what each command is answered in each
//!   situation;
//! - [`Expected::after`] says what a command that was accepted, and anything else that happens, makes of
//!   the axis;
//! - [`whatever_happens_the_axis_is_as_expected`] tries sequences nobody thought of.

mod accepted_amounts;
mod drives;
mod lost_exchanges;
mod machine;
mod moves_and_stops;
mod quiet_clients;
mod rates_and_homing;
mod readings;
mod refused_at_the_start;
mod set_up_at_the_start;
mod speed_changes;

use Command::*;
use Step::*;
use drives::{DriveUnderTest, Ecomodul, Ix7nh};
use ethercat_port::AxisRefusal::{self, *};
use ethercat_port::{AxisCommand, AxisFeature, AxisState, Outcome, Reason, Value, axis_condition};
use ethercat_realtime::DisableWhileMoving::{self, AtOnce, Refuse, StopFirst};
use ethercat_realtime::OUTPUTS_LET_GO_AFTER;
use ethercat_testkit::{CountingAllocator, Rig};
use machine::{AT, AXIS, Machine, controlword};
use proptest::prelude::*;
use rstest::rstest;
use std::marker::PhantomData;
use std::mem;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

// -- what can happen to an axis --

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Enable,
    Disable,
    Home,
    /// To the end of the travel that is further away.
    Move,
    Speed,
    Torque,
    Hold,
    Resume,
    Stop,
    Reset,
}

const COMMANDS: [Command; 10] = [Enable, Disable, Home, Move, Speed, Torque, Hold, Resume, Stop, Reset];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Commanded(Command),
    /// Commanded to an axis that stands, whose drive does not act on it for longer than it may take.
    DriveIgnores(Command),
    /// The homing ends at the reference, or the move at its target.
    Arrives,
    HomingFails,
    /// The drive brakes the axis by itself, as at a limit switch.
    DriveBrakes,
    Fault,
    PowerLost,
    CircuitOpens,
    CircuitCloses,
    /// So many exchanges fail, fewer than it takes to lose control of the machine.
    ExchangesFail(usize),
    /// Target Reached and the acknowledge are missing from one statusword.
    StatusBitsMissing,
    ControlLost,
}

/// How the drive behaves within what it may do.
#[derive(Debug, Clone, Copy, Default)]
struct Behaviour {
    /// It acts on what it is sent so many periods later.
    late: usize,
    /// The degree of [`DriveUnderTest::behave`].
    of_its_own: u32,
}

/// When the next step comes.
#[derive(Debug, Clone, Copy)]
enum Next {
    /// So many periods after the axis has come to what the step makes of it.
    Settled(usize),
    /// So many periods after the step, whatever the axis has made of it by then.
    AtOnce(usize),
}

/// What the machine states of the axis.
#[derive(Debug, Clone, Copy)]
struct Stated {
    keeps_reference: bool,
    disable: DisableWhileMoving,
}

const KEEPS_ITS_REFERENCE: Stated = Stated { keeps_reference: true, disable: StopFirst };

// -- what is expected of the axis --

type Answer = Result<(), AxisRefusal>;
const ACCEPTED: Answer = Ok(());

const ON: &[Step] = &[Commanded(Enable)];
const HOMING: &[Step] = &[Commanded(Enable), Commanded(Home)];
const HOMED: &[Step] = &[Commanded(Enable), Commanded(Home), Arrives];
const HOMING_AGAIN: &[Step] = &[Commanded(Enable), Commanded(Home), Arrives, Commanded(Home)];
const MOVING: &[Step] = &[Commanded(Enable), Commanded(Home), Arrives, Commanded(Move)];

const LASTS: bool = true;
/// The command comes right behind the step, before the axis has done what the step asks for.
const PASSES: bool = false;

/// Each row is a situation: what the axis is brought to, the step that leads from there to the
/// situation, and the answers. A `Disable` and a `Stop` are accepted in all of them.
#[rustfmt::skip]
#[rstest]
//                                                                             Enable              Home                Move                Speed, Torque       Hold                Resume              Reset
#[case::off(                &[],          None,                       LASTS,  [ACCEPTED,           Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::enable_ignored(     &[],          Some(DriveIgnores(Enable)), LASTS,  [ACCEPTED,           Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::coming_on(          &[],          Some(Commanded(Enable)),    PASSES, [ACCEPTED,           Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::not_homed(          &[],          Some(Commanded(Enable)),    LASTS,  [ACCEPTED,           ACCEPTED,           Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)])]
#[case::homing(             ON,           Some(Commanded(Home)),      LASTS,  [ACCEPTED,           Err(Busy),          Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)])]
#[case::homing_failed(      HOMING_AGAIN, Some(HomingFails),          LASTS,  [ACCEPTED,           ACCEPTED,           Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)])]
#[case::homing_cut_off(     HOMING_AGAIN, Some(PowerLost),            LASTS,  [ACCEPTED,           Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::homed(              HOMING,       Some(Arrives),              LASTS,  [ACCEPTED,           ACCEPTED,           ACCEPTED,           ACCEPTED,           Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::homing_again(       HOMED,        Some(Commanded(Home)),      LASTS,  [ACCEPTED,           Err(Busy),          Err(Busy),          Err(Busy),          Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::moving(             HOMED,        Some(Commanded(Move)),      LASTS,  [ACCEPTED,           Err(Busy),          ACCEPTED,           Err(Busy),          ACCEPTED,           Err(NotHeld),       Err(NotFaulted)])]
#[case::move_cut_off(       MOVING,       Some(PowerLost),            LASTS,  [ACCEPTED,           Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::arrived(            MOVING,       Some(Arrives),              LASTS,  [ACCEPTED,           ACCEPTED,           ACCEPTED,           ACCEPTED,           Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::following(          HOMED,        Some(Commanded(Speed)),     LASTS,  [ACCEPTED,           Err(Busy),          Err(Busy),          ACCEPTED,           Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::braking(            MOVING,       Some(Commanded(Stop)),      PASSES, [ACCEPTED,           Err(Busy),          Err(Busy),          Err(Busy),          Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::braking_for_a_hold( MOVING,       Some(Commanded(Hold)),      PASSES, [ACCEPTED,           Err(Busy),          Err(Busy),          Err(Busy),          ACCEPTED,           Err(Busy),          Err(NotFaulted)])]
#[case::held(               MOVING,       Some(Commanded(Hold)),      LASTS,  [ACCEPTED,           Err(Busy),          Err(Busy),          Err(Busy),          ACCEPTED,           ACCEPTED,           Err(NotFaulted)])]
#[case::braking_to_go_off(  MOVING,       Some(Commanded(Disable)),   PASSES, [Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy)])]
#[case::given_up(           HOMED,        Some(DriveIgnores(Move)),   LASTS,  [ACCEPTED,           ACCEPTED,           Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(NotFaulted)])]
#[case::circuit_open(       HOMED,        Some(CircuitOpens),         LASTS,  [Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(NotFaulted)])]
#[case::fault(              &[],          Some(Fault),                LASTS,  [Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       ACCEPTED])]
fn every_command_is_answered<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
    #[case] from: &[Step],
    #[case] step: Option<Step>,
    #[case] lasts: bool,
    #[case] answers: [Answer; 7],
) {
    let [enable, home, a_move, follow, hold, resume, reset] = answers;
    let answers = [enable, ACCEPTED, home, a_move, follow, follow, hold, resume, ACCEPTED, reset];
    let started = || History::<D>::started(KEEPS_ITS_REFERENCE, Behaviour::default());
    let axis = started();
    if !from.iter().chain(&step).all(|step| axis.can(*step)) {
        return;
    }
    for (command, answer) in COMMANDS.into_iter().zip(answers).filter(|(command, _)| axis.can(Commanded(*command))) {
        let answered = || -> Result<(), TestCaseError> {
            let mut history = started();
            for step in from {
                history.goes_on(*step, Next::Settled(UNDER_WAY_AFTER))?;
            }
            let mut before = history.now();
            match step {
                Some(step) if lasts => history.goes_on(step, Next::Settled(UNDER_WAY_AFTER))?,
                Some(step) => {
                    history.happens(step);
                },
                None => {}
            }
            if lasts {
                before = history.now();
            }
            prop_assert_eq!(history.command(command), answer);
            history.settles(Commanded(command), before)?;
            history.stays(UNDER_WAY_AFTER)
        };
        answered().unwrap_or_else(|broken| panic!("{command:?}: {broken}"));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Standing,
    Homing,
    Moving,
    Following,
    Held,
}

/// What the axis is, by all that happened to it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Expected {
    on: bool,
    referenced: bool,
    doing: Doing,
    /// Where the move it makes, holds or made last ends.
    move_end: Option<i32>,
    fault: bool,
    circuit_open: bool,
    power_lost: bool,
    homing_failed: bool,
    /// The drive ignored a command. The next enable ends that where it was an enable, and only a
    /// home where it was a motion: until then the axis is given up.
    drive_ignored: bool,
    given_up: bool,
}

impl Expected {
    const AT_THE_START: Expected = Expected {
        on: false,
        referenced: false,
        doing: Doing::Standing,
        move_end: None,
        fault: false,
        circuit_open: false,
        power_lost: false,
        homing_failed: false,
        drive_ignored: false,
        given_up: false,
    };

    /// After a step that happened, which for a command is one that was accepted. A move goes to `end`.
    /// The axis can still be `braking` for a step before.
    fn after(self, step: Step, stated: Stated, end: i32, braking: bool) -> Expected {
        let stopped = Expected {
            doing: Doing::Standing,
            move_end: None,
            referenced: self.referenced && self.doing != Doing::Homing,
            ..self
        };
        let off = Expected { on: false, referenced: stopped.referenced && stated.keeps_reference, ..stopped };
        // Off without having stopped: where the axis ends up is not known.
        let cut_off = Expected { referenced: off.referenced && self.stands() && !braking, ..off };
        match step {
            Commanded(Enable) => Expected { on: true, power_lost: false, drive_ignored: self.given_up, ..self },
            Commanded(Disable) if stated.disable == AtOnce => cut_off,
            Commanded(Disable) | ControlLost => off,
            Commanded(Home) => Expected {
                doing: Doing::Homing,
                homing_failed: false,
                drive_ignored: false,
                given_up: false,
                ..stopped
            },
            Commanded(Move) => Expected { doing: Doing::Moving, move_end: Some(end), ..self },
            Commanded(Speed | Torque) => Expected { doing: Doing::Following, ..stopped },
            Commanded(Hold) => Expected { doing: Doing::Held, ..self },
            Commanded(Resume) => Expected { doing: Doing::Moving, ..self },
            Commanded(Stop) | DriveBrakes => stopped,
            Commanded(Reset) => Expected { fault: false, power_lost: false, drive_ignored: self.given_up, ..self },
            DriveIgnores(Enable) => Expected { drive_ignored: true, ..off },
            DriveIgnores(Reset) => Expected { fault: true, drive_ignored: true, ..self },
            DriveIgnores(_) => Expected { drive_ignored: true, given_up: true, ..stopped },
            Arrives => Expected { doing: Doing::Standing, referenced: true, ..self },
            HomingFails => Expected { homing_failed: true, ..stopped },
            Fault => Expected { fault: true, referenced: false, ..off },
            PowerLost => Expected { power_lost: true, ..cut_off },
            CircuitOpens => Expected { circuit_open: true, power_lost: self.power_lost || self.on, ..cut_off },
            CircuitCloses => Expected { circuit_open: false, ..self },
            ExchangesFail(_) | StatusBitsMissing => self,
        }
    }

    fn stands(&self) -> bool {
        matches!(self.doing, Doing::Standing | Doing::Held)
    }

    fn can_happen(&self, step: Step) -> bool {
        match step {
            // A drive that still shows the error of the homing before makes this one a failed one.
            DriveIgnores(Home) if self.homing_failed => false,
            DriveIgnores(Reset) => self.fault,
            DriveIgnores(command) => self.doing == Doing::Standing && self.on == (command != Enable),
            Arrives => matches!(self.doing, Doing::Homing | Doing::Moving),
            HomingFails => self.doing == Doing::Homing,
            DriveBrakes => !self.stands(),
            Fault => !self.fault,
            PowerLost => self.on,
            CircuitOpens => !self.circuit_open,
            CircuitCloses => self.circuit_open,
            Commanded(_) | ExchangesFail(_) | StatusBitsMissing | ControlLost => true,
        }
    }

    fn state(&self) -> AxisState {
        match self.doing {
            _ if self.fault || self.given_up && self.stands() => AxisState::Error,
            Doing::Homing => AxisState::Homing,
            Doing::Moving | Doing::Following => AxisState::Moving,
            _ if !self.on => AxisState::Disabled,
            _ if !self.referenced => AxisState::NotHomed,
            _ => AxisState::Idle,
        }
    }
}

// -- sequences --

fn any_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => prop::sample::select(&COMMANDS[..]).prop_map(Commanded),
        3 => prop::sample::select(vec![Enable, Home, Move, Hold, Resume]).prop_map(Commanded),
        3 => Just(Arrives),
        1 => prop::sample::select(vec![Enable, Home, Move, Speed, Reset]).prop_map(DriveIgnores),
        2 => prop::sample::select(vec![HomingFails, DriveBrakes, Fault, PowerLost, ControlLost]),
        2 => prop::sample::select(vec![CircuitOpens, CircuitCloses, CircuitCloses]),
        1 => prop_oneof![(1usize..4).prop_map(ExchangesFail), Just(StatusBitsMissing)],
    ]
}

prop_compose! {
    /// Lateness as recorded: a drive showed its new state within seven periods.
    fn any_behaviour()(late in prop_oneof![Just(0), 1usize..=7], of_its_own in 0u32..3) -> Behaviour {
        Behaviour { late, of_its_own }
    }
}

prop_compose! {
    fn any_statement()(keeps_reference: bool, disable in prop::sample::select(vec![StopFirst, Refuse, AtOnce])) -> Stated {
        Stated { keeps_reference, disable }
    }
}

fn any_next() -> impl Strategy<Value = Next> {
    prop_oneof![3 => (0usize..8).prop_map(Next::Settled), 1 => (0usize..8).prop_map(Next::AtOnce)]
}

/// On an axis that is off, homed or moving at first. A step that cannot happen is left out.
#[rstest]
fn whatever_happens_the_axis_is_as_expected<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let config = ProptestConfig { cases: 200, ..ProptestConfig::default() };
    proptest!(config, |(
        stated in any_statement(),
        behaviour in any_behaviour(),
        first in prop::sample::select(vec![&[], HOMED, MOVING]),
        then in prop::collection::vec((any_step(), any_next()), 0..=24),
    )| {
        let mut history = History::<D>::started(stated, behaviour);
        for (step, next) in first.iter().map(|step| (*step, Next::Settled(0))).chain(then) {
            history.goes_on(step, next)?;
        }
        history.comes_to_rest()?;
    });
}

const SOON: Next = Next::AtOnce(0);
const THEN: Next = Next::Settled(5);

/// What drives of the machines went through, in the order it happened.
#[rstest]
// It showed the homing as attained for some periods more, in which a move would have read as taken.
#[case::moved_right_after_its_homing(
    Behaviour { late: 0, of_its_own: 1 },
    &[(Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, Next::Settled(0)), (Commanded(Move), THEN), (Arrives, THEN)]
)]
#[case::its_circuit_opened_after_a_stop_of_its_homing(
    Behaviour::default(),
    &[
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Commanded(Stop), THEN),
        (CircuitOpens, THEN), (CircuitCloses, THEN),
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, THEN),
    ]
)]
#[case::its_circuit_opened_after_a_stop_of_a_move(
    Behaviour::default(),
    &[
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, THEN), (Commanded(Move), THEN), (Commanded(Stop), THEN),
        (CircuitOpens, THEN), (CircuitCloses, THEN),
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, THEN),
    ]
)]
// Where it ends up is not known: it has no reference then.
#[case::its_circuit_opened_while_it_braked(
    Behaviour::default(),
    &[
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, THEN),
        (Commanded(Move), Next::Settled(UNDER_WAY_AFTER)), (Commanded(Stop), Next::AtOnce(2)), (CircuitOpens, THEN),
    ]
)]
#[case::its_circuit_opened_before_a_late_drive_began_its_move(
    Behaviour { late: 4, of_its_own: 0 },
    &[
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, THEN),
        (Commanded(Move), Next::AtOnce(1)), (CircuitOpens, THEN),
    ]
)]
// It begins what it was sent before the stop, and stands only then.
#[case::stopped_before_a_late_drive_began_its_homing(
    Behaviour { late: 7, of_its_own: 0 },
    &[(Commanded(Enable), THEN), (Commanded(Home), Next::AtOnce(5)), (Commanded(Stop), THEN)]
)]
#[case::stopped_before_a_late_drive_began_its_move(
    Behaviour { late: 7, of_its_own: 0 },
    &[
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, THEN),
        (Commanded(Move), Next::AtOnce(5)), (Commanded(Stop), THEN),
    ]
)]
#[case::stopped_before_a_late_drive_followed_its_speed(
    Behaviour { late: 7, of_its_own: 0 },
    &[
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, THEN),
        (Commanded(Speed), Next::AtOnce(10)), (Commanded(Stop), THEN),
    ]
)]
#[case::its_circuit_opened_after_a_fault(
    Behaviour::default(),
    &[
        (Fault, THEN), (Commanded(Reset), THEN), (Commanded(Enable), THEN),
        (CircuitOpens, THEN), (CircuitCloses, THEN),
        (Commanded(Enable), THEN), (Commanded(Home), THEN), (Arrives, THEN),
    ]
)]
#[case::switched_off_while_its_answers_were_late(
    Behaviour { late: 1, of_its_own: 0 }, &[(Commanded(Enable), THEN), (Commanded(Disable), THEN)]
)]
#[case::a_fault_while_it_came_on(
    Behaviour::default(), &[(Commanded(Enable), SOON), (Fault, THEN), (Commanded(Reset), Next::Settled(50))]
)]
#[case::its_circuit_opened_and_closed_before_it_was_on(
    Behaviour { late: 3, of_its_own: 0 }, &[(Commanded(Enable), Next::AtOnce(1)), (CircuitOpens, THEN), (CircuitCloses, Next::Settled(50))]
)]
#[case::the_reset_was_lost(Behaviour::default(), &[(Fault, THEN), (Commanded(Reset), SOON), (ExchangesFail(3), THEN)])]
fn an_axis_comes_through<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
    #[case] behaviour: Behaviour,
    #[case] steps: &[(Step, Next)],
) {
    let mut history = History::<D>::started(KEEPS_ITS_REFERENCE, behaviour);
    let mut comes_through = || {
        steps.iter().try_for_each(|(step, next)| history.goes_on(*step, *next))?;
        history.comes_to_rest()
    };
    comes_through().unwrap_or_else(|broken| panic!("{broken}"));
}

/// What the machine states of a disable in motion: its answer, and whether the axis brakes under power
/// before it goes off.
#[rstest]
#[case::braked_first(StopFirst, ACCEPTED, true)]
#[case::refused(Refuse, Err(Busy), true)]
#[case::at_once(AtOnce, ACCEPTED, false)]
fn a_disable_in_motion_does_what_the_machine_states<D: DriveUnderTest>(
    #[values(Ix7nh, Ecomodul)] _drive: D,
    #[case] disable: DisableWhileMoving,
    #[case] answer: Answer,
    #[case] stays_on: bool,
) {
    let mut history = History::<D>::started(Stated { disable, ..KEEPS_ITS_REFERENCE }, Behaviour::default());
    for step in MOVING {
        history.goes_on(*step, Next::Settled(UNDER_WAY_AFTER)).unwrap();
    }
    assert_eq!(history.command(Disable), answer);
    history.rig.steps(2);
    assert_eq!(history.powered(), stays_on);
}

// -- an axis and what happened to it --

/// In the drive's units. A move over half of the travel takes longer than a step, and the
/// acceleration is so low that a stop takes several periods.
const TRAVEL: [i32; 2] = [0, 500_000];
const MOVE_SPEED: f64 = 100_000.0;
/// More than the steps of a random history take, so that a homing ends only where the history says so.
const HOMING_PERIODS: u32 = 600;

/// More periods than an axis takes to come to what it is after a step.
const SETTLED_WITHIN: usize = 150;
/// More periods than a move over the travel takes, and than a homing.
const ARRIVED_WITHIN: usize = 3000;
/// Fewer periods than a homing or a move takes, and enough for the axis to be at its speed.
const UNDER_WAY_AFTER: usize = 60;
/// More periods than a drive may take to act on an enable, and on a motion.
const ENABLE_GIVEN_UP_WITHIN: usize = 1100;
const MOTION_GIVEN_UP_WITHIN: usize = 120;
/// More periods than a drive is late.
const REACHES_THE_DRIVE_WITHIN: usize = 10;

struct History<D> {
    drive: PhantomData<D>,
    rig: Rig,
    stated: Stated,
    behaviour: Behaviour,
    expected: Expected,
    /// It went off while it stood and still told of a motion. The drive may have been about to begin
    /// it, or the stop have ended in that period, so the axis may or may not have kept its reference.
    reference_unsure: bool,
    /// The last step, where the axis has not come to what it makes of it yet.
    under_way: Option<Step>,
    told: Vec<String>,
}

impl<D: DriveUnderTest> History<D> {
    /// The machine, in control of its axis.
    fn started(stated: Stated, behaviour: Behaviour) -> History<D> {
        let mut simulated = D::simulated(HOMING_PERIODS);
        D::behave(&mut simulated, behaviour.of_its_own);
        let machine = Machine::of::<D>()
            .stating("signal.Axis.keeps_reference", stated.keeps_reference)
            .disabling_in_motion(stated.disable);
        let rig = machine.started::<D>(simulated).expect("the machine starts");
        rig.sim.set_late(AT, behaviour.late);
        History {
            drive: PhantomData,
            rig,
            stated,
            behaviour,
            expected: Expected::AT_THE_START,
            reference_unsure: false,
            under_way: None,
            told: Vec::new(),
        }
    }

    fn simulated<R>(&self, does: impl FnOnce(&mut D::Simulated) -> R) -> R {
        self.rig.sim.with_device(AT, does)
    }

    fn powered(&self) -> bool {
        self.simulated(|drive| D::powered(drive))
    }

    /// Whether the driver has the command or tells of the circuit, and the simulated drive does the rest.
    fn can(&self, step: Step) -> bool {
        let description = &self.rig.port.description;
        let axis = &description.targets[usize::from(description.target(AXIS).expect("the axis"))];
        let has = |feature| axis.features.contains(&feature);
        match step {
            Commanded(Move) | DriveIgnores(Move) => has(AxisFeature::Positioning),
            Commanded(Speed) | DriveIgnores(Speed) => has(AxisFeature::Speed),
            Commanded(Torque) => has(AxisFeature::Torque),
            Commanded(Hold | Resume) => has(AxisFeature::Hold),
            DriveBrakes => D::BRAKE.is_some(),
            CircuitOpens | CircuitCloses => self.rig.axis(AXIS).safe_torque_off.is_some(),
            StatusBitsMissing => D::HIDE_STATUS_BITS.is_some(),
            _ => true,
        }
    }

    /// What the axis shows, in the terms of what is expected of it.
    fn shows(&self) -> (Expected, AxisState) {
        let axis = self.rig.axis(AXIS);
        let raised = |code: &str| self.rig.reading(&format!("{AXIS}.{code}")).value == Value::Boolean(true);
        let shown = Expected {
            on: self.powered(),
            referenced: axis.referenced,
            doing: match (axis.held, axis.state) {
                (true, _) => Doing::Held,
                (_, AxisState::Homing) => Doing::Homing,
                (_, AxisState::Moving) if axis.target.is_some() => Doing::Moving,
                (_, AxisState::Moving) => Doing::Following,
                _ => Doing::Standing,
            },
            move_end: axis.target,
            fault: raised(axis_condition::DRIVE_FAULT),
            circuit_open: axis.safe_torque_off == Some(true),
            power_lost: raised(axis_condition::POWER_LOST),
            homing_failed: raised(axis_condition::HOMING_FAILED),
            drive_ignored: raised(axis_condition::DRIVE_IGNORED_COMMAND),
            // The state tells.
            given_up: self.expected.given_up,
        };
        (shown, axis.state)
    }

    /// Whether the axis tells that it moves.
    fn moves(&self) -> bool {
        matches!(self.shows().1, AxisState::Moving | AxisState::Homing)
    }

    fn as_expected(&self) -> bool {
        let shows = self.shows();
        let referenced = if self.reference_unsure { shows.0.referenced } else { self.expected.referenced };
        let expected = Expected { referenced, ..self.expected };
        shows == (expected, expected.state())
    }

    /// Expects what a step that happened makes of the axis, with `end` and `braking` as in
    /// [`Expected::after`]. `stood` is whether it had no speed at the step.
    fn expects(&mut self, step: Step, end: i32, braking: bool, stood: bool) {
        let before = self.expected;
        self.expected = before.after(step, self.stated, end, braking);
        let could_keep = before.referenced && before.doing != Doing::Homing && self.stated.keeps_reference;
        let goes_off = matches!(step, Commanded(Disable) | ControlLost | PowerLost | CircuitOpens);
        self.reference_unsure |= goes_off && braking && stood && could_keep;
        self.reference_unsure &= !matches!(step, Fault | Commanded(Home) | Arrives);
    }

    fn position(&self) -> i32 {
        self.rig.axis(AXIS).position
    }

    fn speed(&self) -> i32 {
        self.rig.axis(AXIS).speed
    }

    fn now(&self) -> (Expected, i32) {
        (self.expected, self.position())
    }

    fn broken(&self, rule: &str) -> TestCaseError {
        let (expected, shows) = ((self.expected, self.expected.state()), self.shows());
        let told = self.told.join("\n  ");
        TestCaseError::fail(format!("{rule}\nexpected: {expected:?}\n   shows: {shows:?}\nafter:\n  {told}"))
    }

    fn far_end(&self) -> i32 {
        let [low, high] = TRAVEL;
        if self.position() < (low + high) / 2 { high } else { low }
    }

    /// Commands the axis, and expects of it what the command makes of it where it is accepted.
    fn command(&mut self, command: Command) -> Answer {
        let (end, braking) = (self.far_end(), self.moves());
        let sent = match command {
            Enable => AxisCommand::Enable,
            Disable => AxisCommand::Disable,
            Home => AxisCommand::Home,
            Move => AxisCommand::MoveTo { position: end.into(), direction: None },
            Speed => AxisCommand::Speed { speed: MOVE_SPEED },
            Torque => AxisCommand::Torque { torque: 10.0 },
            Hold => AxisCommand::Hold,
            Resume => AxisCommand::Resume,
            Stop => AxisCommand::Stop,
            Reset => AxisCommand::ResetFault,
        };
        let answer = match self.rig.command(AXIS, Value::AxisCommand(sent)) {
            Some(Outcome::Applied) => Ok(()),
            Some(Outcome::Rejected(Reason::Axis(refusal))) => Err(refusal),
            other => panic!("{command:?} came out as {other:?}"),
        };
        self.told.push(format!("{command:?}: {answer:?}"));
        if answer == ACCEPTED {
            // Its speed as the command found it.
            let stood = self.speed() == 0;
            self.expects(Commanded(command), end, braking, stood);
        }
        answer
    }

    /// Lets a step happen, without waiting for what it makes of the axis. Whether it can.
    fn happens(&mut self, step: Step) -> bool {
        if !self.expected.can_happen(step) || !self.can(step) {
            return false;
        }
        let (braking, stood) = (self.moves(), self.speed() == 0);
        match step {
            Commanded(command) => {
                self.command(command).ok();
                return true;
            }
            DriveIgnores(command) => {
                self.rig.steps(REACHES_THE_DRIVE_WITHIN);
                self.simulated(|drive| D::act(drive, false));
                let accepted = self.command(command) == ACCEPTED;
                if accepted {
                    self.rig.steps(if command == Enable { ENABLE_GIVEN_UP_WITHIN } else { MOTION_GIVEN_UP_WITHIN });
                }
                self.simulated(|drive| D::act(drive, true));
                self.rig.steps(REACHES_THE_DRIVE_WITHIN);
                if !accepted {
                    return true;
                }
            }
            ExchangesFail(count) => self.without_exchanges(count),
            ControlLost => {
                let period = self.rig.port.description.period;
                self.without_exchanges(OUTPUTS_LET_GO_AFTER.as_nanos().div_ceil(period.as_nanos()) as usize);
                self.rig.step_until("control is back", SETTLED_WITHIN, Rig::in_control);
            }
            // A motion ends by itself once it is under way.
            DriveBrakes | Arrives | HomingFails => {
                for _ in 0..SETTLED_WITHIN {
                    if self.speed() != 0 {
                        break;
                    }
                    self.rig.step();
                }
                self.rig.steps(REACHES_THE_DRIVE_WITHIN);
                self.drive_does(step);
            }
            _ => self.drive_does(step),
        }
        self.told.push(format!("{step:?}"));
        self.expects(step, 0, braking, stood);
        true
    }

    fn drive_does(&self, step: Step) {
        const REACHED_AND_ACKNOWLEDGE: u16 = 1 << 10 | 1 << 12;
        self.simulated(|drive| match step {
            Fault => D::fault(drive),
            PowerLost => D::lose_power(drive),
            HomingFails => D::fail_next_homing(drive),
            DriveBrakes => D::BRAKE.expect("the drive brakes by itself")(drive),
            CircuitOpens => D::OPEN_CIRCUIT.expect("a drive that tells of its circuit has one to open")(drive, true),
            CircuitCloses => D::OPEN_CIRCUIT.expect("a drive that tells of its circuit has one to open")(drive, false),
            StatusBitsMissing => D::HIDE_STATUS_BITS.expect("its bits can be hidden")(drive, REACHED_AND_ACKNOWLEDGE),
            _ => {}
        });
    }

    fn without_exchanges(&mut self, count: usize) {
        self.rig.sim.set_failing(true);
        self.rig.steps(count);
        self.rig.sim.set_failing(false);
        self.rig.step();
    }

    /// One period, and what holds in every one of a drive that is not late.
    fn step(&mut self) -> Result<(), TestCaseError> {
        const SHUTDOWN: u16 = 0x06;
        const DISABLE_VOLTAGE: u16 = 0x00;
        const FAULT_RESET: u16 = 0x80;
        let ((before, _), reset_before) = (self.shows(), controlword(&self.rig.sim.outputs(AT)) & FAULT_RESET != 0);
        let allocations = self.rig.step_counting_allocations();
        if self.behaviour.late > 0 {
            return Ok(());
        }
        if allocations != 0 {
            return Err(self.broken("a period allocates"));
        }
        let (word, (shown, state)) = (controlword(&self.rig.sim.outputs(AT)), self.shows());
        if before.circuit_open && ![SHUTDOWN, DISABLE_VOLTAGE].contains(&word) {
            return Err(self.broken(&format!("is sent {word:#06x} under an open circuit")));
        }
        let reset = word & FAULT_RESET != 0;
        if reset && !before.fault || reset_before && !reset && before.fault && !shown.drive_ignored {
            return Err(self.broken("is not sent the reset for as long as the fault lasts, and no longer"));
        }
        match state {
            AxisState::Disabled if shown.on && self.expected.on => Err(self.broken("shows off and is on")),
            AxisState::NotHomed | AxisState::Idle if !shown.on => Err(self.broken("shows on and is off")),
            _ => Ok(()),
        }
    }

    /// The axis comes to what is expected of it after a step. `before` is what it was, and where.
    fn settles(&mut self, step: Step, before: (Expected, i32)) -> Result<(), TestCaseError> {
        // A late drive may begin a motion while the axis is switched off, as it stood until then.
        let brakes_first = step == Commanded(Disable) && self.stated.disable == StopFirst && self.behaviour.late == 0;
        let limit = if matches!(step, Arrives | HomingFails) { ARRIVED_WITHIN } else { SETTLED_WITHIN };
        // What was on its way to the drive still shows for as long as the drive is late.
        let late = self.behaviour.late;
        let (mut periods, mut settled, mut untold) = (0, 0, 0);
        let moves = matches!(step, Commanded(_)) && self.under_way.is_none() && !self.expected.stands();
        if moves && self.shows().1 != self.expected.state() {
            return Err(self.broken("does not tell of the motion at once"));
        }
        loop {
            let is_so = self.as_expected() && !(self.expected.stands() && self.speed() != 0);
            settled = if is_so { settled + 1 } else { 0 };
            // One period more, in which the drive is sent what the axis makes of the step.
            if settled > 2 * late + 1 {
                break;
            }
            if periods == limit {
                return Err(self.broken("does not come to what is expected"));
            }
            let (was_on, speed) = (self.powered(), self.speed());
            self.step()?;
            if brakes_first && speed != 0 && was_on && !self.powered() {
                return Err(self.broken("is switched off in motion"));
            }
            untold = if self.speed() == 0 || self.moves() { 0 } else { untold + 1 };
            if untold > 2 * late {
                return Err(self.broken("moves and does not tell"));
            }
            periods += 1;
        }
        if mem::take(&mut self.reference_unsure) {
            self.expected.referenced = self.shows().0.referenced;
        }
        let position = self.position();
        if step == Arrives && position != self.expected.move_end.unwrap_or(0) {
            return Err(self.broken(&format!("arrived at {position}")));
        }
        let stood = self.under_way.take().is_none() && before.0.stands();
        if late == 0 && stood && self.expected.stands() && position != before.1 {
            return Err(self.broken(&format!("stood at {} and went to {position}", before.1)));
        }
        Ok(())
    }

    /// A step that can happen, and what it makes of the axis.
    fn goes_on(&mut self, step: Step, next: Next) -> Result<(), TestCaseError> {
        let (shown, _) = self.shows();
        let overtakes = match step {
            // A drive that is in its fault already shows nothing of another one.
            Fault => !shown.fault,
            // One that still brakes to go off loses its power, and tells.
            CircuitOpens => self.expected.on || !shown.on || self.stated.disable != StopFirst,
            _ => matches!(step, Commanded(_) | ExchangesFail(_)),
        };
        if !overtakes {
            self.comes_to_rest()?;
        }
        let before = self.now();
        if !self.happens(step) {
            return Ok(());
        }
        match next {
            Next::AtOnce(periods) if matches!(step, Commanded(_)) => {
                self.under_way = Some(step);
                (0..periods).try_for_each(|_| self.step())
            }
            Next::AtOnce(periods) | Next::Settled(periods) => {
                self.settles(step, before)?;
                self.stays(periods)
            }
        }
    }

    fn comes_to_rest(&mut self) -> Result<(), TestCaseError> {
        self.under_way.map_or(Ok(()), |step| self.settles(step, self.now()))
    }

    fn stays(&mut self, periods: usize) -> Result<(), TestCaseError> {
        let position = self.position();
        for _ in 0..periods {
            self.step()?;
            if !self.as_expected() || self.expected.stands() && self.position() != position {
                return Err(self.broken("does not stay so"));
            }
        }
        Ok(())
    }
}
