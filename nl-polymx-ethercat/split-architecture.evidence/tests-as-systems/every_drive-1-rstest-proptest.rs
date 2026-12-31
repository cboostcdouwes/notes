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

/// Each row is a situation: what the axis is brought to, the step that leads from there to the
/// situation, and the answers. A `Disable` and a `Stop` are taken in all of them.
#[rustfmt::skip]
#[rstest]
//                                                                          Enable              Home                Move                Speed, Torque       Hold                Resume              Reset
#[case::off(                 &[],          None,                   LASTS,  [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::enable_not_taken(    &[],          Some(NotTaken(Enable)), LASTS,  [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::coming_on(           &[],          Some(Given(Enable)),    PASSES, [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::not_homed(           &[],          Some(Given(Enable)),    LASTS,  [TAKEN,              TAKEN,              Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)])]
#[case::homing(              ON,           Some(Given(Home)),      LASTS,  [TAKEN,              Err(Busy),          Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)])]
#[case::homing_failed(       HOMING_AGAIN, Some(HomingFails),      LASTS,  [TAKEN,              TAKEN,              Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)])]
#[case::homing_cut_off(      HOMING_AGAIN, Some(PowerLost),        LASTS,  [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::homed(               HOMING,       Some(Arrives),          LASTS,  [TAKEN,              TAKEN,              TAKEN,              TAKEN,              Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::homing_again(        HOMED,        Some(Given(Home)),      LASTS,  [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::moving(              HOMED,        Some(Given(Move)),      LASTS,  [TAKEN,              Err(Busy),          TAKEN,              Err(Busy),          TAKEN,              Err(NotHeld),       Err(NotFaulted)])]
#[case::move_cut_off(        MOVING,       Some(PowerLost),        LASTS,  [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)])]
#[case::arrived(             MOVING,       Some(Arrives),          LASTS,  [TAKEN,              TAKEN,              TAKEN,              TAKEN,              Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::following(           HOMED,        Some(Given(Speed)),     LASTS,  [TAKEN,              Err(Busy),          Err(Busy),          TAKEN,              Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::braking(             MOVING,       Some(Given(Stop)),      PASSES, [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          Err(NoMove),        Err(NotHeld),       Err(NotFaulted)])]
#[case::braking_for_a_hold(  MOVING,       Some(Given(Hold)),      PASSES, [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          TAKEN,              Err(Busy),          Err(NotFaulted)])]
#[case::held(                MOVING,       Some(Given(Hold)),      LASTS,  [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          TAKEN,              TAKEN,              Err(NotFaulted)])]
#[case::braking_to_go_off(   MOVING,       Some(Given(Disable)),   PASSES, [Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy)])]
#[case::given_up(            HOMED,        Some(NotTaken(Move)),   LASTS,  [TAKEN,              TAKEN,              Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(NotFaulted)])]
#[case::circuit_open(        HOMED,        Some(CircuitOpens),     LASTS,  [Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(NotFaulted)])]
#[case::fault(               &[],          Some(Fault),            LASTS,  [Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       TAKEN])]
fn every_command_is_answered(
    #[values(Ix7nh, Ecomodul)] drive: Drive,
    #[case] from: &[Step],
    #[case] step: Option<Step>,
    #[case] lasts: bool,
    #[case] answers: [Answer; 7],
) {
    let [enable, home, a_move, follow, hold, resume, reset] = answers;
    let answers = [enable, TAKEN, home, a_move, follow, follow, hold, resume, TAKEN, reset];
    if !from.iter().chain(&step).all(|step| drive.can(*step)) {
        return;
    }
    for (command, answer) in COMMANDS.into_iter().zip(answers).filter(|(command, _)| drive.can(Given(*command))) {
        let answered = || -> Result<(), TestCaseError> {
            let mut history = History::started(drive, KEEPS_ITS_REFERENCE, Behaviour::default());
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
            prop_assert_eq!(history.give(command), answer);
            history.settles(Given(command), before)?;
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
        move_end: None,
        fault: false,
        circuit_open: false,
        power_lost: false,
        homing_failed: false,
        not_taken: false,
        given_up: false,
    };

    /// After a step that happened, which for a command is one that was taken. A move goes to `end`.
    fn after(self, step: Step, stated: Stated, end: i32) -> Expected {
        let stopped = Expected {
            doing: Doing::Standing,
            move_end: None,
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
            Given(Move) => Expected { doing: Doing::Moving, move_end: Some(end), ..self },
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
        5 => prop::sample::select(&COMMANDS[..]).prop_map(Given),
        3 => prop::sample::select(vec![Enable, Home, Move, Hold, Resume]).prop_map(Given),
        3 => Just(Arrives),
        1 => prop::sample::select(vec![Enable, Home, Move, Speed]).prop_map(NotTaken),
        2 => prop::sample::select(vec![HomingFails, DriveBrakes, Fault, PowerLost, ControlLost]),
        2 => prop::sample::select(vec![CircuitOpens, CircuitCloses, CircuitCloses]),
        1 => prop_oneof![(1usize..4).prop_map(ExchangesFail), Just(StatusBitsMissing)],
    ]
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

/// Steps up to eight periods apart, on an axis that is off, homed or moving at first. A step that cannot happen
/// is left out.
#[rstest]
fn whatever_happens_the_axis_is_as_expected(#[values(Ix7nh, Ecomodul)] drive: Drive) {
    let config = ProptestConfig { cases: 200, failure_persistence: None, ..ProptestConfig::default() };
    proptest!(config, |(
        stated in any_statement(),
        behaviour in any_behaviour(),
        first in prop::sample::select(vec![&[], HOMED, MOVING]),
        then in prop::collection::vec((any_step(), 0usize..8), 0..=24),
    )| {
        let mut history = History::started(drive, stated, behaviour);
        for (step, stays) in first.iter().map(|step| (*step, 0)).chain(then) {
            history.goes_on(step, stays)?;
        }
    });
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
        history.goes_on(*step, UNDER_WAY_AFTER).unwrap();
    }
    assert_eq!(history.give(Disable), answer);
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
/// More periods than a drive is late.
const REACHES_THE_DRIVE_WITHIN: usize = 10;

struct History {
    drive: Drive,
    rig: Rig,
    stated: Stated,
    behaviour: Behaviour,
    expected: Expected,
    told: Vec<String>,
}

impl History {
    fn started(drive: Drive, stated: Stated, behaviour: Behaviour) -> History {
        let rig = drive.started(stated, behaviour);
        History { drive, rig, stated, behaviour, expected: Expected::AT_THE_START, told: Vec::new() }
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
            move_end: axis.target,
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

    fn broken(&self, rule: &str) -> TestCaseError {
        let (expected, shows) = ((self.expected, self.expected.state()), self.shows());
        let told = self.told.join("\n  ");
        TestCaseError::fail(format!("{rule}\nexpected: {expected:?}\n   shows: {shows:?}\nafter:\n  {told}"))
    }

    fn far_end(&self) -> i32 {
        let [low, high] = self.drive.travel();
        if self.position() < (low + high) / 2 { high } else { low }
    }

    /// Gives a command, and expects of the axis what it makes of it where it is taken.
    fn give(&mut self, command: Command) -> Answer {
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
        if answer == TAKEN {
            self.expected = self.expected.after(Given(command), self.stated, end);
        }
        answer
    }

    /// Lets a step happen, without waiting for what it makes of the axis. Whether it can.
    fn happens(&mut self, step: Step) -> bool {
        if !self.expected.can_happen(step) || !self.drive.can(step) {
            return false;
        }
        match step {
            Given(command) => {
                self.give(command).ok();
                return true;
            }
            NotTaken(command) => {
                self.rig.steps(REACHES_THE_DRIVE_WITHIN);
                self.drive.acts(&self.rig, false);
                let taken = self.give(command) == TAKEN;
                if taken {
                    self.rig.steps(if command == Enable { ENABLE_GIVEN_UP_WITHIN } else { MOTION_GIVEN_UP_WITHIN });
                }
                self.drive.acts(&self.rig, true);
                self.rig.steps(REACHES_THE_DRIVE_WITHIN);
                if !taken {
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
                self.drive.does(&self.rig, step);
            }
            _ => self.drive.does(&self.rig, step),
        }
        self.told.push(format!("{step:?}"));
        self.expected = self.expected.after(step, self.stated, 0);
        true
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
                return Err(self.broken("does not come to what is expected"));
            }
            let (was_on, speed) = (self.drive.powered(&self.rig), self.speed());
            self.rig.step();
            if brakes_first && speed != 0 && was_on && !self.drive.powered(&self.rig) {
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
