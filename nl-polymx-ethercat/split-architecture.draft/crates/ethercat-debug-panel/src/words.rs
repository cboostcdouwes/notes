//! What came of a call, in words a person at the machine can act on.

use ethercat_grpc::proto::{AxisRefusal, NotReached, Reason};
use tonic::Code;

pub fn reason(reason: Reason) -> &'static str {
    match reason {
        Reason::Unspecified => "rejected for a reason this panel does not know",
        Reason::UnknownTarget => "the machine has no such target",
        Reason::ReadOnly => "the target is read-only",
        Reason::WrongValueKind => "the target does not take this kind of value",
        Reason::OutOfRange => "outside the target's limits",
        Reason::NoSuchCommand => "the axis does not have this command",
        Reason::EarlierOfGroupRejected => "an earlier command of the same group was rejected",
    }
}

pub fn not_reached(cause: NotReached) -> &'static str {
    match cause {
        NotReached::Unspecified => "no command reaches the devices, for a cause this panel does not know",
        NotReached::RingMismatch => "the ring does not match the machine's configuration",
        NotReached::NoExchangeYet => "the server has not reached every device since it started",
        NotReached::NoFrame => "the ring does not answer",
        NotReached::DevicesMissing => "a device on the ring does not take part",
        NotReached::ServerLate => "the server was held up: give the command again",
        NotReached::ServerEnds => "the server is ending",
    }
}

pub fn axis_refusal(refusal: AxisRefusal) -> &'static str {
    match refusal {
        AxisRefusal::Unspecified => "the axis refused it for a reason this panel does not know",
        AxisRefusal::NotEnabled => "the power stage is off: enable the axis first",
        AxisRefusal::NotHomed => "the axis has no reference: home it first",
        AxisRefusal::Faulted => "the axis is in a fault, or gave up a command",
        AxisRefusal::NotFaulted => "the drive reports no fault to reset",
        AxisRefusal::Busy => "the axis is busy",
        AxisRefusal::NoMove => "no move is under way to hold",
        AxisRefusal::NotHeld => "no move is held",
        AxisRefusal::SafeTorqueOff => "the safety circuit keeps the torque off",
        AxisRefusal::SpeedNotStated => "the axis has no speed for its moves: write its move speed",
        AxisRefusal::AccelerationNotStated => {
            "the axis has no acceleration for its moves: write its move acceleration"
        }
        AxisRefusal::NotRotary => "a direction is only for a rotary axis",
        AxisRefusal::SetupUnverified => "the driver could not verify the drive's setup at the start",
    }
}

/// A call the server did not carry out as asked, or that never reached it.
pub fn failed_call(code: Code, message: &str, panel_version: &str) -> String {
    match code {
        Code::Unavailable | Code::DeadlineExceeded => "the machine's server does not answer".to_owned(),
        Code::FailedPrecondition => format!(
            "this panel speaks version {panel_version} of the interface, which may not command this server"
        ),
        Code::PermissionDenied => "the server was not started for debugging".to_owned(),
        _ => message.to_owned(),
    }
}
