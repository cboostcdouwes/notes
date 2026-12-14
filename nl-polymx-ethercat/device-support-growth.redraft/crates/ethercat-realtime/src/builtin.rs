//! Rule kinds every server has.

use crate::bind::{Binder, Guard, Input, Output, Target};
use crate::rules::{Rule, RuleKind, View};
use ethercat_port::{Command, Value};
use indexmap::IndexMap;
use serde::Deserialize;

/// At most one of the member outputs is on at a time. Switching from one member to another
/// takes two commands: the first off, then the other on.
pub struct MutuallyExclusive {
    members: Vec<Output>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutuallyExclusiveConfig {
    members: Vec<String>,
}

impl RuleKind for MutuallyExclusive {
    const KIND: &'static str = "mutually_exclusive";
    type Config = MutuallyExclusiveConfig;

    fn bind(config: Self::Config, binder: &mut Binder) -> Result<Self, String> {
        if config.members.len() < 2 {
            return Err("needs at least two members".into());
        }
        let members = config
            .members
            .iter()
            .map(|name| binder.output(name))
            .collect::<Result<_, _>>()?;
        Ok(MutuallyExclusive { members })
    }
}

impl Rule for MutuallyExclusive {
    fn admit(&mut self, view: &View, command: &Command) -> Result<(), &'static str> {
        let switches_member_on = command.value == Value::Digital(true)
            && self.members.iter().any(|m| m.id() == command.target);
        let another_is_on = self
            .members
            .iter()
            .any(|m| m.id() != command.target && view.output(*m));
        if switches_member_on && another_is_on {
            return Err("another member of this interlock is on");
        }
        Ok(())
    }
}

/// A client-held guard: once a client applies it, every command to the `refuse` targets is
/// refused until that client releases it. Applying succeeds only when every `require` entry
/// already holds: an output at its commanded level, an input at a level read this period.
pub struct HeldGuard {
    guard: Guard,
    require: Vec<(Requirement, bool)>,
    refuse: Vec<Target>,
}

enum Requirement {
    Input(Input),
    Output(Output),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldGuardConfig {
    require: IndexMap<String, bool>,
    refuse: Vec<String>,
}

impl RuleKind for HeldGuard {
    const KIND: &'static str = "held_guard";
    type Config = HeldGuardConfig;

    fn bind(config: Self::Config, binder: &mut Binder) -> Result<Self, String> {
        let mut require = Vec::new();
        for (name, level) in config.require {
            let requirement = match binder.input(&name) {
                Ok(input) => Requirement::Input(input),
                Err(_) => Requirement::Output(
                    binder
                        .output(&name)
                        .map_err(|_| format!("{name} is not a digital input or output"))?,
                ),
            };
            require.push((requirement, level));
        }
        let refuse = config
            .refuse
            .iter()
            .map(|name| binder.any(name))
            .collect::<Result<_, _>>()?;
        Ok(HeldGuard {
            guard: binder.held_guard(),
            require,
            refuse,
        })
    }
}

impl Rule for HeldGuard {
    fn admit(&mut self, view: &View, command: &Command) -> Result<(), &'static str> {
        if view.applied(self.guard) && self.refuse.iter().any(|t| t.id() == command.target) {
            return Err("held by a client");
        }
        Ok(())
    }

    fn may_apply(&mut self, view: &View) -> Result<(), &'static str> {
        let met = self
            .require
            .iter()
            .all(|(requirement, level)| match requirement {
                Requirement::Input(input) => view.input(*input) == Some(*level),
                Requirement::Output(output) => view.output(*output) == *level,
            });
        if met {
            Ok(())
        } else {
            Err("apply condition not met")
        }
    }
}
