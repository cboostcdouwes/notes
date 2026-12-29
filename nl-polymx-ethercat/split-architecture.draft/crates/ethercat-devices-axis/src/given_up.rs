//! Why an axis gives up a command it had taken, and how long the drive gets to take one.

use crate::interface::state;
use ethercat_port::axis_condition::COMMAND_NOT_TAKEN;
use ethercat_realtime::{DeviceIo, Local};
use std::time::Duration;

/// How long the drive may take to answer a step of a command: to show a mode, to acknowledge a
/// setpoint or a start, or to leave its fault under a reset.
pub(crate) const COMMAND_DEADLINE: Duration = Duration::from_secs(1);

/// How long the drive may take to switch its power stage on. The iX7NH takes it up to 3 s after
/// its supply came on (V1.7 p. 3-23), and searches its commutation for up to 5 s (0x201C).
const ENABLE_DEADLINE: Duration = Duration::from_secs(10);

/// The periods a time takes, rounded up; as many as the count holds where it is longer.
pub(crate) fn periods(time: Duration, period: Duration) -> u32 {
    u32::try_from(time.as_nanos().div_ceil(period.as_nanos().max(1))).unwrap_or(u32::MAX)
}

/// How long the axis has waited for the drive, against how long it may.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Deadline {
    periods: u32,
    waited: u32,
}

impl Deadline {
    pub(crate) fn of_a_command(period: Duration) -> Deadline {
        Deadline {
            periods: periods(COMMAND_DEADLINE, period),
            waited: 0,
        }
    }

    pub(crate) fn of_an_enable(period: Duration) -> Deadline {
        Deadline {
            periods: periods(ENABLE_DEADLINE, period),
            waited: 0,
        }
    }

    /// The axis waits for another answer from now on.
    pub(crate) fn restart(&mut self) {
        self.waited = 0;
    }

    /// One period, in which the axis is `waiting` for the drive or not. Whether it has now
    /// waited too long; the count then starts over, as it does when the wait ends.
    pub(crate) fn passed(&mut self, waiting: bool) -> bool {
        self.waited = if waiting { self.waited + 1 } else { 0 };
        let passed = self.waited >= self.periods;
        if passed {
            self.waited = 0;
        }
        passed
    }
}

/// Why a command is given up. Each is a condition of the axis.
pub(crate) const GIVEN_UP: [&str; 1] = [COMMAND_NOT_TAKEN];

/// States the conditions of [`GIVEN_UP`], declared in that order from `first` on: raised are
/// the one the axis's last motion was given up for, and `COMMAND_NOT_TAKEN` also where the
/// power stage says the drive did not take the last `Enable` or fault reset.
pub(crate) fn state_given_up(
    io: &mut DeviceIo,
    first: Local,
    why: Option<&'static str>,
    power_command_not_taken: bool,
) {
    for (condition, code) in (first..).zip(GIVEN_UP) {
        let power = power_command_not_taken && code == COMMAND_NOT_TAKEN;
        state(io, condition, why == Some(code) || power);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deadline_passes_only_after_waiting_that_long_without_a_break() {
        let mut deadline = Deadline::of_a_command(COMMAND_DEADLINE / 4);
        let waits = [true, true, false, true, true, true, true];
        let passed = waits.map(|waiting| deadline.passed(waiting));
        assert_eq!(passed, [false, false, false, false, false, false, true]);
    }
}
