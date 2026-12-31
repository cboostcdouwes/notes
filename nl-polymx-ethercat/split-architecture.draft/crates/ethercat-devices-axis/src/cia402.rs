//! What the CiA 402 drive profile fixes for every drive: the states a drive reports in its
//! statusword, the controlword's commands, the bits both words have in every mode, and the
//! modes of operation every drive has, the numbers of its homing methods.

use ethercat_realtime::HomingMethod;
use ethercat_realtime::Side::{self, Negative, Positive};
use ethercat_realtime::SwitchReference::{IndexPulse, Passing};
use std::ops::RangeInclusive;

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

/// How a drive numbers its homing methods (0x6098), beside CiA 402's own [`METHODS`].
#[derive(Debug)]
pub(crate) struct HomingNumbers {
    /// The drive's number for one of CiA 402's, where it has that method.
    pub of_standard: fn(i8) -> Option<i8>,
    /// Its numbers for driving into a stop, which the standard has no method for: into the
    /// negative and the positive one with the index pulse, then without.
    pub of_stops: [i8; 4],
    /// The numbers of the methods that are the drive's own.
    pub own: RangeInclusive<i8>,
}

const STOPS: [HomingMethod; 4] = [
    HomingMethod::Stop { at: Negative, at_index_pulse: true },
    HomingMethod::Stop { at: Positive, at_index_pulse: true },
    HomingMethod::Stop { at: Negative, at_index_pulse: false },
    HomingMethod::Stop { at: Positive, at_index_pulse: false },
];

const fn limit_switch(at: Side) -> HomingMethod {
    HomingMethod::LimitSwitch { at, at_index_pulse: true }
}

const fn to_end(on_side: Side, side: Side) -> HomingMethod {
    HomingMethod::HomeSwitchToEnd { on_side, reference: IndexPulse(side) }
}

const fn in_travel(search_towards: Side, stretch_end: Side, side: Side) -> HomingMethod {
    HomingMethod::HomeSwitchInTravel { search_towards, stretch_end, reference: IndexPulse(side) }
}

/// CiA 402's homing methods at a switch with the index pulse, by their number from 1 on. The same
/// methods without the index pulse are 16 further.
const AT_A_SWITCH: [HomingMethod; 14] = [
    limit_switch(Negative),
    limit_switch(Positive),
    to_end(Positive, Negative),
    to_end(Positive, Positive),
    to_end(Negative, Positive),
    to_end(Negative, Negative),
    in_travel(Positive, Negative, Negative),
    // 8, 9, 12 and 13 are placed by the pattern of the others: see `refuse_unverified`.
    in_travel(Positive, Negative, Positive),
    in_travel(Positive, Positive, Negative),
    in_travel(Positive, Positive, Positive),
    in_travel(Negative, Positive, Positive),
    in_travel(Negative, Positive, Negative),
    in_travel(Negative, Negative, Positive),
    in_travel(Negative, Negative, Negative),
];

fn without_index_pulse(method: HomingMethod) -> HomingMethod {
    use HomingMethod::{HomeSwitchInTravel, HomeSwitchToEnd, LimitSwitch};
    let passing = |reference| match reference {
        IndexPulse(side) | Passing(side) => Passing(side),
    };
    match method {
        LimitSwitch { at, .. } => LimitSwitch { at, at_index_pulse: false },
        HomeSwitchToEnd { on_side, reference } => HomeSwitchToEnd { on_side, reference: passing(reference) },
        HomeSwitchInTravel { search_towards, stretch_end, reference } => {
            HomeSwitchInTravel { search_towards, stretch_end, reference: passing(reference) }
        }
        other => other,
    }
}

/// CiA 402's homing methods with their numbers.
fn standard_methods() -> impl Iterator<Item = (i8, HomingMethod)> {
    let at_a_switch = (1..).zip(AT_A_SWITCH);
    let without = (17..).zip(AT_A_SWITCH.map(without_index_pulse));
    let others = [
        (33, HomingMethod::IndexPulse { towards: Negative }),
        (34, HomingMethod::IndexPulse { towards: Positive }),
        (35, HomingMethod::Here),
    ];
    at_a_switch.chain(without).chain(others)
}

impl HomingNumbers {
    /// Every method the drive has that has a name, with the drive's number.
    fn named(&self) -> impl Iterator<Item = (i8, HomingMethod)> {
        let standard = standard_methods().filter_map(|(number, method)| Some(((self.of_standard)(number)?, method)));
        standard.chain(self.of_stops.into_iter().zip(STOPS))
    }

    /// The method the drive has under `number`: under its name where it has one.
    pub fn method(&self, number: i8) -> HomingMethod {
        let named = self.named().find(|(of, _)| *of == number);
        named.map_or(HomingMethod::DriveSpecific(number), |(_, method)| method)
    }

    /// The drive's number for a method, or why it takes none.
    pub fn number(&self, method: HomingMethod) -> Result<i8, String> {
        refuse_unverified(method)?;
        let number = match method {
            HomingMethod::DriveSpecific(number) => Some(number).filter(|number| self.own.contains(number)),
            method => self.named().find(|(_, named)| *named == method).map(|(number, _)| number),
        };
        number.ok_or_else(|| format!("{method:?} is no homing method the drive has"))
    }
}

/// Refuses a homing method whose number is not certain. The iX7NH's and the ECOMODUL's manuals
/// do not tell 8 from 9 nor 12 from 13, nor these without the index pulse: a wrong one leaves
/// the reference at another point. Remove a method here once a drive has shown its reference.
fn refuse_unverified(method: HomingMethod) -> Result<(), String> {
    match method {
        HomingMethod::HomeSwitchInTravel { stretch_end, reference: IndexPulse(side) | Passing(side), .. }
            if side != stretch_end =>
        {
            Err(format!("{method:?}: its number is not verified on a drive, see `refuse_unverified`"))
        }
        _ => Ok(()),
    }
}

/// The switches that are wired to an axis's inputs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Switches {
    pub positive_limit: bool,
    pub negative_limit: bool,
    /// The home switch.
    pub reference: bool,
}

impl Switches {
    /// Refuses a homing method that uses a switch that is not there. One that searches a home
    /// switch in the travel turns around at the limit switch on that side.
    pub fn check(&self, method: HomingMethod) -> Result<(), String> {
        let reference = ("reference", self.reference);
        let limit_at = |side: Side| match side {
            Negative => ("negative_limit", self.negative_limit),
            Positive => ("positive_limit", self.positive_limit),
        };
        let used = match method {
            HomingMethod::LimitSwitch { at, .. } => vec![limit_at(at)],
            HomingMethod::HomeSwitchToEnd { .. } => vec![reference],
            HomingMethod::HomeSwitchInTravel { search_towards, .. } => vec![reference, limit_at(search_towards)],
            _ => vec![],
        };
        match used.iter().find(|(_, wired)| !wired) {
            Some((switch, _)) => Err(format!(
                "{method:?} needs a {switch} input; the sides are the drive's, which a negative `device` in the scale \
                 turns around"
            )),
            None => Ok(()),
        }
    }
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

    const STANDARD: HomingNumbers = HomingNumbers { of_standard: Some, of_stops: [-1, -2, -3, -4], own: -6..=-1 };

    #[test]
    fn a_homing_method_whose_number_is_not_verified_is_refused() {
        let refused = STANDARD.named().filter(|(_, method)| STANDARD.number(*method).is_err());
        assert_eq!(refused.map(|(number, _)| number).collect::<Vec<_>>(), [8, 9, 12, 13, 24, 25, 28, 29]);
    }

    #[test]
    fn a_method_has_one_number_and_a_number_one_method() {
        let named: Vec<_> = STANDARD.named().collect();
        for (at, (number, method)) in named.iter().enumerate() {
            assert!(named[..at].iter().all(|(other, of)| other != number && of != method), "{number}");
        }
    }

    #[test]
    fn a_drives_own_method_is_one_of_its_own_numbers() {
        assert_eq!(STANDARD.method(-6), HomingMethod::DriveSpecific(-6));
        assert_eq!(STANDARD.number(HomingMethod::DriveSpecific(-6)), Ok(-6));
        for lacked in [-7, 35] {
            assert!(STANDARD.number(HomingMethod::DriveSpecific(lacked)).is_err(), "{lacked}");
        }
    }

    #[test]
    fn the_statuswords_read_off_the_bench_unit_decode_to_their_states() {
        // Axis 1 was in an encoder fault (E00) and axis 2 idle when scanned, 2026-11-04.
        assert_eq!(DriveState::from_statusword(0x0018), Some(DriveState::Fault));
        assert_eq!(DriveState::from_statusword(0x0031), Some(DriveState::ReadyToSwitchOn));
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
            assert_eq!(DriveState::from_statusword(statusword | 0xFF90), Some(state), "{statusword:#06x}");
        }
        assert_eq!(DriveState::from_statusword(0x0001), None);
    }
}
