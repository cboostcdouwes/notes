//! The calls of the interface. Each `Command` waits for its own answer and each `Follow` has
//! readings of its own, so one caller's unread readings or pending answer never hold up another's.

use crate::call_log::{CallLog, EndOfReadings, TransferLine};
use crate::convert::{self, NotACommand};
use crate::proto::machine_server::{Machine, MachineServer};
use crate::{proto, version};
use derive_setters::Setters;
use ethercat_frontend::{Clients, NotQueued, Told};
use ethercat_port::{Mailbox, MailboxError, TargetId, Transfer, Value};
use futures_util::future::{self, Either};
use futures_util::stream::{self, Stream};
use std::net::SocketAddr;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, watch};
use tonic::{Request, Response, Status};
use tracing::Instrument;

/// The call metadata that carries the version of the interface a client was written for.
pub const VERSION_KEY: &str = "x-api-semver";

/// What a `Command` call is answered with.
pub(crate) type Answered = Result<Response<proto::Outcome>, Status>;

/// What a machine's `main` decides about its gRPC service.
#[derive(Debug, Clone, Default, PartialEq, Eq, Setters)]
#[non_exhaustive]
pub struct ServiceOptions {
    /// The server is started for debugging: clients may read and write the objects of the
    /// devices' dictionaries and the registers of their EtherCAT controllers. Off, the four
    /// calls are refused.
    pub object_access: bool,
}

/// The interface's service over one machine's front end.
pub struct MachineService {
    clients: Clients,
    options: ServiceOptions,
    /// True once the server that serves this is ending: every `Follow` call then ends.
    ending: Arc<watch::Sender<bool>>,
    log: Arc<CallLog>,
}

/// The service to add to a tonic server, on whatever that server listens on. Its `Follow`
/// calls end when their callers end them; a server that is to end them itself is [`serve`].
///
/// [`serve`]: crate::serve
pub fn service(clients: Clients, options: ServiceOptions) -> MachineServer<MachineService> {
    ending_service(clients, options).0
}

/// The service, with the means to tell it that its server is ending: setting it to true ends
/// every `Follow` call, which a caller would otherwise keep open for as long as it likes.
pub(crate) fn ending_service(
    clients: Clients,
    options: ServiceOptions,
) -> (MachineServer<MachineService>, Arc<watch::Sender<bool>>) {
    let ending = Arc::new(watch::Sender::new(false));
    let service = MachineService { clients, options, ending: ending.clone(), log: Arc::default() };
    (MachineServer::new(service), ending)
}

/// Completes when the server is ending. Never, where nothing can say so any more.
async fn server_is_ending(ending: &mut watch::Receiver<bool>) {
    if ending.wait_for(|ending| *ending).await.is_err() {
        std::future::pending::<()>().await;
    }
}

fn may_command<T>(request: &Request<T>) -> bool {
    let stated = request.metadata().get(VERSION_KEY).and_then(|version| version.to_str().ok());
    stated.is_some_and(|client| version::compatible(client, version::current()))
}

/// Refuses a call that changes something unless its caller's version may command.
fn commanding<T>(request: &Request<T>) -> Result<(), Status> {
    match may_command(request) {
        true => Ok(()),
        false => Err(Status::failed_precondition(format!(
            "this call needs `{VERSION_KEY}` with a version compatible with the server's {}",
            version::current()
        ))),
    }
}

/// One transfer by the mailbox thread, waited for without a thread: the call is woken by the
/// reply.
async fn transferred(mailbox: &Mailbox, device: u16, transfer: Transfer) -> Result<Vec<u8>, MailboxError> {
    let (answered, answer) = oneshot::channel();
    // A call that was cancelled meanwhile has no reader for the reply.
    let answered = move |reply| drop(answered.send(reply));
    mailbox.transfer(device, transfer, Box::new(answered))?;
    // Without a reply the mailbox thread has ended.
    answer.await.unwrap_or(Err(MailboxError::Closed))
}

fn device_reply(transferred: Result<Vec<u8>, MailboxError>) -> Response<proto::DeviceReply> {
    use proto::device_reply::Is;
    let is = match transferred {
        Ok(data) => Is::Data(data),
        Err(MailboxError::Abort(code)) => Is::Abort(code),
        Err(other) => Is::Failure(other.to_string()),
    };
    Response::new(proto::DeviceReply { is: Some(is) })
}

fn not_queued(rejection: proto::Rejection) -> Response<proto::Outcome> {
    Response::new(convert::not_queued(rejection))
}

impl MachineService {
    fn target(&self, name: &str) -> Result<TargetId, Status> {
        let found = self.clients.description().target(name);
        found.ok_or_else(|| Status::not_found(format!("the machine has no target named {name}")))
    }

    /// The targets a call of `client` asks the readings of.
    fn read_targets(&self, client: Option<SocketAddr>, names: &[String]) -> Result<Vec<TargetId>, Status> {
        let targets = names.iter().map(|name| self.target(name)).collect::<Result<_, Status>>();
        targets.inspect_err(|refusal| self.log.readings_refused(client, refusal))
    }

    /// Carries out one transfer for `client`, with its line in the log.
    async fn device_reply(
        &self,
        client: Option<SocketAddr>,
        device: u16,
        transfer: Transfer,
    ) -> Response<proto::DeviceReply> {
        let model = self.clients.description().devices.get(usize::from(device)).map(|device| device.name.as_str());
        // At the level that is always written, so that a warning has it where the log starts at
        // warnings.
        let span = tracing::error_span!("device", position = device, model);
        let line = TransferLine::of(client, &transfer);
        let reply = transferred(self.clients.mailbox(), device, transfer).await;
        span.in_scope(|| line.write(&reply));
        device_reply(reply)
    }

    /// Refuses a call that reads or writes a device outside the cycle, unless the server is
    /// started for debugging.
    fn for_debugging(&self) -> Result<(), Status> {
        match self.options.object_access {
            true => Ok(()),
            false => Err(Status::permission_denied("this server is not started for debugging")),
        }
    }

    /// The address of an object, for a server that gives access to them.
    fn object(&self, device: u32, index: u32, subindex: u32) -> Result<(u16, u16, u8), Status> {
        self.for_debugging()?;
        let address = (u16::try_from(device), u16::try_from(index), u8::try_from(subindex));
        match address {
            (Ok(device), Ok(index), Ok(subindex)) => Ok((device, index, subindex)),
            _ => Err(Status::invalid_argument("no object has that device, index or subindex")),
        }
    }

    /// The device and the address of a register, for a server that gives access to them.
    fn register(&self, device: u32, address: u32) -> Result<(u16, u16), Status> {
        self.for_debugging()?;
        match (u16::try_from(device), u16::try_from(address)) {
            (Ok(device), Ok(address)) => Ok((device, address)),
            _ => Err(Status::invalid_argument("no register has that device or address")),
        }
    }

    /// The commands a call carries, every one checked. The error is the answer to a call that is
    /// refused before any is queued.
    fn commands_of(&self, request: &Request<proto::Commands>) -> Result<Vec<(TargetId, Value)>, Answered> {
        commanding(request).map_err(Err)?;
        let asked = &request.get_ref().commands;
        // The queue never has room for so many, so none of them is looked at.
        if asked.len() > self.clients.most_commands_together() {
            return Err(Ok(not_queued(convert::queue_full())));
        }
        let mut commands = Vec::new();
        for (at, command) in asked.iter().enumerate() {
            let target = self.target(&command.target).map_err(Err)?;
            match convert::command_value(command.value) {
                Ok(value) => commands.push((target, value)),
                Err(NotACommand::Rejected(reason)) => {
                    let rejection = convert::rejection(reason, Some(at), self.clients.description());
                    return Err(Ok(not_queued(rejection)));
                }
                Err(NotACommand::Malformed(field)) => {
                    let problem = format!("the command to {} has no valid `{field}`", command.target);
                    return Err(Err(Status::invalid_argument(problem)));
                }
            }
        }
        match commands.is_empty() {
            true => Err(Err(Status::invalid_argument("the call carries no command"))),
            false => Ok(commands),
        }
    }

    /// Sends the commands of a call to the machine and waits for what comes of them.
    async fn carry_out(&self, request: Request<proto::Commands>) -> Answered {
        let machine = self.clients.description();
        let commands = match self.commands_of(&request) {
            Ok(commands) => commands,
            Err(answer) => {
                let asked = &request.get_ref().commands;
                // Of a call with more than can be sent its line names the first ones.
                let named = &asked[..asked.len().min(self.clients.most_commands_together())];
                self.log.refused(machine, named, &answer);
                return answer;
            }
        };
        let queued = match self.clients.send(&commands).await {
            Ok(queued) => queued,
            Err(NotQueued::Rejected { reason, command }) => {
                return Ok(not_queued(convert::rejection(reason, Some(command), machine)));
            }
            Err(NotQueued::QueueFull) => return Ok(not_queued(convert::queue_full())),
            // The realtime part ended, or the front end has a reason this interface has no
            // message for.
            Err(other) => return Err(Status::unavailable(other.to_string())),
        };
        // From here the commands are in the queue: a caller that leaves cancels nothing.
        let ended = || Status::unavailable("the realtime part ended before the outcome was known");
        let answer = queued.answer().await.ok_or_else(ended)?;
        Ok(Response::new(convert::outcome(answer, machine)))
    }
}

#[tonic::async_trait]
impl Machine for MachineService {
    async fn describe(&self, _: Request<proto::DescribeRequest>) -> Result<Response<proto::Description>, Status> {
        let description = self.clients.description();
        let object_access = self.options.object_access;
        let group = |target| self.clients.display_group(target).map(str::to_owned);
        Ok(Response::new(convert::description(description, version::current(), object_access, group)))
    }

    async fn hello(&self, request: Request<proto::HelloRequest>) -> Result<Response<proto::Welcome>, Status> {
        let may_command = may_command(&request);
        self.log.hello(request.remote_addr(), may_command);
        Ok(Response::new(proto::Welcome { interface_version: version::current().to_owned(), may_command }))
    }

    async fn command(&self, request: Request<proto::Commands>) -> Result<Response<proto::Outcome>, Status> {
        // At the level that is always written, so that a warning has it where the log starts at
        // warnings.
        let call = tracing::error_span!("command", client = request.remote_addr().map(tracing::field::display));
        self.carry_out(request).instrument(call).await
    }

    async fn read(&self, request: Request<proto::TargetNames>) -> Result<Response<proto::Readings>, Status> {
        let client = request.remote_addr();
        let names = request.into_inner().targets;
        let (period, readings) = self.clients.readings(&self.read_targets(client, &names)?);
        let told = |(target, reading): (String, Option<ethercat_port::Reading>)| {
            let reading = reading.ok_or_else(|| Status::internal(format!("{target} has no reading")))?;
            Ok(proto::Told { target, reading: Some(convert::reading(reading)), period })
        };
        let readings = names.into_iter().zip(readings).map(told);
        Ok(Response::new(proto::Readings { readings: readings.collect::<Result<_, Status>>()? }))
    }

    type FollowStream = Pin<Box<dyn Stream<Item = Result<proto::Told, Status>> + Send>>;

    async fn follow(&self, request: Request<proto::FollowRequest>) -> Result<Response<Self::FollowStream>, Status> {
        let client = request.remote_addr();
        let asked = request.into_inner();
        if asked.targets.is_empty() {
            return Err(Status::invalid_argument("the call names no target"));
        }
        let targets = self.read_targets(client, &asked.targets)?;
        let followed = self.clients.follow(&targets, Duration::from_millis(asked.at_most_every_ms.into()));
        let description = self.clients.description().clone();
        let ending = self.ending.subscribe();
        let end = self.log.follows(client, targets.len());
        // The stream is polled only while its caller reads, so a caller that does not read
        // leaves its readings unread, and the pump ends them. The caller that ends the call
        // drops the stream and with it the follow.
        let told = stream::unfold(Some((followed, ending, end)), move |following| {
            let description = description.clone();
            async move {
                let (mut followed, mut ending, mut end) = following?;
                let next = {
                    let told = pin!(followed.next());
                    let server_ends = pin!(server_is_ending(&mut ending));
                    match future::select(told, server_ends).await {
                        Either::Left((told, _)) => told,
                        Either::Right(((), _)) => {
                            end.because = EndOfReadings::SERVER_ENDS;
                            return Some((Err(Status::unavailable(end.because)), None));
                        }
                    }
                };
                let Some(Told { target, reading, period }) = next else {
                    end.because = match followed.fell_behind() {
                        true => EndOfReadings::NOT_READ,
                        false => EndOfReadings::REALTIME_PART_ENDED,
                    };
                    return Some((Err(Status::aborted(end.because)), None));
                };
                let target = description.targets[usize::from(target)].name.clone();
                let told = proto::Told { target, reading: Some(convert::reading(reading)), period };
                Some((Ok(told), Some((followed, ending, end))))
            }
        });
        Ok(Response::new(Box::pin(told)))
    }

    async fn read_object(
        &self,
        request: Request<proto::ObjectRequest>,
    ) -> Result<Response<proto::DeviceReply>, Status> {
        let client = request.remote_addr();
        let of = request.into_inner();
        let (device, index, sub) = self.object(of.device, of.index, of.subindex)?;
        let read = Transfer::ReadObject { index, sub };
        Ok(self.device_reply(client, device, read).await)
    }

    async fn write_object(&self, request: Request<proto::ObjectWrite>) -> Result<Response<proto::DeviceReply>, Status> {
        commanding(&request)?;
        let client = request.remote_addr();
        let of = request.into_inner();
        let (device, index, sub) = self.object(of.device, of.index, of.subindex)?;
        let write = Transfer::WriteObject { index, sub, data: of.data };
        Ok(self.device_reply(client, device, write).await)
    }

    async fn read_register(
        &self,
        request: Request<proto::RegisterRequest>,
    ) -> Result<Response<proto::DeviceReply>, Status> {
        let client = request.remote_addr();
        let of = request.into_inner();
        let (device, address) = self.register(of.device, of.address)?;
        let bytes = usize::try_from(of.bytes).map_err(|_| Status::invalid_argument("no register is that long"))?;
        let read = Transfer::ReadRegisters { address, bytes };
        Ok(self.device_reply(client, device, read).await)
    }

    async fn write_register(
        &self,
        request: Request<proto::RegisterWrite>,
    ) -> Result<Response<proto::DeviceReply>, Status> {
        commanding(&request)?;
        let client = request.remote_addr();
        let of = request.into_inner();
        let (device, address) = self.register(of.device, of.address)?;
        let write = Transfer::WriteRegisters { address, data: of.data };
        Ok(self.device_reply(client, device, write).await)
    }
}
