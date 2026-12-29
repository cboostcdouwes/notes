//! What the CiA 402 drive profile fixes for every drive: the states a drive reports in its
//! statusword, the controlword's commands, the bits both words have in every mode, and the
//! modes of operation every drive has, the numbers of its homing methods.

use ethercat_realtime::{HomingMethod, Side, SwitchReference};

/// Controlword commands (CiA-402).
pub(crate) const DISABLE_VOLTAGE: u16 = 0x00;
pub(crate) const SHUTDOWN: u16 = 0x06;
pub(crate) const SWITCH_ON: u16 = 0x07;
pub(crate) const ENABLE_OPERATION: u16 = 0x0F;
/// Enable Operation with bit 2 cleared.
pub(crate) const QUICK_STOP: u16 = 0x0B;
/// Rising edge clears a fault.
pub(crate) const FAULT_RESET: u16 = 0x80;
/// Bit 4: New Setpoint in profile position mode, Homing Start in homing mode.
pub(crate) const START: u16 = 1 << 4;
/// Bit 5: a new setpoint replaces the current one at once.
pub(crate) const CHANGE_IMMEDIATELY: u16 = 1 << 5;

/// Statusword bits whose meaning depends on the mode (manual 0x6041).
pub(crate) const TARGET_REACHED: u16 = 1 << 10;
/// Setpoint Acknowledge in profile position mode, Homing Attained in homing mode.
pub(crate) const ACKNOWLEDGE: u16 = 1 << 12;
pub(crate) const HOMING_ERROR: u16 = 1 << 13;
/// Controlword bit 8: brake to a standstill and stay in Operation Enabled.
pub(crate) const HALT: u16 = 1 << 8;

/// Modes of operation (0x6060).
pub(crate) const PROFILE_POSITION: i8 = 1;
pub(crate) const HOMING: i8 = 6;

/// What CiA 402 adds to a homing method's number (0x6098) for the same method without the
/// index pulse.
const WITHOUT_INDEX_PULSE: i8 = 16;

/// CiA 402's number (0x6098) for a homing method, or `None` for one the standard has none for.
pub(crate) fn homing_number(method: HomingMethod) -> Option<i8> {
    use Side::{Negative, Positive};
    let at_switch = |with_index_pulse: i8, reference: SwitchReference| match reference {
        SwitchReference::IndexPulse(_) => with_index_pulse,
        SwitchReference::Passing(_) => with_index_pulse + WITHOUT_INDEX_PULSE,
    };
    let side_of = |reference: SwitchReference| match reference {
        SwitchReference::IndexPulse(side) | SwitchReference::Passing(side) => side,
    };
    Some(match method {
        HomingMethod::Here => 35,
        HomingMethod::IndexPulse { towards: Negative } => 33,
        HomingMethod::IndexPulse { towards: Positive } => 34,
        HomingMethod::LimitSwitch { at, at_index_pulse } => {
            let with_index_pulse = match at {
                Negative => 1,
                Positive => 2,
            };
            match at_index_pulse {
                true => with_index_pulse,
                false => with_index_pulse + WITHOUT_INDEX_PULSE,
            }
        }
        HomingMethod::HomeSwitchToEnd { on_side, reference } => {
            let with_index_pulse = match (on_side, side_of(reference)) {
                (Positive, Negative) => 3,
                (Positive, Positive) => 4,
                (Negative, Positive) => 5,
                (Negative, Negative) => 6,
            };
            at_switch(with_index_pulse, reference)
        }
        HomingMethod::HomeSwitchInTravel {
            search_towards,
            stretch_end,
            reference,
        } => {
            // 8, 9, 12 and 13 are placed by the pattern of the others: see `refuse_unverified`.
            let with_index_pulse = match (search_towards, stretch_end, side_of(reference)) {
                (Positive, Negative, Negative) => 7,
                (Positive, Negative, Positive) => 8,
                (Positive, Positive, Negative) => 9,
                (Positive, Positive, Positive) => 10,
                (Negative, Positive, Positive) => 11,
                (Negative, Positive, Negative) => 12,
                (Negative, Negative, Positive) => 13,
                (Negative, Negative, Negative) => 14,
            };
            at_switch(with_index_pulse, reference)
        }
        HomingMethod::Stop { .. } | HomingMethod::DriveSpecific(_) => return None,
    })
}

/// Refuses a homing method whose number is not certain. The iX7NH's and the ECOMODUL's manuals
/// do not tell 8 from 9 nor 12 from 13, nor these without the index pulse: a wrong one leaves
/// the reference at another point. Remove a method here once a drive has shown its reference.
pub(crate) fn refuse_unverified(method: HomingMethod) -> Result<(), String> {
    match method {
        HomingMethod::HomeSwitchInTravel {
            stretch_end,
            reference: SwitchReference::IndexPulse(side) | SwitchReference::Passing(side),
            ..
        } if side != stretch_end => Err(format!(
            "{method:?}: its number is not verified on a drive, see `refuse_unverified`"
        )),
        _ => Ok(()),
    }
}

/// Whether a homing method drives the axis into a mechanical stop, which a drive then has to
/// be told how to notice.
pub(crate) fn drives_into_a_stop(method: HomingMethod) -> bool {
    matches!(method, HomingMethod::Stop { .. })
}

/// The method a drive has under `number`: the named method that `number_of` gives this number,
/// or the number as a method of the drive's own where no named one has it.
pub(crate) fn method_numbered(number: i8, number_of: impl Fn(HomingMethod) -> Option<i8>) -> HomingMethod {
    let mut named = named_homing_methods().into_iter();
    named
        .find(|method| number_of(*method) == Some(number))
        .unwrap_or(HomingMethod::DriveSpecific(number))
}

/// A method under its name: one stated by a number of the drive that a named method has is
/// that method. What a method needs is decided from this.
pub(crate) fn by_its_name(method: HomingMethod, number_of: impl Fn(HomingMethod) -> Option<i8>) -> HomingMethod {
    match method {
        HomingMethod::DriveSpecific(number) => method_numbered(number, number_of),
        named => named,
    }
}

/// Every homing method that has a name.
pub(crate) fn named_homing_methods() -> Vec<HomingMethod> {
    const SIDES: [Side; 2] = [Side::Negative, Side::Positive];
    let mut methods = vec![HomingMethod::Here];
    for side in SIDES {
        methods.push(HomingMethod::IndexPulse { towards: side });
        for at_index_pulse in [true, false] {
            methods.push(HomingMethod::LimitSwitch {
                at: side,
                at_index_pulse,
            });
            methods.push(HomingMethod::Stop {
                at: side,
                at_index_pulse,
            });
        }
        for reference_side in SIDES {
            let references = [
                SwitchReference::IndexPulse(reference_side),
                SwitchReference::Passing(reference_side),
            ];
            for reference in references {
                methods.push(HomingMethod::HomeSwitchToEnd {
                    on_side: side,
                    reference,
                });
                for stretch_end in SIDES {
                    methods.push(HomingMethod::HomeSwitchInTravel {
                        search_towards: side,
                        stretch_end,
                        reference,
                    });
                }
            }
        }
    }
    methods
}

/// The CiA-402 state an axis reports in its statusword.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DriveState {
    NotReadyToSwitchOn,
    SwitchOnDisabled,
    ReadyToSwitchOn,
    SwitchedOn,
    OperationEnabled,
    QuickStopActive,
    FaultReactionActive,
    Fault,
}

impl DriveState {
    /// Decode the state bits of a statusword, or `None` for a bit pattern CiA-402 does not
    /// define.
    pub(crate) fn from_statusword(statusword: u16) -> Option<DriveState> {
        // Two masks, because the first three states leave bit 5 (Quick Stop) undefined.
        match (statusword & 0x4F, statusword & 0x6F) {
            (0x00, _) => Some(DriveState::NotReadyToSwitchOn),
            (0x40, _) => Some(DriveState::SwitchOnDisabled),
            (0x0F, _) => Some(DriveState::FaultReactionActive),
            (0x08, _) => Some(DriveState::Fault),
            (_, 0x21) => Some(DriveState::ReadyToSwitchOn),
            (_, 0x23) => Some(DriveState::SwitchedOn),
            (_, 0x27) => Some(DriveState::OperationEnabled),
            (_, 0x07) => Some(DriveState::QuickStopActive),
            _ => None,
        }
    }

    pub(crate) fn is_fault(self) -> bool {
        matches!(self, DriveState::Fault | DriveState::FaultReactionActive)
    }
}

/// The command that takes a drive one state on towards Operation Enabled, and holds it there.
/// `None` for a state a driver handles in its own way: a fault, a quick stop, a drive that is
/// not ready.
pub(crate) fn towards_operation(state: DriveState) -> Option<u16> {
    match state {
        DriveState::SwitchOnDisabled => Some(SHUTDOWN),
        DriveState::ReadyToSwitchOn => Some(SWITCH_ON),
        DriveState::SwitchedOn | DriveState::OperationEnabled => Some(ENABLE_OPERATION),
        _ => None,
    }
}

/// The controlword bits that command motion: a start, a setpoint that replaces at once, a halt.
const MOTION: u16 = START | CHANGE_IMMEDIATELY | HALT;

/// `command`, a word that walks or holds the power states, with the `motion` bits where the
/// drive shows Operation Enabled and its safe-torque-off input is not known to be open, and
/// with none of them otherwise. A driver that cannot read the input gives `None` for it.
///
/// The bits mean something only in Operation Enabled, and the drives' manuals define the power
/// commands without them. With its safe-torque-off input open an iX7NH does act on one outside
/// its meaning: Halt keeps the drive in the power state it is in, against Shutdown too. That is
/// measured on one drive and not in its manual; `ix7nh::sim` names the record.
pub(crate) fn with_motion(
    command: u16,
    motion: u16,
    state: Option<DriveState>,
    safe_torque_off: Option<bool>,
) -> u16 {
    match state {
        Some(DriveState::OperationEnabled) if safe_torque_off != Some(true) => {
            command | (motion & MOTION)
        }
        _ => command & !MOTION,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_STATE: [DriveState; 8] = [
        DriveState::NotReadyToSwitchOn,
        DriveState::SwitchOnDisabled,
        DriveState::ReadyToSwitchOn,
        DriveState::SwitchedOn,
        DriveState::OperationEnabled,
        DriveState::QuickStopActive,
        DriveState::FaultReactionActive,
        DriveState::Fault,
    ];

    /// A safe-torque-off input that is closed, and one the driver cannot read.
    const NOT_OPEN: [Option<bool>; 2] = [Some(false), None];
    const EVERY_MOTION: [u16; 3] = [START, START | CHANGE_IMMEDIATELY, HALT];

    #[test]
    fn the_bits_that_command_motion_are_sent_only_in_operation_enabled() {
        for (motion, safe_torque_off) in EVERY_MOTION.into_iter().flat_map(|motion| NOT_OPEN.map(|input| (motion, input))) {
            for state in EVERY_STATE.map(Some).into_iter().chain([None]) {
                let walk = state.and_then(towards_operation).unwrap_or(SHUTDOWN);
                let sent = with_motion(walk, motion, state, safe_torque_off);
                let expected = match state {
                    Some(DriveState::OperationEnabled) => walk | motion,
                    _ => walk,
                };
                assert_eq!(sent, expected, "{motion:#06x} in {state:?}, {safe_torque_off:?}");
            }
        }
    }

    #[test]
    fn no_bit_that_commands_motion_is_sent_while_the_safe_torque_off_input_is_open() {
        for motion in EVERY_MOTION {
            for state in EVERY_STATE.map(Some).into_iter().chain([None]) {
                for command in [SHUTDOWN, ENABLE_OPERATION] {
                    let sent = with_motion(command | motion, motion, state, Some(true));
                    assert_eq!(sent, command, "{motion:#06x} in {state:?}");
                }
            }
        }
    }

    #[test]
    fn a_fault_reset_is_sent_in_any_state_beside_the_motion_bits() {
        for (state, safe_torque_off) in EVERY_STATE.into_iter().flat_map(|state| [Some(true), Some(false), None].map(|input| (state, input))) {
            let sent = with_motion(DISABLE_VOLTAGE | FAULT_RESET, HALT, Some(state), safe_torque_off);
            assert_eq!(sent & FAULT_RESET, FAULT_RESET, "{state:?}, {safe_torque_off:?}");
        }
    }

    #[test]
    fn a_homing_method_whose_number_is_not_verified_is_refused() {
        let refused = |method: &HomingMethod| refuse_unverified(*method).is_err();
        let methods = named_homing_methods().into_iter().filter(refused);
        let mut numbers: Vec<i8> = methods.filter_map(homing_number).collect();
        numbers.sort();
        assert_eq!(numbers, [8, 9, 12, 13, 24, 25, 28, 29]);
    }

    #[test]
    fn every_kind_of_homing_method_but_a_drives_own_is_among_the_named_ones() {
        let mut kinds = Vec::new();
        for method in named_homing_methods() {
            let kind = std::mem::discriminant(&method);
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        let a_drives_own = std::mem::discriminant(&HomingMethod::DriveSpecific(0));
        assert!(!kinds.contains(&a_drives_own));
        assert_eq!(kinds.len() + 1, HomingMethod::KINDS);
    }

    #[test]
    fn a_number_that_a_named_method_has_reads_back_as_that_method() {
        let standard = |method| homing_number(method);
        let on_a_limit_switch = HomingMethod::LimitSwitch {
            at: Side::Negative,
            at_index_pulse: true,
        };
        let number = homing_number(on_a_limit_switch).unwrap();
        assert_eq!(method_numbered(number, standard), on_a_limit_switch);
        assert_eq!(by_its_name(HomingMethod::DriveSpecific(number), standard), on_a_limit_switch);
        assert_eq!(method_numbered(-99, standard), HomingMethod::DriveSpecific(-99));
    }

    #[test]
    fn no_two_homing_methods_have_the_same_number() {
        let numbers: Vec<i8> = named_homing_methods().into_iter().filter_map(homing_number).collect();
        for (at, number) in numbers.iter().enumerate() {
            assert!(!numbers[..at].contains(number), "{number} twice");
        }
    }

    #[test]
    fn the_statuswords_read_off_the_bench_unit_decode_to_their_states() {
        // Axis 1 was in an encoder fault (E00) and axis 2 idle when scanned, 2026-11-04.
        assert_eq!(DriveState::from_statusword(0x0018), Some(DriveState::Fault));
        assert_eq!(
            DriveState::from_statusword(0x0031),
            Some(DriveState::ReadyToSwitchOn)
        );
    }

    #[test]
    fn every_cia402_state_decodes_whatever_its_undefined_bits_hold() {
        let cases = [
            (0x0000, DriveState::NotReadyToSwitchOn),
            (0x0040, DriveState::SwitchOnDisabled),
            (0x0021, DriveState::ReadyToSwitchOn),
            (0x0023, DriveState::SwitchedOn),
            (0x0027, DriveState::OperationEnabled),
            (0x0007, DriveState::QuickStopActive),
            (0x000F, DriveState::FaultReactionActive),
            (0x0008, DriveState::Fault),
        ];
        for (statusword, state) in cases {
            // Bits 7 and up (warning, remote, target reached, ...) are not state bits.
            assert_eq!(
                DriveState::from_statusword(statusword | 0xFF90),
                Some(state),
                "{statusword:#06x}"
            );
        }
        assert_eq!(DriveState::from_statusword(0x0001), None);
    }
}
