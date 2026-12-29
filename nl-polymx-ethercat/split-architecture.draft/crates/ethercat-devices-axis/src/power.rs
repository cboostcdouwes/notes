//! The power stage of an axis as its driver keeps it, whatever the drive.

use crate::cia402::DriveState;
use crate::given_up::{COMMAND_DEADLINE, periods};
use ethercat_port::AxisRefusal;
use std::time::Duration;

/// One axis's power stage: off from the start, and after a `Disable`, a fault and a stage that
/// went off unasked, until an `Enable`.
// Provisional name.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PowerStage {
    /// The stage is to be on: the drive is walked up to Operation Enabled, not held off it.
    pub(crate) enabled: bool,
    /// The drive has reached Operation Enabled, as its driver reads that off the drive's state.
    /// From then on a stage that is not on is a loss.
    pub(crate) operational: bool,
    /// The stage was switched off while the drive had it on, and the drive has not shown it off
    /// since. Until then it is not switched on again, so that an `Enable` right behind a
    /// `Disable` does not leave it on and whatever ran under way.
    going_off: bool,
    /// The stage went off without a `Disable` or a fault and no `Enable` came since.
    pub(crate) power_lost: bool,
    /// The drive did not switch the stage on in time and no `Enable` came since.
    enable_not_taken: bool,
    /// The drive stayed in its fault for as long as a reset is sent, and no reset or `Enable`
    /// came since.
    reset_not_taken: bool,
    /// A Fault Reset asked for by a reset command and not ended yet. It waits for the fault
    /// state while the drive still reacts to the fault, and for nothing else: it never goes to a
    /// later fault.
    reset: Option<Reset>,
    /// The longest a reset waits and the longest it is sent, in periods of the machine's cycle:
    /// the time a drive gets to answer a step of a command.
    reset_periods: u32,
}

/// The periods a Fault Reset waited for the fault state, and those it was sent for.
#[derive(Debug, Clone, Copy, Default)]
struct Reset {
    waited: u32,
    sent: u32,
}

impl PowerStage {
    /// A stage that is off, on a machine whose cycle has this `period`.
    pub(crate) fn new(period: Duration) -> PowerStage {
        PowerStage {
            enabled: false,
            operational: false,
            going_off: false,
            power_lost: false,
            enable_not_taken: false,
            reset_not_taken: false,
            reset: None,
            reset_periods: periods(COMMAND_DEADLINE, period),
        }
    }

    /// Switch the stage on: the drive is walked up to Operation Enabled over the next periods.
    /// A faulted drive is reset first.
    pub(crate) fn enable(&mut self, faulted: bool) -> Result<(), AxisRefusal> {
        if faulted {
            return Err(AxisRefusal::Faulted);
        }
        self.enabled = true;
        self.power_lost = false;
        self.enable_not_taken = false;
        self.reset_not_taken = false;
        Ok(())
    }

    /// Whether the drive did not take the last `Enable` or the last fault reset in time.
    pub(crate) fn command_not_taken(&self) -> bool {
        self.enable_not_taken || self.reset_not_taken
    }

    /// Whether the drive is to be walked up to Operation Enabled and held there now.
    pub(crate) fn to_be_on(&self) -> bool {
        self.enabled && !self.going_off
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
        self.going_off |= self.operational;
        self.enabled = false;
        self.operational = false;
    }

    /// Ask for one fault reset, at standstill. Only a fault the drive itself reports qualifies.
    /// A reset that is still under way refuses the next one as busy.
    pub(crate) fn reset_fault(&mut self, faulted: bool, speed: i32) -> Result<(), AxisRefusal> {
        if !faulted {
            return Err(AxisRefusal::NotFaulted);
        }
        if speed != 0 || self.reset.is_some() {
            return Err(AxisRefusal::Busy);
        }
        self.reset = Some(Reset::default());
        self.reset_not_taken = false;
        Ok(())
    }

    /// Whether to send Fault Reset in this period, whose image is built on inputs that show the
    /// drive in `state`.
    ///
    /// The bit stays set from the period the drive shows its fault state until the one it has
    /// left it: a drive acts on the bit's rising edge, and may look at the bit only now and
    /// then, so one period of it is not always seen (an ECOMODUL cleared its fault on 2 of 14
    /// resets of one 10 ms period; `ecomodul::sim` has the measurement). A drive that stays in
    /// its fault for as long as a step of a command may take has not taken the reset: the bit
    /// is cleared, and that is told until the next reset or `Enable`. So has one that goes on
    /// reacting to its fault for as long; an ECOMODUL can be set to stay there (0x21F2, manual
    /// 5.1.8).
    // Provisional name.
    pub(crate) fn send_reset(&mut self, state: Option<DriveState>) -> bool {
        let Some(reset) = &mut self.reset else {
            return false;
        };
        match state {
            Some(DriveState::FaultReactionActive) if reset.waited < self.reset_periods => {
                reset.waited += 1;
                false
            }
            Some(DriveState::Fault) if reset.sent < self.reset_periods => {
                reset.sent += 1;
                true
            }
            _ => {
                self.reset = None;
                self.reset_not_taken = state.is_some_and(DriveState::is_fault);
                false
            }
        }
    }

    /// Whether Fault Reset went out in the last period that had inputs: what a period without
    /// fresh inputs repeats, so that the bit does not fall and rise again under a reset.
    pub(crate) fn reset_under_way(&self) -> bool {
        self.reset.is_some_and(|reset| reset.sent > 0)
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
        self.going_off &= on;
        fault || lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAULT: Option<DriveState> = Some(DriveState::Fault);
    const GONE: Option<DriveState> = Some(DriveState::SwitchOnDisabled);
    /// A period of which a reset's longest time is a whole number.
    const PERIOD: Duration = Duration::from_millis(10);

    /// Off, as a driver starts with it.
    fn off() -> PowerStage {
        PowerStage::new(PERIOD)
    }

    /// Enabled, with the drive at Operation Enabled.
    fn on() -> PowerStage {
        let mut power = off();
        power.enable(false).unwrap();
        power.operational = true;
        power
    }

    /// The periods a reset is sent for at most.
    fn longest_reset() -> u32 {
        periods(COMMAND_DEADLINE, PERIOD)
    }

    #[test]
    fn the_stage_is_off_until_an_enable() {
        let mut power = off();
        assert!(!power.enabled);
        assert_eq!(power.enable(false), Ok(()));
        assert!(power.enabled);
    }

    #[test]
    fn an_enable_is_refused_while_the_drive_is_faulted() {
        let mut power = off();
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
        let mut power = off();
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
    fn a_stage_switched_off_and_on_again_at_once_is_off_until_the_drive_has_shown_it_off() {
        let mut power = on();
        power.off();
        power.enable(false).unwrap();
        assert!(!power.to_be_on());
        power.observe(false, true);
        assert!(!power.to_be_on());
        power.observe(false, false);
        assert!(power.to_be_on());
        assert!(!power.power_lost);
    }

    #[test]
    fn a_reset_needs_a_fault_the_drive_reports() {
        assert_eq!(on().reset_fault(false, 0), Err(AxisRefusal::NotFaulted));
    }

    #[test]
    fn a_reset_is_refused_while_the_axis_moves() {
        let mut power = off();
        assert_eq!(power.reset_fault(true, 120), Err(AxisRefusal::Busy));
        assert!(!power.send_reset(FAULT));
    }

    #[test]
    fn a_reset_whose_fault_is_gone_does_not_go_to_a_later_one() {
        let mut power = off();
        power.reset_fault(true, 0).unwrap();
        assert!(!power.send_reset(GONE));
        assert!(!power.send_reset(FAULT));
    }

    #[test]
    fn a_reset_is_sent_for_as_long_as_the_drive_stays_in_its_fault_and_no_longer() {
        let mut power = off();
        power.reset_fault(true, 0).unwrap();
        let held = longest_reset() / 2;
        assert!((0..held).all(|_| power.send_reset(FAULT)));
        assert!(power.reset_under_way());
        assert!(!power.send_reset(GONE));
        assert!(!power.reset_under_way());
        assert!(!power.send_reset(FAULT));
        assert!(!power.command_not_taken());
    }

    #[test]
    fn a_reset_waits_while_the_drive_still_reacts_to_its_fault() {
        let mut power = off();
        power.reset_fault(true, 0).unwrap();
        assert!(!power.send_reset(Some(DriveState::FaultReactionActive)));
        assert!(!power.reset_under_way());
        assert!(power.send_reset(FAULT));
    }

    #[test]
    fn a_drive_that_never_ends_its_reaction_to_the_fault_did_not_take_the_reset() {
        let reacting = Some(DriveState::FaultReactionActive);
        let mut power = off();
        power.reset_fault(true, 0).unwrap();
        assert!((0..=longest_reset()).all(|_| !power.send_reset(reacting)));
        assert!(power.command_not_taken());
        // The next one is taken, and goes to the fault state once the drive shows it.
        power.reset_fault(true, 0).unwrap();
        assert!(power.send_reset(FAULT));
    }

    #[test]
    fn a_second_reset_waits_for_the_one_under_way() {
        let mut power = off();
        assert_eq!(power.reset_fault(true, 0), Ok(()));
        assert_eq!(power.reset_fault(true, 0), Err(AxisRefusal::Busy));
        assert!(power.send_reset(FAULT));
        assert_eq!(power.reset_fault(true, 0), Err(AxisRefusal::Busy));
        assert!(!power.send_reset(GONE));
        assert_eq!(power.reset_fault(true, 0), Ok(()));
    }

    #[test]
    fn a_drive_that_stays_in_its_fault_for_the_longest_a_reset_is_sent_did_not_take_it() {
        let mut power = off();
        power.reset_fault(true, 0).unwrap();
        let sent = (0..2 * longest_reset()).filter(|_| power.send_reset(FAULT)).count();
        assert_eq!(sent, longest_reset() as usize);
        assert!(power.command_not_taken());
        assert!(!power.reset_under_way());
        // The next reset takes it back, and so does an `Enable` once the fault is gone.
        power.reset_fault(true, 0).unwrap();
        assert!(!power.command_not_taken());
    }

    #[test]
    fn a_reset_is_sent_for_one_period_at_least_whatever_the_cycles_period() {
        let mut power = PowerStage::new(2 * COMMAND_DEADLINE);
        power.reset_fault(true, 0).unwrap();
        assert!(power.send_reset(FAULT));
        assert!(!power.send_reset(FAULT));
        assert!(power.command_not_taken());
    }
}
