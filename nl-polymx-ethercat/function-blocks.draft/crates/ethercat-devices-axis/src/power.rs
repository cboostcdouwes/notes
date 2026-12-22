//! The power stage of an axis as its driver keeps it, whatever the drive.

use crate::cia402::DriveState;
use ethercat_port::AxisRefusal;

/// One axis's power stage: off from the start, and after a `Disable`, a fault and a stage that
/// went off unasked, until an `Enable`.
// Provisional name.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PowerStage {
    /// The stage is to be on: the drive is walked up to Operation Enabled, not held off it.
    pub(crate) enabled: bool,
    /// The drive has reached Operation Enabled, as its driver reads that off the drive's state.
    /// From then on a stage that is not on is a loss.
    pub(crate) operational: bool,
    /// The stage went off without a `Disable` or a fault and no `Enable` came since.
    pub(crate) power_lost: bool,
    /// The drive did not switch the stage on in time and no `Enable` came since.
    pub(crate) enable_not_taken: bool,
    /// One Fault Reset pulse asked for by a reset command. It waits for the fault state while
    /// the drive still reacts to the fault, and for nothing else: it never fires on a later
    /// fault. The drive acts on the bit's rising edge.
    reset_requested: bool,
}

impl PowerStage {
    /// Switch the stage on: the drive is walked up to Operation Enabled over the next periods.
    /// A faulted drive is reset first.
    pub(crate) fn enable(&mut self, faulted: bool) -> Result<(), AxisRefusal> {
        if faulted {
            return Err(AxisRefusal::Faulted);
        }
        self.enabled = true;
        self.power_lost = false;
        self.enable_not_taken = false;
        Ok(())
    }

    /// Whether the stage is to be on and has not come on yet.
    pub(crate) fn coming_on(&self) -> bool {
        self.enabled && !self.operational
    }

    /// The drive did not switch the stage on in time: it stays off, so that it does not come on
    /// unexpectedly later.
    pub(crate) fn give_up_enable(&mut self) {
        self.off();
        self.enable_not_taken = true;
    }

    /// The stage is off, asked for or not; it comes back on only through `enable`.
    // Provisional name.
    pub(crate) fn off(&mut self) {
        self.enabled = false;
        self.operational = false;
    }

    /// Ask for one Fault Reset pulse, at standstill. Only a fault the drive itself reports
    /// qualifies.
    pub(crate) fn reset_fault(&mut self, faulted: bool, speed: i32) -> Result<(), AxisRefusal> {
        if !faulted {
            return Err(AxisRefusal::NotFaulted);
        }
        if speed != 0 || self.reset_requested {
            return Err(AxisRefusal::Busy);
        }
        self.reset_requested = true;
        Ok(())
    }

    /// Whether to send the Fault Reset pulse asked for, with the image built on inputs that show
    /// the drive in `state`.
    // Provisional name.
    pub(crate) fn take_reset(&mut self, state: Option<DriveState>) -> bool {
        if state == Some(DriveState::FaultReactionActive) {
            return false;
        }
        std::mem::take(&mut self.reset_requested) && state == Some(DriveState::Fault)
    }

    /// Takes what the drive's state says: whether it reports a `fault`, and whether its stage
    /// is `on`. A fault, or a stage that went off unasked, leaves the stage off until an
    /// `Enable`; whether one of the two did so now.
    // Provisional name.
    pub(crate) fn observe(&mut self, fault: bool, on: bool) -> bool {
        let lost = self.operational && !on;
        self.power_lost |= lost && !fault;
        if fault || lost {
            self.off();
        }
        fault || lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAULT: Option<DriveState> = Some(DriveState::Fault);

    /// Enabled, with the drive at Operation Enabled.
    fn on() -> PowerStage {
        let mut power = PowerStage::default();
        power.enable(false).unwrap();
        power.operational = true;
        power
    }

    #[test]
    fn the_stage_is_off_until_an_enable() {
        let mut power = PowerStage::default();
        assert!(!power.enabled);
        assert_eq!(power.enable(false), Ok(()));
        assert!(power.enabled);
    }

    #[test]
    fn an_enable_is_refused_while_the_drive_is_faulted() {
        let mut power = PowerStage::default();
        assert_eq!(power.enable(true), Err(AxisRefusal::Faulted));
        assert!(!power.enabled);
    }

    #[test]
    fn a_stage_that_goes_off_unasked_stays_off_and_is_lost_until_an_enable() {
        let mut power = on();
        assert!(power.observe(false, false));
        assert!(!power.enabled && power.power_lost);
        assert!(!power.observe(false, false));
        assert!(power.power_lost);
        power.enable(false).unwrap();
        assert!(!power.power_lost);
    }

    #[test]
    fn a_fault_takes_the_stage_off_and_is_no_lost_power() {
        let mut power = on();
        assert!(power.observe(true, false));
        assert!(!power.enabled && !power.power_lost);
    }

    #[test]
    fn a_stage_that_is_still_coming_on_is_not_lost() {
        let mut power = PowerStage::default();
        power.enable(false).unwrap();
        assert!(!power.observe(false, false));
        assert!(power.enabled && !power.power_lost);
    }

    #[test]
    fn a_stage_switched_off_is_not_lost() {
        let mut power = on();
        power.off();
        assert!(!power.observe(false, false));
        assert!(!power.power_lost);
    }

    #[test]
    fn a_reset_needs_a_fault_the_drive_reports() {
        assert_eq!(on().reset_fault(false, 0), Err(AxisRefusal::NotFaulted));
    }

    #[test]
    fn a_reset_is_refused_while_the_axis_moves() {
        let mut power = PowerStage::default();
        assert_eq!(power.reset_fault(true, 120), Err(AxisRefusal::Busy));
        assert!(!power.take_reset(FAULT));
    }

    #[test]
    fn a_reset_whose_fault_is_gone_does_not_fire_on_a_later_one() {
        let mut power = PowerStage::default();
        power.reset_fault(true, 0).unwrap();
        assert!(!power.take_reset(Some(DriveState::SwitchOnDisabled)));
        assert!(!power.take_reset(FAULT));
    }

    #[test]
    fn a_reset_asks_for_one_pulse_and_a_second_waits_for_it() {
        let mut power = PowerStage::default();
        assert_eq!(power.reset_fault(true, 0), Ok(()));
        assert_eq!(power.reset_fault(true, 0), Err(AxisRefusal::Busy));
        assert!(power.take_reset(FAULT));
        assert!(!power.take_reset(FAULT));
        assert_eq!(power.reset_fault(true, 0), Ok(()));
    }
}
