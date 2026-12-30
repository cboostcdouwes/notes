//! What an axis was told to do, whatever its drive: which commands it takes now, what it is
//! making, what waits, and what it keeps of the past (its reference, a held move, why a command
//! was given up). A driver makes the motions this hands out, one step of its drive's handshake
//! per period, and says how they went.

use crate::given_up::{COMMAND_DEADLINE, Deadline, periods};
use crate::interface::{Refused, derive_state};
use crate::power::PowerStage;
use ethercat_port::axis_condition::COMMAND_NOT_TAKEN;
use ethercat_port::{AxisRefusal, AxisState, Reason};
use ethercat_realtime::DriveCommand;
use std::time::Duration;

// Provisional names: everything in this file.

/// A move, in the values the drive's objects take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Move {
    pub position: i32,
    pub speed: u32,
    pub acceleration: u32,
}

/// What an axis follows from period to period, in the values the drive's objects take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Setpoint {
    Speed(i32),
    Torque(i16),
}

impl Setpoint {
    fn same_kind(self, other: Setpoint) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// The speed and the torque to send.
    pub fn values(self) -> (i32, i16) {
        match self {
            Setpoint::Speed(speed) => (speed, 0),
            Setpoint::Torque(torque) => (0, torque),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Motion {
    Home,
    Move(Move),
    Follow(Setpoint),
}

/// The steps in which a driver has its drive make a motion.
pub(crate) trait Steps: Copy {
    /// The step a motion starts with.
    fn first(motion: Motion) -> Self;
    /// The step from which the drive gets a move that replaces the one it is making.
    fn replacing() -> Self;
    /// Whether the drive has taken its move and takes another in its place.
    fn takes_a_replacement(self) -> bool;
    /// Where following goes on when a speed is followed by a torque, or a torque by a speed: the
    /// drive has to change its mode.
    fn followed_by_the_other_kind(self) -> Self;
    /// Whether the step ends only when the drive answers what it was sent.
    fn waits_for_drive(self) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Doing<Step> {
    Nothing,
    Making(Motion, Step),
    /// Braking the motion until the axis stands.
    Stopping(Motion),
}

/// What the drive shows that decides which commands the axis takes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Shown {
    pub fault: bool,
    /// In any unit; zero is standstill.
    pub speed: i32,
    /// The safety circuit is known to be open.
    pub circuit_open: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Commanded<Step> {
    pub power: PowerStage,
    /// The drive took the settings the driver's motions rely on, read back at the start.
    /// Without, the axis takes no motion.
    pub setup_verified: bool,
    pub homed: bool,
    /// The machine states that the reference holds while the power stage is off.
    pub keeps_reference: bool,
    pub homing_failed: bool,
    pub doing: Doing<Step>,
    /// Taken, and made once the driver starts it.
    next: Option<Motion>,
    /// A move braked by a hold, for a resume to make.
    held: Option<Move>,
    /// The move under way or last made: what the drive is sent. Its acceleration is also the
    /// one a stop brakes at.
    pub sent: Move,
    /// The highest acceleration the machine states for the axis, in the drive's value.
    pub highest_acceleration: u32,
    /// Why the last motion was given up, one of [`GIVEN_UP`](crate::given_up::GIVEN_UP). Only a
    /// home recovers.
    pub given_up: Option<&'static str>,
    command_deadline: Deadline,
    enable_deadline: Deadline,
    /// Periods left in which a homing error can still be the last run's: the drive clears it
    /// once it has seen the start of this one.
    old_homing_error: u32,
    /// How many that are at a homing's start.
    old_homing_error_periods: u32,
}

impl<Step: Steps> Commanded<Step> {
    pub fn new(period: Duration) -> Commanded<Step> {
        Commanded {
            power: PowerStage::new(period),
            setup_verified: false,
            homed: false,
            keeps_reference: false,
            homing_failed: false,
            doing: Doing::Nothing,
            next: None,
            held: None,
            sent: Move { position: 0, speed: 0, acceleration: 0 },
            highest_acceleration: 0,
            given_up: None,
            command_deadline: Deadline::of_a_command(period),
            enable_deadline: Deadline::of_an_enable(period),
            old_homing_error: 0,
            old_homing_error_periods: periods(COMMAND_DEADLINE, period),
        }
    }

    /// Takes the highest acceleration the machine states, before the start.
    pub fn state_highest_acceleration(&mut self, acceleration: u32) {
        self.highest_acceleration = acceleration;
        self.sent.acceleration = acceleration;
    }

    // -- commands --

    /// One command: taken, or refused with why. `motion` makes the motion of a command that
    /// carries an amount, in the drive's values; it is asked once the axis is ready for one.
    pub fn command(
        &mut self,
        command: DriveCommand,
        shown: Shown,
        motion: impl FnOnce() -> Result<Motion, Reason>,
    ) -> Result<(), Refused> {
        match command {
            // A drive takes no power command while its circuit is open, so an enable would only
            // run into its deadline.
            DriveCommand::Enable if shown.circuit_open && !shown.fault => {
                return Err(AxisRefusal::SafeTorqueOff.into());
            }
            DriveCommand::Enable => self.power.enable(shown.fault)?,
            DriveCommand::Disable => self.switched_off(),
            DriveCommand::Stop => self.stop(),
            DriveCommand::ResetFault => {
                self.power.reset_fault(shown.fault, shown.speed)?;
                self.switched_off();
                self.homed = false;
            }
            DriveCommand::Home => self.home(shown)?,
            DriveCommand::Hold => self.hold(shown)?,
            DriveCommand::Resume => self.resume(shown)?,
            DriveCommand::MoveBy { .. } => return Err(Reason::NoSuchCommand.into()),
            DriveCommand::MoveTo { .. } | DriveCommand::Speed { .. } | DriveCommand::Torque { .. } => {
                self.ready(shown)?;
                match motion()? {
                    Motion::Home => self.home(shown)?,
                    Motion::Move(to) => self.move_to(to)?,
                    Motion::Follow(setpoint) => self.follow(setpoint)?,
                }
            }
        }
        Ok(())
    }

    /// Whether the axis can move at all. The safety circuit comes before the power stage it
    /// switched off: "not enabled" sends an operator to a command that is not missing.
    fn powered(&self, shown: Shown) -> Result<(), AxisRefusal> {
        if shown.fault {
            return Err(AxisRefusal::Faulted);
        }
        if shown.circuit_open {
            return Err(AxisRefusal::SafeTorqueOff);
        }
        if !self.setup_verified {
            return Err(AxisRefusal::SetupUnverified);
        }
        if !self.power.operational {
            return Err(AxisRefusal::NotEnabled);
        }
        Ok(())
    }

    /// Whether the axis takes motion from a reference.
    fn ready(&self, shown: Shown) -> Result<(), AxisRefusal> {
        if self.given_up.is_some() {
            return Err(AxisRefusal::Faulted);
        }
        self.powered(shown)?;
        match self.homed {
            true => Ok(()),
            false => Err(AxisRefusal::NotHomed),
        }
    }

    fn is_busy(&self) -> bool {
        self.next.is_some() || !matches!(self.doing, Doing::Nothing)
    }

    fn home(&mut self, shown: Shown) -> Result<(), AxisRefusal> {
        self.powered(shown)?;
        if self.is_busy() || self.held.is_some() {
            return Err(AxisRefusal::Busy);
        }
        self.given_up = None;
        self.next = Some(Motion::Home);
        Ok(())
    }

    /// A move from standstill, or one that replaces the move under way. One given before the
    /// drive has taken the move before it is refused as busy; its giver can give it again in a
    /// later period.
    fn move_to(&mut self, to: Move) -> Result<(), AxisRefusal> {
        match self.doing {
            _ if self.held.is_some() || self.next.is_some() => return Err(AxisRefusal::Busy),
            Doing::Nothing => self.next = Some(Motion::Move(to)),
            Doing::Making(Motion::Move(_), step) if step.takes_a_replacement() => {
                self.sent = to;
                self.make(Motion::Move(to), Step::replacing());
            }
            _ => return Err(AxisRefusal::Busy),
        }
        Ok(())
    }

    /// Follow a setpoint from now on, or replace the one followed. Taken at standstill and while
    /// one is followed; a move must be stopped first.
    fn follow(&mut self, setpoint: Setpoint) -> Result<(), AxisRefusal> {
        let to = Motion::Follow(setpoint);
        match (self.doing, self.next) {
            _ if self.held.is_some() => return Err(AxisRefusal::Busy),
            (Doing::Making(Motion::Follow(before), step), _) => match before.same_kind(setpoint) {
                true => self.doing = Doing::Making(to, step),
                false => self.make(to, step.followed_by_the_other_kind()),
            },
            (Doing::Nothing, None | Some(Motion::Follow(_))) => self.next = Some(to),
            _ => return Err(AxisRefusal::Busy),
        }
        Ok(())
    }

    /// Brake what is made and drop what waits or is held. With nothing under way it does
    /// nothing, so a function can call it every period. An interrupted homing run leaves no
    /// reference.
    pub fn stop(&mut self) {
        self.next = None;
        self.held = None;
        if let Doing::Making(motion, _) = self.doing {
            self.homed &= motion != Motion::Home;
            self.doing = Doing::Stopping(motion);
        }
    }

    /// Brake a move as `stop` does and keep it for a resume.
    fn hold(&mut self, shown: Shown) -> Result<(), AxisRefusal> {
        if shown.fault || self.given_up.is_some() {
            return Err(AxisRefusal::Faulted);
        }
        if self.held.is_some() {
            return Ok(());
        }
        let held = match (self.next, self.doing) {
            (Some(Motion::Move(to)), _) | (None, Doing::Making(Motion::Move(to), _)) => to,
            _ => {
                self.powered(shown)?;
                return Err(AxisRefusal::NoMove);
            }
        };
        self.stop();
        self.held = Some(held);
        Ok(())
    }

    /// Make the held move, once the axis stands.
    fn resume(&mut self, shown: Shown) -> Result<(), AxisRefusal> {
        self.ready(shown)?;
        let held = self.held.ok_or(AxisRefusal::NotHeld)?;
        if self.is_busy() {
            return Err(AxisRefusal::Busy);
        }
        self.held = None;
        self.next = Some(Motion::Move(held));
        Ok(())
    }

    // -- what the driver says of each period --

    /// Takes what the drive's state says: whether it reports a `fault`, and whether its stage is
    /// `on`. After a fault, or a stage that went off unasked, nothing is under way any more;
    /// whether one of the two was seen now.
    pub fn observe(&mut self, fault: bool, on: bool) -> bool {
        self.homed &= !fault;
        let lost = self.power.observe(fault, on);
        if lost {
            self.switched_off();
        }
        lost
    }

    /// The power stage is off, asked for or not, and comes back on only through an enable.
    /// The reference goes with it unless the machine states that it holds.
    fn switched_off(&mut self) {
        self.stop();
        self.doing = Doing::Nothing;
        self.power.off();
        self.homed &= self.keeps_reference;
    }

    /// Takes the motion that waits, where nothing is under way. Its first step.
    pub fn start_next(&mut self) -> Option<Motion> {
        let motion = match self.doing {
            Doing::Nothing => self.next.take()?,
            _ => return None,
        };
        match motion {
            Motion::Home => {
                self.homing_failed = false;
                self.sent.acceleration = self.highest_acceleration;
            }
            Motion::Move(to) => self.sent = to,
            Motion::Follow(_) => {}
        }
        self.make(motion, Step::first(motion));
        Some(motion)
    }

    fn make(&mut self, motion: Motion, step: Step) {
        self.doing = Doing::Making(motion, step);
        self.command_deadline.restart();
    }

    /// The motion goes on with this step.
    pub fn go_on(&mut self, step: Step) {
        if let Doing::Making(_, now) = &mut self.doing {
            *now = step;
        }
    }

    /// The motion is made, or the axis stands after a stop.
    pub fn finished(&mut self) {
        if let Doing::Making(Motion::Home, _) = self.doing {
            self.homed = !self.homing_failed;
        }
        self.doing = Doing::Nothing;
    }

    /// The drive's homing `error` in a period of a homing run, which the drive was told to start
    /// or not yet. Whether the run failed: an error that is still the last run's does not count.
    pub fn homing_error(&mut self, error: bool, started: bool) -> bool {
        self.old_homing_error = match (error, started) {
            (false, _) => 0,
            (true, false) => self.old_homing_error_periods,
            (true, true) => self.old_homing_error.saturating_sub(1),
        };
        let failed = started && error && self.old_homing_error == 0;
        if failed {
            self.homing_failed = true;
            self.homed = false;
        }
        failed
    }

    /// One period of waiting for the drive. An enable the drive does not take in time leaves the
    /// stage off, and a motion it does not answer in time is given up; whether that was now.
    pub fn waited(&mut self) -> bool {
        if self.enable_deadline.passed(self.power.coming_on()) {
            self.switched_off();
            self.power.give_up_enable();
        }
        let waits = matches!(self.doing, Doing::Making(_, step) if step.waits_for_drive());
        let given_up = self.command_deadline.passed(waits);
        if given_up {
            self.give_up();
        }
        given_up
    }

    /// Stop, and take no motion until a home.
    pub fn give_up(&mut self) {
        self.stop();
        self.given_up = Some(COMMAND_NOT_TAKEN);
    }

    // -- what the axis shows --

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// The state the axis shows. What waits shows as under way, so that a client that reads
    /// right after its command does not see the axis idle. An axis that gave up reads Moving
    /// until it stands.
    pub fn state(&self, shown: Shown) -> AxisState {
        let motion = match self.doing {
            Doing::Nothing => self.next,
            Doing::Making(motion, _) => Some(motion),
            Doing::Stopping(_) => None,
        };
        let busy = match (self.doing, motion) {
            (Doing::Stopping(_), _) => Some(AxisState::Moving),
            (_, Some(Motion::Home)) => Some(AxisState::Homing),
            // Under a setpoint the axis takes no move, also while the setpoint is zero.
            (_, Some(Motion::Move(_) | Motion::Follow(_))) => Some(AxisState::Moving),
            (_, None) => None,
        };
        let given_up = self.given_up.is_some() && (busy.is_none() || shown.speed == 0);
        derive_state(shown.fault || given_up, busy, self.power.operational, self.homed)
    }
}
