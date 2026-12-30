//! The lines in the log about calls: one for every `Command` call, with who made it and what
//! came of it, and one for every `Hello`.

use crate::{convert, proto};
use ethercat_frontend::LogAllowance;
use ethercat_port::{AxisCommand, Description, TargetId, TargetInfo, TargetKind, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Instant;
use tonic::{Response, Status};

/// The lines that share one [`LogAllowance`].
#[derive(PartialEq, Eq, Hash)]
enum Alike {
    Hello,
    /// Of the calls whose first command is to this target; `None` for one the machine lacks.
    /// Rejected ones are apart, so that a command repeated in vain hides none that is applied.
    Commands { first: Option<TargetId>, rejected: bool },
}

/// What a line says of the lines alike that are not written.
#[derive(Default)]
struct HeldBack {
    /// How many there were since the one before.
    before: Option<u64>,
    /// True where the next one will be, if it comes soon.
    next: Option<bool>,
}

#[derive(Default)]
pub(crate) struct CallLog(Mutex<HashMap<Alike, LogAllowance>>);

impl CallLog {
    /// `None` where the line is held back.
    fn may_write(&self, line: Alike) -> Option<HeldBack> {
        let mut allowances = self.0.lock().expect("no holder panics");
        let allowance = allowances.entry(line).or_default();
        let before = allowance.line(Instant::now())?;
        Some(HeldBack { before: (before > 0).then_some(before), next: allowance.is_used_up().then_some(true) })
    }

    pub fn hello(&self, client: Option<SocketAddr>, may_command: bool) {
        let Some(HeldBack { before: held_back, next: next_held_back }) = self.may_write(Alike::Hello) else { return };
        let client = client.map(tracing::field::display);
        tracing::info!(client, may_command, held_back, next_held_back, "a client says hello");
    }

    /// The line of a call that gives these commands, to be told the answer.
    pub fn commands(
        &self,
        machine: &Description,
        client: Option<SocketAddr>,
        commands: &[proto::TargetValue],
    ) -> CommandsLine<'_> {
        let mut line = CommandsLine {
            log: self,
            client,
            commands: Vec::new(),
            first: commands.first().and_then(|command| machine.target(&command.target)),
            in_a_stream: true,
            reason: None,
            rejected_command: None,
            period: None,
        };
        for command in commands {
            let target = machine.target(&command.target).map(|id| &machine.targets[usize::from(id)]);
            let value = convert::command_value(command.value);
            line.in_a_stream &= matches!((target, value), (Some(target), Ok(value)) if in_a_stream(target, value));
            line.commands.push(Told {
                target: command.target.clone(),
                value: value.map_or_else(|no_command| format!("{no_command:?}"), told),
                position: target.and_then(|target| target.device),
            });
        }
        line
    }
}

/// Whether such a command is given over and over: a write of a virtual signal, as a heartbeat
/// is, or a speed or a torque for an axis to follow.
fn in_a_stream(target: &TargetInfo, value: Value) -> bool {
    let followed = matches!(value, Value::AxisCommand(AxisCommand::Speed { .. } | AxisCommand::Torque { .. }));
    // An abstraction and its parts have no device either, and what they are told goes to one.
    let virtual_signal = target.device.is_none() && target.part_of.is_none() && target.kind != TargetKind::Axis;
    followed || virtual_signal
}

/// A command's value as its call's line tells it.
fn told(value: Value) -> String {
    match value {
        // As it was written: a count has no decimals.
        Value::Number(Some(number)) => format!("Number({number})"),
        other => format!("{other:?}"),
    }
}

/// One command as its call's line tells it.
struct Told {
    target: String,
    value: String,
    position: Option<u16>,
}

/// The line of one `Command` call, written when it is dropped: a caller that leaves before the
/// answer ends the call, and its commands may be carried out all the same.
pub(crate) struct CommandsLine<'a> {
    log: &'a CallLog,
    client: Option<SocketAddr>,
    commands: Vec<Told>,
    first: Option<TargetId>,
    in_a_stream: bool,
    /// Of a rejected call: why, and the place of the command it was rejected for.
    reason: Option<String>,
    rejected_command: Option<u32>,
    /// The period of the outcome.
    period: Option<u64>,
}

impl CommandsLine<'_> {
    pub fn answered(mut self, answer: &Result<Response<proto::Outcome>, Status>) {
        match answer {
            Err(status) => self.reason = Some(format!("{:?}", status.message())),
            Ok(answer) => {
                let answer = answer.get_ref();
                let rejection = answer.rejection.as_ref();
                self.reason = rejection.map(reason);
                self.rejected_command = rejection.and_then(|rejection| rejection.command);
                self.period = answer.period;
            }
        }
    }

    /// What `of` tells of each command, in the call's order.
    fn of_each(&self, of: impl Fn(&Told) -> String) -> String {
        self.commands.iter().map(of).collect::<Vec<_>>().join("; ")
    }
}

/// Why a call was rejected, by the interface's names, which do not change as a sentence does.
fn reason(rejection: &proto::Rejection) -> String {
    let named = rejection.why.as_ref().map(|why| format!("{why:?}"));
    named.unwrap_or_else(|| rejection.explanation.clone())
}

impl Drop for CommandsLine<'_> {
    fn drop(&mut self) {
        let rejected = self.reason.is_some();
        let debug = self.in_a_stream && !rejected;
        let HeldBack { before: held_back, next: next_held_back } = match debug {
            true => HeldBack::default(),
            false => match self.log.may_write(Alike::Commands { first: self.first, rejected }) {
                Some(held_back) => held_back,
                None => return,
            },
        };
        let what = match (rejected, self.period) {
            (true, _) => "commands rejected",
            (false, Some(_)) => "commands applied",
            (false, None) => "the caller left before its commands were answered",
        };
        // Of a command that is alone in its call the target says it.
        let rejected_command = self.rejected_command.filter(|_| self.commands.len() > 1);
        let rejected_command = rejected_command.and_then(|place| self.commands.get(place as usize));
        let has_a_device = self.commands.iter().any(|command| command.position.is_some());
        let position = has_a_device.then(|| {
            self.of_each(|command| command.position.map_or("-".to_owned(), |position| position.to_string()))
        });
        // The level is a part of the place a line is written at, so each has its own.
        macro_rules! write_at {
            ($level:ident) => {
                tracing::$level!(
                    client = self.client.map(tracing::field::display),
                    target = self.of_each(|command| command.target.clone()),
                    value = %self.of_each(|command| command.value.clone()),
                    position = position.as_ref().map(tracing::field::display),
                    reason = self.reason.as_ref().map(tracing::field::display),
                    rejected_target = rejected_command.map(|command| command.target.as_str()),
                    period = self.period,
                    held_back,
                    next_held_back,
                    "{what}"
                )
            };
        }
        match (rejected, debug) {
            (true, _) => write_at!(warn),
            (false, true) => write_at!(debug),
            (false, false) => write_at!(info),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_frontend::Answer;
    use ethercat_port::{AxisRefusal, Origin, Outcome, Reason};
    use ethercat_testkit::log_lines::{LogLine, ReadLog};
    use std::time::Duration;
    use tracing::Level;

    const VALVE: &str = "Valve";
    const AXIS: &str = "Axis";
    const HEARTBEAT: &str = "Heartbeat";
    /// An abstraction made of axes, and a part of it.
    const LIFT: &str = "Lift";
    const LIFT_SPEED: &str = "Lift.move_speed";
    const VALVE_AT: u16 = 1;
    const AXIS_AT: u16 = 2;

    fn target(name: &str, kind: TargetKind, device: Option<u16>, part_of: Option<TargetId>) -> TargetInfo {
        TargetInfo {
            writable: true,
            origin: if device.is_some() { Origin::Wired } else { Origin::Virtual },
            device,
            part_of,
            ..TargetInfo::new(name, kind)
        }
    }

    fn machine() -> Description {
        Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::from_millis(1),
            targets: vec![
                target(VALVE, TargetKind::Digital, Some(VALVE_AT), None),
                target(AXIS, TargetKind::Axis, Some(AXIS_AT), None),
                target(HEARTBEAT, TargetKind::Digital, None, None),
                target(LIFT, TargetKind::Axis, None, None),
                target(LIFT_SPEED, TargetKind::Number, None, Some(3)),
            ],
            devices: vec![],
            functions: vec![],
            ring_mismatches: vec![],
        }
    }

    fn on() -> proto::Value {
        proto::Value { is: Some(proto::value::Is::Digital(true)) }
    }

    fn number(value: f64) -> proto::Value {
        proto::Value { is: Some(proto::value::Is::Number(proto::Number { value: Some(value) })) }
    }

    fn axis(command: proto::axis_command::Is) -> proto::Value {
        let command = proto::AxisCommand { is: Some(command) };
        proto::Value { is: Some(proto::value::Is::AxisCommand(command)) }
    }

    fn answer(outcome: Outcome, rejected_command: Option<usize>) -> Result<Response<proto::Outcome>, Status> {
        let answer = Answer { outcome, period: 7, rejected_command };
        Ok(Response::new(convert::outcome(answer, &machine())))
    }

    /// Writes the line of a call that gives these commands and is answered with this.
    fn call(log: &CallLog, commands: &[(&str, proto::Value)], answer: &Result<Response<proto::Outcome>, Status>) {
        let command = |(target, value): &(&str, proto::Value)| {
            proto::TargetValue { target: (*target).to_owned(), value: Some(*value) }
        };
        let commands: Vec<proto::TargetValue> = commands.iter().map(command).collect();
        log.commands(&machine(), Some(([10, 0, 0, 7], 4000).into()), &commands).answered(answer);
    }

    /// The one line a call leaves in a log of its own.
    fn line_of(commands: &[(&str, proto::Value)], answer: &Result<Response<proto::Outcome>, Status>) -> LogLine {
        let written = ReadLog::start();
        call(&CallLog::default(), commands, answer);
        match &written.lines()[..] {
            [line] => line.clone(),
            other => panic!("not one line: {other:?}"),
        }
    }

    #[test]
    fn a_call_is_one_line_that_tells_who_gave_which_targets_which_values() {
        let enable = axis(proto::axis_command::Is::Enable(proto::Nothing {}));
        let line = line_of(&[(VALVE, on()), (AXIS, enable), (LIFT, enable)], &answer(Outcome::Applied, None));
        assert_eq!(line.field("client"), Some("10.0.0.7:4000"));
        assert_eq!(line.field("target"), Some("Valve; Axis; Lift"));
        assert_eq!(line.field("value"), Some("Digital(true); AxisCommand(Enable); AxisCommand(Enable)"));
        assert_eq!(line.field("position"), Some("1; 2; -"));
        assert_eq!(line.field("period"), Some("7"));
    }

    #[test]
    fn a_whole_number_is_told_with_all_its_digits_and_no_decimals() {
        for (given, told) in [
            (f64::from(u32::MAX), u32::MAX.to_string()),
            (f64::from(i32::MIN), i32::MIN.to_string()),
            (7.5, "7.5".to_owned()),
        ] {
            let line = line_of(&[(LIFT_SPEED, number(given))], &answer(Outcome::Applied, None));
            assert_eq!(line.field("value"), Some(format!("Number({told})").as_str()));
        }
    }

    #[test]
    fn a_command_to_a_device_or_an_axis_is_information_and_one_of_a_steady_stream_is_for_debugging() {
        use proto::axis_command::Is;
        let speed = number(5.0);
        let move_to = axis(Is::MoveTo(proto::MoveTo { position: 1.0, direction: None }));
        for (target, value, level) in [
            (VALVE, on(), Level::INFO),
            (AXIS, move_to, Level::INFO),
            (LIFT, move_to, Level::INFO),
            (LIFT_SPEED, speed, Level::INFO),
            (AXIS, axis(Is::Speed(1.0)), Level::DEBUG),
            (AXIS, axis(Is::Torque(1.0)), Level::DEBUG),
            (HEARTBEAT, on(), Level::DEBUG),
        ] {
            let line = line_of(&[(target, value)], &answer(Outcome::Applied, None));
            assert_eq!(line.level, level, "{target}: {value:?}");
        }
        // One command that is in no stream is enough.
        let both = line_of(&[(HEARTBEAT, on()), (VALVE, on())], &answer(Outcome::Applied, None));
        assert_eq!(both.level, Level::INFO);
    }

    #[test]
    fn a_rejected_command_is_a_warning_with_its_reason_whatever_its_target() {
        let busy = answer(Outcome::Rejected(Reason::Axis(AxisRefusal::Busy)), Some(1));
        let line = line_of(&[(HEARTBEAT, on()), (AXIS, axis(proto::axis_command::Is::Speed(1.0)))], &busy);
        assert_eq!(line.level, Level::WARN);
        assert_eq!(line.field("rejected_target"), Some(AXIS));
        assert!(line.field("reason").expect("a reason").contains("Busy"));

        let line = line_of(&[(HEARTBEAT, on())], &Err(Status::failed_precondition("another version")));
        assert_eq!(line.level, Level::WARN);
        assert!(line.field("reason").expect("a reason").contains("another version"));
    }

    #[test]
    fn a_call_whose_caller_left_before_the_answer_is_logged() {
        let written = ReadLog::start();
        let log = CallLog::default();
        let command = proto::TargetValue { target: VALVE.to_owned(), value: Some(on()) };
        drop(log.commands(&machine(), None, &[command]));
        let lines = written.lines_of(VALVE);
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].level, lines[0].field("period")), (Level::INFO, None));
    }

    #[test]
    fn a_rejected_command_that_is_repeated_does_not_fill_the_log_and_hides_no_applied_one() {
        const REPEATED: usize = 1000;
        let written = ReadLog::start();
        let log = CallLog::default();
        for _ in 0..REPEATED {
            call(&log, &[(VALVE, on())], &answer(Outcome::Rejected(Reason::ReadOnly), Some(0)));
        }
        let rejected = written.lines_of(VALVE);
        assert!(rejected.len() < REPEATED / 10, "{} lines", rejected.len());
        assert_eq!(rejected.first().and_then(|line| line.field("next_held_back")), None);
        assert_eq!(rejected.last().and_then(|line| line.field("next_held_back")), Some("true"));
        call(&log, &[(VALVE, on())], &answer(Outcome::Applied, None));
        assert_eq!(written.lines_of(VALVE).last().map(|line| line.level), Some(Level::INFO));
    }
}
