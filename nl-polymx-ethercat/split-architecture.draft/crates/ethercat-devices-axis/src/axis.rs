//! One axis behind a CiA 402 drive, the same for every model: which commands it accepts, what it
//! is doing, and what its drive is sent. Three rules hold it together:
//!
//! - [`Axis::command`] only decides and remembers;
//! - [`Axis::period`] takes what the drive reported and goes one step on;
//! - [`Axis::sent`] is a function of the two: a period without fresh inputs sends the same again,
//!   but for what a command changed since.
//!
//! What a model does its own way is its [`Model`].

use crate::cia402::{
    self, ACKNOWLEDGE, CHANGE_IMMEDIATELY, DISABLE_VOLTAGE, DriveState, ENABLE_OPERATION, FAULT_RESET, HALT, HOMING,
    HOMING_ERROR, HomingNumbers, PROFILE_POSITION, QUICK_STOP, SHUTDOWN, START, TARGET_REACHED,
};
use ethercat_port::{AxisFeature, AxisRefusal, AxisState, Reason, axis_condition};
use ethercat_realtime::{AxisReading, DriveCommand, HomingMethod, MoveRates};
use std::time::Duration;

/// How long the drive may take to answer a step of a command: to show a mode, to acknowledge a
/// setpoint or a start, to leave its fault under a reset, to slow down for a stop.
pub(crate) const COMMAND_DEADLINE: Duration = Duration::from_secs(1);

/// How long the drive may take to switch its power stage on. The iX7NH takes it up to 3 s after
/// its supply came on (V1.7 p. 3-23), and searches its commutation for up to 5 s (0x201C).
const ENABLE_DEADLINE: Duration = Duration::from_secs(10);

/// How a drive brakes with its power stage on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Brake {
    /// By Halt, which the drive gets whenever nothing is to move: it may still hold the setpoint
    /// of a move that is over.
    Halt,
    /// By Quick Stop, with an option that keeps the stage on. The drive discards its setpoint.
    QuickStop,
}

/// What CiA 402 leaves to the drive, as one model does it. Speeds and accelerations are per
/// second and per second squared, in the unit of the axis's positions.
#[derive(Debug)]
pub(crate) struct Model {
    pub brake: Brake,
    /// Modes of operation (0x6060) that follow a speed (0x60FF) and a torque (0x6071).
    pub speed_mode: i8,
    pub torque_mode: i8,
    /// Periods a move's target is sent for before the start edge that acts on it.
    pub settle: u8,
    /// The drive's steps of a speed for 1 per second, and the highest speed its objects take.
    pub speed_steps: u32,
    pub highest_speed: u32,
    /// One of the drive's steps of an acceleration, per second squared.
    pub acceleration_step: u32,
    /// The highest torque its object takes, in the drive's steps.
    pub highest_torque: i16,
    pub homing: HomingNumbers,
    /// Whether Homing Attained can stay high in the mode of moves, until homing mode is back.
    pub attained_can_stay: bool,
    /// Whether a method searches the reference at the second homing speed (0x6099:02).
    pub uses_zero_speed: fn(HomingMethod) -> bool,
    pub features: &'static [AxisFeature],
    pub fault_codes: &'static [(u32, &'static str)],
}

/// A move, in the values the drive's objects take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Move {
    pub position: i32,
    pub speed: u32,
    pub acceleration: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motion {
    Home,
    Move(Move),
    Speed(i32),
    Torque(i16),
}

/// How far the drive is with a motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The mode and the target are sent, for so many more periods at least, and the axis stands.
    Arm(u8),
    /// As `Arm`, while the drive goes on with the motion before.
    Replace,
    /// Bit 4 is up: until the drive acknowledges a move, and until it has homed. Homing Attained
    /// and Homing Error may still be the last run's until they were seen low.
    Start {
        attained_low: bool,
        error_low: bool,
    },
    /// Bit 4 is down for a period before the homing mode ends.
    Release,
    /// The homing is over: until the drive shows the mode of moves.
    LeaveHoming,
    /// Homing Attained stayed high in the mode of moves, where it reads as an acknowledge that
    /// never ends. An iX7NH lowers it once it is back in homing mode.
    ClearAttained,
    Running,
}

/// What the axis is doing with its power stage on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Standing,
    Making(Motion, Step),
    /// Braking, with the move a hold keeps.
    Stopping(Motion, Option<Move>),
    /// Standing, with a move for a resume to make.
    Held(Move),
}

/// How far a motion got at the drive, which acts on what it is sent some periods later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Begun {
    /// Nothing that moves the axis was sent.
    NotSent,
    Sent,
    /// The drive took the move, and the axis can still stand: an iX7NH began 2 of 514 recorded moves
    /// 10 and 13 periods of 10 ms after it had acknowledged them.
    Taken,
    Begun,
}

/// Why a power stage is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Off {
    /// From the start, after a `Disable`, a fault or its reset.
    Asked,
    /// It went off without a `Disable` or a fault, or an open circuit kept it from coming on.
    Lost,
    /// The drive ignored the last `Enable` or fault reset for too long.
    DriveIgnored,
}

/// The power stage, until the next command to it. The counts are periods waited for the drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Off(Off),
    ComingOn {
        waited: u32,
    },
    On,
    /// Switched off, and the drive has not shown it off yet. Until then an `Enable` waits, so
    /// that one right behind a `Disable` does not leave on whatever ran.
    GoingOff {
        on_again: bool,
    },
    /// Fault Reset goes out while the drive is `in_fault`: from the period it shows its fault
    /// state until it has left it, because a drive may look at the bit only now and then (an
    /// ECOMODUL cleared its fault on 2 of 14 resets of one 10 ms period). It waits for the fault
    /// state while the drive still reacts to the fault, and never goes to a later fault.
    Resetting {
        in_fault: bool,
        waited: u32,
    },
}

/// What the drive reported in an exchange, in its own values.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Reported {
    pub statusword: u16,
    pub mode: i8,
    pub position: i32,
    pub speed: i32,
    pub torque: Option<i16>,
    pub error_code: u16,
    /// `None` where the drive does not tell.
    pub safe_torque_off: Option<bool>,
}

impl Reported {
    fn state(&self) -> Option<DriveState> {
        DriveState::from_statusword(self.statusword)
    }

    fn fault(&self) -> bool {
        self.state().is_some_and(DriveState::is_fault)
    }

    fn circuit_open(&self) -> bool {
        self.safe_torque_off == Some(true)
    }
}

/// What the drive is sent, in its own values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sent {
    pub controlword: u16,
    pub mode: i8,
    pub to: Move,
    pub speed: i32,
    pub torque: i16,
}

/// The conditions of every axis, in the order [`Axis::conditions`] gives their levels.
pub(crate) const CONDITIONS: [&str; 4] = [
    axis_condition::DRIVE_FAULT,
    axis_condition::POWER_LOST,
    axis_condition::HOMING_FAILED,
    axis_condition::DRIVE_IGNORED_COMMAND,
];

/// What the machine states of an axis, in the drive's values.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Stated {
    /// The reference holds while the power stage is off, where the axis stood when it went off.
    pub keeps_reference: bool,
    pub highest_acceleration: u32,
    /// How close to its target a move ends; `None` leaves that to the drive.
    pub window: Option<u32>,
    /// The drive's steps of a torque for the motor's rated torque. Without, the axis has none.
    pub rated_torque: Option<u16>,
}

#[derive(Debug, Clone)]
pub(crate) struct Axis {
    model: &'static Model,
    pub stated: Stated,
    /// The drive holds the settings a motion relies on, read back at the start. Without, the axis
    /// accepts no motion.
    pub setup_verified: bool,
    reported: Reported,
    stage: Stage,
    doing: Doing,
    /// The last move ended by itself: the drive holds its target, without a Halt.
    at_target: bool,
    homed: bool,
    homing_failed: bool,
    /// The drive ignored the last motion or its stop for too long. Only a home recovers.
    given_up: bool,
    /// The move under way or last made. Its acceleration is also the one a stop brakes at.
    to: Move,
    /// What the drive showed of the motion since it was sent.
    begun: Begun,
    /// Periods the drive did not answer the step it is at, or did not slow down for a stop.
    waited: u32,
    /// The lowest speed since the stop.
    slowest: u32,
    command_periods: u32,
    enable_periods: u32,
}

/// The periods a time takes, rounded up.
fn periods(time: Duration, period: Duration) -> u32 {
    u32::try_from(time.as_nanos().div_ceil(period.as_nanos().max(1))).unwrap_or(u32::MAX)
}

impl Axis {
    pub fn new(model: &'static Model, period: Duration) -> Axis {
        Axis {
            model,
            stated: Stated::default(),
            setup_verified: false,
            reported: Reported::default(),
            stage: Stage::Off(Off::Asked),
            doing: Doing::Standing,
            at_target: false,
            homed: false,
            homing_failed: false,
            given_up: false,
            to: Move::default(),
            begun: Begun::NotSent,
            waited: 0,
            slowest: 0,
            command_periods: periods(COMMAND_DEADLINE, period),
            enable_periods: periods(ENABLE_DEADLINE, period),
        }
    }

    /// Takes what the machine states, before the start. A stop before the first move brakes at
    /// the highest acceleration.
    pub fn state(&mut self, stated: Stated) {
        self.stated = stated;
        self.to.acceleration = stated.highest_acceleration;
    }

    // -- commands --

    /// One command: accepted, or refused with why. `rates` come with a move.
    pub fn command(&mut self, command: DriveCommand, rates: Option<MoveRates>) -> Result<(), Reason> {
        let motion = match command {
            DriveCommand::Enable => return Ok(self.enable()?),
            DriveCommand::Disable => {
                self.switch_off();
                return Ok(());
            }
            DriveCommand::Stop => {
                self.stop();
                return Ok(());
            }
            DriveCommand::ResetFault => return Ok(self.reset_fault()?),
            DriveCommand::Hold => return Ok(self.hold()?),
            DriveCommand::Resume => return Ok(self.resume()?),
            DriveCommand::MoveBy { .. } => return Err(Reason::NoSuchCommand),
            DriveCommand::Home => {
                self.powered()?;
                Motion::Home
            }
            DriveCommand::MoveTo { position, .. } => {
                self.ready()?;
                Motion::Move(self.a_move(position, rates.ok_or(Reason::NoSuchCommand)?)?)
            }
            DriveCommand::Speed { speed } => {
                self.ready()?;
                let within = speed.unsigned_abs() <= self.model.highest_speed;
                let steps = within.then(|| speed.checked_mul(self.model.speed_steps as i32)).flatten();
                Motion::Speed(steps.ok_or(Reason::OutOfRange)?)
            }
            DriveCommand::Torque { torque } => {
                self.ready()?;
                let rated = self.stated.rated_torque.ok_or(Reason::NoSuchCommand)?;
                let steps = i16::try_from(i64::from(torque) * i64::from(rated) / 1000).ok();
                let within = |steps: &i16| steps.unsigned_abs() <= self.model.highest_torque.unsigned_abs();
                Motion::Torque(steps.filter(within).ok_or(Reason::OutOfRange)?)
            }
        };
        Ok(self.start(motion)?)
    }

    fn a_move(&self, position: i32, rates: MoveRates) -> Result<Move, Reason> {
        let acceleration = rates.acceleration / self.model.acceleration_step;
        if !(1..=self.model.highest_speed).contains(&rates.speed) || acceleration == 0 {
            return Err(Reason::OutOfRange);
        }
        Ok(Move { position, speed: rates.speed * self.model.speed_steps, acceleration })
    }

    /// Whether the axis can move at all. The safety circuit comes before the power stage it
    /// switched off: "not enabled" sends an operator to a command that is not missing.
    fn powered(&self) -> Result<(), AxisRefusal> {
        match self.stage {
            _ if self.reported.fault() => Err(AxisRefusal::Faulted),
            _ if self.reported.circuit_open() => Err(AxisRefusal::SafeTorqueOff),
            _ if !self.setup_verified => Err(AxisRefusal::SetupUnverified),
            Stage::On => Ok(()),
            _ => Err(AxisRefusal::NotEnabled),
        }
    }

    /// Whether the axis accepts motion from a reference.
    fn ready(&self) -> Result<(), AxisRefusal> {
        if self.given_up {
            return Err(AxisRefusal::Faulted);
        }
        self.powered()?;
        self.homed.then_some(()).ok_or(AxisRefusal::NotHomed)
    }

    fn enable(&mut self) -> Result<(), AxisRefusal> {
        if self.reported.fault() {
            return Err(AxisRefusal::Faulted);
        }
        // A drive acts on no power command while its circuit is open.
        if self.reported.circuit_open() {
            return Err(AxisRefusal::SafeTorqueOff);
        }
        self.stage = match self.stage {
            Stage::Off(_) | Stage::Resetting { .. } => Stage::ComingOn { waited: 0 },
            Stage::GoingOff { .. } => Stage::GoingOff { on_again: true },
            on => on,
        };
        Ok(())
    }

    fn switch_off(&mut self) {
        self.stage = match self.stage {
            Stage::On | Stage::GoingOff { .. } => Stage::GoingOff { on_again: false },
            Stage::ComingOn { .. } => Stage::Off(Off::Asked),
            off => off,
        };
        self.powerless();
    }

    /// Nothing is under way without power, and the reference goes unless the machine states that
    /// it holds. An axis that had not stopped loses it all the same: no drive is sure to count
    /// where it ends up.
    fn powerless(&mut self) {
        self.at_target = false;
        self.homed &= self.stated.keeps_reference && self.stopped();
        self.doing = Doing::Standing;
    }

    fn stopped(&self) -> bool {
        matches!(self.doing, Doing::Standing | Doing::Held(_))
    }

    /// One fault reset, at standstill, for a fault the drive itself reports.
    fn reset_fault(&mut self) -> Result<(), AxisRefusal> {
        if !self.reported.fault() {
            return Err(AxisRefusal::NotFaulted);
        }
        if self.reported.speed != 0 || matches!(self.stage, Stage::Resetting { .. }) {
            return Err(AxisRefusal::Busy);
        }
        let in_fault = self.reported.state() == Some(DriveState::Fault);
        self.stage = Stage::Resetting { in_fault, waited: 0 };
        Ok(())
    }

    /// Makes a motion from standstill, or in place of one of its kind that the drive acts on.
    fn start(&mut self, motion: Motion) -> Result<(), AxisRefusal> {
        use Motion::{Home, Move, Speed, Torque};
        let step = match (self.doing, motion) {
            (Doing::Standing, _) => Step::Arm(if matches!(motion, Move(_)) { self.model.settle } else { 0 }),
            (Doing::Making(Move(_), Step::Running), Move(_)) => Step::Replace,
            (Doing::Making(Speed(_) | Torque(_), Step::Running), Speed(_) | Torque(_)) => Step::Replace,
            (Doing::Making(Speed(_) | Torque(_), step), Speed(_) | Torque(_)) => step,
            _ => return Err(AxisRefusal::Busy),
        };
        match motion {
            Move(to) => self.to = to,
            _ => self.to.acceleration = self.stated.highest_acceleration,
        }
        if motion == Home {
            self.given_up = false;
            self.homing_failed = false;
        }
        self.doing = Doing::Making(motion, step);
        self.begun = Begun::NotSent;
        self.at_target &= step != Step::Arm(0) || matches!(motion, Move(_) | Home);
        self.waited = 0;
        Ok(())
    }

    /// Brakes what is made and drops what is held. With nothing under way it does nothing, so a
    /// function can call it every period.
    fn stop(&mut self) {
        self.brake(None);
    }

    fn brake(&mut self, held: Option<Move>) {
        self.doing = match self.doing {
            Doing::Making(motion, _) => {
                self.at_target = false;
                self.homed &= motion != Motion::Home;
                self.waited = 0;
                self.slowest = u32::MAX;
                Doing::Stopping(motion, held)
            }
            Doing::Stopping(motion, _) => Doing::Stopping(motion, held),
            Doing::Standing | Doing::Held(_) => Doing::Standing,
        };
    }

    /// Brakes a move as `stop` does and keeps it for a resume.
    fn hold(&mut self) -> Result<(), AxisRefusal> {
        match self.doing {
            _ if self.reported.fault() || self.given_up => Err(AxisRefusal::Faulted),
            Doing::Held(_) | Doing::Stopping(_, Some(_)) => Ok(()),
            Doing::Making(Motion::Move(to), _) => {
                self.brake(Some(to));
                Ok(())
            }
            _ => self.powered().and(Err(AxisRefusal::NoMove)),
        }
    }

    fn resume(&mut self) -> Result<(), AxisRefusal> {
        self.ready()?;
        match self.doing {
            Doing::Held(to) => {
                self.doing = Doing::Standing;
                self.start(Motion::Move(to))
            }
            Doing::Stopping(_, Some(_)) => Err(AxisRefusal::Busy),
            _ => Err(AxisRefusal::NotHeld),
        }
    }

    // -- one period --

    /// Takes what the drive reported, and goes one step on.
    pub fn period(&mut self, reported: Reported) {
        self.reported = reported;
        self.homed &= !reported.fault();
        self.stage = self.next_stage();
        if self.stage != Stage::On {
            return self.powerless();
        }
        // A drive can still show itself on for a while after an open circuit took the torque.
        self.homed &= !reported.circuit_open() || self.stopped();
        // An open circuit, or a Quick Stop of the drive's own, ends whatever ran. A drive can still
        // be in the Quick Stop of the motion before when the next one is armed.
        let runs = !matches!(self.doing, Doing::Stopping(..) | Doing::Making(_, Step::Arm(_)));
        if reported.circuit_open() || (reported.state() == Some(DriveState::QuickStopActive) && runs) {
            self.stop();
        }
        self.begun = self.next_begun();
        match self.doing {
            Doing::Making(motion, step) => self.advance(motion, step),
            Doing::Stopping(_, held) if self.stands() => {
                self.doing = held.map_or(Doing::Standing, Doing::Held);
            }
            Doing::Stopping(..) => self.watch_the_stop(),
            Doing::Standing | Doing::Held(_) => {}
        }
    }

    fn next_stage(&self) -> Stage {
        let state = self.reported.state();
        let on = match state {
            Some(DriveState::OperationEnabled) => true,
            Some(DriveState::QuickStopActive) => self.model.brake == Brake::QuickStop,
            _ => false,
        };
        match self.stage {
            Stage::Off(why) => Stage::Off(why),
            Stage::Resetting { in_fault, waited } => match state {
                Some(DriveState::Fault) if !in_fault => Stage::Resetting { in_fault: true, waited: 0 },
                Some(state) if !state.is_fault() => Stage::Off(Off::Asked),
                _ if waited + 1 >= self.command_periods => Stage::Off(Off::DriveIgnored),
                _ => Stage::Resetting { in_fault, waited: waited + 1 },
            },
            _ if self.reported.fault() => Stage::Off(Off::Asked),
            // It would come on by itself once the circuit closes.
            Stage::ComingOn { .. } if self.reported.circuit_open() => Stage::Off(Off::Lost),
            Stage::ComingOn { .. } if on => Stage::On,
            Stage::ComingOn { waited } if waited + 1 >= self.enable_periods => Stage::Off(Off::DriveIgnored),
            Stage::ComingOn { waited } => Stage::ComingOn { waited: waited + 1 },
            Stage::On if !on => Stage::Off(Off::Lost),
            Stage::GoingOff { on_again: true } if !on => Stage::ComingOn { waited: 0 },
            Stage::GoingOff { on_again: false } if !on => Stage::Off(Off::Asked),
            stage => stage,
        }
    }

    fn mode_of(&self, motion: Motion) -> i8 {
        match motion {
            Motion::Home => HOMING,
            Motion::Move(_) => PROFILE_POSITION,
            Motion::Speed(_) => self.model.speed_mode,
            Motion::Torque(_) => self.model.torque_mode,
        }
    }

    /// One step of a motion, which waits for what the drive reports.
    fn advance(&mut self, motion: Motion, step: Step) {
        let shows = |bit: u16| self.reported.statusword & bit != 0;
        // Bit 12 is Setpoint Acknowledge for a move and Homing Attained for a homing.
        let (acknowledged, error) = (shows(ACKNOWLEDGE), shows(HOMING_ERROR));
        let enabled = self.reported.state() == Some(DriveState::OperationEnabled);
        let in_mode = enabled && self.reported.mode == self.mode_of(motion);
        let next = match (step, motion) {
            (Step::Arm(left @ 1..), _) => Step::Arm(left - 1),
            (Step::Arm(_) | Step::Replace, _) if !in_mode => step,
            (Step::Arm(_) | Step::Replace, Motion::Speed(_) | Motion::Torque(_)) => Step::Running,
            (Step::Arm(_) | Step::Replace, Motion::Move(_)) if acknowledged => step,
            (Step::Arm(_) | Step::Replace, _) => Step::Start { attained_low: false, error_low: !error },
            // Bits 12 and 13 are a homing's only while the drive shows the mode of homings.
            (Step::Start { .. }, Motion::Home) if !in_mode => step,
            (Step::Start { attained_low, error_low }, Motion::Home) => {
                let (attained_low, error_low) = (attained_low || !acknowledged, error_low || !error);
                if error && error_low {
                    self.homing_failed = true;
                    if self.model.brake == Brake::QuickStop {
                        self.homed = false;
                        self.doing = Doing::Standing;
                        return;
                    }
                    return self.stop();
                }
                match attained_low && acknowledged && shows(TARGET_REACHED) {
                    true => Step::Release,
                    false => Step::Start { attained_low, error_low },
                }
            }
            (Step::Start { .. }, _) if acknowledged => Step::Running,
            (Step::Release, _) if self.model.attained_can_stay => {
                self.at_target = false;
                Step::LeaveHoming
            }
            (Step::LeaveHoming, _) if !enabled || self.reported.mode != PROFILE_POSITION => step,
            (Step::LeaveHoming, _) if acknowledged => Step::ClearAttained,
            (Step::ClearAttained, _) if !in_mode || acknowledged => step,
            (Step::ClearAttained, _) => Step::LeaveHoming,
            (Step::Release | Step::LeaveHoming, _) => {
                self.homed = true;
                self.at_target = false;
                self.doing = Doing::Standing;
                return;
            }
            (Step::Running, Motion::Move(to)) if shows(TARGET_REACHED) && self.is_at(to.position) => {
                self.doing = Doing::Standing;
                self.at_target = true;
                return;
            }
            (Step::Start { .. } | Step::Running, _) => step,
        };
        // A homing takes as long as the drive searches. Target Reached is low meanwhile, and high
        // where the drive did not start it.
        let searches = next == Step::Start { attained_low: true, error_low: true } && !shows(TARGET_REACHED);
        // Going to and fro between the two modes is no progress.
        let leaves = |step| matches!(step, Step::LeaveHoming | Step::ClearAttained);
        let waits = (next == step && next != Step::Running && !searches) || (leaves(step) && leaves(next));
        self.waited = if waits { self.waited + 1 } else { 0 };
        self.doing = Doing::Making(motion, next);
        if self.waited >= self.command_periods {
            self.homing_failed |= motion == Motion::Home && error;
            self.given_up = true;
            self.stop();
        }
    }

    /// Whether the axis stands at a move's target, where the machine states how close that is.
    fn is_at(&self, target: i32) -> bool {
        let Some(window) = self.stated.window else {
            return true;
        };
        let off = i64::from(self.reported.position) - i64::from(target);
        self.reported.speed == 0 && off.abs() <= window.into()
    }

    /// Target Reached is low while a homing searches and while a move is on its way, from when the
    /// axis begins to move. It says nothing of a followed speed or torque.
    fn next_begun(&self) -> Begun {
        let (Doing::Making(motion, _) | Doing::Stopping(motion, _)) = self.doing else {
            return Begun::NotSent;
        };
        let shows = |bit: u16| self.reported.statusword & bit != 0;
        match (self.begun, motion) {
            (Begun::NotSent, _) => Begun::NotSent,
            (Begun::Sent, Motion::Move(_)) if !shows(ACKNOWLEDGE) => Begun::Sent,
            (Begun::Sent | Begun::Taken, Motion::Move(_)) if shows(TARGET_REACHED) => Begun::Taken,
            (Begun::Sent, Motion::Home) if shows(TARGET_REACHED) => Begun::Sent,
            (Begun::Sent, Motion::Speed(_) | Motion::Torque(_)) if self.reported.speed == 0 => Begun::Sent,
            _ => Begun::Begun,
        }
    }

    /// Whether what goes out now asks the drive for a motion.
    fn moves_the_axis(&self) -> bool {
        match self.doing {
            Doing::Making(Motion::Home | Motion::Move(_), Step::Start { .. }) => true,
            Doing::Making(Motion::Speed(speed), Step::Replace | Step::Running) => speed != 0,
            Doing::Making(Motion::Torque(torque), Step::Replace | Step::Running) => torque != 0,
            _ => false,
        }
    }

    /// Whether a stop is over. The axis can stand while the drive does not act on the stop yet. One
    /// that brakes by Quick Stop has to show it. One that brakes by Halt does not show that: a motion it
    /// was sent has to begin first, or to stay away for as long as a step may take.
    fn stands(&self) -> bool {
        let acts_on_it = match (self.model.brake, self.begun) {
            (Brake::Halt, Begun::NotSent | Begun::Begun) => true,
            (Brake::Halt, Begun::Sent | Begun::Taken) => self.given_up || self.waited >= self.command_periods,
            (Brake::QuickStop, _) => self.reported.state() == Some(DriveState::QuickStopActive),
        };
        acts_on_it && self.reported.speed == 0
    }

    /// A stop during which the axis does not slow down for as long as a step may take is one the
    /// drive ignores. It is asked for all the same until the axis stands.
    fn watch_the_stop(&mut self) {
        let speed = self.reported.speed.unsigned_abs();
        self.waited = if speed < self.slowest { 0 } else { self.waited.saturating_add(1) };
        self.slowest = self.slowest.min(speed);
        self.given_up |= speed != 0 && self.waited >= self.command_periods;
    }

    // -- what the drive is sent --

    /// What goes out now. The drive may get it even where the exchange fails.
    pub fn send(&mut self) -> Sent {
        if self.begun == Begun::NotSent && self.moves_the_axis() {
            self.begun = Begun::Sent;
        }
        self.sent()
    }

    fn sent(&self) -> Sent {
        let mode = match self.doing {
            // A followed torque is braked at a speed of zero.
            Doing::Stopping(Motion::Torque(_), _) => self.model.speed_mode,
            Doing::Making(_, Step::LeaveHoming) => PROFILE_POSITION,
            Doing::Making(motion, _) | Doing::Stopping(motion, _) => self.mode_of(motion),
            _ if self.model.brake == Brake::QuickStop => PROFILE_POSITION,
            // Halt goes out only at Operation Enabled. In homing mode a drive that gets there goes
            // to no setpoint it still holds.
            _ if self.homed && self.reported.state() == Some(DriveState::OperationEnabled) => PROFILE_POSITION,
            _ => HOMING,
        };
        // Zero before the drive shows the setpoint's mode, and while a stop brakes.
        let (speed, torque) = match self.doing {
            Doing::Making(Motion::Speed(speed), Step::Replace | Step::Running) => (speed, 0),
            Doing::Making(Motion::Torque(torque), Step::Replace | Step::Running) => (0, torque),
            _ => (0, 0),
        };
        Sent { controlword: self.controlword(), mode, to: self.to, speed, torque }
    }

    /// The walk up to Operation Enabled, or the word that holds the drive off it; and at Operation
    /// Enabled what the axis is doing. The bits that command motion go out only there, and with
    /// the safe-torque-off input not known to be open: an iX7NH acts on Halt outside its meaning
    /// then and keeps the power state it is in, against Shutdown too (measured on one drive;
    /// `ix7nh::sim` names the record).
    fn controlword(&self) -> u16 {
        match self.stage {
            Stage::Resetting { in_fault: true, .. } => return FAULT_RESET,
            Stage::ComingOn { .. } | Stage::On => {}
            _ => return DISABLE_VOLTAGE,
        }
        let stopping = matches!(self.doing, Doing::Stopping(..));
        match self.reported.state() {
            // The stage must be off when the circuit closes: an iX7NH that still shows Operation
            // Enabled then falls to Switched On at its next homing start and stays there.
            _ if self.reported.circuit_open() => SHUTDOWN,
            Some(DriveState::QuickStopActive) if stopping => QUICK_STOP,
            Some(DriveState::QuickStopActive) => ENABLE_OPERATION,
            Some(DriveState::OperationEnabled) => match (self.doing, self.model.brake) {
                (Doing::Making(Motion::Home, Step::Start { .. }), _) => ENABLE_OPERATION | START,
                (Doing::Making(_, Step::Start { .. }), _) => ENABLE_OPERATION | START | CHANGE_IMMEDIATELY,
                (Doing::Making(_, Step::Replace | Step::Release | Step::Running), _) => ENABLE_OPERATION,
                (_, Brake::Halt) if self.at_target => ENABLE_OPERATION,
                (_, Brake::Halt) => ENABLE_OPERATION | HALT,
                (Doing::Stopping(..), Brake::QuickStop) => QUICK_STOP,
                (_, Brake::QuickStop) => ENABLE_OPERATION,
            },
            Some(state) => cia402::towards_operation(state).unwrap_or(DISABLE_VOLTAGE),
            None => DISABLE_VOLTAGE,
        }
    }

    // -- what the axis shows --

    /// The state the axis shows. A fault outranks everything. An axis that gave up reads Moving
    /// until it stands; under a followed setpoint it reads Moving also while that is zero.
    fn state_shown(&self) -> AxisState {
        let busy = match self.doing {
            Doing::Making(Motion::Home, _) => Some(AxisState::Homing),
            Doing::Making(..) | Doing::Stopping(..) => Some(AxisState::Moving),
            Doing::Standing | Doing::Held(_) => None,
        };
        match busy {
            _ if self.reported.fault() => AxisState::Error,
            None if self.given_up => AxisState::Error,
            Some(_) if self.given_up && self.reported.speed == 0 => AxisState::Error,
            Some(busy) => busy,
            None if self.stage != Stage::On => AxisState::Disabled,
            None if !self.homed => AxisState::NotHomed,
            None => AxisState::Idle,
        }
    }

    pub fn reading(&self) -> AxisReading {
        let Reported { position, speed, torque, error_code, safe_torque_off, .. } = self.reported;
        AxisReading {
            state: self.state_shown(),
            position,
            speed: speed / self.model.speed_steps as i32,
            target: None,
            torque: torque.map(i32::from),
            held: matches!(self.doing, Doing::Held(_) | Doing::Stopping(_, Some(_))),
            fault_code: (self.reported.fault() && error_code != 0).then_some(error_code.into()),
            safe_torque_off,
            referenced: self.homed,
        }
    }

    /// Whether the axis goes to the end of its last move, is held on its way there, or stands
    /// there.
    pub fn keeps_to_its_move(&self) -> bool {
        match self.doing {
            Doing::Making(Motion::Move(_), _) | Doing::Stopping(_, Some(_)) | Doing::Held(_) => true,
            Doing::Standing => self.at_target,
            Doing::Making(..) | Doing::Stopping(_, None) => false,
        }
    }

    /// The levels of [`CONDITIONS`].
    pub fn conditions(&self) -> [bool; CONDITIONS.len()] {
        let ignored = self.given_up || self.stage == Stage::Off(Off::DriveIgnored);
        [self.reported.fault(), self.stage == Stage::Off(Off::Lost), self.homing_failed, ignored]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ecomodul, ix7nh};

    const ENABLED: u16 = 0x0027;
    const FAULT: u16 = 0x0008;
    const HOMED: u16 = ENABLED | TARGET_REACHED | ACKNOWLEDGE;
    const QUICK_STOP_ACTIVE: u16 = 0x0007;
    const RATES: Option<MoveRates> = Some(MoveRates { speed: 1000, acceleration: 1000 });

    /// Both brakes: what follows holds for every model.
    const MODELS: [&Model; 2] = [&ecomodul::MODEL, &ix7nh::MODEL];

    impl Axis {
        /// A period in which the drive reports the statusword and the speed, in the mode it is sent.
        fn hears(&mut self, statusword: u16, speed: i32) -> Sent {
            let mode = self.sent().mode;
            self.period(Reported { statusword, speed, mode, ..Reported::default() });
            self.send()
        }

        /// As `hears`, until what it sends or shows is so.
        fn hears_until(&mut self, statusword: u16, speed: i32, is_so: impl Fn(&Axis) -> bool) {
            let within = 2 * self.command_periods;
            assert!(
                (0..within).any(|_| is_so(self) || {
                    self.hears(statusword, speed);
                    false
                }),
                "{self:?}"
            );
        }

        fn shows(&self, state: AxisState) -> bool {
            self.reading().state == state
        }

        fn homing_failed(&self) -> bool {
            self.conditions()[2]
        }

        fn drive_ignored_command(&self) -> bool {
            self.conditions()[3]
        }
    }

    fn enabled(model: &'static Model) -> Axis {
        let mut axis = Axis::new(model, Duration::from_millis(10));
        axis.setup_verified = true;
        axis.state(Stated { rated_torque: Some(2000), ..Stated::default() });
        axis.command(DriveCommand::Enable, None).unwrap();
        axis.hears(ENABLED, 0);
        axis
    }

    /// With Homing Start sent, to a drive that has shown `statusword` since before it.
    fn homing(model: &'static Model, statusword: u16) -> Axis {
        let mut axis = enabled(model);
        axis.command(DriveCommand::Home, None).unwrap();
        axis.hears_until(statusword, 0, |axis| axis.sent().controlword & START != 0);
        axis
    }

    fn homed(model: &'static Model) -> Axis {
        let mut axis = homing(model, ENABLED);
        axis.hears(ENABLED, 100);
        axis.hears(HOMED, 0);
        axis.hears_until(ENABLED, 0, |axis| axis.shows(AxisState::Idle));
        axis
    }

    fn moving(model: &'static Model, position: i32) -> Axis {
        let mut axis = homed(model);
        axis.command(DriveCommand::MoveTo { position, direction: None }, RATES).unwrap();
        axis.hears_until(ENABLED, 0, |axis| axis.sent().controlword & START != 0);
        axis.hears(ENABLED | ACKNOWLEDGE, 1000);
        axis
    }

    /// Following a speed, with a stop asked for.
    fn stopping(model: &'static Model) -> Axis {
        let mut axis = homed(model);
        axis.command(DriveCommand::Speed { speed: 1000 }, None).unwrap();
        axis.hears_until(ENABLED, 64_000, |axis| axis.sent().speed != 0);
        axis.command(DriveCommand::Stop, None).unwrap();
        axis
    }

    #[test]
    fn homing_attained_left_from_the_last_run_does_not_end_the_next_one() {
        for model in MODELS {
            let mut axis = homing(model, HOMED);
            assert_eq!(axis.hears(HOMED, 0).controlword & START, START);
            axis.hears(ENABLED, 100);
            axis.hears(HOMED, 0);
            axis.hears_until(ENABLED, 0, |axis| axis.shows(AxisState::Idle));
        }
    }

    /// CiA 402 (homing mode): attained without Target Reached is a homing whose axis is still on its way.
    #[test]
    fn homing_attained_ends_a_homing_only_with_target_reached() {
        for model in MODELS {
            let mut axis = homing(model, ENABLED);
            axis.hears(ENABLED, 100);
            axis.hears(ENABLED | ACKNOWLEDGE, 100);
            assert!(axis.shows(AxisState::Homing) && axis.sent().controlword & START != 0);
            axis.hears(HOMED, 0);
            axis.hears_until(ENABLED, 0, |axis| axis.shows(AxisState::Idle));
        }
    }

    /// A drive that is late still shows the mode in between after the next homing was sent.
    #[test]
    fn what_a_drive_shows_of_the_last_run_after_a_mode_in_between_does_not_end_the_next_one() {
        let shown = |axis: &mut Axis, statusword, mode| {
            axis.period(Reported { statusword, mode, ..Reported::default() });
        };
        for model in MODELS {
            for left in [HOMED, ENABLED | HOMING_ERROR] {
                let mut axis = homing(model, left);
                shown(&mut axis, ENABLED, PROFILE_POSITION);
                shown(&mut axis, left, HOMING);
                assert!(axis.shows(AxisState::Homing) && !axis.homing_failed(), "{left:#06x}");
            }
        }
    }

    #[test]
    fn a_homing_error_left_from_the_last_run_does_not_end_the_next_one() {
        for model in MODELS {
            let mut axis = homing(model, ENABLED | HOMING_ERROR);
            axis.hears(ENABLED | HOMING_ERROR, 0);
            assert!(axis.shows(AxisState::Homing));
            axis.hears(ENABLED, 100);
            axis.hears(ENABLED | HOMING_ERROR, 0);
            assert!(axis.homing_failed());
        }
    }

    #[test]
    fn a_homing_error_that_stays_from_the_start_on_fails_the_homing() {
        for model in MODELS {
            let mut axis = homing(model, ENABLED | HOMING_ERROR);
            for _ in 0..=axis.command_periods {
                axis.hears(ENABLED | HOMING_ERROR, 0);
            }
            assert!(axis.homing_failed() && !axis.reading().referenced);
        }
    }

    #[test]
    fn a_homing_the_drive_does_not_start_is_given_up() {
        for model in MODELS {
            let mut axis = homing(model, ENABLED | TARGET_REACHED);
            axis.hears_until(ENABLED | TARGET_REACHED, 0, |axis| axis.shows(AxisState::Error));
            assert!(axis.drive_ignored_command() && !axis.reading().referenced);
        }
    }

    #[test]
    fn a_homing_may_take_as_long_as_the_drive_searches_also_where_the_axis_stands() {
        for model in MODELS {
            let mut axis = homing(model, ENABLED | TARGET_REACHED);
            for _ in 0..3 * axis.command_periods {
                axis.hears(ENABLED, 0);
            }
            assert!(axis.shows(AxisState::Homing));
        }
    }

    #[test]
    fn a_speed_is_sent_once_the_drive_shows_the_mode_that_follows_it() {
        for model in MODELS {
            let mut axis = homed(model);
            axis.command(DriveCommand::Speed { speed: 1000 }, None).unwrap();
            for _ in 0..3 {
                axis.period(Reported { statusword: ENABLED, mode: PROFILE_POSITION, ..Reported::default() });
                assert_eq!((axis.sent().mode, axis.sent().speed), (model.speed_mode, 0));
            }
            axis.hears(ENABLED, 0);
            assert_eq!(axis.sent().speed, 1000 * model.speed_steps as i32);
        }
    }

    /// As the iX7NH's 514 moves were recorded: two of them began long after they were acknowledged.
    #[test]
    fn a_stop_behind_a_move_the_drive_has_yet_to_begin_ends_once_it_began_and_stands_or_never_began() {
        const AT_REST: u16 = ENABLED | TARGET_REACHED;
        for begins in [true, false] {
            let mut axis = homed(&ix7nh::MODEL);
            axis.command(DriveCommand::MoveTo { position: 1000, direction: None }, RATES).unwrap();
            axis.hears_until(AT_REST, 0, |axis| axis.sent().controlword & START != 0);
            axis.hears(AT_REST | ACKNOWLEDGE, 0);
            axis.command(DriveCommand::Stop, None).unwrap();
            for _ in 0..15 {
                axis.hears(AT_REST, 0);
                assert!(axis.shows(AxisState::Moving));
            }
            if begins {
                axis.hears(ENABLED, 1000);
                assert!(axis.shows(AxisState::Moving));
                axis.hears(AT_REST, 0);
            }
            axis.hears_until(AT_REST, 0, |axis| axis.shows(AxisState::Idle));
            assert!(!axis.drive_ignored_command(), "begins: {begins}");
        }
    }

    /// The move before ends while the one in its place is on its way to the drive.
    #[test]
    fn a_stop_behind_a_move_in_place_of_another_does_not_end_with_the_one_before() {
        let mut axis = moving(&ix7nh::MODEL, 1000);
        axis.command(DriveCommand::MoveTo { position: 2000, direction: None }, RATES).unwrap();
        axis.hears_until(ENABLED, 1000, |axis| axis.sent().controlword & START != 0);
        axis.command(DriveCommand::Stop, None).unwrap();
        axis.hears(ENABLED, 1000);
        axis.hears(ENABLED | TARGET_REACHED, 0);
        assert!(axis.shows(AxisState::Moving));
    }

    #[test]
    fn a_stop_of_an_axis_that_follows_a_speed_of_zero_ends_at_once() {
        let mut axis = homed(&ix7nh::MODEL);
        axis.command(DriveCommand::Speed { speed: 0 }, None).unwrap();
        for _ in 0..5 {
            axis.hears(ENABLED, 0);
        }
        axis.command(DriveCommand::Stop, None).unwrap();
        axis.hears(ENABLED, 0);
        assert!(axis.shows(AxisState::Idle));
    }

    #[test]
    fn a_stop_the_drive_does_not_slow_down_for_is_ignored_and_goes_on_being_asked() {
        for model in MODELS {
            let mut axis = stopping(model);
            let asked = axis.sent();
            for _ in 0..=axis.command_periods {
                assert_eq!(axis.hears(ENABLED, 64_000), asked);
            }
            assert!(axis.drive_ignored_command());
        }
    }

    #[test]
    fn a_stop_may_take_as_long_as_the_axis_slows_down() {
        for model in MODELS {
            let mut axis = stopping(model);
            for speed in (1..3 * axis.command_periods as i32).rev() {
                axis.hears(ENABLED, -speed);
            }
            assert!(!axis.drive_ignored_command());
        }
    }

    #[test]
    fn a_stop_by_quick_stop_is_over_only_once_the_drive_has_shown_it() {
        let mut axis = moving(&ecomodul::MODEL, 5000);
        axis.command(DriveCommand::Stop, None).unwrap();
        axis.hears(ENABLED, 0);
        assert!(axis.shows(AxisState::Moving));
        axis.hears(QUICK_STOP_ACTIVE, 0);
        assert!(axis.shows(AxisState::Idle));
    }

    #[test]
    fn a_move_in_place_of_another_starts_once_the_drive_has_lowered_its_acknowledge() {
        for model in MODELS {
            let mut axis = moving(model, 5000);
            axis.command(DriveCommand::MoveTo { position: 9000, direction: None }, RATES).unwrap();
            assert_eq!(axis.hears(ENABLED | ACKNOWLEDGE, 1000).controlword & START, 0);
            let sent = axis.hears(ENABLED, 1000);
            assert_eq!((sent.controlword & START, sent.to.position), (START, 9000));
        }
    }

    #[test]
    fn a_move_ends_within_the_stated_window_of_its_target() {
        for model in MODELS {
            let mut axis = moving(model, 5000);
            axis.stated.window = Some(10);
            let mut ends_at = |position| {
                let statusword = ENABLED | TARGET_REACHED;
                axis.period(Reported { statusword, position, mode: PROFILE_POSITION, ..Reported::default() });
                axis.shows(AxisState::Idle)
            };
            assert!(!ends_at(4989) && ends_at(4990));
        }
    }

    #[test]
    fn a_fault_is_not_reset_while_the_axis_still_moves() {
        for model in MODELS {
            let mut axis = homed(model);
            axis.hears(FAULT, 120);
            assert_eq!(axis.command(DriveCommand::ResetFault, None), Err(Reason::Axis(AxisRefusal::Busy)));
            axis.hears(FAULT, 0);
            assert_eq!(axis.command(DriveCommand::ResetFault, None), Ok(()));
        }
    }

    #[test]
    fn a_fault_code_is_shown_in_a_fault_alone_and_only_where_the_drive_gives_one() {
        let mut axis = enabled(&ecomodul::MODEL);
        let mut shown = |statusword, error_code| {
            axis.period(Reported { statusword, error_code, ..Reported::default() });
            axis.reading().fault_code
        };
        assert_eq!(shown(ENABLED, 0x7305), None);
        assert_eq!(shown(FAULT, 0), None);
        assert_eq!(shown(FAULT, 0x7305), Some(0x7305));
    }

    #[test]
    fn a_torque_above_what_the_drives_object_takes_is_out_of_range() {
        // The ECOMODUL's is a current of up to 16383 (manual, 0x6078), the iX7NH's 16 bits. The torque
        // is in thousandths of the rated one, which is 2000 of the drive's steps.
        for (model, highest) in [(&ecomodul::MODEL, 16383), (&ix7nh::MODEL, 32767)] {
            let most = highest / 2;
            for torque in [most + 1, -most - 1] {
                let refused = homed(model).command(DriveCommand::Torque { torque }, None);
                assert_eq!(refused, Err(Reason::OutOfRange), "{torque}");
            }
            assert_eq!(homed(model).command(DriveCommand::Torque { torque: most }, None), Ok(()));
        }
    }
}
