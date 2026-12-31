//! What a client is given: the answer to a call's commands, and the readings of what it follows.

use crate::command_log::CommandsLine;
use crate::pump::{FollowRequest, InTheQueue, Mail, Shared};
use derive_setters::Setters;
use ethercat_port::{CommandId, Description, Mailbox, Outcome, Reading, Reason, TargetId, Value};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout_at};

/// How long clients may keep things waiting.
#[derive(Debug, Clone, PartialEq, Eq, Setters)]
#[non_exhaustive]
pub struct ClientLimits {
    /// How many readings a client may leave unread, of what it follows with one call, before
    /// it is told no more of them.
    pub unread: usize,
    /// How long a command waits for room in the command queue before it is not given: a
    /// command must not take effect long after it was given.
    pub queue_wait: Duration,
}

impl Default for ClientLimits {
    fn default() -> ClientLimits {
        ClientLimits { unread: 1024, queue_wait: Duration::from_secs(1) }
    }
}

/// What came of the commands of one call. Of a command to an abstraction: applied when every
/// command it became was, else the first rejection. Of a group: applied when every command was,
/// else the first rejection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub outcome: Outcome,
    pub period: u64,
    /// Of a rejection: the place, in the call, of the command it is for. A command given alone
    /// is at place 0, also where it is to an abstraction and one of the commands it became was
    /// rejected.
    pub rejected_command: Option<usize>,
}

/// The commands of one call, in the queue. Dropping this cancels none of them.
#[derive(Debug)]
pub struct GivenCommands {
    /// Of two calls, the one whose commands went into the queue later has the higher id.
    pub id: CommandId,
    answer: oneshot::Receiver<Answer>,
    line: CommandsLine,
}

impl GivenCommands {
    /// What came of them. `None` where the realtime part ended before that was known.
    pub async fn answer(self) -> Option<Answer> {
        let answer = self.answer.await.ok();
        self.line.answered(answer);
        answer
    }
}

/// A reading of a followed target, as it was in `period`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Told {
    pub target: TargetId,
    pub reading: Reading,
    pub period: u64,
}

/// The readings of what a client follows with one call. Dropping this ends the follow.
pub struct FollowedReadings {
    told: mpsc::Receiver<Told>,
    fell_behind: Arc<AtomicBool>,
}

impl FollowedReadings {
    /// The next reading. `None` once too many were left unread, or the realtime part ended.
    pub async fn next(&mut self) -> Option<Told> {
        self.told.recv().await
    }

    /// As [`next`](Self::next), for a caller outside async code.
    pub fn next_blocking(&mut self) -> Option<Told> {
        self.told.blocking_recv()
    }

    /// Whether the readings ended because too many were left unread, not because the realtime
    /// part ended.
    pub fn fell_behind(&self) -> bool {
        self.fell_behind.load(Ordering::Relaxed)
    }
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

/// The way to the machine for everything above the port: a transport, a machine's own services
/// and a test each hold one.
#[derive(Clone)]
pub struct Clients {
    pub(crate) shared: Arc<Shared>,
    pub(crate) requests: Sender<FollowRequest>,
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

    /// How many changes were dropped since the start because the front end fell behind the cycle.
    pub fn dropped_changes(&self) -> u64 {
        self.shared.dropped_changes.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Gives the commands of one call. Several are a group, to targets of the machine: one cycle
    /// takes them together, in this order, and stops at the first it rejects, so that no later
    /// one reaches its target. An abstraction takes a command that is given alone.
    ///
    /// Submits from the caller. While the queue is full it waits, woken by the pump at each
    /// published state, when the cycle has emptied the queue. Panics outside a tokio runtime
    /// that has its timer enabled.
    ///
    /// Each call gets a line in the log, with what came of it once that is known. It is written
    /// in the `tracing` span this is called in, which is to say who gives the commands.
    pub async fn give(&self, commands: &[(TargetId, Value)]) -> Result<GivenCommands, NotGiven> {
        let line = CommandsLine::new(&self.shared, commands);
        match self.queued(commands).await {
            Ok((id, answer)) => Ok(GivenCommands { id, answer, line }),
            Err(why) => {
                line.not_given(why);
                Err(why)
            }
        }
    }

    /// Puts the commands of a call in the queue once it has room.
    async fn queued(&self, commands: &[(TargetId, Value)]) -> Result<InTheQueue, NotGiven> {
        let (parts, front) = self.shared.parts(commands)?;
        let until = Instant::now() + self.shared.limits.queue_wait;
        let once_there_is_room = async {
            loop {
                // Made before the try, so that a wake between the try and the wait is not missed.
                let room = self.shared.room.notified();
                if let Some(queued) = self.shared.try_submit(&parts, front)? {
                    return Ok(queued);
                }
                if parts.len() > self.shared.capacity || Instant::now() >= until {
                    return Err(NotGiven::QueueFull);
                }
                room.await;
            }
        };
        timeout_at(until, once_there_is_room).await.unwrap_or(Err(NotGiven::QueueFull))
    }

    /// Follows these targets: the reading of each comes at once, and then whenever it differs
    /// from the last one told. With `at_most_every` zero no change is missed, also one that lasts
    /// a single period, unless the front end falls behind the cycle, which it logs. With a time,
    /// two readings of a target are at least that far apart, and what happened in between is not
    /// told: a change that came and went is missed. A target nobody has is left out.
    pub fn follow(&self, targets: &[TargetId], at_most_every: Duration) -> FollowedReadings {
        let period = self.shared.description.period.as_nanos().max(1);
        let apart = u64::try_from(at_most_every.as_nanos().div_ceil(period)).unwrap_or(u64::MAX);
        let (readings, told) = mpsc::channel(self.shared.limits.unread.max(1));
        let fell_behind = Arc::new(AtomicBool::new(false));
        let mail = Mail { readings, fell_behind: fell_behind.clone() };
        // Fails only once the pump has ended, which `told` then shows.
        let _ = self.requests.send(FollowRequest { targets: targets.into(), apart, mail });
        FollowedReadings { told, fell_behind }
    }

    /// Completes once the realtime part, or the front end itself, has ended.
    pub async fn ended(&self) {
        // Who follows nothing is told nothing, until its readings end.
        self.follow(&[], Duration::ZERO).next().await;
    }
}
