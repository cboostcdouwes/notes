//! A client's connection to the pump.

use crate::pump::{Request, Shared, ToAbstraction};
use derive_setters::Setters;
use ethercat_port::{CommandId, ControlLoss, Description, Mailbox, Outcome, Reading, Reason, TargetId, Value};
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
    /// Of what one call gave. Of a command to an abstraction: applied when every command it
    /// became was, else the first rejection. Of a group: applied when every command was, else
    /// the first rejection.
    Outcome {
        id: CommandId,
        outcome: Outcome,
        period: u64,
        /// Of a rejection: the place, in the call that gave it, of the command it is for. A
        /// command given alone is at place 0, also where it is to an abstraction and one of
        /// the commands it became was rejected.
        rejected_command: Option<usize>,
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
    /// Refused before anything was sent, by an abstraction's own check or because a group
    /// names a target that is not the machine's. `command` is the place, in the call, of the
    /// command it is for.
    #[error("command {command} refused: {reason:?}")]
    Rejected { reason: Reason, command: usize },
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

/// The group the cycle's own targets ([`ethercat_port::bus_target`]) are shown in, and what it
/// states about each device ([`ethercat_port::device_condition`]).
pub const CYCLE_DISPLAY_GROUP: &str = "Ring and cycle";

/// A machine as clients are told of it: the description they get, and the group each target is
/// shown in. It needs no running machine: [`crate::described`] makes one of a description alone.
#[derive(Clone)]
pub struct DescribedMachine {
    /// The machine's targets followed by the front end's own.
    pub(crate) description: Arc<Description>,
    /// Per target of the description, the group stated for the target itself.
    pub(crate) display_groups: Arc<[Option<String>]>,
    /// The group given for a device, by its ring position.
    pub(crate) device_display_groups: Arc<[(u16, String)]>,
}

impl DescribedMachine {
    /// The machine's targets followed by the front end's own, which a client names by their
    /// place in this list.
    pub fn description(&self) -> &Arc<Description> {
        &self.description
    }

    /// The same machine, with these groups for targets to be shown in: each entry a target's
    /// name and its group, which replaces a group the target had. The groups are for a
    /// display, such as a debug panel's; nothing below the transports reads them.
    pub fn with_display_groups(mut self, groups: &[(String, String)]) -> DescribedMachine {
        let stated = |(target, before): (&ethercat_port::TargetInfo, &Option<String>)| {
            let given = groups.iter().find(|(name, _)| *name == target.name);
            given.map(|(_, group)| group.clone()).or_else(|| before.clone())
        };
        self.display_groups = self.description.targets.iter().zip(self.display_groups.iter()).map(stated).collect();
        self
    }

    /// The same machine, with these groups for the targets of a device to be shown in: each
    /// entry a device's ring position and its group. It holds for the device's signals and for
    /// the targets the device has of its own, where nothing nearer gives them a group.
    pub fn with_device_display_groups(mut self, groups: &[(u16, String)]) -> DescribedMachine {
        self.device_display_groups = groups.into();
        self
    }

    /// The target, then the target it is a part of, and so on up. No way up is longer than
    /// the number of targets, so one that goes round ends there.
    fn upwards(&self, target: TargetId) -> impl Iterator<Item = TargetId> + '_ {
        let targets = &self.description.targets;
        let mut next = targets.get(usize::from(target)).map(|_| target);
        let up = std::iter::from_fn(move || {
            let at = next?;
            next = targets[usize::from(at)].part_of;
            Some(at)
        });
        up.take(targets.len())
    }

    /// The group a transport shows the target in, where it has one. The nearest wins: the
    /// group stated for the target itself, else that of the nearest target above it that has
    /// one, else the group given for its device.
    ///
    /// Stated for a target itself: the cycle's own targets and every device's condition of not
    /// answering are in [`CYCLE_DISPLAY_GROUP`], a function block's signals in the group named after the block, and an abstraction in the
    /// group it states, unless [`DescribedMachine::with_display_groups`] gave another.
    pub fn display_group(&self, target: TargetId) -> Option<&str> {
        let stated = |at: TargetId| self.display_groups.get(usize::from(at))?.as_deref();
        let of_its_device = |at: TargetId| {
            let device = self.description.targets[usize::from(at)].device?;
            let given = self.device_display_groups.iter().find(|(position, _)| *position == device);
            given.map(|(_, group)| group.as_str())
        };
        self.upwards(target).find_map(stated).or_else(|| self.upwards(target).find_map(of_its_device))
    }
}

/// Makes clients. A transport holds one and makes a client per connection.
#[derive(Clone)]
pub struct Clients {
    pub(crate) shared: Arc<Shared>,
    pub(crate) requests: Sender<Request>,
    pub(crate) described: DescribedMachine,
}

impl Clients {
    /// The machine's targets followed by the front end's own, which a client names by their
    /// place in this list.
    pub fn description(&self) -> &Arc<Description> {
        &self.shared.description
    }

    /// The most commands one call can give together: what the command queue holds.
    pub fn most_commands_together(&self) -> usize {
        self.shared.capacity
    }

    /// The machine as clients are told of it, with the groups its targets are shown in.
    pub fn described(&self) -> &DescribedMachine {
        &self.described
    }

    /// As [`DescribedMachine::with_display_groups`].
    pub fn with_display_groups(mut self, groups: &[(String, String)]) -> Clients {
        self.described = self.described.with_display_groups(groups);
        self
    }

    /// As [`DescribedMachine::with_device_display_groups`].
    pub fn with_device_display_groups(mut self, groups: &[(u16, String)]) -> Clients {
        self.described = self.described.with_device_display_groups(groups);
        self
    }

    /// As [`DescribedMachine::display_group`].
    pub fn display_group(&self, target: TargetId) -> Option<&str> {
        self.described.display_group(target)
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

    /// The last time control of the machine was lost, as the latest published state tells it.
    pub fn control_loss(&self) -> Option<ControlLoss> {
        self.shared.state().control_loss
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

    /// Whether its messages ended because it did not read them in time, not because the
    /// realtime part ended.
    pub fn was_disconnected(&self) -> bool {
        self.disconnected.load(Ordering::Relaxed)
    }

    /// Gives one command; its outcome comes as a message with the id returned.
    pub async fn command(&self, target: TargetId, value: Value) -> Result<CommandId, NotGiven> {
        let alone = |reason| NotGiven::Rejected { reason, command: 0 };
        let (parts, front) = self.shared.parts(target, value).map_err(alone)?;
        self.give(parts, front).await
    }

    /// Gives commands to targets of the machine as one group: one cycle takes them together, in
    /// this order, and stops at the first it rejects, so that no later one reaches its target.
    /// One outcome comes for all: applied when every one was, else the first rejection, with
    /// the place of the command it is for.
    pub async fn command_all(&self, commands: &[(TargetId, Value)]) -> Result<CommandId, NotGiven> {
        let elsewhere = |(target, _): &(TargetId, Value)| !self.shared.of_the_machine(*target);
        if let Some(command) = commands.iter().position(elsewhere) {
            return Err(NotGiven::Rejected { reason: Reason::UnknownTarget, command });
        }
        self.give(commands.to_vec(), None).await
    }

    /// Submits from the caller. While the queue is full it waits, woken by the pump at each
    /// published state, when the cycle has emptied the queue, and also now and then while the
    /// cycle publishes none.
    async fn give(&self, parts: Vec<(TargetId, Value)>, front: Option<ToAbstraction>) -> Result<CommandId, NotGiven> {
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
        let apart = u64::try_from(at_most_every.as_nanos().div_ceil(period)).unwrap_or(u64::MAX);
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
