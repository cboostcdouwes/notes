//! The lines in the log about calls that send the machine no commands: one for every `Hello`,
//! and one for every `Command` call that is refused before its commands are queued. The front end
//! writes the line of those that are queued.

use crate::proto;
use crate::service::Answered;
use ethercat_frontend::{HeldBack, LogAllowances};
use ethercat_port::{Description, TargetId};
use std::net::SocketAddr;

/// The lines that share one allowance.
#[derive(PartialEq, Eq, Hash)]
enum Alike {
    Hello,
    /// Of the calls whose first command is to this target; `None` for one the machine lacks.
    Refused {
        first: Option<TargetId>,
    },
}

#[derive(Default)]
pub(crate) struct CallLog(LogAllowances<Alike>);

impl CallLog {
    pub fn hello(&self, client: Option<SocketAddr>, may_command: bool) {
        let Some(HeldBack { before: held_back, next: next_held_back }) = self.0.may_write(Alike::Hello) else { return };
        let client = client.map(tracing::field::display);
        tracing::info!(client, may_command, held_back, next_held_back, "a client says hello");
    }

    /// The line of a `Command` call that carries `asked` and is refused with `answer`.
    pub fn refused(&self, machine: &Description, asked: &[proto::TargetValue], answer: &Answered) {
        let first = asked.first().and_then(|command| machine.target(&command.target));
        let may_write = self.0.may_write(Alike::Refused { first });
        let Some(HeldBack { before: held_back, next: next_held_back }) = may_write else { return };
        let rejection = answer.as_ref().ok().and_then(|answer| answer.get_ref().rejection.as_ref());
        // As the client is told it.
        let reason = match answer {
            Err(status) => Some(status.message()),
            Ok(_) => rejection.map(|rejection| rejection.explanation.as_str()),
        };
        let targets: Vec<&str> = asked.iter().map(|command| command.target.as_str()).collect();
        let rejected_target = rejection.and_then(|rejection| targets.get(rejection.command? as usize));
        let target = targets.join("; ");
        tracing::warn!(target, reason, rejected_target, held_back, next_held_back, "commands rejected");
    }
}
