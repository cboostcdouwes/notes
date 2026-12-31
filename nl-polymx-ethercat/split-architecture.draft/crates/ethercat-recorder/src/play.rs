//! The interface, served from a recording.

use crate::clock::{Clock, Control, Moment};
use crate::recording::Recording;
use crate::ring_lines::{RingFollower, RingLines};
use ethercat_grpc::proto::machine_server::{Machine, MachineServer};
use ethercat_grpc::proto::{
    Commands, DescribeRequest, Description, DeviceReply, FollowRequest, HelloRequest, ObjectRequest, ObjectWrite,
    Outcome, Reading, Readings, Reason, RegisterRequest, RegisterWrite, Rejection, TargetNames, TargetValue, Told,
    Welcome, rejection::Why, value::Is,
};
use ethercat_grpc::{VERSION_KEY, version};
use futures_util::{Stream, StreamExt, stream};
use std::hash::{BuildHasher, DefaultHasher, Hash, Hasher, RandomState};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::time::timeout;
use tonic::transport::Server;
use tonic::transport::server::TcpIncoming;
use tonic::{Request, Response, Status};

/// How often a client that follows is told what was played.
const TOLD_EVERY: Duration = Duration::from_millis(10);

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PlayError {
    #[error("the recorded machine has a target {0} itself")]
    NameTaken(&'static str),
    #[error("the recorded machine states no period")]
    NoPeriod,
    #[error("the recording of the ring is of another start of the server")]
    OtherStart,
    #[error("the recording cannot be served: {0}")]
    Serving(#[from] tonic::transport::Error),
    #[error("the listening socket cannot be used: {0}")]
    Listener(Box<dyn std::error::Error + Send + Sync>),
}

/// Serves the recording on `listener` as the machine it is of, from its start on. With a recording of the
/// ring from the same start of the server, it prints the ring's lines as the playback passes them.
pub async fn play(recording: Recording, ring: Option<RingLines>, listener: TcpListener) -> Result<(), PlayError> {
    if ring.as_ref().is_some_and(|ring| ring.boot_id() != Some(recording.description.boot_id)) {
        return Err(PlayError::OtherStart);
    }
    let playback = Playback::new(recording, Instant::now())?;
    let connections = TcpIncoming::from_listener(listener, true, None).map_err(PlayError::Listener)?;
    if let Some(ring) = ring {
        tokio::spawn(print_ring(RingFollower::new(ring), playback.clock.subscribe()));
    }
    let service = MachineServer::new(Service(Arc::new(playback)));
    Ok(Server::builder().add_service(service).serve_with_incoming(connections).await?)
}

async fn print_ring(mut ring: RingFollower, mut clock: watch::Receiver<Clock>) {
    loop {
        let moment = clock.borrow_and_update().moment(Instant::now());
        for line in ring.due(&moment) {
            println!("{line}");
        }
        // Late is no error: the playback went on by itself.
        let _ = timeout(TOLD_EVERY, clock.changed()).await;
    }
}

/// A target of the playback: one of the recording by its place there, or a control.
#[derive(Debug, Clone, Copy)]
enum Played {
    Recorded(usize),
    Control(Control),
}

pub(crate) struct Playback {
    pub(crate) recording: Recording,
    pub(crate) description: Description,
    pub(crate) clock: watch::Sender<Clock>,
}

impl Playback {
    pub(crate) fn new(recording: Recording, now: Instant) -> Result<Playback, PlayError> {
        let recorded = &recording.description;
        let has = |control: &Control| recorded.targets.iter().any(|target| target.name == control.name());
        if let Some(control) = Control::ALL.into_iter().find(has) {
            return Err(PlayError::NameTaken(control.name()));
        }
        if recorded.period_us == 0 {
            return Err(PlayError::NoPeriod);
        }
        let period = Duration::from_micros(recorded.period_us);
        let clock = Clock::new((recording.start, recording.end), period, now);
        let controls = Control::ALL.map(|control| clock.described(control));
        let mut fingerprint = DefaultHasher::new();
        (recorded.fingerprint, Control::ALL.map(Control::name)).hash(&mut fingerprint);
        let description = Description {
            machine: format!("{} (recording)", recorded.machine),
            // This program's own: a client that sees another one forgets the periods it was told.
            boot_id: RandomState::new().hash_one(recorded.boot_id),
            fingerprint: fingerprint.finish(),
            interface_version: version::current().to_owned(),
            targets: recorded.targets.iter().cloned().chain(controls).collect(),
            object_access: false,
            ..recorded.clone()
        };
        Ok(Playback { recording, description, clock: watch::Sender::new(clock) })
    }

    fn target(&self, name: &str) -> Result<Played, Status> {
        if let Some(control) = Control::ALL.into_iter().find(|control| control.name() == name) {
            return Ok(Played::Control(control));
        }
        let place = self.recording.description.targets.iter().position(|target| target.name == name);
        place.map(Played::Recorded).ok_or_else(|| Status::not_found(format!("the recording has no target {name}")))
    }

    fn targets(&self, names: &[String]) -> Result<Vec<Played>, Status> {
        names.iter().map(|name| self.target(name)).collect()
    }

    fn told(&self, target: Played, period: u64, reading: Reading) -> Told {
        let name = match target {
            Played::Recorded(place) => &self.recording.description.targets[place].name,
            Played::Control(control) => control.name(),
        };
        Told { target: name.to_owned(), reading: Some(reading), period }
    }

    fn reading(&self, target: Played, moment: &Moment) -> Reading {
        match target {
            Played::Recorded(place) => moment.shown(self.recording.reading(place, moment.recorded)),
            Played::Control(control) => moment.of(control),
        }
    }

    pub(crate) fn read(&self, names: &[String], now: Instant) -> Result<Vec<Told>, Status> {
        let moment = self.clock.borrow().moment(now);
        let told = |target| self.told(target, moment.period(), self.reading(target, &moment));
        Ok(self.targets(names)?.into_iter().map(told).collect())
    }

    /// Carries out commands in their order, up to the first that is rejected.
    pub(crate) fn command(&self, commands: &[TargetValue], now: Instant) -> Result<Outcome, Status> {
        if commands.is_empty() {
            return Err(Status::invalid_argument("the call carries no command"));
        }
        let commands = commands.iter().map(|command| {
            let is = command.value.and_then(|value| value.is);
            let is = is.ok_or_else(|| Status::invalid_argument(format!("no value for {}", command.target)))?;
            Ok((self.target(&command.target)?, is))
        });
        let commands: Vec<(Played, Is)> = commands.collect::<Result<_, Status>>()?;
        let mut rejection = None;
        self.clock.send_modify(|clock| {
            rejection = (0..).zip(commands).find_map(|(place, (target, value))| {
                let (reason, explanation) = match target {
                    Played::Recorded(_) => (Reason::ReadOnly, "this is a recording: only its replay takes commands"),
                    Played::Control(control) => match clock.command(control, value, now) {
                        Ok(()) => return None,
                        Err(reason @ Reason::OutOfRange) => (reason, "the value is outside the limits of the target"),
                        Err(reason) => (reason, "the target takes another kind of value"),
                    },
                };
                let why = Some(Why::Reason(reason.into()));
                Some(Rejection { why, explanation: explanation.to_owned(), command: Some(place) })
            });
        });
        Ok(Outcome { period: Some(self.clock.borrow().moment(now).period()), rejection })
    }
}

/// A client's follow of its targets.
pub(crate) struct Follower {
    playback: Arc<Playback>,
    clock: watch::Receiver<Clock>,
    at_most_every: Duration,
    /// Up to which recorded period it was told every change.
    told_up_to: u64,
    followed: Vec<Followed>,
}

struct Followed {
    target: Played,
    last: Option<LastTold>,
}

struct LastTold {
    reading: Reading,
    at: Instant,
    jumps: u64,
}

/// Whether a follower is told a reading after another: it has another value, or one that is known
/// where the other was not.
fn differs(reading: &Reading, told: &Reading) -> bool {
    reading.value != told.value || reading.fresh_at.is_some() != told.fresh_at.is_some()
}

impl Follower {
    pub(crate) fn new(playback: Arc<Playback>, asked: &FollowRequest) -> Result<Follower, Status> {
        if asked.targets.is_empty() {
            return Err(Status::invalid_argument("the call names no target"));
        }
        let followed = playback.targets(&asked.targets)?.into_iter().map(|target| Followed { target, last: None });
        Ok(Follower {
            followed: followed.collect(),
            clock: playback.clock.subscribe(),
            at_most_every: Duration::from_millis(asked.at_most_every_ms.into()),
            told_up_to: 0,
            playback,
        })
    }

    /// What it has not been told yet and is due. After a jump that is every target.
    pub(crate) fn due(&mut self, now: Instant) -> Vec<Told> {
        let moment = self.clock.borrow_and_update().moment(now);
        let recording = &self.playback.recording;
        let mut due = Vec::new();
        for Followed { target, last } in &mut self.followed {
            let present = (moment.period(), self.playback.reading(*target, &moment));
            let readings = match (last.as_ref().filter(|last| last.jumps == moment.jumps), *target) {
                _ if last.as_ref().is_some_and(|last| now < last.at + self.at_most_every) => continue,
                (Some(_), Played::Recorded(place)) if self.at_most_every.is_zero() => {
                    let told = recording.told(place, self.told_up_to, moment.recorded);
                    told.map(|(period, reading)| (period + moment.ahead, moment.shown(reading))).collect()
                }
                _ => vec![present],
            };
            for (period, reading) in readings {
                let known =
                    last.as_ref().is_some_and(|last| last.jumps == moment.jumps && !differs(&reading, &last.reading));
                if !known {
                    due.push(self.playback.told(*target, period, reading));
                    *last = Some(LastTold { reading, at: now, jumps: moment.jumps });
                }
            }
        }
        self.told_up_to = moment.recorded;
        due.sort_by_key(|told| told.period);
        due
    }

    async fn next(&mut self) -> Vec<Told> {
        loop {
            let due = self.due(Instant::now());
            if !due.is_empty() {
                return due;
            }
            // Either way it is time to look again.
            let _ = timeout(TOLD_EVERY, self.clock.changed()).await;
        }
    }
}

fn may_command<T>(request: &Request<T>) -> bool {
    let stated = request.metadata().get(VERSION_KEY).and_then(|version| version.to_str().ok());
    stated.is_some_and(|client| version::compatible(client, version::current()))
}

fn no_devices() -> Status {
    Status::permission_denied("this is a recording: there are no devices to read or write")
}

struct Service(Arc<Playback>);

#[tonic::async_trait]
impl Machine for Service {
    async fn describe(&self, _: Request<DescribeRequest>) -> Result<Response<Description>, Status> {
        Ok(Response::new(self.0.description.clone()))
    }

    async fn hello(&self, request: Request<HelloRequest>) -> Result<Response<Welcome>, Status> {
        let interface_version = version::current().to_owned();
        Ok(Response::new(Welcome { interface_version, may_command: may_command(&request) }))
    }

    async fn command(&self, request: Request<Commands>) -> Result<Response<Outcome>, Status> {
        if !may_command(&request) {
            let why = format!("this call needs `{VERSION_KEY}` with a version compatible with {}", version::current());
            return Err(Status::failed_precondition(why));
        }
        self.0.command(&request.get_ref().commands, Instant::now()).map(Response::new)
    }

    async fn read(&self, request: Request<TargetNames>) -> Result<Response<Readings>, Status> {
        let readings = self.0.read(&request.get_ref().targets, Instant::now())?;
        Ok(Response::new(Readings { readings }))
    }

    type FollowStream = Pin<Box<dyn Stream<Item = Result<Told, Status>> + Send>>;

    async fn follow(&self, request: Request<FollowRequest>) -> Result<Response<Self::FollowStream>, Status> {
        let follower = Follower::new(self.0.clone(), request.get_ref())?;
        let told = stream::unfold(follower, |mut follower| async move {
            let told = follower.next().await;
            Some((stream::iter(told.into_iter().map(Ok)), follower))
        });
        Ok(Response::new(Box::pin(told.flatten())))
    }

    async fn read_object(&self, _: Request<ObjectRequest>) -> Result<Response<DeviceReply>, Status> {
        Err(no_devices())
    }

    async fn write_object(&self, _: Request<ObjectWrite>) -> Result<Response<DeviceReply>, Status> {
        Err(no_devices())
    }

    async fn read_register(&self, _: Request<RegisterRequest>) -> Result<Response<DeviceReply>, Status> {
        Err(no_devices())
    }

    async fn write_register(&self, _: Request<RegisterWrite>) -> Result<Response<DeviceReply>, Status> {
        Err(no_devices())
    }
}
