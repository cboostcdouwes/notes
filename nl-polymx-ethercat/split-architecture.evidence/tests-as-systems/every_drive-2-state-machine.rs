//! What an axis answers and does, the same behind every drive:
//!
//! - the table at [`every_command_is_answered`] says what each command is answered in each
//!   situation;
//! - [`Expected::after`] says what a command that was taken, and anything else that happens, makes of
//!   the axis;
//! - [`whatever_happens_the_axis_is_as_expected`] tries sequences nobody thought of.

use Command::*;
use Drive::{Ecomodul, Ix7nh};
use Step::*;
use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_devices_axis::ix7nh::{Ix7nhFactory, SimIx7nh};
use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_machine_file::Families;
use ethercat_port::AxisRefusal::{self, *};
use ethercat_port::{AxisCommand, AxisState, Limits, Outcome, Quantity, Reason, Value, axis_condition, axis_part};
use ethercat_realtime::DisableWhileMoving::{self, AtOnce, Refuse, StopFirst};
use ethercat_realtime::{AxisSetup, Homing, HomingMethod, OUTPUTS_LET_GO_AFTER, Side};
use ethercat_testkit::{Rig, ring};
use proptest::prelude::*;
use proptest_state_machine::{ReferenceStateMachine, StateMachineTest, prop_state_machine};
use rstest::rstest;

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
    Given(Command),
    /// Given to a standing axis whose drive does not act on it for longer than it may take.
    NotTaken(Command),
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
    /// How often it still shows a homing as attained after it left the homing mode (iX7NH).
    keeps_attained: u32,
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
const TAKEN: Answer = Ok(());

const ON: &[Step] = &[Given(Enable)];
const HOMING: &[Step] = &[Given(Enable), Given(Home)];
const HOMED: &[Step] = &[Given(Enable), Given(Home), Arrives];
const HOMING_AGAIN: &[Step] = &[Given(Enable), Given(Home), Arrives, Given(Home)];
const MOVING: &[Step] = &[Given(Enable), Given(Home), Arrives, Given(Move)];

const LASTS: bool = true;
/// The command comes right behind the step, before the axis has done what the step asks for.
const PASSES: bool = false;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Situation {
    Off,
    EnableNotTaken,
    ComingOn,
    NotHomed,
    Homing,
    HomingFailed,
    HomingCutOff,
    Homed,
    HomingAgain,
    Moving,
    MoveCutOff,
    Arrived,
    Following,
    Braking,
    BrakingForAHold,
    Held,
    BrakingToGoOff,
    GivenUp,
    CircuitOpen,
    Fault,
}

/// What each command is answered in each situation. A `Disable` and a `Stop` are taken in all of them.
#[rustfmt::skip]
const fn answers(situation: Situation) -> [Answer; 7] {
    match situation {
        //                                Enable              Home                Move                Speed, Torque       Hold                Resume              Reset
        Situation::Off =>                [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)],
        Situation::EnableNotTaken =>     [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)],
        Situation::ComingOn =>           [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)],
        Situation::NotHomed =>           [TAKEN,              TAKEN,              Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)],
        Situation::Homing =>             [TAKEN,              Err(Busy),          Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)],
        Situation::HomingFailed =>       [TAKEN,              TAKEN,              Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)],
        Situation::HomingCutOff =>       [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)],
        Situation::Homed =>              [TAKEN,              TAKEN,              TAKEN,              TAKEN,              Err(NoMove),        Err(NotHeld),       Err(NotFaulted)],
        Situation::HomingAgain =>        [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          Err(NoMove),        Err(NotHeld),       Err(NotFaulted)],
        Situation::Moving =>             [TAKEN,              Err(Busy),          TAKEN,              Err(Busy),          TAKEN,              Err(NotHeld),       Err(NotFaulted)],
        Situation::MoveCutOff =>         [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)],
        Situation::Arrived =>            [TAKEN,              TAKEN,              TAKEN,              TAKEN,              Err(NoMove),        Err(NotHeld),       Err(NotFaulted)],
        Situation::Following =>          [TAKEN,              Err(Busy),          Err(Busy),          TAKEN,              Err(NoMove),        Err(NotHeld),       Err(NotFaulted)],
        Situation::Braking =>            [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          Err(NoMove),        Err(NotHeld),       Err(NotFaulted)],
        Situation::BrakingForAHold =>    [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          TAKEN,              Err(Busy),          Err(NotFaulted)],
        Situation::Held =>               [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          TAKEN,              TAKEN,              Err(NotFaulted)],
        Situation::BrakingToGoOff =>     [Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy)],
        Situation::GivenUp =>            [TAKEN,              TAKEN,              Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(NotFaulted)],
        Situation::CircuitOpen =>        [Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(NotFaulted)],
        Situation::Fault =>              [Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       TAKEN],
    }
}

fn answer(situation: Situation, command: Command) -> Answer {
    let [enable, home, a_move, follow, hold, resume, reset] = answers(situation);
    match command {
        Disable | Stop => TAKEN,
        Enable => enable,
        Home => home,
        Move => a_move,
        Speed | Torque => follow,
        Hold => hold,
        Resume => resume,
        Reset => reset,
    }
}

/// What the axis is brought to, and the step that leads from there to the situation.
#[rustfmt::skip]
#[rstest]
#[case(Situation::Off,              &[],          None,                   LASTS)]
#[case(Situation::EnableNotTaken,   &[],          Some(NotTaken(Enable)), LASTS)]
#[case(Situation::ComingOn,         &[],          Some(Given(Enable)),    PASSES)]
#[case(Situation::NotHomed,         &[],          Some(Given(Enable)),    LASTS)]
#[case(Situation::Homing,           ON,           Some(Given(Home)),      LASTS)]
#[case(Situation::HomingFailed,     HOMING_AGAIN, Some(HomingFails),      LASTS)]
#[case(Situation::HomingCutOff,     HOMING_AGAIN, Some(PowerLost),        LASTS)]
#[case(Situation::Homed,            HOMING,       Some(Arrives),          LASTS)]
#[case(Situation::HomingAgain,      HOMED,        Some(Given(Home)),      LASTS)]
#[case(Situation::Moving,           HOMED,        Some(Given(Move)),      LASTS)]
#[case(Situation::MoveCutOff,       MOVING,       Some(PowerLost),        LASTS)]
#[case(Situation::Arrived,          MOVING,       Some(Arrives),          LASTS)]
#[case(Situation::Following,        HOMED,        Some(Given(Speed)),     LASTS)]
#[case(Situation::Braking,          MOVING,       Some(Given(Stop)),      PASSES)]
#[case(Situation::BrakingForAHold,  MOVING,       Some(Given(Hold)),      PASSES)]
#[case(Situation::Held,             MOVING,       Some(Given(Hold)),      LASTS)]
#[case(Situation::BrakingToGoOff,   MOVING,       Some(Given(Disable)),   PASSES)]
#[case(Situation::GivenUp,          HOMED,        Some(NotTaken(Move)),   LASTS)]
#[case(Situation::CircuitOpen,      HOMED,        Some(CircuitOpens),     LASTS)]
#[case(Situation::Fault,            &[],          Some(Fault),            LASTS)]
fn every_command_is_answered(
    #[values(Ix7nh, Ecomodul)] drive: Drive,
    #[case] situation: Situation,
    #[case] from: &[Step],
    #[case] step: Option<Step>,
    #[case] lasts: bool,
) {
    if !from.iter().chain(&step).all(|step| drive.can(*step)) {
        return;
    }
    for command in COMMANDS.into_iter().filter(|command| drive.can(Given(*command))) {
        let mut history = History::started(drive, KEEPS_ITS_REFERENCE, Behaviour::default());
        for step in from {
            history.goes_on(*step, UNDER_WAY_AFTER);
        }
        let mut before = history.now();
        match step {
            Some(step) if lasts => history.goes_on(step, UNDER_WAY_AFTER),
            Some(step) => history.happens(step),
            None => {}
        }
        if lasts {
            before = history.now();
        }
        history.give(command, answer(situation, command));
        history.settles(Given(command), before);
        history.stays(UNDER_WAY_AFTER);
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
    /// It makes or holds a move, or stands where its last one ended.
    has_move_end: bool,
    fault: bool,
    circuit_open: bool,
    power_lost: bool,
    homing_failed: bool,
    /// The drive did not take a command. The next enable ends that where it was an enable, and only a
    /// home where it was a motion: until then the axis is given up.
    not_taken: bool,
    given_up: bool,
}

impl Expected {
    const AT_THE_START: Expected = Expected {
        on: false,
        referenced: false,
        doing: Doing::Standing,
        has_move_end: false,
        fault: false,
        circuit_open: false,
        power_lost: false,
        homing_failed: false,
        not_taken: false,
        given_up: false,
    };

    /// After a step that happened, which for a command is one that was taken.
    fn after(self, step: Step, stated: Stated) -> Expected {
        let stopped = Expected {
            doing: Doing::Standing,
            has_move_end: false,
            referenced: self.referenced && self.doing != Doing::Homing,
            ..self
        };
        let off = Expected { on: false, referenced: stopped.referenced && stated.keeps_reference, ..stopped };
        match step {
            Given(Enable) => Expected { on: true, power_lost: false, not_taken: self.given_up, ..self },
            Given(Disable) | ControlLost => off,
            Given(Home) => {
                Expected { doing: Doing::Homing, homing_failed: false, not_taken: false, given_up: false, ..stopped }
            }
            Given(Move) => Expected { doing: Doing::Moving, has_move_end: true, ..self },
            Given(Speed | Torque) => Expected { doing: Doing::Following, ..stopped },
            Given(Hold) => Expected { doing: Doing::Held, ..self },
            Given(Resume) => Expected { doing: Doing::Moving, ..self },
            Given(Stop) | DriveBrakes => stopped,
            Given(Reset) => Expected { fault: false, power_lost: false, not_taken: self.given_up, ..self },
            NotTaken(Enable) => Expected { not_taken: true, ..off },
            NotTaken(_) => Expected { not_taken: true, given_up: true, ..stopped },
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
            NotTaken(Home) if self.homing_failed => false,
            NotTaken(command) => self.doing == Doing::Standing && self.on == (command != Enable),
            Arrives => matches!(self.doing, Doing::Homing | Doing::Moving),
            HomingFails => self.doing == Doing::Homing,
            DriveBrakes => !self.stands(),
            Fault => !self.fault,
            PowerLost => self.on,
            CircuitOpens => !self.circuit_open,
            CircuitCloses => self.circuit_open,
            Given(_) | ExchangesFail(_) | StatusBitsMissing | ControlLost => true,
        }
    }

    /// The situation whose answers it gives.
    fn situation(&self) -> Situation {
        match self.doing {
            _ if self.fault => Situation::Fault,
            _ if self.circuit_open => Situation::CircuitOpen,
            _ if !self.on => Situation::Off,
            Doing::Standing if self.given_up => Situation::GivenUp,
            Doing::Standing if !self.referenced => Situation::NotHomed,
            Doing::Standing => Situation::Homed,
            Doing::Homing if !self.referenced => Situation::Homing,
            Doing::Homing => Situation::HomingAgain,
            Doing::Moving => Situation::Moving,
            Doing::Following => Situation::Following,
            Doing::Held => Situation::Held,
        }
    }

    fn answer(&self, command: Command, stated: Stated) -> Answer {
        let from_a_reference = matches!(command, Move | Speed | Torque | Hold | Resume);
        match self.situation() {
            _ if command == Disable && stated.disable == Refuse && !self.stands() => Err(Busy),
            _ if self.given_up && from_a_reference => Err(Faulted),
            situation => answer(situation, command),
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

/// An axis on its machine, as the sequences expect it.
#[derive(Debug, Clone, Copy)]
struct ExpectedAxis {
    drive: Drive,
    stated: Stated,
    behaviour: Behaviour,
    is: Expected,
}

impl ReferenceStateMachine for ExpectedAxis {
    type State = ExpectedAxis;
    /// A step, and how many periods the axis then stays so.
    type Transition = (Step, usize);

    fn init_state() -> BoxedStrategy<ExpectedAxis> {
        let homed = Expected { on: true, referenced: true, ..Expected::AT_THE_START };
        let moving = Expected { doing: Doing::Moving, has_move_end: true, ..homed };
        let is = prop::sample::select(vec![Expected::AT_THE_START, homed, moving]);
        let drive = prop::sample::select(vec![Ix7nh, Ecomodul]);
        (drive, any_statement(), any_behaviour(), is)
            .prop_map(|(drive, stated, behaviour, is)| ExpectedAxis { drive, stated, behaviour, is })
            .boxed()
    }

    fn transitions(axis: &ExpectedAxis) -> BoxedStrategy<(Step, usize)> {
        let axis = *axis;
        let mut steps: Vec<(u32, Step)> = COMMANDS.map(|command| (2, Given(command))).to_vec();
        steps.extend([Enable, Home, Move, Hold, Resume].map(|command| (3, Given(command))));
        steps.extend([Enable, Home, Move, Speed].map(|command| (1, NotTaken(command))));
        steps.extend(
            [Fault, PowerLost, ControlLost, CircuitOpens, StatusBitsMissing, ExchangesFail(3)].map(|step| (1, step)),
        );
        steps.extend([Arrives, HomingFails, DriveBrakes, CircuitCloses].map(|step| (6, step)));
        steps.retain(|(_, step)| Self::preconditions(&axis, &(*step, 0)));
        let steps = steps.into_iter().map(|(weight, step)| (weight, Just(step))).collect();
        (prop::strategy::Union::new_weighted(steps), 0usize..8).boxed()
    }

    fn preconditions(axis: &ExpectedAxis, (step, _): &(Step, usize)) -> bool {
        let taken = |command| axis.is.answer(command, axis.stated) == TAKEN;
        axis.drive.can(*step) && axis.is.can_happen(*step) && !matches!(*step, NotTaken(command) if !taken(command))
    }

    fn apply(mut axis: ExpectedAxis, (step, _): &(Step, usize)) -> ExpectedAxis {
        axis.is = match *step {
            Given(command) if axis.is.answer(command, axis.stated) != TAKEN => axis.is,
            NotTaken(command) => axis.is.after(Given(command), axis.stated).after(*step, axis.stated),
            step => axis.is.after(step, axis.stated),
        };
        axis
    }
}

impl StateMachineTest for History {
    type SystemUnderTest = History;
    type Reference = ExpectedAxis;

    fn init_test(axis: &ExpectedAxis) -> History {
        let mut history = History::started(axis.drive, axis.stated, axis.behaviour);
        let leads_there = match axis.is.situation() {
            Situation::Off => &[],
            Situation::Homed => HOMED,
            _ => MOVING,
        };
        for step in leads_there {
            history.goes_on(*step, 0);
        }
        history
    }

    fn apply(mut history: History, _: &ExpectedAxis, (step, stays): (Step, usize)) -> History {
        history.goes_on(step, stays);
        history
    }

    fn check_invariants(history: &History, axis: &ExpectedAxis) {
        assert_eq!(history.expected, axis.is);
    }
}

prop_compose! {
    /// Lateness as recorded: a drive showed its new state within seven periods.
    fn any_behaviour()(late in prop_oneof![Just(0), 1usize..=7], keeps_attained in 0u32..3) -> Behaviour {
        Behaviour { late, keeps_attained }
    }
}

prop_compose! {
    fn any_statement()(keeps_reference: bool, disable in prop::sample::select(vec![StopFirst, Refuse, AtOnce])) -> Stated {
        Stated { keeps_reference, disable }
    }
}

prop_state_machine! {
    #![proptest_config(ProptestConfig { cases: 400, failure_persistence: None, ..ProptestConfig::default() })]

    /// Steps up to eight periods apart, on either drive, on an axis that is off, homed or moving
    /// at first.
    #[test]
    fn whatever_happens_the_axis_is_as_expected(sequential 1..=12 => History);
}

/// What the machine states of a disable in motion: its answer, and whether the axis brakes under power
/// before it goes off.
#[rstest]
#[case::braked_first(StopFirst, TAKEN, true)]
#[case::refused(Refuse, Err(Busy), true)]
#[case::at_once(AtOnce, TAKEN, false)]
fn a_disable_in_motion_does_what_the_machine_states(
    #[values(Ix7nh, Ecomodul)] drive: Drive,
    #[case] disable: DisableWhileMoving,
    #[case] answer: Answer,
    #[case] stays_on: bool,
) {
    let mut history = History::started(drive, Stated { disable, ..KEEPS_ITS_REFERENCE }, Behaviour::default());
    for step in MOVING {
        history.goes_on(*step, UNDER_WAY_AFTER);
    }
    history.give(Disable, answer);
    history.rig.steps(2);
    assert_eq!(drive.powered(&history.rig), stays_on);
}

// -- an axis and what happened to it --

/// More periods than an axis takes to come to what it is after a step.
const SETTLED_WITHIN: usize = 150;
/// More periods than a move over the travel takes, and than a homing.
const ARRIVED_WITHIN: usize = 3000;
/// Fewer periods than a homing or a move takes, and enough for the axis to be at its speed.
const UNDER_WAY_AFTER: usize = 60;
/// More periods than a drive may take to act on an enable, and on a motion.
const ENABLE_GIVEN_UP_WITHIN: usize = 1100;
const MOTION_GIVEN_UP_WITHIN: usize = 120;
/// More periods than a late drive takes to take a move.
const MOVE_TAKEN_WITHIN: usize = 60;
/// More periods than a drive is late.
const REACHES_THE_DRIVE_WITHIN: usize = 10;

struct History {
    drive: Drive,
    rig: Rig,
    stated: Stated,
    behaviour: Behaviour,
    expected: Expected,
    /// Where the last move given goes.
    end: i32,
    told: Vec<String>,
}

impl History {
    fn started(drive: Drive, stated: Stated, behaviour: Behaviour) -> History {
        let rig = drive.started(stated, behaviour);
        History { drive, rig, stated, behaviour, expected: Expected::AT_THE_START, end: 0, told: Vec::new() }
    }

    /// What the axis shows, in the terms of what is expected of it.
    fn shows(&self) -> (Expected, AxisState) {
        let name = self.drive.axis();
        let axis = self.rig.axis(name);
        let raised = |code: &str| self.rig.reading(&format!("{name}.{code}")).value == Value::Boolean(true);
        let shown = Expected {
            on: self.drive.powered(&self.rig),
            referenced: axis.referenced,
            doing: match (axis.held, axis.state) {
                (true, _) => Doing::Held,
                (_, AxisState::Homing) => Doing::Homing,
                (_, AxisState::Moving) if axis.target.is_some() => Doing::Moving,
                (_, AxisState::Moving) => Doing::Following,
                _ => Doing::Standing,
            },
            has_move_end: axis.target.is_some(),
            fault: raised(axis_condition::DRIVE_FAULT),
            circuit_open: axis.safe_torque_off == Some(true),
            power_lost: raised(axis_condition::POWER_LOST),
            homing_failed: raised(axis_condition::HOMING_FAILED),
            not_taken: raised(axis_condition::COMMAND_NOT_TAKEN),
            // The state tells.
            given_up: self.expected.given_up,
        };
        (shown, axis.state)
    }

    fn as_expected(&self) -> bool {
        self.shows() == (self.expected, self.expected.state())
    }

    fn position(&self) -> i32 {
        self.rig.axis(self.drive.axis()).position
    }

    fn speed(&self) -> i32 {
        self.rig.axis(self.drive.axis()).speed
    }

    fn now(&self) -> (Expected, i32) {
        (self.expected, self.position())
    }

    fn broken(&self, rule: &str) -> ! {
        let (expected, shows) = ((self.expected, self.expected.state()), self.shows());
        panic!("{rule}\nexpected: {expected:?}\n   shows: {shows:?}\nafter:\n  {}", self.told.join("\n  "));
    }

    fn far_end(&self) -> i32 {
        let [low, high] = self.drive.travel();
        if self.position() < (low + high) / 2 { high } else { low }
    }

    /// Gives a command, which is to be answered so.
    fn give(&mut self, command: Command, expected: Answer) {
        let end = self.far_end();
        let sent = match command {
            Enable => AxisCommand::Enable,
            Disable => AxisCommand::Disable,
            Home => AxisCommand::Home,
            Move => AxisCommand::MoveTo { position: end.into(), direction: None },
            Speed => AxisCommand::Speed { speed: self.drive.rates()[0] },
            Torque => AxisCommand::Torque { torque: 10.0 },
            Hold => AxisCommand::Hold,
            Resume => AxisCommand::Resume,
            Stop => AxisCommand::Stop,
            Reset => AxisCommand::ResetFault,
        };
        let answer = match self.rig.command(self.drive.axis(), Value::AxisCommand(sent)) {
            Some(Outcome::Applied) => Ok(()),
            Some(Outcome::Rejected(Reason::Axis(refusal))) => Err(refusal),
            other => panic!("{command:?} came out as {other:?}"),
        };
        self.told.push(format!("{command:?}: {answer:?}"));
        if answer != expected {
            self.broken(&format!("{command:?} is to be answered {expected:?}"));
        }
        if answer == TAKEN {
            self.expected = self.expected.after(Given(command), self.stated);
            self.end = if command == Move { end } else { self.end };
        }
    }

    /// Lets a step happen, without waiting for what it makes of the axis.
    fn happens(&mut self, step: Step) {
        match step {
            Given(command) => {
                // A move is refused until the drive has taken the one before.
                if command == Move && self.expected.doing == Doing::Moving {
                    self.rig.steps(MOVE_TAKEN_WITHIN);
                }
                return self.give(command, self.expected.answer(command, self.stated));
            }
            NotTaken(command) => {
                self.rig.steps(REACHES_THE_DRIVE_WITHIN);
                self.drive.acts(&self.rig, false);
                self.give(command, TAKEN);
                self.rig.steps(if command == Enable { ENABLE_GIVEN_UP_WITHIN } else { MOTION_GIVEN_UP_WITHIN });
                self.drive.acts(&self.rig, true);
                self.rig.steps(REACHES_THE_DRIVE_WITHIN);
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
                self.drive.does(&self.rig, step);
            }
            _ => self.drive.does(&self.rig, step),
        }
        self.told.push(format!("{step:?}"));
        self.expected = self.expected.after(step, self.stated);
    }

    fn without_exchanges(&mut self, count: usize) {
        self.rig.sim.set_failing(true);
        self.rig.steps(count);
        self.rig.sim.set_failing(false);
        self.rig.step();
    }

    /// The axis comes to what is expected of it after a step. `before` is what it was, and where.
    fn settles(&mut self, step: Step, before: (Expected, i32)) {
        // A late drive may begin a motion while the axis is switched off, as it stood until then.
        let brakes_first = step == Given(Disable) && self.stated.disable == StopFirst && self.behaviour.late == 0;
        let limit = if matches!(step, Arrives | HomingFails) { ARRIVED_WITHIN } else { SETTLED_WITHIN };
        // What was on its way to the drive still shows for as long as the drive is late.
        let late = self.behaviour.late;
        let (mut periods, mut settled, mut untold) = (0, 0, 0);
        loop {
            let is_so = self.as_expected() && !(self.expected.stands() && self.speed() != 0);
            settled = if is_so { settled + 1 } else { 0 };
            if settled > 2 * late {
                break;
            }
            if periods == limit {
                self.broken("does not come to what is expected");
            }
            let (was_on, speed) = (self.drive.powered(&self.rig), self.speed());
            self.rig.step();
            if brakes_first && speed != 0 && was_on && !self.drive.powered(&self.rig) {
                self.broken("is switched off in motion");
            }
            let tells = matches!(self.shows().1, AxisState::Moving | AxisState::Homing);
            untold = if self.speed() == 0 || tells { 0 } else { untold + 1 };
            if untold > 2 * late {
                self.broken("moves and does not tell");
            }
            periods += 1;
        }
        let position = self.position();
        if self.expected.has_move_end && self.rig.axis(self.drive.axis()).target != Some(self.end) {
            self.broken("does not go where it was sent");
        }
        if step == Arrives && position != if self.expected.has_move_end { self.end } else { 0 } {
            self.broken(&format!("arrived at {position}"));
        }
        if late == 0 && before.0.stands() && self.expected.stands() && position != before.1 {
            self.broken(&format!("stood at {} and went to {position}", before.1));
        }
    }

    /// A step, and what it makes of the axis, which stays so for some periods.
    fn goes_on(&mut self, step: Step, stays: usize) {
        let before = self.now();
        self.happens(step);
        self.settles(step, before);
        self.stays(stays);
    }

    fn stays(&mut self, periods: usize) {
        let position = self.position();
        for _ in 0..periods {
            self.rig.step();
            if !self.as_expected() || self.expected.stands() && self.position() != position {
                self.broken("does not stay so");
            }
        }
    }
}

// -- the drives --

#[derive(Debug, Clone, Copy)]
enum Drive {
    Ix7nh,
    Ecomodul,
}

impl Drive {
    fn axis(self) -> &'static str {
        self.axes()[0]
    }

    /// The axes of the machine, the one the tests command first.
    fn axes(self) -> &'static [&'static str] {
        match self {
            Ix7nh => &["Slide"],
            Ecomodul => &["Light1", "Light2"],
        }
    }

    /// Where the drive is on its ring.
    fn position(self) -> u16 {
        match self {
            Ix7nh => 2,
            Ecomodul => 0,
        }
    }

    /// The travel in the drive's units. A move over half of it takes longer than a step.
    fn travel(self) -> [i32; 2] {
        match self {
            Ix7nh => [0, 500_000],
            Ecomodul => [0, 200_000],
        }
    }

    /// The speed and the acceleration of a move, so low that a stop takes several periods.
    fn rates(self) -> [f64; 2] {
        match self {
            Ix7nh => [100_000.0, 500_000.0],
            Ecomodul => [40_000.0, 200_000.0],
        }
    }

    /// A machine with this drive, in control of it.
    fn started(self, stated: Stated, behaviour: Behaviour) -> Rig {
        const HOMING_PERIODS: u32 = 200;
        let (machine, setup, ring) = match self {
            Ix7nh => {
                let homing = Homing::new(HomingMethod::Stop { at: Side::Negative, at_index_pulse: false }, 50_000.0);
                let setup = AxisSetup::default().homing(homing.zero_speed(10_000.0)).position_window(1000.0);
                let mut drive = SimIx7nh::new();
                drive.homing_periods = HOMING_PERIODS;
                drive.keep_homing_attained(behaviour.keeps_attained);
                let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL1008"), drive];
                (include_str!("machines/slide.toml").to_owned(), setup, ring)
            }
            Ecomodul => {
                let method = HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false };
                let homing = Homing::new(method, 40_000.0).zero_speed(800.0).acceleration(400_000.0);
                let mut module = SimEcomodul::new();
                module.homing_periods = HOMING_PERIODS;
                let machine = include_str!("machines/lights.toml");
                let machine = machine.replacen("[signal.Light1]\n", "[signal.Light1]\nrated_current = 2000\n", 1);
                (machine, AxisSetup::default().homing(homing), ring![module])
            }
        };
        let families = Families::new().family(Terminals).family(Ix7nhFactory).family(EcomodulFactory);
        let mut config = ethercat_machine_file::config(&machine, &families).expect("the machine file loads");
        let setup = setup.keeps_reference(stated.keeps_reference).disable_while_moving(stated.disable);
        let [low, high] = self.travel().map(|end| Some(f64::from(end)));
        let [speed, acceleration] = self.rates().map(Some);
        for axis in self.axes() {
            let axis = config.axis(axis);
            config.configure(axis, setup.clone());
            config.limit(axis, Quantity::Position, Limits { min: low, max: high });
            config.limit(axis, Quantity::Speed, Limits { min: None, max: speed });
            config.limit(axis, Quantity::Acceleration, Limits { min: None, max: acceleration });
        }

        let mut rig = Rig::new(config, ring);
        rig.sim.set_late(self.position(), behaviour.late);
        for (setting, rate) in [axis_part::MOVE_SPEED, axis_part::MOVE_ACCELERATION].iter().zip(self.rates()) {
            rig.send(&format!("{}.{setting}", self.axis()), Value::Float(Some(rate)));
        }
        rig.steps(2);
        rig
    }

    /// The iX7NH never brakes by itself. The ECOMODUL has no hold, and does not tell of its safety
    /// circuit.
    fn can(self, step: Step) -> bool {
        match self {
            Ix7nh => step != DriveBrakes,
            Ecomodul => !matches!(step, Given(Hold | Resume) | CircuitOpens | CircuitCloses),
        }
    }

    fn does(self, rig: &Rig, step: Step) {
        const REACHED_AND_ACKNOWLEDGE: u16 = 1 << 10 | 1 << 12;
        match self {
            Ix7nh => rig.sim.with_device::<SimIx7nh, _>(self.position(), |drive| match step {
                Fault => drive.inject_fault(0x51),
                PowerLost => drive.drop_power(),
                HomingFails => drive.fail_next_homing(),
                CircuitOpens => drive.set_sto_open(true),
                CircuitCloses => drive.set_sto_open(false),
                StatusBitsMissing => drive.hide_status_bits(REACHED_AND_ACKNOWLEDGE),
                _ => {}
            }),
            Ecomodul => rig.sim.with_device::<SimEcomodul, _>(self.position(), |module| match step {
                Fault => module.inject_fault(1, 0x7305),
                PowerLost => module.drop_power(1),
                HomingFails => module.fail_next_homing(1),
                DriveBrakes => module.quick_stop(1),
                StatusBitsMissing => module.hide_status_bits(REACHED_AND_ACKNOWLEDGE),
                _ => {}
            }),
        }
    }

    /// Whether the drive acts on what it is sent, from now on.
    fn acts(self, rig: &Rig, acts: bool) {
        match self {
            Ix7nh => rig.sim.with_device::<SimIx7nh, _>(self.position(), |drive| drive.set_answering(acts)),
            Ecomodul => rig.sim.with_device::<SimEcomodul, _>(self.position(), |module| module.set_answering(acts)),
        }
    }

    fn powered(self, rig: &Rig) -> bool {
        match self {
            Ix7nh => rig.sim.with_device::<SimIx7nh, _>(self.position(), |drive| drive.powered()),
            Ecomodul => rig.sim.with_device::<SimEcomodul, _>(self.position(), |module| module.powered(1)),
        }
    }
}
