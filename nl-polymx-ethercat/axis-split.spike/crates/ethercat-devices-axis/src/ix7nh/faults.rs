//! What the iX7NH's alarm codes mean.

/// The alarm an axis reports as its fault code, by code. The code is the AL-nn number the drive
/// displays, read as hexadecimal: 0x603F carries "the last alarm code (HEX value) that occurred
/// in the servo drive". From the iX7NH manual Ver1.7 (En, 2026-04), chapter 11.2.2 "Servo Drive
/// (Alarm and warning)", with AL-27 from the descriptions of 0x2610 and 0x280C.
///
/// Every one of them switches the servo off. All but the AL-3x alarms clear on a fault reset;
/// an AL-3x alarm clears only when power is applied again, as its text says.
pub const ALARMS: [(u32, &str); 36] = [
    (0x10, "IPM fault: overcurrent detected in hardware"),
    (0x11, "IPM overheat"),
    (0x14, "over current detected in software"),
    (0x15, "current offset abnormality"),
    (0x16, "current limit exceeded: overcurrent detected in hardware"),
    (0x17, "STO open: the safe-torque-off input is not made"),
    (0x21, "continuous overload"),
    (0x22, "drive overheat 1"),
    (0x23, "regenerative overload"),
    (0x24, "motor cable open: the motor is disconnected"),
    (0x25, "drive overheat 2"),
    (0x26, "encoder overheat"),
    (0x27, "motor overheat"),
    (0x28, "DC cooling fan abnormality"),
    (0x29, "regeneration brake abnormality"),
    (
        0x30,
        "serial encoder communication error; clears only on a power cycle, not on an alarm reset",
    ),
    (0x31, "encoder cable disconnection; clears only on a power cycle, not on an alarm reset"),
    (0x32, "encoder data error; clears only on a power cycle, not on an alarm reset"),
    (0x33, "motor ID setting error; clears only on a power cycle, not on an alarm reset"),
    (
        0x34,
        "Z phase open: the encoder index pulse is missing; clears only on a power cycle, not on an alarm reset",
    ),
    (0x35, "encoder battery voltage low; clears only on a power cycle, not on an alarm reset"),
    (
        0x36,
        "encoder sine wave amplitude error; clears only on a power cycle, not on an alarm reset",
    ),
    (
        0x37,
        "encoder sine wave frequency error; clears only on a power cycle, not on an alarm reset",
    ),
    (0x38, "encoder setting error; clears only on a power cycle, not on an alarm reset"),
    (0x3B, "encoder position loss; clears only on a power cycle, not on an alarm reset"),
    (0x40, "under voltage"),
    (0x41, "over voltage"),
    (0x42, "main power fail"),
    (0x43, "control power fail"),
    (0x50, "over speed limit"),
    (0x51, "excessive position error"),
    (0x53, "excessive speed deviation"),
    (0x56, "excessive position command"),
    (0x57, "encoder output abnormality"),
    (0x63, "parameter checksum abnormality"),
    (0x71, "factory settings abnormality"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_one_meaning_and_a_text() {
        for (at, (code, text)) in ALARMS.iter().enumerate() {
            assert!(!text.trim().is_empty(), "{code:#x}");
            assert!(ALARMS[..at].iter().all(|(other, _)| other != code), "{code:#x}");
        }
    }
}
