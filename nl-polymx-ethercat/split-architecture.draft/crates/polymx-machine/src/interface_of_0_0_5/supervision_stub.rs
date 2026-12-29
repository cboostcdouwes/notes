//! What stands in for a block that supervises clients: the outputs 0.0.5 marks `supervised`.
//! It commands nothing. A session is credited with these outputs, and with the axes, once it
//! commanded them, and a client of 0.0.5 reports the loss of what it was credited with.

/// The outputs a session is credited with. One the machine lacks is never commanded.
pub(super) const CREDITED_OUTPUTS: [&str; 12] = [
    "FlipperUp",
    "FlipperDown",
    "FlipperVacuum",
    "FlipperRelease",
    "SledVacuum",
    "SledRelease",
    "RobotVacuum",
    "RobotRelease",
    "BarcodeLaser",
    "SafetyErrorAcknowledge",
    "SafetyDumpValveTest",
    "SafetyEthercatSafe",
];
