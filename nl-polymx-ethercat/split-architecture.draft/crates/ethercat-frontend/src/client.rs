//! A client's connection to the pump.

use crate::pump::{Request, Shared};
use derive_setters::Setters;
use ethercat_port::{CommandId, Description, Mailbox, Outcome, Reading, Reason, TargetId, Value};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::Receiver;

/// How long clients may keep things waiting.
#[derive(Debug, Clone, PartialEq, Eq, Setters)]
#[non_exhaustive]
pub struct ClientLimits {
    /// How many unread messages a client may have before it is disconnected.
    pub unread: usize,
    /// How long a command waits for room in the command queue before it is not given: a
    /// command must not take effect long after it was given.
    pub queue_wait: Duration,
}

impl Default for ClientLimits {
    fn default() -> ClientLimits {
        ClientLimits {
            unread: 1024,
            queue_wait: Duration::from_secs(1),
        }
    }
}

/// What a client is sent: the outcome of its own command, and the readings of what it follows.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Message {
    /// Of a command to an abstraction: applied when every command it became was, else the
    /// first rejection.
    Outcome {
        id: CommandId,
        outcome: Outcome,
        period: u64,
    },
    Reading {
        target: TargetId,
        reading: Reading,
        period: u64,
    },
}

/// Why a command was not given to the machine. It did not take effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NotGiven {
    /// Refused by an abstraction's own check, before anything was sent.
    #[error("refused: {0:?}")]
    Rejected(Reason),
    /// The command queue had no room within [`ClientLimits::queue_wait`], or never has room
    /// for this many commands together.
    #[error("the command queue stayed full")]
    QueueFull,
    /// This client was disconnected for not reading its messages.
    #[error("the client was disconnected")]
    Disconnected,
    #[error("the realtime part ended")]
    Ended,
}

/// The group the cycle's own targets ([`ethercat_port::bus_target`]) are shown in.
pub const CYCLE_DISPLAY_GROUP: &str = "Ring and cycle";

/// Makes clients. A transport holds one and makes a client per connection.
#[derive(Clone)]
pub struct Clients {
    pub(crate) shared: Arc<Shared>,
    pub(crate) requests: Sender<Request>,
    /// Per target of the description, the group stated for the target itself.
    pub(crate) display_groups: Arc<[Option<String>]>,
}

impl Clients {
    /// The machine's targets followed by the front end's own, which a client names by their
    /// place in this list.
    pub fn description(&self) -> &Arc<Description> {
        &self.shared.description
    }

    /// The same clients, with these groups for targets to be shown in: each entry a target's
    /// name and its group, which replaces a group the target had. The groups are for a
    /// display, such as a debug panel's; nothing below the transports reads them.
    pub fn with_display_groups(mut self, groups: &[(String, String)]) -> Clients {
        let targets = &self.shared.description.targets;
        let stated = |(target, before): (&ethercat_port::TargetInfo, &Option<String>)| {
            let given = groups.iter().find(|(name, _)| *name == target.name);
            given.map(|(_, group)| group.clone()).or_else(|| before.clone())
        };
        self.display_groups = targets.iter().zip(self.display_groups.iter()).map(stated).collect();
        self
    }

    /// The group a transport shows the target in, where it has one: the group stated for the
    /// target, and for a part without one the group of the nearest target above it that has
    /// one. The cycle's own targets are in [`CYCLE_DISPLAY_GROUP`], and an abstraction in the
    /// group it states, unless [`Clients::with_display_groups`] gave another.
    pub fn display_group(&self, target: TargetId) -> Option<&str> {
        let targets = &self.shared.description.targets;
        let mut shown_with = target;
        // No way up is longer than the number of targets, unless it goes round.
        for _ in 0..targets.len() {
            if let Some(group) = self.display_groups.get(usize::from(shown_with))? {
                return Some(group);
            }
            shown_with = targets[usize::from(shown_with)].part_of?;
        }
        None
    }

    /// Reads and writes of the devices' objects, outside the cycle.
    pub fn mailbox(&self) -> &Mailbox {
        &self.shared.mailbox
    }

    /// The readings of these targets in the latest published state, all of that one state, with
    /// its period. `None` for a target nobody has.
    pub fn readings(&self, targets: &[TargetId]) -> (u64, Vec<Option<Reading>>) {
        let state = self.shared.state();
        let of = |target: &TargetId| self.shared.reading(*target, &state.readings);
        (state.period, targets.iter().map(of).collect())
    }

    pub fn client(&self) -> Client {
        let (mail, messages) = tokio::sync::mpsc::channel(self.shared.limits.unread.max(1));
        let id = self.shared.next_client.fetch_add(1, Ordering::Relaxed);
        let disconnected = Arc::new(AtomicBool::new(false));
        // A send fails only once the pump has ended, which `messages` then shows.
        let _ = self.requests.send(Request::Connect(id, mail, disconnected.clone()));
        Client {
            id,
            shared: self.shared.clone(),
            requests: self.requests.clone(),
            disconnected,
            messages,
        }
    }
}

/// One client's connection to the pump: it gives commands and receives what it asked for.
pub struct Client {
    id: u64,
    shared: Arc<Shared>,
    requests: Sender<Request>,
    disconnected: Arc<AtomicBool>,
    messages: Receiver<Message>,
}

impl Drop for Client {
    /// A client that leaves cancels no command it gave.
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Disconnect(self.id));
    }
}

impl Client {
    pub fn description(&self) -> &Arc<Description> {
        &self.shared.description
    }

    /// The next message. `None` once the client was disconnected for not reading, or the
    /// realtime part ended.
    pub async fn next(&mut self) -> Option<Message> {
        self.messages.recv().await
    }

    /// As [`next`](Self::next), for a caller outside async code.
    pub fn next_blocking(&mut self) -> Option<Message> {
        self.messages.blocking_recv()
    }

    /// Gives one command; its outcome comes as a message with the id returned.
    pub async fn command(&self, target: TargetId, value: Value) -> Result<CommandId, NotGiven> {
        let (parts, front) = self.shared.parts(target, value).map_err(NotGiven::Rejected)?;
        self.give(parts, front).await
    }

    /// Gives commands to targets of the machine as one group: one cycle takes them together, in
    /// this order, and stops at the first it rejects, so that no later one reaches its target.
    /// One outcome comes for all: applied when every one was, else the first rejection.
    pub async fn command_all(&self, commands: &[(TargetId, Value)]) -> Result<CommandId, NotGiven> {
        let of_the_machine = |(target, _): &(TargetId, Value)| self.shared.of_the_machine(*target);
        if !commands.iter().all(of_the_machine) {
            return Err(NotGiven::Rejected(Reason::UnknownTarget));
        }
        self.give(commands.to_vec(), None).await
    }

    /// Submits from the caller. While the queue is full it waits, woken by the pump at each
    /// published state, when the cycle has emptied the queue.
    async fn give(&self, parts: Vec<(TargetId, Value)>, front: Option<usize>) -> Result<CommandId, NotGiven> {
        let until = Instant::now() + self.shared.limits.queue_wait;
        loop {
            // Made before the try, so that a wake between the try and the wait is not missed.
            let room = self.shared.room.notified();
            if self.disconnected.load(Ordering::Relaxed) {
                return Err(NotGiven::Disconnected);
            }
            if self.shared.ended.load(Ordering::Relaxed) {
                return Err(NotGiven::Ended);
            }
            if let Some(id) = self.shared.try_submit(self.id, &parts, front, &self.requests) {
                return Ok(id);
            }
            if parts.len() > self.shared.capacity || Instant::now() >= until {
                return Err(NotGiven::QueueFull);
            }
            room.await;
        }
    }

    /// From now on the target's reading comes as a message: at once, and then whenever it
    /// differs from the last one sent, but no more often than `at_most_every`. With no time
    /// between them every change comes, a position in every period it moves. With a time, the
    /// latest value comes when the time is over, and what happened in between does not.
    /// Following again changes the time.
    pub fn follow(&self, target: TargetId, at_most_every: Duration) {
        let period = self.shared.description.period.as_nanos().max(1);
        let apart = at_most_every.as_nanos().div_ceil(period) as u64;
        let _ = self.requests.send(Request::Follow(self.id, target, apart));
    }

    pub fn unfollow(&self, target: TargetId) {
        let _ = self.requests.send(Request::Unfollow(self.id, target));
    }

    /// The target's reading in the latest published state.
    pub fn read(&self, target: TargetId) -> Option<Reading> {
        self.shared.reading(target, &self.shared.state().readings)
    }
}
