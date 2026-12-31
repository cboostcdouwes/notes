//! Sending a session's commands, and the status a refusal is answered with.

use super::machine::MachineOf005;
use super::session_metadata::refused;
use super::sessions::{Authority, Place, Receipt};
use ethercat_frontend::{NotQueued, QueuedCommands, explanation};
use ethercat_port::{AxisRefusal, CommandId, Description, Outcome, Reason, TargetId, Value};
use std::time::Instant;
use tonic::{Code, Status};
use tracing::Instrument;

/// The status 0.0.5's clients get for a refusal: 0.0.5's own code where it refuses for the same
/// reason, and FAILED_PRECONDITION where it has no such refusal. After CANCELLED,
/// DEADLINE_EXCEEDED, UNKNOWN, UNAVAILABLE, INTERNAL or DATA_LOSS its Python client takes the
/// command for one that may have been carried out, and sends no other until its session is
/// released: a refusal is never one of them.
pub(crate) fn refusal_status(reason: Reason, machine: &Description) -> Status {
    let code = match reason {
        Reason::OutOfRange | Reason::Axis(AxisRefusal::SpeedNotStated | AxisRefusal::AccelerationNotStated) => {
            Code::InvalidArgument
        }
        Reason::Axis(AxisRefusal::Busy) => Code::Aborted,
        _ => Code::FailedPrecondition,
    };
    Status::new(code, explanation(reason, machine))
}

/// The status 0.0.5's clients get where commands were not queued.
fn not_queued_status(why: NotQueued, machine: &Description) -> Status {
    match why {
        NotQueued::Rejected { reason, .. } => refusal_status(reason, machine),
        NotQueued::QueueFull => Status::resource_exhausted(why.to_string()),
        other => Status::unavailable(other.to_string()),
    }
}

impl MachineOf005 {
    /// Sends a session's commands together, as one group where they are several.
    pub(crate) async fn send(
        &self,
        authority: &Authority,
        commands: &[(TargetId, Value)],
    ) -> Result<QueuedCommands, Status> {
        // At the level that is always written, so that a warning has it where the log starts at
        // warnings. Around the sending alone: a line about another session, such as one that
        // expired, is not to be in it.
        let session = tracing::error_span!("0.0.5 session", generation = authority.generation);
        let queued = self.clients.send(commands).instrument(session).await;
        queued.map_err(|why| not_queued_status(why, self.clients.description()))
    }

    /// Waits until the devices have the commands.
    pub(crate) async fn applied(&self, queued: QueuedCommands) -> Result<CommandId, Status> {
        let id = queued.id;
        let ended = || Status::unavailable("the realtime part ended before the outcome was known");
        match queued.answer().await.ok_or_else(ended)?.outcome {
            Outcome::Applied => Ok(id),
            Outcome::Rejected(reason) => Err(refusal_status(reason, self.clients.description())),
        }
    }

    /// A sign of the session's client, before a command of its is looked at.
    pub(crate) fn renewed(&self, authority: &Authority) -> Result<(), Status> {
        self.sessions.renew(authority, Instant::now()).map(drop).map_err(refused)
    }

    /// Credits the session with what its command reached.
    pub(crate) fn credited(
        &self,
        authority: &Authority,
        places: &[Place],
        command: CommandId,
    ) -> Result<Receipt, Status> {
        let credited = self.sessions.credit(authority, places, command, Instant::now());
        // Not a refusal: the devices have the command.
        credited.map_err(|_| Status::unknown("the command was carried out, and its session ended meanwhile"))
    }

    /// Sends a session's commands together, waits until the devices have them and credits the
    /// session with `places`.
    pub(crate) async fn commanded(
        &self,
        authority: &Authority,
        places: &[Place],
        commands: &[(TargetId, Value)],
    ) -> Result<Receipt, Status> {
        self.renewed(authority)?;
        let command = self.applied(self.send(authority, commands).await?).await?;
        self.credited(authority, places, command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_port::FunctionInfo;
    use std::time::Duration;

    const BLOCKS: [&str; 2] = ["Interlock", "Guard"];

    fn machine() -> Description {
        Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::ZERO,
            targets: Vec::new(),
            devices: Vec::new(),
            functions: BLOCKS.map(|name| FunctionInfo { name: name.to_owned() }).into(),
            ring_mismatches: Vec::new(),
        }
    }

    #[test]
    fn a_refusal_by_a_function_block_names_the_block_to_a_client_of_0_0_5() {
        let refused = refusal_status(Reason::Refused { function: 1, why: "not now" }, &machine());
        assert_eq!(refused.code(), Code::FailedPrecondition);
        assert!(refused.message().contains(BLOCKS[1]), "{}", refused.message());
    }

    #[test]
    fn a_refusal_that_0_0_5_has_too_has_the_status_code_it_has_there() {
        for (reason, code) in [
            (Reason::OutOfRange, Code::InvalidArgument),
            (Reason::Axis(AxisRefusal::SpeedNotStated), Code::InvalidArgument),
            (Reason::Axis(AxisRefusal::AccelerationNotStated), Code::InvalidArgument),
            (Reason::Axis(AxisRefusal::Busy), Code::Aborted),
            (Reason::Axis(AxisRefusal::NotHomed), Code::FailedPrecondition),
        ] {
            assert_eq!(refusal_status(reason, &machine()).code(), code, "{reason:?}");
        }
        assert_eq!(not_queued_status(NotQueued::QueueFull, &machine()).code(), Code::ResourceExhausted);
    }

    #[test]
    fn no_refusal_makes_a_client_of_0_0_5_uncertain_whether_the_command_was_carried_out() {
        let uncertain =
            [Code::Cancelled, Code::DeadlineExceeded, Code::Unknown, Code::Unavailable, Code::Internal, Code::DataLoss];
        let axis = AxisRefusal::ALL.iter().map(|refusal| Reason::Axis(*refusal));
        for reason in Reason::ONE_OF_EACH.into_iter().chain(axis) {
            let code = refusal_status(reason, &machine()).code();
            assert!(code != Code::Ok && !uncertain.contains(&code), "{reason:?}: {code:?}");
        }
    }
}
