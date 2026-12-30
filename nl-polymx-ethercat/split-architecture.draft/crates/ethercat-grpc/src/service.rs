//! The calls of the interface. Each `Command` and each `Follow` is a client of the pump of its
//! own, so one caller's unread readings or pending outcome never hold up another's.

use crate::call_log::CallLog;
use crate::convert::{self, NotACommand};
use crate::proto::machine_server::{Machine, MachineServer};
use crate::{proto, version};
use derive_setters::Setters;
use ethercat_frontend::{Clients, Message, NotGiven};
use ethercat_port::{Mailbox, MailboxError, TargetId, Transfer};
use futures_util::future::{self, Either};
use futures_util::stream::{self, Stream};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, watch};
use tonic::{Request, Response, Status};

/// The call metadata that carries the version of the interface a client was written for.
pub const VERSION_KEY: &str = "x-api-semver";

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
    log: CallLog,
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
    let service = MachineService { clients, options, ending: ending.clone(), log: CallLog::default() };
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

/// The answer for commands that were not given. `rejected_command` is the place of the
/// command a rejection is for.
fn not_given(why: proto::not_given::Why, rejected_command: Option<usize>) -> Response<proto::Outcomes> {
    let not_given = proto::NotGiven { why: Some(why) };
    Response::new(proto::Outcomes {
        is: Some(proto::outcomes::Is::NotGiven(not_given)),
        period: 0,
        rejected_command: rejected_command.map(place),
    })
}

/// A command's place in its call, as the answer carries it. No call holds more commands than
/// the number has room for.
fn place(command: usize) -> u32 {
    u32::try_from(command).unwrap_or(u32::MAX)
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

fn object_reply(transferred: Result<Vec<u8>, MailboxError>) -> Response<proto::ObjectReply> {
    let is = match transferred {
        Ok(data) => proto::object_reply::Is::Data(data),
        Err(MailboxError::Abort(code)) => proto::object_reply::Is::Abort(code),
        Err(other) => proto::object_reply::Is::Failure(other.to_string()),
    };
    Response::new(proto::ObjectReply { is: Some(is) })
}

fn register_reply(transferred: Result<Vec<u8>, MailboxError>) -> Response<proto::RegisterReply> {
    let is = match transferred {
        Ok(data) => proto::register_reply::Is::Data(data),
        Err(error) => proto::register_reply::Is::Failure(error.to_string()),
    };
    Response::new(proto::RegisterReply { is: Some(is) })
}

impl MachineService {
    fn target(&self, name: &str) -> Result<TargetId, Status> {
        let found = self.clients.description().target(name);
        found.ok_or_else(|| Status::not_found(format!("the machine has no target named {name}")))
    }

    /// Every target of a call. A call that names more than the machine has names some twice,
    /// and looking up a list without a bound keeps the other clients waiting.
    fn targets(&self, names: &[String]) -> Result<Vec<TargetId>, Status> {
        let all = self.clients.description().targets.len();
        if names.len() > all {
            let many = format!("the call names {} targets and the machine has {all}", names.len());
            return Err(Status::invalid_argument(many));
        }
        names.iter().map(|name| self.target(name)).collect()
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

    /// Gives the commands of a call to the machine and waits for what comes of them.
    async fn carry_out(&self, request: Request<proto::Commands>) -> Result<Response<proto::Outcomes>, Status> {
        use proto::not_given::Why;
        commanding(&request)?;
        let machine = self.clients.description().clone();
        let refused = |reason, command| {
            Ok(not_given(Why::Rejected(convert::rejection(reason, &machine)), Some(command)))
        };
        let asked = request.into_inner().commands;
        // The queue never has room for so many, so none of them is looked at.
        if asked.len() > self.clients.most_commands_together() {
            return Ok(not_given(Why::QueueFull(proto::Nothing {}), None));
        }
        // Every command is checked before any is given.
        let mut commands = Vec::new();
        for (at, command) in asked.into_iter().enumerate() {
            let target = self.target(&command.target)?;
            match convert::command_value(command.value) {
                Ok(value) => commands.push((target, value)),
                Err(NotACommand::Rejected(reason)) => return refused(reason, at),
                Err(NotACommand::Malformed(field)) => {
                    let problem = format!("the command to {} has no valid `{field}`", command.target);
                    return Err(Status::invalid_argument(problem));
                }
            }
        }
        let mut client = self.clients.client();
        let given = match commands.as_slice() {
            [] => return Err(Status::invalid_argument("the call carries no command")),
            [(target, value)] => client.command(*target, *value).await,
            together => client.command_all(together).await,
        };
        let of = match given {
            Ok(id) => id,
            Err(NotGiven::Rejected { reason, command }) => return refused(reason, command),
            Err(NotGiven::QueueFull) => return Ok(not_given(Why::QueueFull(proto::Nothing {}), None)),
            // This call's client is read below and so is not disconnected: the realtime part
            // ended, or the front end has a reason this interface has no message for.
            Err(other) => return Err(Status::unavailable(other.to_string())),
        };
        // From here the commands are in the queue. A caller that leaves drops this client,
        // which cancels nothing.
        loop {
            match client.next().await {
                Some(Message::Outcome { id, outcome, period, rejected_command }) if id == of => {
                    return Ok(Response::new(proto::Outcomes {
                        is: Some(proto::outcomes::Is::Outcome(convert::outcome(outcome, &machine))),
                        period,
                        rejected_command: rejected_command.map(place),
                    }));
                }
                Some(_) => {}
                None => {
                    let ended = "the realtime part ended before the outcome was known";
                    return Err(Status::unavailable(ended));
                }
            }
        }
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

    async fn command(&self, request: Request<proto::Commands>) -> Result<Response<proto::Outcomes>, Status> {
        let asked = &request.get_ref().commands;
        // A call with more is refused whole, and its line then names the first ones.
        let named = &asked[..asked.len().min(self.clients.most_commands_together())];
        let line = self.log.commands(self.clients.description(), request.remote_addr(), named);
        let answer = self.carry_out(request).await;
        line.answered(&answer);
        answer
    }

    async fn read(&self, request: Request<proto::TargetNames>) -> Result<Response<proto::Readings>, Status> {
        let names = request.into_inner().targets;
        let (period, readings) = self.clients.readings(&self.targets(&names)?);
        let told = |(target, reading): (String, Option<ethercat_port::Reading>)| {
            let reading = reading.ok_or_else(|| Status::internal(format!("{target} has no reading")))?;
            Ok(proto::Told { target, reading: Some(convert::reading(reading)), period })
        };
        let readings = names.into_iter().zip(readings).map(told);
        Ok(Response::new(proto::Readings { readings: readings.collect::<Result<_, Status>>()? }))
    }

    type FollowStream = Pin<Box<dyn Stream<Item = Result<proto::Told, Status>> + Send>>;

    async fn follow(&self, request: Request<proto::FollowRequest>) -> Result<Response<Self::FollowStream>, Status> {
        let asked = request.into_inner();
        if asked.targets.is_empty() {
            return Err(Status::invalid_argument("the call names no target"));
        }
        let targets = self.targets(&asked.targets)?;
        let client = self.clients.client();
        let at_most_every = Duration::from_millis(asked.at_most_every_ms.into());
        for target in targets {
            client.follow(target, at_most_every);
        }
        let description = self.clients.description().clone();
        let ending = self.ending.subscribe();
        // The stream is polled only while its caller reads, so a caller that does not read
        // leaves this client's messages unread, and the pump disconnects it. The caller that
        // ends the call drops the stream and with it the client.
        let told = stream::unfold(Some((client, ending)), move |following| {
            let description = description.clone();
            async move {
                let (mut client, mut ending) = following?;
                loop {
                    let next = {
                        let message = pin!(client.next());
                        let server_ends = pin!(server_is_ending(&mut ending));
                        match future::select(message, server_ends).await {
                            Either::Left((message, _)) => message,
                            Either::Right(((), _)) => {
                                let ended = Status::unavailable("the server is ending");
                                return Some((Err(ended), None));
                            }
                        }
                    };
                    match next {
                        Some(Message::Reading { target, reading, period }) => {
                            let told = proto::Told {
                                target: description.targets[usize::from(target)].name.clone(),
                                reading: Some(convert::reading(reading)),
                                period,
                            };
                            return Some((Ok(told), Some((client, ending))));
                        }
                        // This client gives no command, so no outcome comes for it.
                        Some(_) => {}
                        None => {
                            let ended = "ended by the server: the readings were not read, or the realtime part ended";
                            return Some((Err(Status::aborted(ended)), None));
                        }
                    }
                }
            }
        });
        Ok(Response::new(Box::pin(told)))
    }

    async fn read_object(&self, request: Request<proto::ObjectRequest>) -> Result<Response<proto::ObjectReply>, Status> {
        let of = request.into_inner();
        let (device, index, sub) = self.object(of.device, of.index, of.subindex)?;
        let read = Transfer::ReadObject { index, sub };
        Ok(object_reply(transferred(self.clients.mailbox(), device, read).await))
    }

    async fn write_object(&self, request: Request<proto::ObjectWrite>) -> Result<Response<proto::ObjectReply>, Status> {
        commanding(&request)?;
        let of = request.into_inner();
        let (device, index, sub) = self.object(of.device, of.index, of.subindex)?;
        let write = Transfer::WriteObject { index, sub, data: of.data };
        Ok(object_reply(transferred(self.clients.mailbox(), device, write).await))
    }

    async fn read_register(&self, request: Request<proto::RegisterRequest>) -> Result<Response<proto::RegisterReply>, Status> {
        let of = request.into_inner();
        let (device, address) = self.register(of.device, of.address)?;
        let bytes = usize::try_from(of.bytes).map_err(|_| Status::invalid_argument("no register is that long"))?;
        let read = Transfer::ReadRegisters { address, bytes };
        Ok(register_reply(transferred(self.clients.mailbox(), device, read).await))
    }

    async fn write_register(&self, request: Request<proto::RegisterWrite>) -> Result<Response<proto::RegisterReply>, Status> {
        commanding(&request)?;
        let of = request.into_inner();
        let (device, address) = self.register(of.device, of.address)?;
        let write = Transfer::WriteRegisters { address, data: of.data };
        Ok(register_reply(transferred(self.clients.mailbox(), device, write).await))
    }
}
