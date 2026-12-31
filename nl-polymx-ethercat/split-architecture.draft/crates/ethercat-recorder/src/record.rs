//! The client that makes a recording.

use crate::recording::{CarriedUpTo, Entry, Writer};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{DescribeRequest, FollowRequest, Readings, TargetNames, Told};
use ethercat_grpc::version;
use futures_util::{Stream, StreamExt, stream};
use std::collections::HashMap;
use std::fs::File;
use std::future::Future;
use std::io;
use std::path::Path;
use std::pin::pin;
use std::sync::mpsc::{Receiver, TrySendError, sync_channel};
use std::thread;
use std::time::Duration;
use tokio::time::{MissedTickBehavior, interval};
use tonic::transport::{Channel, Endpoint};
use tonic::{Request, Status};

/// How often every target is read, and the file flushed. `Follow` does not tell that a target is
/// no longer fresh; only a reading does.
const READ_EVERY: Duration = Duration::from_millis(100);
/// How long the server may take to answer.
const ANSWERED_WITHIN: Duration = Duration::from_secs(5);
/// How many entries wait for the file at most.
const WAITING: usize = 1 << 16;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RecordError {
    #[error("the server cannot be reached: {0}")]
    Connection(#[from] tonic::transport::Error),
    #[error("the server refused: {0}")]
    Refused(#[from] Status),
    #[error("the server has version {0} of the interface, this program has {current}", current = version::current())]
    OtherInterface(String),
    #[error("the file cannot be written: {0}")]
    File(#[from] io::Error),
}

/// What is recorded of what the server tells: every reading `Follow` tells, and of the readings of
/// all targets those that say something else about freshness than the recording does.
#[derive(Default)]
pub(crate) struct Recorder {
    carried: HashMap<String, CarriedUpTo>,
}

impl Recorder {
    pub(crate) fn followed(&mut self, told: Told) -> Entry {
        self.carried.insert(told.target.clone(), CarriedUpTo::of(&told));
        Entry::Told(told)
    }

    pub(crate) fn read(&mut self, readings: Vec<Told>) -> Vec<Entry> {
        let mut entries = Vec::new();
        let period = readings.iter().map(|told| told.period).max();
        for told in readings {
            let fresh_at = told.reading.and_then(|reading| reading.fresh_at);
            let recorded = self.carried.get(&told.target).map(|carried| carried.fresh_at(told.period));
            if recorded != Some(fresh_at) {
                entries.push(self.followed(told));
            }
        }
        entries.extend(period.map(Entry::Reached));
        entries
    }
}

/// Records the machine served at `server`, as `host:port`, in a new file until `until` completes or
/// the server's readings end. Says why the recording ended.
pub async fn record(server: &str, file: &Path, until: impl Future<Output = ()>) -> Result<String, RecordError> {
    let endpoint = Endpoint::from_shared(format!("http://{server}"))?.connect_timeout(ANSWERED_WITHIN);
    let mut machine = MachineClient::new(endpoint.connect().await?);
    let description = machine.describe(DescribeRequest {}).await?.into_inner();
    if !version::compatible(version::current(), &description.interface_version) {
        return Err(RecordError::OtherInterface(description.interface_version));
    }
    let targets: Vec<String> = description.targets.iter().map(|target| target.name.clone()).collect();
    let every_change = FollowRequest { targets: targets.clone(), at_most_every_ms: 0 };
    let followed = machine.follow(every_change).await?.into_inner();
    let ended = stream::iter([Err(Status::unavailable("the server ended the readings"))]);
    let followed = followed.chain(ended).map(|told| told.map(Heard::Followed));
    let read = readings(machine, targets).map(|readings| readings.map(|readings| Heard::Read(readings.readings)));
    let mut heard = pin!(stream::select(followed, read).take_until(until));

    let file = File::create_new(file)?;
    let (entries, waiting) = sync_channel(WAITING);
    let writer = thread::spawn(move || write(file, waiting));
    let mut recorder = Recorder::default();
    let mut next = vec![Entry::Description(description)];
    let why = loop {
        match next.drain(..).try_for_each(|entry| entries.try_send(entry)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => break "the file could not keep up".to_owned(),
            Err(TrySendError::Disconnected(_)) => break "the file could not be written".to_owned(),
        }
        next = match heard.next().await {
            Some(Ok(Heard::Followed(told))) => vec![recorder.followed(told)],
            Some(Ok(Heard::Read(readings))) => recorder.read(readings),
            Some(Err(status)) => break status.message().to_owned(),
            None => break "the recorder was asked to end".to_owned(),
        };
    };
    // Fails where the writer has ended, which then says why.
    let _ = entries.send(Entry::Ended(why.clone()));
    drop(entries);
    writer.join().expect("the writer does not panic")?;
    Ok(why)
}

enum Heard {
    Followed(Told),
    Read(Vec<Told>),
}

/// The readings of all targets, at an interval.
fn readings(machine: MachineClient<Channel>, targets: Vec<String>) -> impl Stream<Item = Result<Readings, Status>> {
    let mut every = interval(READ_EVERY);
    every.set_missed_tick_behavior(MissedTickBehavior::Delay);
    stream::unfold((machine, every), move |(mut machine, mut every)| {
        let mut asked = Request::new(TargetNames { targets: targets.clone() });
        asked.set_timeout(ANSWERED_WITHIN);
        async move {
            every.tick().await;
            let read = machine.read(asked).await.map(|readings| readings.into_inner());
            Some((read, (machine, every)))
        }
    })
}

fn write(file: File, entries: Receiver<Entry>) -> io::Result<()> {
    let mut file = Writer::new(file);
    for entry in entries {
        let all_were_read = matches!(entry, Entry::Reached(_));
        file.write(entry)?;
        if all_were_read {
            file.flush()?;
        }
    }
    file.finish().map(drop)
}
