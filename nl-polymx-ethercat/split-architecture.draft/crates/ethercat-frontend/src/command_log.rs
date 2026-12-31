//! The line in the log for the commands of each call, whatever interface the call came through:
//! what was given to which targets, and what came of it. Who gave them is told by the `tracing`
//! span they are given in, which the interface opens.

use crate::client::{Answer, NotGiven};
use crate::explanation::rejecting_block;
use crate::log_allowance::{HeldBack, LogAllowances};
use crate::pump::Shared;
use ethercat_port::{AxisCommand, Description, Outcome, Reason, TargetId, TargetInfo, TargetKind, Value};
use std::sync::Arc;
use tracing::Span;

/// The lines that share one allowance: of the calls whose first command is to this target.
/// Rejected ones are apart, so that a command repeated in vain hides none that is applied.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct AlikeCalls {
    first: Option<TargetId>,
    rejected: bool,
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

/// The line of the commands of one call, written when it is dropped: a caller that leaves before
/// the answer ends the call, and its commands may be carried out all the same.
#[derive(Debug)]
pub(crate) struct CommandsLine {
    machine: Arc<Description>,
    allowances: Arc<LogAllowances<AlikeCalls>>,
    /// The span the commands were given in. Their answer may be awaited outside it.
    given_in: Span,
    commands: Vec<(TargetId, Value)>,
    /// Of a rejected call: why, by the port's names, which do not change as a sentence does, the
    /// function block that rejected it, and the place of the command it was rejected for.
    reason: Option<String>,
    function_block: Option<String>,
    rejected_command: Option<usize>,
    /// The period of the outcome.
    period: Option<u64>,
}

impl CommandsLine {
    pub fn new(shared: &Shared, commands: &[(TargetId, Value)]) -> CommandsLine {
        CommandsLine {
            machine: shared.description.clone(),
            allowances: shared.log_allowances.clone(),
            given_in: Span::current(),
            commands: commands.to_vec(),
            reason: None,
            function_block: None,
            rejected_command: None,
            period: None,
        }
    }

    fn rejected(&mut self, reason: Reason, command: Option<usize>) {
        self.reason = Some(format!("{reason:?}"));
        self.function_block = rejecting_block(reason, &self.machine);
        self.rejected_command = command;
    }

    pub fn not_given(mut self, why: NotGiven) {
        match why {
            NotGiven::Rejected { reason, command } => self.rejected(reason, Some(command)),
            other => self.reason = Some(format!("{other:?}")),
        }
    }

    /// `None` where the realtime part ended before the outcome was known.
    pub fn answered(mut self, answer: Option<Answer>) {
        let Some(Answer { outcome, period, rejected_command }) = answer else {
            self.reason = Some("the realtime part ended before the outcome was known".to_owned());
            return;
        };
        self.period = Some(period);
        if let Outcome::Rejected(reason) = outcome {
            self.rejected(reason, rejected_command);
        }
    }

    fn target(&self, target: TargetId) -> Option<&TargetInfo> {
        self.machine.targets.get(usize::from(target))
    }

    /// The target's name; its place where the machine describes no target there.
    fn name(&self, target: TargetId) -> String {
        self.target(target).map_or_else(|| target.to_string(), |target| target.name.clone())
    }

    /// The ring position of the target's device.
    fn position(&self, target: TargetId) -> Option<u16> {
        self.target(target)?.device
    }

    /// What `of` tells of each command, in the call's order.
    fn of_each(&self, of: impl Fn(TargetId, Value) -> String) -> String {
        self.commands.iter().map(|&(target, value)| of(target, value)).collect::<Vec<_>>().join("; ")
    }
}

impl Drop for CommandsLine {
    fn drop(&mut self) {
        let rejected = self.reason.is_some();
        let streamed =
            |&(target, value): &(TargetId, Value)| self.target(target).is_some_and(|target| in_a_stream(target, value));
        let debug = !rejected && self.commands.iter().all(streamed);
        let HeldBack { before: held_back, next: next_held_back } = match debug {
            true => HeldBack::default(),
            false => {
                let first = self.commands.first().map(|(target, _)| *target);
                let Some(held_back) = self.allowances.may_write(AlikeCalls { first, rejected }) else { return };
                held_back
            }
        };
        let what = match (rejected, self.period) {
            (true, _) => "commands rejected",
            (false, Some(_)) => "commands applied",
            (false, None) => "the caller left before its commands were answered",
        };
        // Of a command that is alone in its call the target says it.
        let rejected_command = self.rejected_command.filter(|_| self.commands.len() > 1);
        let rejected_target =
            rejected_command.and_then(|place| self.commands.get(place)).map(|(target, _)| self.name(*target));
        let has_a_device = self.commands.iter().any(|(target, _)| self.position(*target).is_some());
        // The level is a part of the place a line is written at, so each has its own.
        macro_rules! write_at {
            ($level:ident) => {
                tracing::$level!(
                    parent: &self.given_in,
                    target = self.of_each(|target, _| self.name(target)),
                    value = %self.of_each(|_, value| told(value)),
                    position = has_a_device.then(|| tracing::field::display(self.of_each(|target, _| {
                        self.position(target).map_or("-".to_owned(), |position| position.to_string())
                    }))),
                    reason = self.reason.as_ref().map(tracing::field::display),
                    function_block = self.function_block,
                    rejected_target,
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
