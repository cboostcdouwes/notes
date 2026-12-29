//! What every axis driver does the same way at the device interface: declaring its axis,
//! stating a condition's level, deriving the state the axis shows, and refusing a command.

use ethercat_port::{
    AxisCommand, AxisRefusal, AxisState, Limits, Quantity, Reason, TargetKind, Value,
};
use ethercat_realtime::{AxisReading, Binder, DeviceIo, Entry, Local};

/// Declares the axis of one entry with what it has on every drive: speeds from 1 up, because
/// zero would latch a setpoint the drive can never reach, accelerations from the lowest the
/// drive's objects take, and what its fault codes mean, which the cycle shows on the part of
/// the axis that reports the code. The highest of each is the machine's to
/// state: a highest declared here would stand in for one the machine left out.
// Provisional name.
pub(crate) fn declare_axis<W>(
    binder: &mut Binder<W>,
    entry: Entry<W>,
    lowest_acceleration: u32,
    fault_codes: &'static [(u32, &'static str)],
) -> Result<Local, String> {
    let axis = binder.target(entry, TargetKind::Axis, Value::Axis(AxisReading::INITIAL.state))?;
    let at_least = |min: u32| Limits {
        min: Some(min.into()),
        max: None,
    };
    binder.limit(axis, Quantity::Speed, at_least(1));
    binder.limit(axis, Quantity::Acceleration, at_least(lowest_acceleration));
    binder.fault_codes(axis, fault_codes);
    Ok(axis)
}

/// States a condition's level: raised while `present`.
pub(crate) fn state(io: &mut DeviceIo, condition: Local, present: bool) {
    if present {
        io.raise(condition);
    } else {
        io.clear(condition);
    }
}

/// While the exchange fails nothing reaches the drive, so an axis takes only what makes it
/// stand or powerless: the first exchange after the failure then carries that, and not the
/// interrupted move.
pub(crate) fn accepts_without_exchange(value: &Value) -> bool {
    matches!(value, Value::AxisCommand(AxisCommand::Stop | AxisCommand::Disable))
}

/// The state an axis shows. A fault outranks everything; an axis that is not `busy` homing or
/// moving is Disabled while its power stage is off, whether or not it keeps its reference.
pub(crate) fn derive_state(
    fault: bool,
    busy: Option<AxisState>,
    powered: bool,
    homed: bool,
) -> AxisState {
    match busy {
        _ if fault => AxisState::Error,
        Some(busy) => busy,
        None if !powered => AxisState::Disabled,
        None if !homed => AxisState::NotHomed,
        None => AxisState::Idle,
    }
}

/// Why a driver does not take a command: the port's reason. A type of this crate, so that `?`
/// makes one of an [`AxisRefusal`] as well as of a [`Reason`].
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refused(Reason);

impl From<AxisRefusal> for Refused {
    fn from(why: AxisRefusal) -> Refused {
        Refused(Reason::Axis(why))
    }
}

impl From<Reason> for Refused {
    fn from(why: Reason) -> Refused {
        Refused(why)
    }
}

impl From<Refused> for Reason {
    fn from(Refused(why): Refused) -> Reason {
        why
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_outranks_everything_an_axis_does() {
        for busy in [None, Some(AxisState::Homing), Some(AxisState::Moving)] {
            assert_eq!(derive_state(true, busy, true, true), AxisState::Error);
            assert_eq!(derive_state(true, busy, false, false), AxisState::Error);
        }
    }

    #[test]
    fn an_axis_that_homes_or_moves_shows_that() {
        let homing = Some(AxisState::Homing);
        assert_eq!(derive_state(false, homing, true, false), AxisState::Homing);
        let moving = Some(AxisState::Moving);
        assert_eq!(derive_state(false, moving, true, true), AxisState::Moving);
    }

    #[test]
    fn an_axis_at_rest_is_disabled_while_its_power_stage_is_off_also_with_a_reference() {
        assert_eq!(derive_state(false, None, false, true), AxisState::Disabled);
        assert_eq!(derive_state(false, None, false, false), AxisState::Disabled);
    }

    #[test]
    fn a_powered_axis_at_rest_is_idle_only_with_a_reference() {
        assert_eq!(derive_state(false, None, true, false), AxisState::NotHomed);
        assert_eq!(derive_state(false, None, true, true), AxisState::Idle);
    }
}
