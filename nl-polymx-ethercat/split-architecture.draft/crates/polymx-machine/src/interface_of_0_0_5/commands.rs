//! Giving a session's commands, and the status a refusal is answered with.

use super::machine::MachineOf005;
use super::session_metadata::refused;
use super::sessions::{Authority, Place, Receipt};
use ethercat_frontend::{Client, Message, NotGiven};
use ethercat_port::{AxisRefusal, CommandId, Description, FunctionId, NotReached, Outcome, Reason, TargetId, Value};
use std::time::Instant;
use tonic::Status;

/// The status 0.0.5's clients get for a refusal: 0.0.5's own code where it refuses for the same
/// reason, and FAILED_PRECONDITION where it has no such refusal. After CANCELLED,
/// DEADLINE_EXCEEDED, UNKNOWN, UNAVAILABLE, INTERNAL or DATA_LOSS its Python client takes the
/// command for one that may have been carried out, and gives no other until its session is
/// released: a refusal is never one of them.
pub(super) fn refusal_status(reason: Reason, machine: &Description) -> Status {
    let by_function = |function: FunctionId, why: &str| {
        let function = machine.functions.get(usize::from(function));
        let name = function.map_or("a function block", |function| function.name.as_str());
        Status::failed_precondition(format!("{name}: {why}"))
    };
    match reason {
        Reason::OutOfRange => Status::invalid_argument("a value of the command is out of range"),
        Reason::Axis(AxisRefusal::SpeedNotStated | AxisRefusal::AccelerationNotStated) => {
            Status::invalid_argument("a move needs a speed and an acceleration above zero")
        }
        Reason::Axis(AxisRefusal::Busy) => Status::aborted("the axis is already homing or moving"),
        Reason::Axis(refusal) => Status::failed_precondition(match refusal {
            AxisRefusal::NotEnabled => "the axis's power stage is off",
            AxisRefusal::NotHomed => "the axis has not been homed",
            AxisRefusal::Faulted => "the drive is in a fault",
            AxisRefusal::NotFaulted => "the drive has no fault to reset",
            AxisRefusal::NoMove => "no move is under way",
            AxisRefusal::NotHeld => "no move is held",
            AxisRefusal::SafeTorqueOff => {
                "the drive's safe-torque-off input is open: release the E-stop and reset the safety circuit"
            }
            _ => "the axis does not take this command now",
        }),
        Reason::Refused { function, why } => by_function(function, why),
        Reason::DevicesNotReached(NotReached::AskedFor(function)) => {
            by_function(function, "it holds the machine in its start state")
        }
        Reason::DevicesNotReached(cause) => Status::failed_precondition(match cause {
            NotReached::RingMismatch => "the ring is not the one the machine file describes",
            NotReached::ServerEnds => "the server is ending",
            _ => "the server is not exchanging data with the devices",
        }),
        Reason::Device(why) => Status::failed_precondition(why),
        other => Status::failed_precondition(format!("the machine refused the command: {other:?}")),
    }
}

/// Commands that are in the queue, with the client their outcome comes to.
pub(super) struct GivenCommands {
    client: Client,
    pub id: CommandId,
}

impl GivenCommands {
    /// Waits until the devices have the commands.
    pub async fn applied(mut self) -> Result<CommandId, Status> {
        loop {
            match self.client.next().await {
                Some(Message::Outcome { id, outcome, .. }) if id == self.id => {
                    return match outcome {
                        Outcome::Applied => Ok(id),
                        Outcome::Rejected(reason) => Err(refusal_status(reason, self.client.description())),
                    };
                }
                Some(_) => {}
                None => return Err(Status::unavailable("the realtime part ended before the outcome was known")),
            }
        }
    }
}

impl MachineOf005 {
    /// Gives commands together, as one group where they are several.
    pub(super) async fn give(&self, commands: &[(TargetId, Value)]) -> Result<GivenCommands, Status> {
        let client = self.clients.client();
        let given = match commands {
            [(target, value)] => client.command(*target, *value).await,
            together => client.command_all(together).await,
        };
        match given {
            Ok(id) => Ok(GivenCommands { client, id }),
            Err(NotGiven::Rejected { reason, .. }) => Err(refusal_status(reason, self.clients.description())),
            Err(NotGiven::QueueFull) => Err(Status::resource_exhausted("the command queue stayed full")),
            Err(other) => Err(Status::unavailable(other.to_string())),
        }
    }

    /// A sign of the session's client, before a command of its is looked at.
    pub(super) fn renewed(&self, authority: &Authority) -> Result<(), Status> {
        self.sessions.renew(authority, Instant::now()).map(drop).map_err(refused)
    }

    /// Credits the session with what its command reached.
    pub(super) fn credited(
        &self,
        authority: &Authority,
        places: &[Place],
        command: CommandId,
    ) -> Result<Receipt, Status> {
        let credited = self.sessions.credit(authority, places, command, Instant::now());
        // Not a refusal: the devices have the command.
        credited.map_err(|_| Status::unknown("the command was carried out, and its session ended meanwhile"))
    }

    /// Gives a session's commands together, waits until the devices have them and credits the
    /// session with `places`.
    pub(super) async fn commanded(
        &self,
        authority: &Authority,
        places: &[Place],
        commands: &[(TargetId, Value)],
    ) -> Result<Receipt, Status> {
        self.renewed(authority)?;
        let command = self.give(commands).await?.applied().await?;
        self.credited(authority, places, command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tonic::Code;

    fn machine() -> Description {
        Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::ZERO,
            targets: Vec::new(),
            devices: Vec::new(),
            functions: Vec::new(),
            ring_mismatches: Vec::new(),
        }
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
