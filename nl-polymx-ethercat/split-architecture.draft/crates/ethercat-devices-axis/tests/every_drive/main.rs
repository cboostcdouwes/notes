//! What an axis answers and does, the same behind every drive:
//!
//! - the table at [`every_command_is_answered`] says what each command is answered in each
//!   situation;
//! - [`Expected::after`] says what a command that was accepted, and anything else that happens, makes of
//!   the axis;
//! - [`whatever_happens_the_axis_is_as_expected`] tries sequences nobody thought of.

mod drives;
mod rates_and_homing;

use Command::*;
use Step::*;
use drives::{DriveUnderTest, Ecomodul, Ix7nh};
use ethercat_port::AxisRefusal::{self, *};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisState, Limits, Outcome, Quantity, Reason, Value, axis_condition, axis_part,
};
use ethercat_realtime::DisableWhileMoving::{self, AtOnce, Refuse, StopFirst};
use ethercat_realtime::OUTPUTS_LET_GO_AFTER;
use ethercat_testkit::{Rig, ring};
use proptest::prelude::*;
use rstest::rstest;
use std::marker::PhantomData;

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
    /// Commanded to a standing axis, whose drive does not act on it for longer than it may take.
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
                history.goes_on(*step, UNDER_WAY_AFTER)?;
            }
            let mut before = history.now();
            match step {
                Some(step) if lasts => history.goes_on(step, UNDER_WAY_AFTER)?,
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
    fn after(self, step: Step, stated: Stated, end: i32) -> Expected {
        let stopped = Expected {
            doing: Doing::Standing,
            move_end: None,
            referenced: self.referenced && self.doing != Doing::Homing,
            ..self
        };
        let off = Expected { on: false, referenced: stopped.referenced && stated.keeps_reference, ..stopped };
        match step {
            Commanded(Enable) => Expected { on: true, power_lost: false, drive_ignored: self.given_up, ..self },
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
            DriveIgnores(_) => Expected { drive_ignored: true, given_up: true, ..stopped },
            Arrives => Expected { doing: Doing::Standing, referenced: true, ..self },
            HomingFails => Expected { homing_failed: true, ..stopped },
            Fault => Expected { fault: true, referenced: false, ..off },
            PowerLost => Expected { power_lost: true, ..off },
            CircuitOpens => Expected { circuit_open: true, power_lost: self.power_lost || self.on, ..off },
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
        1 => prop::sample::select(vec![Enable, Home, Move, Speed]).prop_map(DriveIgnores),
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

/// Steps up to eight periods apart, on an axis that is off, homed or moving at first. A step that cannot happen
/// is left out.
#[rstest]
fn whatever_happens_the_axis_is_as_expected<D: DriveUnderTest>(#[values(Ix7nh, Ecomodul)] _drive: D) {
    let config = ProptestConfig { cases: 200, failure_persistence: None, ..ProptestConfig::default() };
    proptest!(config, |(
        stated in any_statement(),
        behaviour in any_behaviour(),
        first in prop::sample::select(vec![&[], HOMED, MOVING]),
        then in prop::collection::vec((any_step(), 0usize..8), 0..=24),
    )| {
        let mut history = History::<D>::started(stated, behaviour);
        for (step, stays) in first.iter().map(|step| (*step, 0)).chain(then) {
            history.goes_on(step, stays)?;
        }
    });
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
        history.goes_on(*step, UNDER_WAY_AFTER).unwrap();
    }
    assert_eq!(history.command(Disable), answer);
    history.rig.steps(2);
    assert_eq!(history.powered(), stays_on);
}

// -- an axis and what happened to it --

/// The one axis of the machine, and where its drive is on the ring.
const AXIS: &str = "Axis";
const AT: u16 = 0;
/// In the drive's units. A move over half of the travel takes longer than a step, and the
/// acceleration is so low that a stop takes several periods.
const TRAVEL: [i32; 2] = [0, 500_000];
const MOVE_SPEED: f64 = 100_000.0;
const MOVE_ACCELERATION: f64 = 500_000.0;
const HOMING_PERIODS: u32 = 200;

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
    told: Vec<String>,
}

impl<D: DriveUnderTest> History<D> {
    /// A machine with one axis, in control of it.
    fn started(stated: Stated, behaviour: Behaviour) -> History<D> {
        let mut simulated = D::simulated(HOMING_PERIODS);
        D::behave(&mut simulated, behaviour.of_its_own);
        let machine = format!(
            "machine = \"one axis\"\nperiod_us = 10000\n\n\
             [[device]]\nposition = {AT}\n{}\n\n\
             [signal.{AXIS}]\ndevice = {AT}\nkind = \"axis\"\n{}\n",
            D::DEVICE,
            D::SIGNAL_OF_ITS_HOMING.join("\n")
        );
        let mut config = ethercat_machine_file::config(&machine, &D::families()).expect("the machine file loads");
        let axis = config.axis(AXIS);
        let setup = D::setup().keeps_reference(stated.keeps_reference).disable_while_moving(stated.disable);
        config.configure(axis, setup);
        let [low, high] = TRAVEL.map(|end| Some(f64::from(end)));
        config.limit(axis, Quantity::Position, Limits { min: low, max: high });
        config.limit(axis, Quantity::Speed, Limits { min: None, max: Some(MOVE_SPEED) });
        config.limit(axis, Quantity::Acceleration, Limits { min: None, max: Some(MOVE_ACCELERATION) });

        let mut rig = Rig::new(config, ring![simulated]);
        rig.sim.set_late(AT, behaviour.late);
        for (setting, rate) in [(axis_part::MOVE_SPEED, MOVE_SPEED), (axis_part::MOVE_ACCELERATION, MOVE_ACCELERATION)]
        {
            rig.send(&format!("{AXIS}.{setting}"), Value::Float(Some(rate)));
        }
        rig.steps(2);
        History { drive: PhantomData, rig, stated, behaviour, expected: Expected::AT_THE_START, told: Vec::new() }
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

    fn as_expected(&self) -> bool {
        self.shows() == (self.expected, self.expected.state())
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
        let end = self.far_end();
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
            self.expected = self.expected.after(Commanded(command), self.stated, end);
        }
        answer
    }

    /// Lets a step happen, without waiting for what it makes of the axis. Whether it can.
    fn happens(&mut self, step: Step) -> bool {
        if !self.expected.can_happen(step) || !self.can(step) {
            return false;
        }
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
        self.expected = self.expected.after(step, self.stated, 0);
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

    /// The axis comes to what is expected of it after a step. `before` is what it was, and where.
    fn settles(&mut self, step: Step, before: (Expected, i32)) -> Result<(), TestCaseError> {
        // A late drive may begin a motion while the axis is switched off, as it stood until then.
        let brakes_first = step == Commanded(Disable) && self.stated.disable == StopFirst && self.behaviour.late == 0;
        let limit = if matches!(step, Arrives | HomingFails) { ARRIVED_WITHIN } else { SETTLED_WITHIN };
        // What was on its way to the drive still shows for as long as the drive is late.
        let late = self.behaviour.late;
        let (mut periods, mut settled, mut untold) = (0, 0, 0);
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
            self.rig.step();
            if brakes_first && speed != 0 && was_on && !self.powered() {
                return Err(self.broken("is switched off in motion"));
            }
            let tells = matches!(self.shows().1, AxisState::Moving | AxisState::Homing);
            untold = if self.speed() == 0 || tells { 0 } else { untold + 1 };
            if untold > 2 * late {
                return Err(self.broken("moves and does not tell"));
            }
            periods += 1;
        }
        let position = self.position();
        if step == Arrives && position != self.expected.move_end.unwrap_or(0) {
            return Err(self.broken(&format!("arrived at {position}")));
        }
        if late == 0 && before.0.stands() && self.expected.stands() && position != before.1 {
            return Err(self.broken(&format!("stood at {} and went to {position}", before.1)));
        }
        Ok(())
    }

    /// A step that can happen, and what it makes of the axis, which stays so for some periods.
    fn goes_on(&mut self, step: Step, stays: usize) -> Result<(), TestCaseError> {
        let before = self.now();
        if !self.happens(step) {
            return Ok(());
        }
        self.settles(step, before)?;
        self.stays(stays)
    }

    fn stays(&mut self, periods: usize) -> Result<(), TestCaseError> {
        let position = self.position();
        for _ in 0..periods {
            self.rig.step();
            if !self.as_expected() || self.expected.stands() && self.position() != position {
                return Err(self.broken("does not stay so"));
            }
        }
        Ok(())
    }
}
