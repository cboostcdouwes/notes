//! The interface's messages as the JSON the page gets, and the page's commands as messages.
//!
//! A name of the interface (a kind, a state, a quantity) reaches the page as the interface
//! spells it, in lower case and without its enum's prefix: `KIND_SAFETY_BLOCK` is `safety_block`.

use crate::machine::Machine;
use ethercat_grpc::proto::{
    self, AxisFeature, AxisRefusal, AxisState, BlockState, Description, DeviceReply, Direction, Kind, NotReached,
    Nothing, Outcome, Quantity, Reason, Target, TargetValue, Told, Welcome, axis_command, device_reply, rejection,
    value,
};
use ethercat_port::{axis_condition, axis_part, bus_target};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use tonic::{Code, Status};

/// An enum value's name as the page gets it: the interface's own, without `prefix`.
fn named(name: &str, prefix: &str) -> String {
    name.strip_prefix(prefix).unwrap_or(name).to_lowercase()
}

fn kind(number: i32) -> String {
    let kind = Kind::try_from(number).unwrap_or(Kind::Unspecified);
    named(kind.as_str_name(), "KIND_")
}

fn quantity(number: i32) -> String {
    let quantity = Quantity::try_from(number).unwrap_or(Quantity::Unspecified);
    named(quantity.as_str_name(), "QUANTITY_")
}

fn feature(number: i32) -> String {
    let feature = AxisFeature::try_from(number).unwrap_or(AxisFeature::Unspecified);
    named(feature.as_str_name(), "AXIS_FEATURE_")
}

fn axis_state(number: i32) -> String {
    let state = AxisState::try_from(number).unwrap_or(AxisState::Unspecified);
    named(state.as_str_name(), "AXIS_STATE_")
}

/// A safety block's state: its name, or its number where the interface has no name for it.
fn block_state(number: i32) -> Value {
    match BlockState::try_from(number) {
        Ok(state) => named(state.as_str_name(), "BLOCK_STATE_").into(),
        Err(_) => number.into(),
    }
}

/// The whole each target is folded under, in the targets' order: what its `part_of` names, when
/// the machine has that target and the wholes above it do not lead back to the target itself. A
/// target whose `part_of` names nothing of the machine, or that is its own whole by way of
/// others, stands by itself, so the page's folding always ends.
fn wholes(targets: &[Target]) -> Vec<Option<&str>> {
    let named: HashMap<&str, &Target> = targets.iter().map(|target| (target.name.as_str(), target)).collect();
    let whole_of = |target: &Target| target.part_of.as_deref().and_then(|name| named.get(name).copied());
    targets
        .iter()
        .map(|target| {
            let whole = whole_of(target)?;
            let mut above = whole;
            // No way up is longer than the number of targets, unless it goes round.
            for _ in 0..targets.len() {
                if above.name == target.name {
                    return None;
                }
                match whole_of(above) {
                    Some(next) => above = next,
                    None => break,
                }
            }
            Some(whole.name.as_str())
        })
        .collect()
}

/// The machine's targets as the page gets them: each with the whole it is folded under and the
/// parts folded directly under it, so a part can itself have parts.
fn targets(targets: &[Target]) -> Vec<Value> {
    let wholes = wholes(targets);
    targets
        .iter()
        .zip(&wholes)
        .map(|(one, whole)| {
            let parts: Vec<&str> = targets
                .iter()
                .zip(&wholes)
                .filter(|(_, of)| **of == Some(one.name.as_str()))
                .map(|(part, _)| part.name.as_str())
                .collect();
            target(one, *whole, &parts)
        })
        .collect()
}

fn target(target: &Target, whole: Option<&str>, parts: &[&str]) -> Value {
    let limits: Map<String, Value> = target
        .limits
        .iter()
        .map(|limit| (quantity(limit.quantity), json!({ "min": limit.min, "max": limit.max })))
        .collect();
    let codes: Vec<Value> =
        target.fault_codes.iter().map(|code| json!({ "code": code.code, "text": code.text })).collect();
    json!({
        "name": target.name,
        "kind": kind(target.kind),
        "writable": target.writable,
        "virtual": target.r#virtual,
        "device": target.device,
        "features": target.features.iter().map(|number| feature(*number)).collect::<Vec<_>>(),
        "limits": limits,
        "unit": target.unit,
        "codes": codes,
        "part_of": whole,
        "parts": parts,
        "display_group": target.display_group,
    })
}

/// What the name of every target about the ring and the cycle starts with: the part of the
/// exchange level's name up to its first dot, with the dot.
fn bus_prefix() -> &'static str {
    let name = bus_target::EXCHANGE_FAILED;
    name.find('.').map_or(name, |dot| &name[..=dot])
}

/// The names every machine's targets go by, from the crate that defines them.
fn names() -> Value {
    json!({
        "axis_part": {
            "position": axis_part::POSITION,
            "speed": axis_part::SPEED,
            "torque": axis_part::TORQUE,
            "move_end": axis_part::MOVE_END,
            "held": axis_part::HELD,
            "fault_code": axis_part::FAULT_CODE,
            "safe_torque_off": axis_part::SAFE_TORQUE_OFF,
            "move_speed": axis_part::MOVE_SPEED,
            "move_acceleration": axis_part::MOVE_ACCELERATION,
        },
        "axis_condition": {
            "drive_fault": axis_condition::DRIVE_FAULT,
        },
        "bus": {
            "in_control": bus_target::IN_CONTROL,
            "cycle_longest": bus_target::CYCLE_LONGEST,
            "prefix": bus_prefix(),
        },
    })
}

/// The page's views, as the page gets them named.
pub mod view {
    /// The machine's own drawing.
    pub const DRAWING: &str = "schematic";
    /// Every target, in groups.
    pub const TARGETS: &str = "targets";
    /// The devices in the ring's order.
    pub const RING: &str = "ring";
    /// The objects of the devices' dictionaries.
    pub const OBJECTS: &str = "objects";
}

/// The views a page has, in the order of their tabs; it opens on the first. A machine's drawing
/// comes before the list of its targets, and the objects are a view only where the server lets
/// them be read.
pub fn views(has_drawing: bool, object_access: bool) -> Vec<&'static str> {
    let drawing = has_drawing.then_some(view::DRAWING);
    let objects = object_access.then_some(view::OBJECTS);
    drawing.into_iter().chain([view::TARGETS, view::RING]).chain(objects).collect()
}

/// The machine as the page shows it. `welcome` says whether this program may command it.
pub fn description(description: &Description, welcome: &Welcome, machine: &Machine) -> Value {
    let devices: Vec<Value> = description
        .devices
        .iter()
        .enumerate()
        .map(|(position, device)| {
            json!({
                "position": position,
                "name": device.name,
                "vendor": device.vendor,
                "product": device.product,
                "revision": device.revision,
            })
        })
        .collect();
    json!({
        "machine": description.machine,
        "simulated": description.simulated,
        // As text: a boot id uses all 64 bits, which a page's numbers do not hold.
        "boot_id": description.boot_id.to_string(),
        "period_us": description.period_us,
        "interface_version": description.interface_version,
        "panel_version": Machine::panel_version(),
        "server": machine.address(),
        "may_command": welcome.may_command,
        "object_access": description.object_access,
        "ring_mismatches": description.ring_mismatches,
        "function_blocks": description.function_blocks,
        "devices": devices,
        "targets": targets(&description.targets),
        "names": names(),
    })
}

fn value(value: &proto::Value) -> Value {
    match &value.is {
        Some(value::Is::Digital(level)) => json!({ "digital": level }),
        Some(value::Is::Axis(state)) => json!({ "axis": axis_state(*state) }),
        Some(value::Is::SafetyBlock(block)) => {
            json!({ "safety_block": { "state": block_state(block.state), "diag": block.diag } })
        }
        Some(value::Is::Number(number)) => json!({ "number": number.value }),
        // A command is never a reading.
        Some(value::Is::AxisCommand(_)) | None => Value::Null,
    }
}

/// One reading: `fresh_at` is absent while no exchange ever carried the value.
pub fn told(told: &Told) -> Value {
    let reading = told.reading.as_ref();
    json!({
        "target": told.target,
        "value": reading.and_then(|reading| reading.value.as_ref()).map(value),
        "fresh_at": reading.and_then(|reading| reading.fresh_at),
        "period": told.period,
    })
}

/// A value the page gives a target.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Given {
    Digital(bool),
    Number(f64),
    AxisCommand(GivenAxisCommand),
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum GivenAxisCommand {
    Enable,
    Disable,
    Home,
    Stop,
    Hold,
    Resume,
    ResetFault,
    MoveTo { position: f64, direction: Option<GivenDirection> },
    Speed(f64),
    Torque(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GivenDirection {
    Shortest,
    Positive,
    Negative,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GivenCommand {
    pub target: String,
    pub value: Given,
}

impl GivenAxisCommand {
    fn message(self) -> proto::AxisCommand {
        use axis_command::Is;
        let is = match self {
            GivenAxisCommand::Enable => Is::Enable(Nothing {}),
            GivenAxisCommand::Disable => Is::Disable(Nothing {}),
            GivenAxisCommand::Home => Is::Home(Nothing {}),
            GivenAxisCommand::Stop => Is::Stop(Nothing {}),
            GivenAxisCommand::Hold => Is::Hold(Nothing {}),
            GivenAxisCommand::Resume => Is::Resume(Nothing {}),
            GivenAxisCommand::ResetFault => Is::ResetFault(Nothing {}),
            GivenAxisCommand::MoveTo { position, direction } => {
                let direction = direction.map(|direction| match direction {
                    GivenDirection::Shortest => Direction::Shortest,
                    GivenDirection::Positive => Direction::Positive,
                    GivenDirection::Negative => Direction::Negative,
                });
                Is::MoveTo(proto::MoveTo { position, direction: direction.map(i32::from) })
            }
            GivenAxisCommand::Speed(speed) => Is::Speed(speed),
            GivenAxisCommand::Torque(torque) => Is::Torque(torque),
        };
        proto::AxisCommand { is: Some(is) }
    }
}

impl GivenCommand {
    pub fn message(&self) -> TargetValue {
        let is = match self.value {
            Given::Digital(level) => value::Is::Digital(level),
            Given::Number(number) => value::Is::Number(proto::Number { value: Some(number) }),
            Given::AxisCommand(command) => value::Is::AxisCommand(command.message()),
        };
        TargetValue { target: self.target.clone(), value: Some(proto::Value { is: Some(is) }) }
    }
}

/// A rejection: who rejected it (`by`), the interface's name for the reason where it has one,
/// the function block where it is by one, and the server's sentence for it (`why`).
fn rejection(rejection: &proto::Rejection) -> Value {
    let mut told = match &rejection.why {
        Some(rejection::Why::Refused(refusal)) => {
            json!({ "by": "function_block", "function_block": refusal.function_block })
        }
        Some(rejection::Why::Reason(number)) => {
            let reason = Reason::try_from(*number).unwrap_or(Reason::Unspecified);
            let by = if reason == Reason::QueueFull { "queue" } else { "cycle" };
            json!({ "by": by, "reason": named(reason.as_str_name(), "REASON_") })
        }
        Some(rejection::Why::Axis(number)) => {
            let refusal = AxisRefusal::try_from(*number).unwrap_or(AxisRefusal::Unspecified);
            json!({ "by": "axis", "reason": named(refusal.as_str_name(), "AXIS_REFUSAL_") })
        }
        Some(rejection::Why::NotReached(number)) => {
            let cause = NotReached::try_from(*number).unwrap_or(NotReached::Unspecified);
            json!({ "by": "cycle", "reason": named(cause.as_str_name(), "NOT_REACHED_") })
        }
        Some(rejection::Why::Device(_)) => json!({ "by": "device" }),
        None => json!({ "by": "cycle" }),
    };
    told["why"] = json!(rejection.explanation);
    if let Some(place) = rejection.command {
        told["rejected_command"] = json!(place);
    }
    told
}

/// What came of a group of commands. `outcome` is `applied`, `rejected` or `not_given`; of a
/// rejection, `rejected_command` is the place in the group of the command it is for.
pub fn outcome(outcome: &Outcome) -> Value {
    let mut told = outcome.rejection.as_ref().map_or_else(|| json!({}), rejection);
    told["outcome"] = json!(match (&outcome.rejection, outcome.period) {
        (None, _) => "applied",
        (Some(_), Some(_)) => "rejected",
        (Some(_), None) => "not_given",
    });
    told["period"] = json!(outcome.period);
    told
}

/// A status code's name as gRPC spells it, in lower case: `PermissionDenied` is `permission_denied`.
fn code_name(code: Code) -> String {
    let mut name = String::new();
    for letter in format!("{code:?}").chars() {
        if letter.is_uppercase() && !name.is_empty() {
            name.push('_');
        }
        name.extend(letter.to_lowercase());
    }
    name
}

/// Why the server did not carry a call out as asked, or was not reached, in a sentence for a
/// person at the machine.
fn why_failed(code: Code, message: &str, panel_version: &str) -> String {
    match code {
        Code::Unavailable | Code::DeadlineExceeded => "the machine's server does not answer".to_owned(),
        Code::FailedPrecondition => format!(
            "this panel speaks version {panel_version} of the interface, which may not command this server"
        ),
        Code::PermissionDenied => "the server was not started for debugging".to_owned(),
        _ => message.to_owned(),
    }
}

/// A call the server did not carry out, or that never reached it: `outcome` is `failed`, and
/// `code` is the interface's name for why.
pub fn failed(status: &Status) -> Value {
    json!({
        "outcome": "failed",
        "code": code_name(status.code()),
        "why": why_failed(status.code(), status.message(), Machine::panel_version()),
    })
}

/// What a device answered to a read or a write of one of its objects.
pub fn device_reply(reply: &DeviceReply) -> Value {
    match &reply.is {
        Some(device_reply::Is::Data(data)) => json!({ "outcome": "done", "data": data }),
        Some(device_reply::Is::Abort(code)) => json!({
            "outcome": "aborted",
            "abort": code,
            "why": format!("the device aborted the transfer with code {code:#010X}"),
        }),
        Some(device_reply::Is::Failure(text)) => json!({ "outcome": "failed", "why": text }),
        None => json!({ "outcome": "failed", "why": "answered without a reply" }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(text: &str) -> Result<GivenCommand, serde_json::Error> {
        serde_json::from_str(text)
    }

    #[test]
    fn a_name_of_the_interface_reaches_the_page_in_lower_case_without_its_enums_prefix() {
        assert_eq!(kind(Kind::SafetyBlock.into()), "safety_block");
        assert_eq!(axis_state(AxisState::NotHomed.into()), "not_homed");
        assert_eq!(quantity(Quantity::Acceleration.into()), "acceleration");
    }

    #[test]
    fn a_number_the_interface_gives_no_name_reads_as_unspecified() {
        assert_eq!(kind(4711), "unspecified");
        assert_eq!(axis_state(4711), "unspecified");
    }

    #[test]
    fn a_safety_blocks_state_reaches_the_page_by_its_name_and_one_without_a_name_as_its_number() {
        let state_told = |state: i32| {
            let block = value::Is::SafetyBlock(proto::SafetyBlock { state, diag: 0 });
            value(&proto::Value { is: Some(block) })["safety_block"]["state"].clone()
        };
        assert_eq!(state_told(BlockState::Stop.into()), json!("stop"));
        let unnamed = (0..).find(|number| BlockState::try_from(*number).is_err()).unwrap();
        assert_eq!(state_told(unnamed), json!(unnamed));
    }

    #[test]
    fn a_number_reaches_the_page_and_comes_back_as_it_is_up_to_both_ends_of_32_bits() {
        let ends = [f64::from(i32::MIN), -40.5, f64::from(i32::MAX), f64::from(1_u32 << 31), f64::from(u32::MAX)];
        for number in ends {
            let read = proto::Value { is: Some(value::Is::Number(proto::Number { value: Some(number) })) };
            let shown = value(&read).to_string();
            let given = given(&format!(r#"{{"target":"A","value":{shown}}}"#)).unwrap();
            assert_eq!(given.message().value, Some(read), "{shown}");
        }
    }

    #[test]
    fn a_number_that_is_absent_reaches_the_page_as_null() {
        let absent = proto::Value { is: Some(value::Is::Number(proto::Number { value: None })) };
        assert_eq!(value(&absent), json!({ "number": null }));
    }

    #[test]
    fn each_command_of_an_axis_becomes_that_command_of_the_interface() {
        use axis_command::Is;
        let command = |text: &str| {
            let given = given(&format!(r#"{{"target":"A","value":{{"axis_command":{text}}}}}"#)).unwrap();
            match given.message().value.unwrap().is.unwrap() {
                value::Is::AxisCommand(command) => command.is.unwrap(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(command(r#""enable""#), Is::Enable(Nothing {}));
        assert_eq!(command(r#""reset_fault""#), Is::ResetFault(Nothing {}));
        assert_eq!(command(r#"{"speed":7}"#), Is::Speed(7.0));
        assert_eq!(command(r#"{"torque":12.5}"#), Is::Torque(12.5));
        let to = proto::MoveTo { position: 9.0, direction: Some(Direction::Negative.into()) };
        assert_eq!(command(r#"{"move_to":{"position":9,"direction":"negative"}}"#), Is::MoveTo(to));
    }

    #[test]
    fn a_command_with_a_value_the_page_cannot_give_is_no_command() {
        assert!(given(r#"{"target":"A","value":{"axis":"idle"}}"#).is_err());
        assert!(given(r#"{"target":"A","value":{"digital":true},"extra":1}"#).is_err());
        assert!(given(r#"{"target":"A","value":{"axis_command":"fly"}}"#).is_err());
    }

    fn part(name: &str, of: Option<&str>) -> Target {
        Target { name: name.to_owned(), part_of: of.map(str::to_owned), ..Target::default() }
    }

    fn parts_of<'a>(targets: &'a [Value], name: &str) -> &'a Value {
        &targets.iter().find(|target| target["name"] == name).unwrap()["parts"]
    }

    #[test]
    fn a_part_of_a_part_is_folded_under_its_whole_at_every_depth() {
        let described = [
            part("Lift", None),
            part("Lift.Left", Some("Lift")),
            part("Lift.Left.position", Some("Lift.Left")),
            part("Lift.Right", Some("Lift")),
        ];
        let targets = targets(&described);
        assert_eq!(*parts_of(&targets, "Lift"), json!(["Lift.Left", "Lift.Right"]));
        assert_eq!(*parts_of(&targets, "Lift.Left"), json!(["Lift.Left.position"]));
        assert_eq!(*parts_of(&targets, "Lift.Left.position"), json!([]));
        assert_eq!(targets[2]["part_of"], "Lift.Left");
        assert_eq!(targets[0]["part_of"], Value::Null);
    }

    #[test]
    fn a_target_whose_whole_the_machine_lacks_stands_by_itself() {
        let targets = targets(&[part("Alone", Some("Missing"))]);
        assert_eq!(targets[0]["part_of"], Value::Null);
    }

    #[test]
    fn targets_that_are_each_others_whole_stand_by_themselves_and_keep_their_parts() {
        let described =
            [part("A", Some("B")), part("B", Some("A")), part("C", Some("C")), part("A.part", Some("A"))];
        let targets = targets(&described);
        for circled in &targets[..3] {
            assert_eq!(circled["part_of"], Value::Null, "{}", circled["name"]);
        }
        assert_eq!(*parts_of(&targets, "A"), json!(["A.part"]));
        assert_eq!(*parts_of(&targets, "B"), json!([]));
    }

    #[test]
    fn every_bus_target_named_by_the_port_starts_with_the_bus_prefix() {
        for name in bus_target::ALL {
            assert!(name.starts_with(bus_prefix()), "{name}");
        }
        assert!(bus_prefix().ends_with('.'));
    }

    #[test]
    fn a_machines_drawing_is_the_view_a_page_opens_on() {
        assert_eq!(views(true, false).first(), Some(&view::DRAWING));
    }

    #[test]
    fn without_a_drawing_a_page_opens_on_the_targets_and_has_no_view_for_one() {
        let views = views(false, false);
        assert_eq!(views.first(), Some(&view::TARGETS));
        assert!(!views.contains(&view::DRAWING));
    }

    #[test]
    fn the_objects_are_a_view_only_where_the_server_lets_them_be_read() {
        assert!(views(false, true).contains(&view::OBJECTS));
        assert!(!views(false, false).contains(&view::OBJECTS));
    }

    fn refused_by(block: &str) -> proto::Rejection {
        let refusal = proto::Refusal { function_block: block.into(), why: "no".into() };
        proto::Rejection { why: Some(rejection::Why::Refused(refusal)), ..Default::default() }
    }

    #[test]
    fn a_refusal_reaches_the_page_with_the_function_blocks_name() {
        assert_eq!(rejection(&refused_by("Second"))["function_block"], "Second");
    }

    #[test]
    fn a_rejection_reaches_the_page_with_the_place_of_its_command_and_an_applied_group_with_none() {
        let of_the_third = proto::Rejection { command: Some(2), ..refused_by("Guard") };
        let rejected = outcome(&Outcome { period: Some(9), rejection: Some(of_the_third) });
        assert_eq!((&rejected["outcome"], &rejected["rejected_command"]), (&json!("rejected"), &json!(2)));
        let applied = outcome(&Outcome { period: Some(9), rejection: None });
        assert_eq!(applied["outcome"], "applied");
        assert!(applied.get("rejected_command").is_none());
    }

    #[test]
    fn a_rejection_is_told_to_the_page_in_the_servers_own_sentence_whatever_its_reason() {
        let sentence = "a sentence only this server says";
        let of_each_sort = [
            rejection::Why::Refused(proto::Refusal::default()),
            rejection::Why::Reason(Reason::ReadOnly.into()),
            rejection::Why::Axis(AxisRefusal::Busy.into()),
            rejection::Why::Device(String::new()),
            rejection::Why::NotReached(NotReached::NoFrame.into()),
        ];
        for why in of_each_sort {
            let rejected = proto::Rejection { why: Some(why), explanation: sentence.to_owned(), command: None };
            assert_eq!(rejection(&rejected)["why"], sentence, "{rejected:?}");
        }
    }

    #[test]
    fn commands_that_no_cycle_was_given_reach_the_page_as_not_given_with_the_reasons_name() {
        let full = proto::Rejection { why: Some(rejection::Why::Reason(Reason::QueueFull.into())), ..Default::default() };
        let told = outcome(&Outcome { period: None, rejection: Some(full) });
        assert_eq!((&told["outcome"], &told["reason"]), (&json!("not_given"), &json!("queue_full")));
        assert_eq!(told["period"], Value::Null);
    }
}
