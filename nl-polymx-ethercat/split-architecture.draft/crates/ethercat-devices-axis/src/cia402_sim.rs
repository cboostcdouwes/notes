//! One simulated axis as CiA 402 describes it, and not as the drivers expect it: the power state
//! machine, homing and Profile Position with their handshakes, faults.
//!
//! A simulated drive says in its own `sim.rs` what it does otherwise, with the source. It decides
//! which command it hears, which mode it is in and what the axis does in the modes not here.

use crate::homing_sim::{HomingRun, towards};
use std::time::Duration;

/// Controlword bit 4: New Setpoint in Profile Position mode, Homing Start in homing mode.
pub(crate) const START: u16 = 1 << 4;
const CHANGE_IMMEDIATELY: u16 = 1 << 5;
const FAULT_RESET: u16 = 1 << 7;
pub(crate) const HALT: u16 = 1 << 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Power {
    #[default]
    SwitchOnDisabled,
    ReadyToSwitchOn,
    SwitchedOn,
    OperationEnabled,
    QuickStopActive,
    FaultReaction,
    Fault,
}

/// What bits 0 to 3 of a controlword ask for. A bit CiA 402 marks "x" for a command is not looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    DisableVoltage,
    QuickStop,
    Shutdown,
    SwitchOn,
    EnableOperation,
}

impl Command {
    pub fn of(controlword: u16) -> Command {
        let set = |bit: u16| controlword & 1 << bit != 0;
        match (set(1), set(2), set(0), set(3)) {
            (false, ..) => Command::DisableVoltage,
            (true, false, ..) => Command::QuickStop,
            (true, true, false, _) => Command::Shutdown,
            (true, true, true, false) => Command::SwitchOn,
            (true, true, true, true) => Command::EnableOperation,
        }
    }
}

/// A Profile Position setpoint, in the drive's position units, per second and per second squared.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Setpoint {
    pub target: i32,
    pub velocity: f64,
    pub acceleration: f64,
    pub deceleration: f64,
}

/// What a period of homing mode did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Homing {
    /// The run went on, or ended with its result.
    Ran,
    /// The run ended without a reference and without an error.
    Interrupted,
    NotStarted,
}

/// An axis as it is when its drive is switched on.
#[derive(Debug, Default)]
pub(crate) struct SimAxis {
    pub power: Power,
    pub controlword: u16,
    /// The bits of the controlword the last frame set.
    pub rising: u16,
    /// The mode the drive shows.
    pub mode: i8,
    pub position: f64,
    /// Per second.
    pub velocity: f64,
    /// The latched Profile Position setpoint the axis has not reached.
    pub setpoint: Option<Setpoint>,
    pub setpoint_acknowledged: bool,
    /// The exchanges the homing run still takes.
    pub homing_left: Option<u32>,
    pub homing_attained: bool,
    /// Stays until the next homing run starts.
    pub homing_error: bool,
    /// The next homing run ends in the homing error.
    pub fail_homing: bool,
    pub error_code: u16,
    /// What caused the fault is still there: no reset clears it.
    pub fault_lasts: bool,
    /// How long the Fault Reset bit has stayed set since it was set in the fault state; `None`
    /// while it is clear, and while it was set before the fault.
    reset_held: Option<Duration>,
}

impl SimAxis {
    pub fn hear(&mut self, controlword: u16) {
        self.rising = controlword & !self.controlword;
        self.controlword = controlword;
    }

    /// Time passes on the controlword the axis has.
    pub fn hear_nothing(&mut self) {
        self.rising = 0;
    }

    pub fn powered(&self) -> bool {
        matches!(self.power, Power::OperationEnabled | Power::QuickStopActive)
    }

    pub fn trip(&mut self, error_code: u16) {
        self.error_code = error_code;
        self.power = Power::Fault;
        self.stand();
    }

    pub fn switch_off(&mut self) {
        self.power = Power::SwitchOnDisabled;
        self.stand();
    }

    /// The axis stands at once and is on no homing run.
    pub fn stand(&mut self) {
        self.velocity = 0.0;
        self.homing_left = None;
    }

    pub fn enter_pre_op(&mut self) {
        self.controlword = 0;
        if !matches!(self.power, Power::Fault | Power::FaultReaction) {
            self.switch_off();
        }
    }

    /// The power state after `period` under `command`. A fault is left once the Fault Reset bit has
    /// stayed set for `reset_after`, with the period in which it is set.
    pub fn change_power(&mut self, command: Option<Command>, reset_after: Duration, period: Duration) {
        self.reset_held = match (self.power, self.controlword & FAULT_RESET != 0) {
            (Power::Fault, true) if self.rising & FAULT_RESET != 0 => Some(period),
            (Power::Fault, true) => self.reset_held.map(|held| held + period),
            _ => None,
        };
        self.power = match (self.power, command) {
            (Power::Fault, _) if !self.fault_lasts && self.reset_held.is_some_and(|held| held >= reset_after) => {
                self.error_code = 0;
                self.reset_held = None;
                Power::SwitchOnDisabled
            }
            (Power::Fault | Power::FaultReaction, _) => self.power,
            (_, Some(Command::DisableVoltage)) => Power::SwitchOnDisabled,
            (Power::ReadyToSwitchOn | Power::SwitchedOn, Some(Command::QuickStop)) => Power::SwitchOnDisabled,
            (Power::OperationEnabled, Some(Command::QuickStop)) => Power::QuickStopActive,
            (Power::SwitchOnDisabled, Some(Command::Shutdown)) => Power::ReadyToSwitchOn,
            (Power::ReadyToSwitchOn, Some(Command::SwitchOn)) => Power::SwitchedOn,
            (Power::SwitchedOn, Some(Command::EnableOperation)) => Power::OperationEnabled,
            (Power::SwitchedOn | Power::OperationEnabled, Some(Command::Shutdown)) => Power::ReadyToSwitchOn,
            (Power::OperationEnabled, Some(Command::SwitchOn)) => Power::SwitchedOn,
            _ => self.power,
        };
        if !self.powered() {
            self.stand();
        }
    }

    /// `seconds` of homing mode, with a run that takes `periods` exchanges and ends at position 0.
    /// The axis has the run's speed; whether its position follows is the drive's.
    pub fn home(&mut self, run: HomingRun, periods: u32, halted: bool, seconds: f64) -> Homing {
        if self.rising & START != 0 {
            self.homing_attained = false;
            self.homing_error = false;
            self.homing_left = Some(periods);
        }
        let Some(left) = self.homing_left else {
            return Homing::NotStarted;
        };
        if self.controlword & START == 0 || halted {
            self.homing_left = None;
            return Homing::Interrupted;
        }
        if left > 0 {
            self.homing_left = Some(left - 1);
            self.velocity = run.speed(self.velocity, left, periods, seconds);
            return Homing::Ran;
        }
        self.stand();
        if std::mem::take(&mut self.fail_homing) || !run.possible {
            self.homing_error = true;
        } else {
            self.position = 0.0;
            self.homing_attained = true;
        }
        Homing::Ran
    }

    /// `seconds` of Profile Position mode. `offered` is the setpoint a start edge latches.
    pub fn follow_setpoint(&mut self, offered: Setpoint, halted: bool, seconds: f64) {
        if self.rising & START != 0 {
            // Without Change Set Immediately a setpoint waits for the running one; this model
            // acts on it once the axis stands.
            if self.controlword & CHANGE_IMMEDIATELY != 0 || self.velocity == 0.0 {
                self.setpoint = Some(offered);
            }
            self.setpoint_acknowledged = true;
        } else if self.controlword & START == 0 {
            self.setpoint_acknowledged = false;
        }
        let Some(setpoint) = self.setpoint else {
            self.velocity = 0.0;
            return;
        };
        let remaining = f64::from(setpoint.target) - self.position;
        let direction = if remaining < 0.0 { -1.0 } else { 1.0 };
        // The speed from which the deceleration ramp still ends on the target.
        let braking = (2.0 * setpoint.deceleration * remaining.abs()).sqrt();
        let wanted = if halted { 0.0 } else { direction * setpoint.velocity.min(braking) };
        self.ramp_to(wanted, setpoint.acceleration, setpoint.deceleration, seconds);
        if !halted && (self.velocity * seconds).abs() >= remaining.abs() {
            self.position = f64::from(setpoint.target);
            self.velocity = 0.0;
            self.setpoint = None;
        } else {
            self.travel(seconds);
        }
    }

    /// Changes the velocity by the ramp that applies: the deceleration where the axis slows down
    /// or turns around, the acceleration otherwise.
    pub fn ramp_to(&mut self, wanted: f64, acceleration: f64, deceleration: f64, seconds: f64) {
        let slowing = wanted.abs() < self.velocity.abs() || wanted * self.velocity < 0.0;
        let ramp = if slowing { deceleration } else { acceleration };
        self.velocity = towards(self.velocity, wanted, ramp * seconds);
    }

    pub fn brake(&mut self, deceleration: f64, seconds: f64) {
        self.velocity = towards(self.velocity, 0.0, deceleration * seconds);
    }

    pub fn travel(&mut self, seconds: f64) {
        self.position += self.velocity * seconds;
    }

    pub fn stands(&self) -> bool {
        self.velocity == 0.0
    }

    /// How far the axis is from the setpoint it has latched.
    pub fn off_target(&self) -> f64 {
        self.setpoint.map_or(0.0, |setpoint| (self.position - f64::from(setpoint.target)).abs())
    }

    /// The bits the power state gives the statusword.
    pub fn state_bits(&self) -> u16 {
        match self.power {
            Power::SwitchOnDisabled => 0x0040,
            Power::ReadyToSwitchOn => 0x0021,
            Power::SwitchedOn => 0x0023,
            Power::OperationEnabled => 0x0027,
            Power::QuickStopActive => 0x0007,
            Power::FaultReaction => 0x000F,
            Power::Fault => 0x0008,
        }
    }

    /// The statusword's bits of homing mode: Target Reached, Homing Attained and Homing Error.
    pub fn homing_bits(&self) -> u16 {
        mode_bits(self.homing_left.is_none() && self.stands(), self.homing_attained)
            | u16::from(self.homing_error) << 13
    }
}

/// The two statusword bits every mode has a meaning of its own for: bit 10, Target Reached, and
/// bit 12.
pub(crate) fn mode_bits(reached: bool, bit12: bool) -> u16 {
    u16::from(reached) << 10 | u16::from(bit12) << 12
}

#[cfg(test)]
mod tests {
    use super::Command::{self, *};

    /// CiA 402's table of commands: bits 3 to 0 of the controlword, `x` where the bit is not looked at.
    #[test]
    fn a_controlword_asks_for_the_command_of_the_standards_table() {
        let table = [
            ("xx0x", DisableVoltage),
            ("x01x", QuickStop),
            ("x110", Shutdown),
            ("0111", SwitchOn),
            ("1111", EnableOperation),
        ];
        for word in 0..16u16 {
            let written = format!("{word:04b}");
            let is = |row: &str| row.chars().zip(written.chars()).all(|(asked, bit)| asked == 'x' || asked == bit);
            let commands: Vec<Command> = table.iter().filter(|(row, _)| is(row)).map(|(_, command)| *command).collect();
            assert_eq!(commands, [Command::of(word)], "{written}");
        }
    }
}
