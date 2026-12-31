//! The port's types as the interface's messages, and a command's message as a port value.

use crate::proto;
use ethercat_frontend::{Answer, NotQueued, block_name, explanation};
use ethercat_port as port;

/// `display_group` gives the group a target is shown in, by its place in the description.
pub(crate) fn description(
    of: &port::Description,
    version: &str,
    object_access: bool,
    display_group: impl Fn(port::TargetId) -> Option<String>,
) -> proto::Description {
    let targets = of.targets.iter().enumerate().map(|(place, info)| proto::Target {
        display_group: display_group(place as port::TargetId),
        ..target(info, of)
    });
    proto::Description {
        machine: of.machine.clone(),
        boot_id: of.boot_id,
        fingerprint: of.fingerprint,
        period_us: of.period.as_micros() as u64,
        interface_version: version.to_owned(),
        targets: targets.collect(),
        devices: of.devices.iter().map(device).collect(),
        function_blocks: of.functions.iter().map(|function| function.name.clone()).collect(),
        ring_mismatches: of.ring_mismatches.clone(),
        object_access,
        simulated: of.simulated,
    }
}

fn target(info: &port::TargetInfo, of: &port::Description) -> proto::Target {
    let limit = |(quantity, limits): &(port::Quantity, port::Limits)| proto::Limit {
        quantity: self::quantity(*quantity).into(),
        min: limits.min,
        max: limits.max,
    };
    let code = |(code, text): &(u32, String)| proto::Code { code: *code, text: text.clone() };
    proto::Target {
        name: info.name.clone(),
        kind: kind(info.kind).into(),
        writable: info.writable,
        r#virtual: match info.origin {
            port::Origin::Wired => false,
            port::Origin::Virtual => true,
        },
        device: info.device.map(u32::from),
        features: info.features.iter().map(|feature| axis_feature(*feature).into()).collect(),
        limits: info.limits.iter().map(limit).collect(),
        unit: info.unit.clone(),
        codes: info.codes.iter().map(code).collect(),
        part_of: info.part_of.map(|whole| of.targets[usize::from(whole)].name.clone()),
        display_group: None,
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
        port::TargetKind::Boolean => proto::Kind::Boolean,
        port::TargetKind::Integer => proto::Kind::Integer,
        port::TargetKind::Float => proto::Kind::Float,
        port::TargetKind::Axis => proto::Kind::Axis,
    }
}

fn axis_feature(of: port::AxisFeature) -> proto::AxisFeature {
    match of {
        port::AxisFeature::Positioning => proto::AxisFeature::Positioning,
        port::AxisFeature::Speed => proto::AxisFeature::Speed,
        port::AxisFeature::Torque => proto::AxisFeature::Torque,
        port::AxisFeature::RelativePositioning => proto::AxisFeature::RelativePositioning,
        port::AxisFeature::Hold => proto::AxisFeature::Hold,
    }
}

fn quantity(of: port::Quantity) -> proto::Quantity {
    match of {
        port::Quantity::Value => proto::Quantity::Value,
        port::Quantity::Position => proto::Quantity::Position,
        port::Quantity::Speed => proto::Quantity::Speed,
        port::Quantity::Acceleration => proto::Quantity::Acceleration,
        port::Quantity::Torque => proto::Quantity::Torque,
    }
}

pub(crate) fn reading(of: port::Reading) -> proto::Reading {
    proto::Reading { value: Some(value(of.value)), fresh_at: of.fresh_at }
}

fn value(of: port::Value) -> proto::Value {
    use proto::value::Is;
    let is = match of {
        port::Value::Boolean(level) => Is::Boolean(level),
        port::Value::Integer(number) => Is::Integer(number),
        port::Value::Float(value) => Is::Float(proto::Float { value }),
        port::Value::Axis(state) => Is::Axis(axis_state(state).into()),
        port::Value::AxisCommand(command) => Is::AxisCommand(axis_command(command)),
    };
    proto::Value { is: Some(is) }
}

fn axis_state(of: port::AxisState) -> proto::AxisState {
    match of {
        port::AxisState::Disabled => proto::AxisState::Disabled,
        port::AxisState::NotHomed => proto::AxisState::NotHomed,
        port::AxisState::Idle => proto::AxisState::Idle,
        port::AxisState::Homing => proto::AxisState::Homing,
        port::AxisState::Moving => proto::AxisState::Moving,
        port::AxisState::Error => proto::AxisState::Error,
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
        port::AxisCommand::MoveTo { position, direction: way } => {
            Is::MoveTo(proto::MoveTo { position, direction: way.map(|way| direction(way).into()) })
        }
        port::AxisCommand::MoveBy { distance } => Is::MoveBy(proto::MoveBy { distance }),
        port::AxisCommand::Speed { speed } => Is::Speed(speed),
        port::AxisCommand::Torque { torque } => Is::Torque(torque),
        port::AxisCommand::Stop => Is::Stop(proto::Nothing {}),
        port::AxisCommand::Hold => Is::Hold(proto::Nothing {}),
        port::AxisCommand::Resume => Is::Resume(proto::Nothing {}),
        port::AxisCommand::ResetFault => Is::ResetFault(proto::Nothing {}),
    };
    proto::AxisCommand { is: Some(is) }
}

/// What came of commands that were queued. `machine` is the description of the machine the
/// answer is of.
pub(crate) fn outcome(of: Answer, machine: &port::Description) -> proto::Outcome {
    let rejection = match of.outcome {
        port::Outcome::Applied => None,
        port::Outcome::Rejected(reason) => Some(rejection(reason, of.rejected_command, machine)),
    };
    proto::Outcome { period: Some(of.period), rejection }
}

/// The outcome of commands that were not queued.
pub(crate) fn not_queued(rejection: proto::Rejection) -> proto::Outcome {
    proto::Outcome { period: None, rejection: Some(rejection) }
}

/// The rejection of a whole call that found no room in the command queue.
pub(crate) fn queue_full() -> proto::Rejection {
    proto::Rejection {
        why: Some(proto::rejection::Why::Reason(proto::Reason::QueueFull.into())),
        explanation: NotQueued::QueueFull.to_string(),
        command: None,
    }
}

/// `command` is the place in the call of the command the rejection is for. A refusal names its
/// function block as `machine` does: the port has the block's place among the machine's
/// function blocks, a client the name.
pub(crate) fn rejection(reason: port::Reason, command: Option<usize>, machine: &port::Description) -> proto::Rejection {
    use proto::rejection::Why;
    let plain = |reason: proto::Reason| Why::Reason(reason.into());
    let refused = |function: port::FunctionId| {
        Why::Refused(proto::Refusal { function_block: block_name(function, machine), why: reason.to_string() })
    };
    let not_reached = |cause: proto::NotReached| Why::NotReached(cause.into());
    let why = match reason {
        port::Reason::Refused { function, .. } => refused(function),
        port::Reason::DevicesNotReached(cause) => match cause {
            port::NotReached::RingMismatch => not_reached(proto::NotReached::RingMismatch),
            port::NotReached::NoExchangeYet => not_reached(proto::NotReached::NoExchangeYet),
            port::NotReached::NoFrame => not_reached(proto::NotReached::NoFrame),
            port::NotReached::DevicesMissing => not_reached(proto::NotReached::DevicesMissing),
            port::NotReached::ServerLate => not_reached(proto::NotReached::ServerLate),
            port::NotReached::ServerEnds => not_reached(proto::NotReached::ServerEnds),
            port::NotReached::AskedFor(function) => refused(function),
        },
        port::Reason::EarlierOfGroupRejected => plain(proto::Reason::EarlierOfGroupRejected),
        port::Reason::UnknownTarget => plain(proto::Reason::UnknownTarget),
        port::Reason::ReadOnly => plain(proto::Reason::ReadOnly),
        port::Reason::WrongValueKind => plain(proto::Reason::WrongValueKind),
        port::Reason::OutOfRange => plain(proto::Reason::OutOfRange),
        port::Reason::NoSuchCommand => plain(proto::Reason::NoSuchCommand),
        port::Reason::Axis(refusal) => Why::Axis(axis_refusal(refusal).into()),
        port::Reason::Device(why) => Why::Device(why.to_owned()),
    };
    proto::Rejection {
        why: Some(why),
        explanation: explanation(reason, machine),
        // No call holds more commands than the number has room for.
        command: command.map(|place| u32::try_from(place).unwrap_or(u32::MAX)),
    }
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
        port::AxisRefusal::AccelerationNotStated => proto::AxisRefusal::AccelerationNotStated,
        port::AxisRefusal::NotRotary => proto::AxisRefusal::NotRotary,
        port::AxisRefusal::SetupUnverified => proto::AxisRefusal::SetupUnverified,
    }
}

/// Why a message is not a command's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotACommand {
    /// The message says no value, or one this interface does not have: the name of the field
    /// that is missing or wrong.
    Malformed(&'static str),
    /// A value no target accepts as a command.
    Rejected(port::Reason),
}

/// The value a command carries, as the port takes it.
pub(crate) fn command_value(of: Option<proto::Value>) -> Result<port::Value, NotACommand> {
    use proto::value::Is;
    match of.and_then(|value| value.is) {
        None => Err(NotACommand::Malformed("value")),
        Some(Is::Boolean(level)) => Ok(port::Value::Boolean(level)),
        Some(Is::Integer(number)) => Ok(port::Value::Integer(number)),
        Some(Is::Float(number)) => Ok(port::Value::Float(number.value)),
        Some(Is::AxisCommand(command)) => Ok(port::Value::AxisCommand(port_axis_command(command)?)),
        // What a target reports is never what it is told.
        Some(Is::Axis(_)) => Err(NotACommand::Rejected(port::Reason::WrongValueKind)),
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
            direction: to.direction.map(port_direction).transpose()?,
        },
        Is::MoveBy(by) => port::AxisCommand::MoveBy { distance: by.distance },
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
        for command in port::AxisCommand::ONE_OF_EACH {
            assert_eq!(through_the_interface(command), Ok(port::Value::AxisCommand(command)));
        }
    }

    /// The name of a value without what it carries, as the interface spells it: `NotHomed` is
    /// `NOT_HOMED`.
    fn spelled(of: &impl std::fmt::Debug) -> String {
        let mut spelled = String::new();
        for letter in format!("{of:?}").chars().take_while(|letter| letter.is_alphanumeric()) {
            if letter.is_uppercase() && !spelled.is_empty() {
                spelled.push('_');
            }
            spelled.extend(letter.to_uppercase());
        }
        spelled
    }

    #[test]
    fn every_value_of_the_port_goes_by_its_own_name_in_the_interface() {
        for of in port::TargetKind::ALL {
            assert_eq!(kind(*of).as_str_name(), format!("KIND_{}", spelled(of)));
        }
        for of in port::AxisFeature::ALL {
            assert_eq!(axis_feature(*of).as_str_name(), format!("AXIS_FEATURE_{}", spelled(of)));
        }
        for of in port::Quantity::ALL {
            assert_eq!(quantity(*of).as_str_name(), format!("QUANTITY_{}", spelled(of)));
        }
        for of in port::AxisState::ALL {
            assert_eq!(axis_state(*of).as_str_name(), format!("AXIS_STATE_{}", spelled(of)));
        }
        for of in port::Value::ONE_OF_EACH {
            assert_eq!(spelled(&value(of).is.expect("a value")), spelled(&of));
        }
        for of in port::AxisCommand::ONE_OF_EACH {
            assert_eq!(spelled(&axis_command(of).is.expect("a command")), spelled(&of));
        }
        for of in [port::Direction::Shortest, port::Direction::Positive, port::Direction::Negative] {
            let to = port::AxisCommand::MoveTo { position: 0.0, direction: Some(of) };
            let Some(proto::axis_command::Is::MoveTo(sent)) = axis_command(to).is else { panic!("another command") };
            assert_eq!(sent.direction().as_str_name(), format!("DIRECTION_{}", spelled(&of)));
            assert_eq!(through_the_interface(to), Ok(port::Value::AxisCommand(to)));
        }
        let axis = port::AxisRefusal::ALL.iter().map(|refusal| port::Reason::Axis(*refusal));
        let not_reached = port::NotReached::ONE_OF_EACH.into_iter().map(port::Reason::DevicesNotReached);
        for reason in port::Reason::ONE_OF_EACH.into_iter().chain(axis).chain(not_reached) {
            use proto::rejection::Why;
            let sent = match rejection(reason, None, &machine_with_blocks(&[])).why.expect("a reason") {
                Why::Reason(sent) => proto::Reason::try_from(sent).unwrap().as_str_name(),
                Why::Axis(sent) => proto::AxisRefusal::try_from(sent).unwrap().as_str_name(),
                Why::NotReached(sent) => proto::NotReached::try_from(sent).unwrap().as_str_name(),
                // Sent with the block's or the device's own words, not by a name.
                Why::Refused(_) | Why::Device(_) => continue,
            };
            let named = match reason {
                port::Reason::Axis(refusal) => format!("AXIS_REFUSAL_{}", spelled(&refusal)),
                port::Reason::DevicesNotReached(cause) => format!("NOT_REACHED_{}", spelled(&cause)),
                other => format!("REASON_{}", spelled(&other)),
            };
            assert_eq!(sent, named);
        }
    }

    /// A machine that runs function blocks of these names, in this order, and has nothing else.
    fn machine_with_blocks(blocks: &[&str]) -> port::Description {
        port::Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: std::time::Duration::from_millis(1),
            targets: Vec::new(),
            devices: Vec::new(),
            functions: blocks.iter().map(|block| port::FunctionInfo { name: (*block).to_owned() }).collect(),
            ring_mismatches: Vec::new(),
        }
    }

    /// The function block a client is told rejected a command, for this reason.
    fn block_told(reason: port::Reason, machine: &port::Description) -> String {
        match rejection(reason, None, machine).why {
            Some(proto::rejection::Why::Refused(refusal)) => refusal.function_block,
            other => panic!("not a refusal: {other:?}"),
        }
    }

    fn refused_by(place: port::FunctionId) -> port::Reason {
        port::Reason::Refused { function: place, why: "not now" }
    }

    #[test]
    fn a_refusal_names_its_function_block_by_the_name_the_machine_describes_it_with() {
        let blocks = ["Interlock", "Guard"];
        let machine = machine_with_blocks(&blocks);
        for (place, block) in blocks.iter().enumerate() {
            let place = place as port::FunctionId;
            assert_eq!(block_told(refused_by(place), &machine), *block);
            let held_in_the_start_state = port::NotReached::AskedFor(place);
            assert_eq!(block_told(port::Reason::DevicesNotReached(held_in_the_start_state), &machine), *block);
        }
    }

    #[test]
    fn a_rejection_is_explained_by_the_sentence_of_the_reason_it_carries() {
        let axis = port::AxisRefusal::ALL.iter().map(|refusal| port::Reason::Axis(*refusal));
        let not_reached = port::NotReached::ONE_OF_EACH.into_iter().map(port::Reason::DevicesNotReached);
        for reason in port::Reason::ONE_OF_EACH.into_iter().chain(axis).chain(not_reached) {
            let told = rejection(reason, None, &machine_with_blocks(&["Interlock", "Guard"]));
            assert!(told.explanation.ends_with(&reason.to_string()), "{reason:?}: {}", told.explanation);
        }
    }

    #[test]
    fn a_refusal_by_a_block_the_machine_does_not_describe_tells_the_blocks_place() {
        let machine = machine_with_blocks(&["Interlock"]);
        assert_eq!(block_told(refused_by(7), &machine), "7");
    }

    #[test]
    fn an_integer_and_a_float_are_told_and_accepted_as_they_are_each_as_its_own_kind() {
        use proto::value::Is;
        for number in [i64::MIN, (1 << 53) + 1, i64::MAX] {
            let told = value(port::Value::Integer(number));
            assert_eq!(told.is, Some(Is::Integer(number)));
            assert_eq!(command_value(Some(told)), Ok(port::Value::Integer(number)));
        }
        for number in [f64::MIN, 40.0, 40.5] {
            let told = value(port::Value::Float(Some(number)));
            assert_eq!(told.is, Some(Is::Float(proto::Float { value: Some(number) })));
            assert_eq!(command_value(Some(told)), Ok(port::Value::Float(Some(number))));
        }
    }

    #[test]
    fn a_reading_sent_as_a_command_is_rejected_as_the_wrong_kind_of_value() {
        let read = value(port::Value::Axis(port::AxisState::Idle));
        assert_eq!(command_value(Some(read)), Err(NotACommand::Rejected(port::Reason::WrongValueKind)));
    }

    #[test]
    fn a_command_without_a_value_or_with_a_direction_the_interface_lacks_is_malformed() {
        assert!(matches!(command_value(None), Err(NotACommand::Malformed(_))));
        let to = proto::MoveTo { position: 0.0, direction: Some(99) };
        let command = proto::AxisCommand { is: Some(proto::axis_command::Is::MoveTo(to)) };
        let value = proto::Value { is: Some(proto::value::Is::AxisCommand(command)) };
        assert!(matches!(command_value(Some(value)), Err(NotACommand::Malformed(_))));
    }
}
