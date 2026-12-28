//! What the machine states of an axis's limits, as a driver takes it before the start.

use ethercat_port::{Limits, Quantity};

/// The travel limits as a drive takes them, in the axis's `unit`, or `None` for an axis without
/// any: one whose position limits the machine did not state.
pub(crate) fn travel(
    limits: &[(Quantity, Limits)],
    unit: &str,
) -> Result<Option<(i32, i32)>, String> {
    let stated = limits.iter().find(|(quantity, _)| *quantity == Quantity::Position);
    let (min, max) = match stated.map(|(_, limits)| (limits.min, limits.max)) {
        None | Some((None, None)) => return Ok(None),
        Some((Some(min), Some(max))) => (min, max),
        Some(_) => return Err("position limits need both bounds, or neither".into()),
    };
    let bound = |bound: i64| i32::try_from(bound).ok();
    match (bound(min), bound(max)) {
        (Some(min), Some(max)) if min < max => Ok(Some((min, max))),
        _ => Err(format!(
            "position limits {min}..={max} {unit} must be two 32-bit positions, the lower first"
        )),
    }
}

/// The highest the machine states for one of the axis's quantities, in the axis's unit, or
/// `None` where it states none.
pub(crate) fn highest(
    limits: &[(Quantity, Limits)],
    of: Quantity,
    name: &str,
) -> Result<Option<u32>, String> {
    let stated = limits.iter().find(|(quantity, _)| *quantity == of);
    let highest = stated.and_then(|(_, limits)| limits.max);
    let fits = |highest: i64| {
        u32::try_from(highest).map_err(|_| format!("the highest {name} {highest} is not 32-bit"))
    };
    highest.map(fits).transpose()
}

/// The most torque the axis may make in either direction, in the drive's steps: the larger of
/// the two sides of its torque limits. `None` where it has none.
pub(crate) fn most_torque(limits: &[(Quantity, Limits)]) -> Result<Option<u16>, String> {
    let stated = limits.iter().find(|(quantity, _)| *quantity == Quantity::Torque);
    let Some((_, Limits { min, max })) = stated else {
        return Ok(None);
    };
    let (Some(min), Some(max)) = (min, max) else {
        return Err("torque limits need both bounds".into());
    };
    let most = min.unsigned_abs().max(max.unsigned_abs());
    let fits = u16::try_from(most).map_err(|_| format!("a torque limit of {most} is not 16-bit"));
    fits.map(Some)
}

/// The highest acceleration the machine states for the axis, which it has to: a stop before the
/// first move brakes at it.
pub(crate) fn highest_acceleration(limits: &[(Quantity, Limits)]) -> Result<u32, String> {
    let highest = highest(limits, Quantity::Acceleration, "acceleration")?;
    let unstated = "state the axis's highest acceleration: a stop before the first move brakes at it";
    highest.ok_or_else(|| unstated.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stated(quantity: Quantity, min: Option<i64>, max: Option<i64>) -> [(Quantity, Limits); 1] {
        [(quantity, Limits { min, max })]
    }

    #[test]
    fn an_axis_whose_position_limits_the_machine_did_not_state_has_no_travel_limits() {
        assert_eq!(travel(&[], "inc"), Ok(None));
        assert_eq!(travel(&stated(Quantity::Position, None, None), "inc"), Ok(None));
        assert_eq!(travel(&stated(Quantity::Speed, Some(1), Some(9)), "inc"), Ok(None));
    }

    #[test]
    fn travel_limits_are_two_32_bit_positions_the_lower_first() {
        let travel = |min, max| travel(&stated(Quantity::Position, min, max), "inc");
        assert_eq!(travel(Some(-5), Some(9)), Ok(Some((-5, 9))));
        assert!(travel(Some(9), Some(-5)).is_err());
        assert!(travel(Some(9), Some(9)).is_err());
        assert!(travel(Some(0), Some(i64::from(i32::MAX) + 1)).is_err());
    }

    #[test]
    fn a_position_limit_on_one_side_only_is_refused() {
        assert!(travel(&stated(Quantity::Position, Some(0), None), "inc").is_err());
        assert!(travel(&stated(Quantity::Position, None, Some(0)), "inc").is_err());
    }

    #[test]
    fn the_highest_of_a_quantity_is_its_stated_upper_limit_where_that_is_32_bit() {
        let highest = |max| highest(&stated(Quantity::Speed, Some(1), max), Quantity::Speed, "speed");
        assert_eq!(highest(Some(4000)), Ok(Some(4000)));
        assert_eq!(highest(None), Ok(None));
        assert!(highest(Some(i64::from(u32::MAX) + 1)).is_err());
        assert!(highest(Some(-1)).is_err());
    }

    #[test]
    fn the_most_torque_is_the_larger_side_of_the_torque_limits() {
        let torque = |min, max| most_torque(&stated(Quantity::Torque, min, max));
        assert_eq!(torque(Some(-500), Some(300)), Ok(Some(500)));
        assert_eq!(torque(Some(-100), Some(300)), Ok(Some(300)));
        assert_eq!(most_torque(&stated(Quantity::Speed, Some(1), Some(9))), Ok(None));
        assert!(torque(Some(-500), None).is_err());
        assert!(torque(Some(-70_000), Some(300)).is_err());
    }

    #[test]
    fn the_highest_acceleration_has_to_be_stated() {
        let acceleration = |max| stated(Quantity::Acceleration, Some(1), max);
        assert_eq!(highest_acceleration(&acceleration(Some(80_000))), Ok(80_000));
        assert!(highest_acceleration(&acceleration(None)).is_err());
        assert!(highest_acceleration(&[]).is_err());
    }
}
