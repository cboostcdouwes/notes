//! What the ECOMODUL's error codes mean.

/// The error an axis reports as its fault code (0x603F, 0x683F for axis 2), by code, with the
/// display codes (A00 ... E25) it stands for. Several display codes share one error code, so a
/// text names them all; 0x2600 tells them apart. From the Object Dictionary manual
/// 20080048-6.92-OBJen-019 (07/2024), §5.24.3.2. Left out: the errors of CAN and of the
/// ECOVARIO only, the gantry error (0xF002), and the internal software reset (D32), whose code
/// the manual gives only as 0x618X.
///
/// Every one of them faults the axis, which drops its power stage.
pub const ERRORS: [(u32, &str); 29] = [
    (0x5530, "flash, EEPROM or loadware error (A00-A05, A10, A11, A22, A23)"),
    (0x5520, "RAM test error (A12)"),
    (0x6310, "incorrect calibration data (A20)"),
    (0x6010, "watchdog error of the standard loadware (A21)"),
    (0x5300, "device could not be started, or runtime error (A25-A27, A30, A50-A52)"),
    (0x8120, "bus error: synchronisation lost (B00)"),
    (0x5442, "restart lock blocks switch-on (D00)"),
    (0x5441, "no external enable (D01)"),
    (0x4210, "over temperature: heat sink above 85 °C (D02) or device above 60 °C (D03)"),
    (0x4310, "motor temperature error at encoder input A (D04) or B (D05)"),
    (0x8612, "negative limit position reached (D06)"),
    (0x8613, "positive limit position reached (D07)"),
    (
        0x2320,
        "short circuit or ground fault of the motor phases (D10), or overcurrent in them (D11)",
    ),
    (0x2310, "i²t limit exceeded, of the device (D12) or of the motor (D13)"),
    (0x5210, "ADC reference measurement failed (D14)"),
    (
        0x3220,
        "undervoltage for safe stop (D15), DC link voltage too low (D22), DC link charging time exceeded (D24), or digital outputs or brake shorted or overloaded (D25)",
    ),
    (0x5112, "24 V supply below 17 V (D20)"),
    (0x3210, "DC link voltage too high, or ballast circuit shorted (D21)"),
    (0x3230, "ballast circuit overloaded (D23)"),
    (0x5111, "internal +15 V supply missing (D27)"),
    (
        0x8611,
        "following error too high (D30), or external position measuring supervision error (D34)",
    ),
    (0x8312, "commutation not found (D31)"),
    (0x6011, "controller watchdog error (D33)"),
    (0x7305, "encoder A error, or no encoder selected (E00-E02, E05, E23)"),
    (0x7306, "encoder B or absolute position error (E06, E10-E12, E20-E22, E24, E25)"),
    (0x7310, "encoder speed too high, or encoder cannot be read (E03, E13)"),
    (0x7602, "wrong or unsupported encoder type, or invalid motor encoder (E14, E15)"),
    (0x7600, "error reading user data from the encoder (E16)"),
    (0x7601, "invalid user data, or motor and amplifier do not fit (E17)"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_one_meaning_and_a_text() {
        for (at, (code, text)) in ERRORS.iter().enumerate() {
            assert!(!text.trim().is_empty(), "{code:#x}");
            assert!(ERRORS[..at].iter().all(|(other, _)| other != code), "{code:#x}");
        }
    }
}
