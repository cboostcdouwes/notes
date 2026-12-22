//! The speed changes of a move, as a driver keeps them while the axis passes them.

use ethercat_port::axis_condition::{
    SPEED_CHANGE_TOO_EARLY, SPEED_CHANGES_SKIPPED, TARGET_BEFORE_SPEED_CHANGES,
};
use ethercat_port::{AxisRefusal, MAX_SPEED_CHANGES, Reason, SpeedChange};

/// The speed changes a move has still to make, in the order the axis passes them. A drive has
/// no object for them, so each is a new setpoint to the same target at the change's speed,
/// which Change Set Immediately makes the drive take while it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct SpeedChanges {
    /// The position from which each counts, and its speed as the drive takes it.
    at: [(i32, u32); MAX_SPEED_CHANGES],
    len: usize,
    next: usize,
    increasing: bool,
}

impl SpeedChanges {
    /// The changes of a move from `start` to `target`, which must lie strictly between the
    /// two in the order the axis passes them. `speed` makes the drive's value of a change's
    /// speed, or refuses it.
    pub(crate) fn between(
        start: i32,
        target: i32,
        changes: &[SpeedChange],
        speed: impl Fn(u32) -> Result<u32, Reason>,
    ) -> Result<SpeedChanges, Reason> {
        let invalid = Reason::Axis(AxisRefusal::InvalidProfile);
        if changes.is_empty() || changes.len() > MAX_SPEED_CHANGES || start == target {
            return Err(invalid);
        }
        let mut made = SpeedChanges {
            len: changes.len(),
            increasing: target > start,
            ..SpeedChanges::default()
        };
        let mut previous = start;
        for (at, change) in made.at.iter_mut().zip(changes) {
            let ahead = if made.increasing {
                previous < change.position && change.position < target
            } else {
                previous > change.position && change.position > target
            };
            if !ahead {
                return Err(invalid);
            }
            *at = (change.position, speed(change.speed)?);
            previous = change.position;
        }
        Ok(made)
    }

    /// Whether an axis at `position` is at or past `threshold`, the way the move goes.
    fn crossed(&self, position: i32, threshold: i32) -> bool {
        if self.increasing {
            position >= threshold
        } else {
            position <= threshold
        }
    }

    /// Whether an axis at `position` is at or past the next change still to make.
    // Provisional name.
    fn due(&self, position: i32) -> bool {
        let next = self.at[..self.len].get(self.next);
        next.is_some_and(|(at, _)| self.crossed(position, *at))
    }

    /// Whether every change is made.
    // Provisional name.
    fn done(&self) -> bool {
        self.next == self.len
    }

    /// The speed of the next change where an axis at `position` is at or past it, with that
    /// change taken off those still to make.
    // Provisional name.
    fn pass(&mut self, position: i32) -> Option<u32> {
        let speed = self.due(position).then(|| self.at[self.next].1)?;
        self.next += 1;
        Some(speed)
    }

    /// One period of the move: the speed of a change to make now, or why the move is given up,
    /// one of [`GIVEN_UP`](crate::given_up::GIVEN_UP). `acknowledged` is whether the drive has
    /// taken the last setpoint and is ready for a next one.
    // Provisional name.
    pub(crate) fn step(
        &mut self,
        position: i32,
        target: i32,
        acknowledged: bool,
    ) -> Result<Option<u32>, &'static str> {
        if self.len == 0 {
            return Ok(None);
        }
        if self.crossed(position, target) && !self.done() {
            return Err(TARGET_BEFORE_SPEED_CHANGES);
        }
        if acknowledged {
            let speed = self.pass(position);
            return match speed.is_some() && self.due(position) {
                true => Err(SPEED_CHANGES_SKIPPED),
                false => Ok(speed),
            };
        }
        match self.due(position) {
            true => Err(SPEED_CHANGE_TOO_EARLY),
            false => Ok(None),
        }
    }

    /// For a move that starts again after a hold: the speed of the last change an axis at
    /// `position` braked past, with every change up to it taken off those still to make.
    pub(crate) fn passed(&mut self, position: i32) -> Option<u32> {
        let mut speed = None;
        while let Some(to) = self.pass(position) {
            speed = Some(to);
        }
        speed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(start: i32, target: i32, at: &[(i32, u32)]) -> Result<SpeedChanges, Reason> {
        let changes: Vec<SpeedChange> = at
            .iter()
            .map(|&(position, speed)| SpeedChange { position, speed })
            .collect();
        SpeedChanges::between(start, target, &changes, Ok)
    }

    const INVALID: Reason = Reason::Axis(AxisRefusal::InvalidProfile);

    #[test]
    fn speed_changes_lie_strictly_between_start_and_target_in_the_order_the_axis_passes_them() {
        assert!(changes(0, 100, &[(10, 5), (60, 9)]).is_ok());
        assert!(changes(100, 0, &[(60, 5), (10, 9)]).is_ok());
        for refused in [
            changes(0, 100, &[(60, 5), (10, 9)]),
            changes(100, 0, &[(10, 5), (60, 9)]),
            changes(0, 100, &[(0, 5)]),
            changes(0, 100, &[(100, 5)]),
            changes(0, 100, &[(10, 5), (10, 9)]),
        ] {
            assert_eq!(refused, Err(INVALID));
        }
    }

    #[test]
    fn a_move_names_at_least_one_speed_change_and_no_more_than_the_port_carries() {
        assert_eq!(changes(0, 100, &[]), Err(INVALID));
        let many: Vec<(i32, u32)> = (1..=MAX_SPEED_CHANGES as i32 + 1).map(|at| (at, 5)).collect();
        assert_eq!(changes(0, 100, &many), Err(INVALID));
    }

    #[test]
    fn a_move_that_goes_nowhere_has_no_speed_changes() {
        assert_eq!(changes(50, 50, &[(50, 5)]), Err(INVALID));
    }

    #[test]
    fn a_speed_the_drive_does_not_take_refuses_the_move_with_the_drives_reason() {
        let change = [SpeedChange { position: 10, speed: 0 }];
        let refused = SpeedChanges::between(0, 100, &change, |_| Err(Reason::OutOfRange));
        assert_eq!(refused, Err(Reason::OutOfRange));
    }

    #[test]
    fn a_change_is_passed_once_the_axis_is_at_or_past_its_position_either_way_round() {
        let mut up = changes(0, 100, &[(10, 5)]).unwrap();
        assert_eq!(up.pass(9), None);
        assert_eq!(up.pass(10), Some(5));
        let mut down = changes(100, 0, &[(10, 5)]).unwrap();
        assert_eq!(down.pass(11), None);
        assert_eq!(down.pass(3), Some(5));
    }

    #[test]
    fn a_passed_change_is_not_made_again() {
        let mut changes = changes(0, 100, &[(10, 5), (60, 9)]).unwrap();
        assert_eq!(changes.pass(20), Some(5));
        assert_eq!(changes.pass(20), None);
        assert!(!changes.done());
        assert_eq!(changes.pass(60), Some(9));
        assert!(changes.done());
    }

    fn two_changes() -> SpeedChanges {
        changes(0, 100, &[(10, 5), (60, 9)]).unwrap()
    }

    #[test]
    fn each_change_is_made_once_the_axis_passes_it_with_the_last_setpoint_acknowledged() {
        let mut changes = two_changes();
        assert_eq!(changes.step(5, 100, true), Ok(None));
        assert_eq!(changes.step(12, 100, true), Ok(Some(5)));
        assert_eq!(changes.step(14, 100, false), Ok(None));
        assert_eq!(changes.step(61, 100, true), Ok(Some(9)));
        assert_eq!(changes.step(100, 100, true), Ok(None));
    }

    #[test]
    fn a_move_is_given_up_when_two_changes_are_passed_in_one_period() {
        assert_eq!(two_changes().step(60, 100, true), Err(SPEED_CHANGES_SKIPPED));
    }

    #[test]
    fn a_move_is_given_up_when_a_change_is_passed_before_the_last_setpoint_is_acknowledged() {
        assert_eq!(two_changes().step(10, 100, false), Err(SPEED_CHANGE_TOO_EARLY));
    }

    #[test]
    fn a_move_is_given_up_when_the_target_is_reached_with_changes_still_to_make() {
        let reached = two_changes().step(100, 100, true);
        assert_eq!(reached, Err(TARGET_BEFORE_SPEED_CHANGES));
    }

    #[test]
    fn a_move_without_speed_changes_is_never_given_up() {
        let mut none = SpeedChanges::default();
        assert_eq!(none.step(100, 100, false), Ok(None));
    }

    #[test]
    fn an_axis_past_several_changes_goes_on_at_the_speed_of_the_last() {
        let mut changes = changes(0, 100, &[(10, 5), (60, 9)]).unwrap();
        assert_eq!(changes.passed(5), None);
        assert_eq!(changes.passed(70), Some(9));
        assert!(changes.done());
    }
}
