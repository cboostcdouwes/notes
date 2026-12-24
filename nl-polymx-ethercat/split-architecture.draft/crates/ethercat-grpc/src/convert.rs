//! The port's types as the interface's messages, and a command's message as a port value.
//!
//! A value of a port enum that can get new values and that this interface has no number for is
//! sent as the message's `UNSPECIFIED`, or as a value that is absent: a client then sees that
//! the server knows more than its interface says.

use crate::proto;
use ethercat_port as port;

pub(crate) fn description(of: &port::Description, version: &str, object_access: bool) -> proto::Description {
    proto::Description {
        machine: of.machine.clone(),
        boot_id: of.boot_id,
        fingerprint: of.fingerprint,
        period_us: of.period.as_micros() as u64,
        interface_version: version.to_owned(),
        targets: of.targets.iter().map(|info| target(info, of)).collect(),
        devices: of.devices.iter().map(device).collect(),
        function_blocks: of.functions.iter().map(|function| function.name.clone()).collect(),
        ring_mismatches: of.ring_mismatches.clone(),
        object_access,
    }
}

fn target(info: &port::TargetInfo, of: &port::Description) -> proto::Target {
    let limit = |(quantity, limits): &(port::Quantity, port::Limits)| proto::Limit {
        quantity: self::quantity(*quantity).into(),
        min: limits.min,
        max: limits.max,
    };
    let fault_code = |(code, text): &(u32, &str)| proto::FaultCode { code: *code, text: (*text).to_owned() };
    proto::Target {
        name: info.name.clone(),
        kind: kind(info.kind).into(),
        r#virtual: match info.origin {
            port::Origin::Wired => false,
            port::Origin::Virtual => true,
        },
        device: info.device.map(u32::from),
        features: info.features.iter().map(|feature| axis_feature(*feature).into()).collect(),
        limits: info.limits.iter().map(limit).collect(),
        unit: info.unit.map(str::to_owned),
        fault_codes: info.fault_codes.iter().map(fault_code).collect(),
        part_of: info.part_of.map(|whole| of.targets[usize::from(whole)].name.clone()),
    }
}

fn device(identity: &port::Identity) -> proto::Device {
    proto::Device {
        name: identity.name.clone(),
        vendor: identity.vendor,
        product: identity.product,
        revision: identity.revision,
    }
}

fn kind(of: port::TargetKind) -> proto::Kind {
    match of {
        port::TargetKind::DigitalIn => proto::Kind::DigitalIn,
        port::TargetKind::DigitalOut => proto::Kind::DigitalOut,
        port::TargetKind::Axis => proto::Kind::Axis,
        port::TargetKind::Measurement => proto::Kind::Measurement,
        port::TargetKind::SafetyBlock => proto::Kind::SafetyBlock,
        port::TargetKind::NumberIn => proto::Kind::NumberIn,
        port::TargetKind::NumberOut => proto::Kind::NumberOut,
        _ => proto::Kind::Unspecified,
    }
}

fn axis_feature(of: port::AxisFeature) -> proto::AxisFeature {
    match of {
        port::AxisFeature::Positioning => proto::AxisFeature::Positioning,
        port::AxisFeature::MoveProfile => proto::AxisFeature::MoveProfile,
        port::AxisFeature::Speed => proto::AxisFeature::Speed,
        port::AxisFeature::Torque => proto::AxisFeature::Torque,
        _ => proto::AxisFeature::Unspecified,
    }
}

fn quantity(of: port::Quantity) -> proto::Quantity {
    match of {
        port::Quantity::Value => proto::Quantity::Value,
        port::Quantity::Position => proto::Quantity::Position,
        port::Quantity::Speed => proto::Quantity::Speed,
        port::Quantity::Acceleration => proto::Quantity::Acceleration,
        port::Quantity::Torque => proto::Quantity::Torque,
        _ => proto::Quantity::Unspecified,
    }
}

pub(crate) fn reading(of: port::Reading) -> proto::Reading {
    proto::Reading {
        value: Some(value(of.value)),
        fresh_at: of.fresh_at,
    }
}

fn value(of: port::Value) -> proto::Value {
    use proto::value::Is;
    let is = match of {
        port::Value::Digital(level) => Some(Is::Digital(level)),
        port::Value::Axis(reading) => Some(Is::Axis(axis_reading(reading))),
        port::Value::AxisCommand(command) => Some(Is::AxisCommand(axis_command(command))),
        port::Value::Measurement(value) => Some(Is::Measurement(proto::Measurement { value })),
        port::Value::SafetyBlock(block) => Some(Is::SafetyBlock(proto::SafetyBlock {
            state: block.state.into(),
            diag: block.diag.into(),
        })),
        port::Value::Number(number) => Some(Is::Number(number)),
        _ => None,
    };
    proto::Value { is }
}

fn axis_reading(of: port::AxisReading) -> proto::AxisReading {
    proto::AxisReading {
        state: axis_state(of.state).into(),
        position: of.position,
        speed: of.speed,
        target: of.target,
        torque: of.torque,
        held: of.held,
        fault_code: of.fault_code,
        safe_torque_off: of.safe_torque_off,
    }
}

fn axis_state(of: port::AxisState) -> proto::AxisState {
    match of {
        port::AxisState::Disabled => proto::AxisState::Disabled,
        port::AxisState::NotHomed => proto::AxisState::NotHomed,
        port::AxisState::Idle => proto::AxisState::Idle,
        port::AxisState::Homing => proto::AxisState::Homing,
        port::AxisState::Moving => proto::AxisState::Moving,
        port::AxisState::Error => proto::AxisState::Error,
        _ => proto::AxisState::Unspecified,
    }
}

fn axis_command(of: port::AxisCommand) -> proto::AxisCommand {
    use proto::axis_command::Is;
    let direction = |direction: port::Direction| match direction {
        port::Direction::Shortest => proto::Direction::Shortest,
        port::Direction::Positive => proto::Direction::Positive,
        port::Direction::Negative => proto::Direction::Negative,
    };
    let is = match of {
        port::AxisCommand::Enable => Is::Enable(proto::Nothing {}),
        port::AxisCommand::Disable => Is::Disable(proto::Nothing {}),
        port::AxisCommand::Home => Is::Home(proto::Nothing {}),
        port::AxisCommand::MoveTo { position, speed, acceleration, direction: way } => Is::MoveTo(proto::MoveTo {
            position,
            speed,
            acceleration,
            direction: way.map(|way| direction(way).into()),
        }),
        port::AxisCommand::MoveBy { distance, speed, acceleration } => {
            Is::MoveBy(proto::MoveBy { distance, speed, acceleration })
        }
        port::AxisCommand::Speed { speed } => Is::Speed(speed),
        port::AxisCommand::Torque { torque } => Is::Torque(torque),
        port::AxisCommand::MoveProfile { position, speed, acceleration, changes, changes_len } => {
            let counted = changes.iter().take(changes_len.into());
            let change = |change: &port::SpeedChange| proto::SpeedChange {
                position: change.position,
                speed: change.speed,
            };
            Is::MoveProfile(proto::MoveProfile {
                position,
                speed,
                acceleration,
                changes: counted.map(change).collect(),
            })
        }
        port::AxisCommand::Stop => Is::Stop(proto::Nothing {}),
        port::AxisCommand::Hold => Is::Hold(proto::Nothing {}),
        port::AxisCommand::Resume => Is::Resume(proto::Nothing {}),
        port::AxisCommand::ResetFault => Is::ResetFault(proto::Nothing {}),
    };
    proto::AxisCommand { is: Some(is) }
}

pub(crate) fn outcome(of: port::Outcome) -> proto::Outcome {
    use proto::outcome::Is;
    let is = match of {
        port::Outcome::Applied => Is::Applied(proto::Nothing {}),
        port::Outcome::Rejected(reason) => Is::Rejected(rejection(reason)),
    };
    proto::Outcome { is: Some(is) }
}

pub(crate) fn rejection(reason: port::Reason) -> proto::Rejection {
    use proto::rejection::Why;
    let plain = |reason: proto::Reason| Why::Reason(reason.into());
    let why = match reason {
        port::Reason::Refused { function, why } => Why::Refused(proto::Refusal {
            function_block: function.into(),
            why: why.to_owned(),
        }),
        port::Reason::RingMismatch => plain(proto::Reason::RingMismatch),
        port::Reason::NotExchanging => plain(proto::Reason::NotExchanging),
        port::Reason::UnknownTarget => plain(proto::Reason::UnknownTarget),
        port::Reason::ReadOnly => plain(proto::Reason::ReadOnly),
        port::Reason::WrongValueKind => plain(proto::Reason::WrongValueKind),
        port::Reason::OutOfRange => plain(proto::Reason::OutOfRange),
        port::Reason::NoSuchCommand => plain(proto::Reason::NoSuchCommand),
        port::Reason::Axis(refusal) => Why::Axis(axis_refusal(refusal).into()),
        port::Reason::Device(why) => Why::Device(why.to_owned()),
        _ => plain(proto::Reason::Unspecified),
    };
    proto::Rejection { why: Some(why) }
}

fn axis_refusal(of: port::AxisRefusal) -> proto::AxisRefusal {
    match of {
        port::AxisRefusal::NotEnabled => proto::AxisRefusal::NotEnabled,
        port::AxisRefusal::NotHomed => proto::AxisRefusal::NotHomed,
        port::AxisRefusal::Faulted => proto::AxisRefusal::Faulted,
        port::AxisRefusal::NotFaulted => proto::AxisRefusal::NotFaulted,
        port::AxisRefusal::Busy => proto::AxisRefusal::Busy,
        port::AxisRefusal::NoMove => proto::AxisRefusal::NoMove,
        port::AxisRefusal::NotHeld => proto::AxisRefusal::NotHeld,
        port::AxisRefusal::SafeTorqueOff => proto::AxisRefusal::SafeTorqueOff,
        port::AxisRefusal::SpeedNotStated => proto::AxisRefusal::SpeedNotStated,
        port::AxisRefusal::InvalidProfile => proto::AxisRefusal::InvalidProfile,
        port::AxisRefusal::NotRotary => proto::AxisRefusal::NotRotary,
        port::AxisRefusal::SetupUnverified => proto::AxisRefusal::SetupUnverified,
        _ => proto::AxisRefusal::Unspecified,
    }
}

/// Why a message is not a command's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotACommand {
    /// The message says no value, or one this interface does not have: the name of the field
    /// that is missing or wrong.
    Malformed(&'static str),
    /// A value no target takes as a command.
    Rejected(port::Reason),
}

/// The value a command carries, as the port takes it.
pub(crate) fn command_value(of: Option<proto::Value>) -> Result<port::Value, NotACommand> {
    use proto::value::Is;
    match of.and_then(|value| value.is) {
        None => Err(NotACommand::Malformed("value")),
        Some(Is::Digital(level)) => Ok(port::Value::Digital(level)),
        Some(Is::Number(number)) => Ok(port::Value::Number(number)),
        Some(Is::AxisCommand(command)) => Ok(port::Value::AxisCommand(port_axis_command(command)?)),
        // What a target reports is never what it is told.
        Some(Is::Axis(_) | Is::Measurement(_) | Is::SafetyBlock(_)) => {
            Err(NotACommand::Rejected(port::Reason::WrongValueKind))
        }
    }
}

fn port_axis_command(of: proto::AxisCommand) -> Result<port::AxisCommand, NotACommand> {
    use proto::axis_command::Is;
    Ok(match of.is.ok_or(NotACommand::Malformed("axis_command"))? {
        Is::Enable(_) => port::AxisCommand::Enable,
        Is::Disable(_) => port::AxisCommand::Disable,
        Is::Home(_) => port::AxisCommand::Home,
        Is::MoveTo(to) => port::AxisCommand::MoveTo {
            position: to.position,
            speed: to.speed,
            acceleration: to.acceleration,
            direction: to.direction.map(port_direction).transpose()?,
        },
        Is::MoveBy(by) => port::AxisCommand::MoveBy {
            distance: by.distance,
            speed: by.speed,
            acceleration: by.acceleration,
        },
        Is::MoveProfile(profile) => {
            let mut changes = [port::SpeedChange::default(); port::MAX_SPEED_CHANGES];
            if profile.changes.len() > changes.len() {
                return Err(NotACommand::Rejected(port::Reason::Axis(port::AxisRefusal::InvalidProfile)));
            }
            for (kept, change) in changes.iter_mut().zip(&profile.changes) {
                *kept = port::SpeedChange { position: change.position, speed: change.speed };
            }
            port::AxisCommand::MoveProfile {
                position: profile.position,
                speed: profile.speed,
                acceleration: profile.acceleration,
                changes,
                changes_len: profile.changes.len() as u8,
            }
        }
        Is::Speed(speed) => port::AxisCommand::Speed { speed },
        Is::Torque(torque) => port::AxisCommand::Torque { torque },
        Is::Stop(_) => port::AxisCommand::Stop,
        Is::Hold(_) => port::AxisCommand::Hold,
        Is::Resume(_) => port::AxisCommand::Resume,
        Is::ResetFault(_) => port::AxisCommand::ResetFault,
    })
}

fn port_direction(of: i32) -> Result<port::Direction, NotACommand> {
    match proto::Direction::try_from(of) {
        Ok(proto::Direction::Shortest) => Ok(port::Direction::Shortest),
        Ok(proto::Direction::Positive) => Ok(port::Direction::Positive),
        Ok(proto::Direction::Negative) => Ok(port::Direction::Negative),
        Ok(proto::Direction::Unspecified) | Err(_) => Err(NotACommand::Malformed("direction")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn through_the_interface(command: port::AxisCommand) -> Result<port::Value, NotACommand> {
        command_value(Some(value(port::Value::AxisCommand(command))))
    }

    #[test]
    fn every_axis_command_comes_back_from_its_message_as_it_was() {
        let change = port::SpeedChange { position: 40, speed: 7 };
        let commands = [
            port::AxisCommand::Enable,
            port::AxisCommand::Disable,
            port::AxisCommand::Home,
            port::AxisCommand::MoveTo {
                position: -5,
                speed: Some(3),
                acceleration: None,
                direction: Some(port::Direction::Negative),
            },
            port::AxisCommand::MoveBy { distance: 9, speed: None, acceleration: Some(2) },
            port::AxisCommand::Speed { speed: -8 },
            port::AxisCommand::Torque { torque: 120 },
            port::AxisCommand::MoveProfile {
                position: 100,
                speed: 10,
                acceleration: 20,
                changes: [change, port::SpeedChange::default()],
                changes_len: 1,
            },
            port::AxisCommand::Stop,
            port::AxisCommand::Hold,
            port::AxisCommand::Resume,
            port::AxisCommand::ResetFault,
        ];
        for command in commands {
            assert_eq!(through_the_interface(command), Ok(port::Value::AxisCommand(command)));
        }
    }

    #[test]
    fn a_reading_given_as_a_command_is_rejected_as_the_wrong_kind_of_value() {
        let measured = value(port::Value::Measurement(Some(1.5)));
        assert_eq!(
            command_value(Some(measured)),
            Err(NotACommand::Rejected(port::Reason::WrongValueKind))
        );
    }

    #[test]
    fn a_move_with_more_speed_changes_than_the_port_carries_is_rejected_as_an_invalid_profile() {
        let change = proto::SpeedChange { position: 1, speed: 1 };
        let profile = proto::MoveProfile {
            position: 10,
            speed: 1,
            acceleration: 1,
            changes: vec![change; port::MAX_SPEED_CHANGES + 1],
        };
        let command = proto::AxisCommand { is: Some(proto::axis_command::Is::MoveProfile(profile)) };
        let value = proto::Value { is: Some(proto::value::Is::AxisCommand(command)) };
        assert_eq!(
            command_value(Some(value)),
            Err(NotACommand::Rejected(port::Reason::Axis(port::AxisRefusal::InvalidProfile)))
        );
    }

    #[test]
    fn a_command_without_a_value_or_with_a_direction_the_interface_lacks_is_malformed() {
        assert!(matches!(command_value(None), Err(NotACommand::Malformed(_))));
        let to = proto::MoveTo { position: 0, speed: None, acceleration: None, direction: Some(99) };
        let command = proto::AxisCommand { is: Some(proto::axis_command::Is::MoveTo(to)) };
        let value = proto::Value { is: Some(proto::value::Is::AxisCommand(command)) };
        assert!(matches!(command_value(Some(value)), Err(NotACommand::Malformed(_))));
    }
}
