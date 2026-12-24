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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_homing_method_whose_number_is_not_verified_is_refused() {
        let refused = |method: &HomingMethod| refuse_unverified(*method).is_err();
        let methods = named_homing_methods().into_iter().filter(refused);
        let mut numbers: Vec<i8> = methods.filter_map(homing_number).collect();
        numbers.sort();
        assert_eq!(numbers, [8, 9, 12, 13, 24, 25, 28, 29]);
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
