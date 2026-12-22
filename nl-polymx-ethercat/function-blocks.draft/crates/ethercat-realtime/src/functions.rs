//! Function blocks every machine can use, as plain functions that add to a configuration. No
//! part of the cycle or the start: they use what a machine's own code can use and nothing else.

use crate::{Config, Input, Io, Output, Refusal, Virtual};
use ethercat_port::{TargetId, TargetKind, Value};

/// At most one of the member outputs is on at a time: a command that switches a member on while
/// another is on is refused. Switching from one member to another takes two commands: the first
/// off, then the other on.
pub fn mutually_exclusive(config: &mut Config, name: &str, members: &[&str]) {
    if members.len() < 2 {
        config.problem(format_args!("{name}: needs at least two members"));
    }
    let members: Vec<Output> = members.iter().map(|member| config.output(member)).collect();
    config.on_command(name, move |io, command| {
        let switches_member_on = command.value == Value::Digital(true)
            && members.iter().any(|member| member.id() == command.target);
        let another_is_on = members
            .iter()
            .any(|member| member.id() != command.target && io.read(*member));
        if switches_member_on && another_is_on {
            return Err(Refusal("another member of this interlock is on"));
        }
        Ok(())
    });
}

/// A level a guard requires before a client may apply it.
#[derive(Clone, Copy)]
enum Requirement {
    Input(Input),
    Output(Output),
}

impl Requirement {
    /// An input holds at a level read in this period, an output at its commanded level.
    fn holds(self, io: &Io, level: bool) -> bool {
        match self {
            Requirement::Input(input) => io.read(input) == Some(level),
            Requirement::Output(output) => io.read(output) == level,
        }
    }
}

/// A guard a client holds: a client-writable virtual signal named `name`. While it is true,
/// every command to a `refuse` target is refused. A client's write of true is refused unless
/// every `require` entry holds, and so is a write of the level the guard already has.
pub fn held_guard(
    config: &mut Config,
    name: &str,
    require: &[(&str, bool)],
    refuse: &[&str],
) -> Virtual {
    let require: Vec<(Requirement, bool)> = require
        .iter()
        .map(|(signal, level)| {
            let found = config.targets().iter().find(|target| target.name == *signal);
            let requirement = match found.map(|target| target.kind) {
                Some(TargetKind::DigitalOut) => Requirement::Output(config.output(signal)),
                _ => Requirement::Input(config.input(signal)),
            };
            (requirement, *level)
        })
        .collect();
    let refuse: Vec<TargetId> = refuse.iter().map(|target| config.target(target)).collect();
    let guard = config.virtual_signal(name, false).client_writable();
    config.on_command(name, move |io, command| {
        let applied = io.read(guard);
        if command.target == guard.id() {
            let apply = command.value == Value::Digital(true);
            if apply == applied {
                return Err(Refusal(if apply {
                    "already applied"
                } else {
                    "not applied"
                }));
            }
            let met = require
                .iter()
                .all(|(requirement, level)| requirement.holds(io, *level));
            if apply && !met {
                return Err(Refusal("apply condition not met"));
            }
        } else if applied && refuse.contains(&command.target) {
            return Err(Refusal("held by a client"));
        }
        Ok(())
    });
    guard
}
