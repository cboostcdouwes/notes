//! What the CiA 402 drive profile fixes for every drive: the states a drive reports in its
//! statusword, the controlword's commands, the bits both words have in every mode, and the
//! modes of operation every drive has.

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
