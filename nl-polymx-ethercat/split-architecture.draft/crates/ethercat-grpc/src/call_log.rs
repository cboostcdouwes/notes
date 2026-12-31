//! The lines in the log about calls: who says hello and who follows readings, what is written to a
//! device outside the cycle, and what is refused. The front end writes the line of the commands
//! that are queued.

use crate::proto;
use crate::service::Answered;
use axum::extract::{Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use ethercat_frontend::{HeldBack, LogAllowances};
use ethercat_port::{Description, MailboxError, TargetId, Transfer};
use std::net::SocketAddr;
use std::sync::Arc;
use tonic::service::Routes;
use tonic::transport::server::TcpConnectInfo;
use tonic::{Code, Status};
use tracing::Instrument;

/// The lines that share one allowance.
#[derive(PartialEq, Eq, Hash)]
enum Alike {
    Hello,
    ReadingsRefused,
    Follows,
    FollowEnds,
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
    /// The line of a call that asks for readings and is refused.
    pub fn readings_refused(&self, client: Option<SocketAddr>, refusal: &Status) {
        let may_write = self.0.may_write(Alike::ReadingsRefused);
        let Some(HeldBack { before: held_back, next: next_held_back }) = may_write else { return };
        let (client, reason) = (client.map(tracing::field::display), refusal.message());
        tracing::warn!(client, reason, held_back, next_held_back, "readings refused");
    }

    /// The line of a client that follows this many targets. The line of the end is written when
    /// what this returns is dropped.
    pub fn follows(self: &Arc<Self>, client: Option<SocketAddr>, targets: usize) -> EndOfReadings {
        if let Some(HeldBack { before: held_back, next: next_held_back }) = self.0.may_write(Alike::Follows) {
            let client = client.map(tracing::field::display);
            tracing::info!(client, targets, held_back, next_held_back, "a client follows readings");
        }
        EndOfReadings { log: self.clone(), client, targets, because: EndOfReadings::CLIENT_LEFT }
    }
}

/// The end of the readings one client follows, whose line is written when this is dropped.
pub(crate) struct EndOfReadings {
    log: Arc<CallLog>,
    client: Option<SocketAddr>,
    targets: usize,
    pub because: &'static str,
}

impl EndOfReadings {
    /// What it is unless anything else is known: nothing but the drop tells of it.
    const CLIENT_LEFT: &str = "the client ended them or left";
    pub const SERVER_ENDS: &str = "the server is ending";
    pub const NOT_READ: &str = "too many were left unread";
    pub const REALTIME_PART_ENDED: &str = "the realtime part ended";
}

impl Drop for EndOfReadings {
    fn drop(&mut self) {
        let may_write = self.log.0.may_write(Alike::FollowEnds);
        let Some(HeldBack { before: held_back, next: next_held_back }) = may_write else { return };
        let EndOfReadings { targets, because, .. } = *self;
        let client = self.client.map(tracing::field::display);
        match because {
            EndOfReadings::NOT_READ => {
                tracing::warn!(client, targets, because, held_back, next_held_back, "followed readings end")
            }
            _ => tracing::info!(client, targets, because, held_back, next_held_back, "followed readings end"),
        }
    }
}

/// The line of one transfer with a device outside the cycle.
pub(crate) struct TransferLine {
    client: Option<SocketAddr>,
    /// The object or the register.
    of: String,
    /// What is written; `None` for a read.
    written: Option<String>,
}

fn hexadecimal(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ")
}

impl TransferLine {
    pub fn of(client: Option<SocketAddr>, transfer: &Transfer) -> TransferLine {
        let object = |index, sub| format!("object {index:#06X}:{sub:02X}");
        let register = |address| format!("register {address:#06X}");
        let (of, written) = match transfer {
            Transfer::ReadObject { index, sub } => (object(index, sub), None),
            Transfer::WriteObject { index, sub, data } => (object(index, sub), Some(hexadecimal(data))),
            Transfer::ReadRegisters { address, .. } => (register(address), None),
            Transfer::WriteRegisters { address, data } => (register(address), Some(hexadecimal(data))),
        };
        TransferLine { client, of, written }
    }

    /// Reads are at `debug`: they change nothing, and a program may repeat them without end.
    pub fn write(self, reply: &Result<Vec<u8>, MailboxError>) {
        let TransferLine { client, of, written } = self;
        let client = client.map(tracing::field::display);
        let problem = reply.as_ref().err().map(tracing::field::display);
        match written {
            None => {
                let read = reply.as_deref().ok().map(hexadecimal);
                tracing::debug!(client, of, read, problem, "read from a device for a client")
            }
            Some(written) if problem.is_some() => {
                tracing::warn!(client, of, written, problem, "not written to a device for a client")
            }
            Some(written) => tracing::info!(client, of, written, "written to a device for a client"),
        }
    }
}

/// The refused calls that share one allowance. `call` is `None` for all that the server does not
/// have, of which there is no end.
#[derive(PartialEq, Eq, Hash)]
struct RefusedCalls {
    code: i32,
    call: Option<String>,
}

/// The services of a machine, each line of whose calls tells the client and the call, with a line
/// for every call that is refused or not served.
pub(crate) fn logged(services: Routes) -> Routes {
    let refused = Arc::<LogAllowances<RefusedCalls>>::default();
    services.into_axum_router().layer(from_fn_with_state(refused, logged_call)).into()
}

async fn logged_call(
    State(refused): State<Arc<LogAllowances<RefusedCalls>>>,
    request: Request,
    next: Next,
) -> Response {
    let call = request.uri().path().trim_start_matches('/').to_owned();
    let client = request.extensions().get::<TcpConnectInfo>().and_then(TcpConnectInfo::remote_addr);
    // At the level that is always written, so that a warning has it where the log starts at
    // warnings.
    let span = tracing::error_span!("call", client = client.map(tracing::field::display), call);
    let answer = next.run(request).instrument(span.clone()).await;
    // A call that is refused at once has its status among the headers.
    if let Some(status) = Status::from_header_map(answer.headers()).filter(|status| status.code() != Code::Ok) {
        let call = (status.code() != Code::Unimplemented).then_some(call);
        if let Some(HeldBack { before: held_back, next: next_held_back }) =
            refused.may_write(RefusedCalls { code: status.code().into(), call })
        {
            let (code, reason) = (status.code(), status.message());
            span.in_scope(|| tracing::warn!(?code, reason, held_back, next_held_back, "call refused"));
        }
    }
    answer
}
