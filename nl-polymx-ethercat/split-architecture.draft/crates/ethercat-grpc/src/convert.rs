//! The port's types as the interface's messages, and a command's message as a port value.
//!
//! A value of a port enum that can get new values and that this interface has no number for is
//! sent as the message's `UNSPECIFIED`, or as a value that is absent: a client then sees that
//! the server knows more than its interface says.

use crate::proto;
use ethercat_frontend::{Answer, NotGiven, block_name, explanation};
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
    let fault_code = |(code, text): &(u32, &str)| proto::FaultCode { code: *code, text: (*text).to_owned() };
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
        fault_codes: info.fault_codes.iter().map(fault_code).collect(),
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
        port::TargetKind::Digital => proto::Kind::Digital,
        port::TargetKind::Number => proto::Kind::Number,
        port::TargetKind::Axis => proto::Kind::Axis,
        port::TargetKind::SafetyBlock => proto::Kind::SafetyBlock,
        _ => proto::Kind::Unspecified,
    }
}

fn axis_feature(of: port::AxisFeature) -> proto::AxisFeature {
    match of {
        port::AxisFeature::Positioning => proto::AxisFeature::Positioning,
        port::AxisFeature::Speed => proto::AxisFeature::Speed,
        port::AxisFeature::Torque => proto::AxisFeature::Torque,
        port::AxisFeature::RelativePositioning => proto::AxisFeature::RelativePositioning,
        port::AxisFeature::Hold => proto::AxisFeature::Hold,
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
        port::Value::Axis(state) => Some(Is::Axis(axis_state(state).into())),
        port::Value::AxisCommand(command) => Some(Is::AxisCommand(axis_command(command))),
        port::Value::Number(value) => Some(Is::Number(proto::Number { value })),
        port::Value::SafetyBlock(block) => Some(Is::SafetyBlock(proto::SafetyBlock {
            state: block_state(block.state),
            diag: block.diag.into(),
        })),
        _ => None,
    };
    proto::Value { is }
}

/// A safety block's state: the interface's state of the name the port has for the number,
/// and the number itself where neither has a name for it.
fn block_state(number: u8) -> i32 {
    let named = match port::BlockState::of(number) {
        Some(port::BlockState::Undefined) => proto::BlockState::Undefined,
        Some(port::BlockState::Run) => proto::BlockState::Run,
        Some(port::BlockState::Stop) => proto::BlockState::Stop,
        Some(port::BlockState::Safe) => proto::BlockState::Safe,
        Some(port::BlockState::Error) => proto::BlockState::Error,
        Some(port::BlockState::Reset) => proto::BlockState::Reset,
        Some(port::BlockState::Start) => proto::BlockState::Start,
        _ => return number.into(),
    };
    named.into()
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
        port::AxisCommand::MoveTo { position, direction: way } => Is::MoveTo(proto::MoveTo {
            position,
            direction: way.map(|way| direction(way).into()),
        }),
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

/// What came of commands that were given. `machine` is the description of the machine the
/// answer is of.
pub(crate) fn outcome(of: Answer, machine: &port::Description) -> proto::Outcome {
    let rejection = match of.outcome {
        port::Outcome::Applied => None,
        port::Outcome::Rejected(reason) => Some(rejection(reason, of.rejected_command, machine)),
    };
    proto::Outcome { period: Some(of.period), rejection }
}

/// The outcome of commands that were not given to the machine.
pub(crate) fn not_given(rejection: proto::Rejection) -> proto::Outcome {
    proto::Outcome { period: None, rejection: Some(rejection) }
}

/// The rejection of a whole call that found no room in the command queue.
pub(crate) fn queue_full() -> proto::Rejection {
    proto::Rejection {
        why: Some(proto::rejection::Why::Reason(proto::Reason::QueueFull.into())),
        explanation: NotGiven::QueueFull.to_string(),
        command: None,
    }
}

/// `command` is the place in the call of the command the rejection is for. A refusal names its
/// function block as `machine` does: the port has the block's place among the machine's
/// function blocks, a client the name.
pub(crate) fn rejection(
    reason: port::Reason,
    command: Option<usize>,
    machine: &port::Description,
) -> proto::Rejection {
    use proto::rejection::Why;
    let plain = |reason: proto::Reason| Why::Reason(reason.into());
    let refused = |function: port::FunctionId| {
        Why::Refused(proto::Refusal {
            function_block: block_name(function, machine),
            why: reason.to_string(),
        })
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
        _ => plain(proto::Reason::Unspecified),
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
        Some(Is::Number(number)) => Ok(port::Value::Number(number.value)),
        Some(Is::AxisCommand(command)) => Ok(port::Value::AxisCommand(port_axis_command(command)?)),
        // What a target reports is never what it is told.
        Some(Is::Axis(_) | Is::SafetyBlock(_)) => {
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

    #[test]
    fn every_value_of_the_ports_lists_has_a_counterpart_of_its_own_in_the_interface() {
        for of in port::TargetKind::ALL {
            assert_ne!(kind(*of), proto::Kind::Unspecified, "{of:?}");
        }
        for of in port::AxisFeature::ALL {
            assert_ne!(axis_feature(*of), proto::AxisFeature::Unspecified, "{of:?}");
        }
        for of in port::Quantity::ALL {
            assert_ne!(quantity(*of), proto::Quantity::Unspecified, "{of:?}");
        }
        for of in port::AxisState::ALL {
            assert_ne!(axis_state(*of), proto::AxisState::Unspecified, "{of:?}");
        }
        for of in port::AxisRefusal::ALL {
            assert_ne!(axis_refusal(*of), proto::AxisRefusal::Unspecified, "{of:?}");
        }
        for of in port::BlockState::ALL {
            assert!(proto::BlockState::try_from(block_state(of.number())).is_ok(), "{of:?}");
        }
        for of in port::Value::ONE_OF_EACH {
            assert!(value(of).is.is_some(), "{of:?}");
        }
        let unspecified = proto::rejection::Why::Reason(proto::Reason::Unspecified.into());
        for of in port::Reason::ONE_OF_EACH {
            assert_ne!(rejection(of, None, &machine_with_blocks(&[])).why, Some(unspecified.clone()), "{of:?}");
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

    /// The state a client is given for a safety block that reports this number.
    fn state_told(number: u8) -> i32 {
        let block = port::Value::SafetyBlock(port::BlockStatus { state: number, diag: 0 });
        match value(block).is {
            Some(proto::value::Is::SafetyBlock(told)) => told.state,
            other => panic!("not a safety block: {other:?}"),
        }
    }

    #[test]
    fn a_safety_blocks_state_keeps_the_safety_logics_number_with_or_without_a_name() {
        for number in 0..=u8::MAX {
            assert_eq!(state_told(number), i32::from(number));
        }
    }

    #[test]
    fn a_safety_blocks_state_without_a_name_is_no_state_of_the_interfaces_list() {
        let unnamed = (0..=u8::MAX).find(|number| port::BlockState::of(*number).is_none()).unwrap();
        assert!(proto::BlockState::try_from(state_told(unnamed)).is_err());
    }

    #[test]
    fn a_number_is_told_and_taken_as_it_is_up_to_both_ends_of_32_bits() {
        let ends = [f64::from(i32::MIN), 40.5, f64::from(i32::MAX), f64::from(1_u32 << 31), f64::from(u32::MAX)];
        for number in ends {
            let of_the_port = port::Value::Number(Some(number));
            let told = value(of_the_port);
            assert_eq!(told.is, Some(proto::value::Is::Number(proto::Number { value: Some(number) })));
            assert_eq!(command_value(Some(told)), Ok(of_the_port));
        }
    }

    #[test]
    fn a_reading_given_as_a_command_is_rejected_as_the_wrong_kind_of_value() {
        let read = value(port::Value::Axis(port::AxisState::Idle));
        assert_eq!(
            command_value(Some(read)),
            Err(NotACommand::Rejected(port::Reason::WrongValueKind))
        );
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
