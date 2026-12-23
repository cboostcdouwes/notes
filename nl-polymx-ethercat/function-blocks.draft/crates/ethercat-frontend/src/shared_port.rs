//! One port, shared by many clients: each command's outcome goes back to its sender, commands
//! wait their turn while the queue is full, and every client reads the state and the changes.
//!
//! A thread of its own reads the port, so nothing here needs an async runtime of a certain make.

use derive_setters::Setters;
use ethercat_port::{
    Command, CommandId, Commands, Description, Event, Mailbox, Outcome, Port, State, TargetId,
    Updates, Value,
};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, oneshot, watch};

/// How long clients may keep things waiting.
#[derive(Debug, Clone, PartialEq, Eq, Setters)]
#[non_exhaustive]
pub struct ClientLimits {
    /// How long a command waits for room in the command queue. One that found none by then is
    /// dropped, and its sender gets [`NoOutcome::QueueFull`]: a command must not take effect
    /// long after it was given.
    pub queue_wait: Duration,
    /// How many changes a client can leave unread before it misses the oldest.
    pub unread_changes: usize,
}

impl Default for ClientLimits {
    fn default() -> ClientLimits {
        ClientLimits {
            queue_wait: Duration::from_secs(1),
            unread_changes: 1024,
        }
    }
}

/// Why a command has no outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NoOutcome {
    /// It did not take effect: the queue had no room for it within [`ClientLimits::queue_wait`].
    #[error("the command queue stayed full")]
    QueueFull,
    /// None of them took effect: the queue never has room for this many together.
    #[error("more commands together than the command queue holds")]
    TooManyTogether,
    /// The realtime part ended. Whether the command took effect is not known.
    #[error("the realtime part ended")]
    Ended,
}

/// What a client that follows the changes is told.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChangeNotice {
    /// A target's value changed in this period.
    Changed {
        target: TargetId,
        value: Value,
        period: u64,
    },
    /// This many changes are missing here. The state has every target's value.
    Missed(u64),
}

/// The changes from the moment of [`SharedPort::changes`] on, in order.
pub struct ChangeNotices(broadcast::Receiver<ChangeNotice>);

impl ChangeNotices {
    /// The next one; `None` once the realtime part has ended.
    pub async fn next(&mut self) -> Option<ChangeNotice> {
        match self.0.recv().await {
            Ok(notice) => Some(notice),
            Err(broadcast::error::RecvError::Lagged(missed)) => Some(ChangeNotice::Missed(missed)),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    }
}

type Answer = oneshot::Sender<Result<Outcome, NoOutcome>>;

/// Commands given together that found no room in the queue yet.
struct Waiting {
    commands: Vec<Command>,
    /// One per command.
    answers: Vec<Answer>,
    until: Instant,
}

/// The way in to the port, and who waits for what.
struct Sending {
    commands: Commands,
    next_id: CommandId,
    /// In the order given; the first is the next into the queue.
    waiting: VecDeque<Waiting>,
    /// Per queued command, who gets its outcome.
    answers: HashMap<CommandId, Answer>,
}

impl Sending {
    /// Queues them, or gives them back where the queue has no room for all.
    fn queue(&mut self, waiting: Waiting) -> Result<(), Waiting> {
        if self.commands.submit_all(&waiting.commands).is_err() {
            return Err(waiting);
        }
        let ids = waiting.commands.iter().map(|command| command.id);
        self.answers.extend(ids.zip(waiting.answers));
        Ok(())
    }

    /// Drops the commands nobody waits for any more and those that waited too long, and queues
    /// the others as far as there is room.
    fn queue_waiting(&mut self) {
        let now = Instant::now();
        let mut full = false;
        for waiting in std::mem::take(&mut self.waiting) {
            if waiting.answers.iter().all(Answer::is_closed) {
                continue;
            }
            if waiting.until <= now {
                for answer in waiting.answers {
                    // Only a sender that is gone does not get it.
                    let _ = answer.send(Err(NoOutcome::QueueFull));
                }
                continue;
            }
            // Behind one that has to wait every later one waits too, so none overtakes it.
            let left = if full { Err(waiting) } else { self.queue(waiting) };
            if let Err(waiting) = left {
                full = true;
                self.waiting.push_back(waiting);
            }
        }
    }
}

struct Shared {
    description: Arc<Description>,
    mailbox: Mailbox,
    /// `None` once the realtime part has ended.
    sending: Mutex<Option<Sending>>,
    limits: ClientLimits,
    /// The most commands the queue holds.
    capacity: usize,
}

impl Shared {
    fn sending(&self) -> MutexGuard<'_, Option<Sending>> {
        self.sending.lock().expect("no holder of this lock panics")
    }
}

/// The realtime part's port, for any number of clients. Cloning it is cheap, and every clone is
/// the same port.
#[derive(Clone)]
pub struct SharedPort {
    shared: Arc<Shared>,
    state: watch::Receiver<Arc<State>>,
    /// Weak, so that the followers see the end when the reading thread has ended.
    changes: broadcast::WeakSender<ChangeNotice>,
}

impl SharedPort {
    /// Starts the thread that reads the port, which runs until the realtime part ends. An error is that the thread did not start.
    pub fn new(port: Port, limits: ClientLimits) -> io::Result<SharedPort> {
        let Port {
            description,
            commands,
            updates,
            mailbox,
        } = port;
        let (state_sender, state) = watch::channel(Arc::new(updates.last().clone()));
        let (change_sender, _) = broadcast::channel(limits.unread_changes.max(1));
        let changes = change_sender.downgrade();
        let shared = Arc::new(Shared {
            description,
            mailbox,
            capacity: commands.capacity(),
            sending: Mutex::new(Some(Sending {
                commands,
                next_id: 0,
                waiting: VecDeque::new(),
                answers: HashMap::new(),
            })),
            limits,
        });
        let reading = shared.clone();
        std::thread::Builder::new()
            .name("port-reader".into())
            .spawn(move || read(updates, &reading, &state_sender, &change_sender))?;
        Ok(SharedPort {
            shared,
            state,
            changes,
        })
    }

    pub fn description(&self) -> &Arc<Description> {
        &self.shared.description
    }

    /// Reads of the devices' objects, outside the cycle.
    pub fn mailbox(&self) -> &Mailbox {
        &self.shared.mailbox
    }

    /// The latest period.
    pub fn state(&self) -> Arc<State> {
        self.state.borrow().clone()
    }

    /// The latest period, for a client that waits for the next one. Its `changed` is an error
    /// once the realtime part has ended.
    pub fn states(&self) -> watch::Receiver<Arc<State>> {
        self.state.clone()
    }

    /// Every change from now on.
    pub fn changes(&self) -> ChangeNotices {
        let receiver = match self.changes.upgrade() {
            Some(sender) => sender.subscribe(),
            // The realtime part has ended: a channel without a sender says so.
            None => broadcast::channel(1).1,
        };
        ChangeNotices(receiver)
    }

    /// Gives one command and waits for its outcome. See [`command_all`](Self::command_all).
    pub async fn command(&self, target: TargetId, value: Value) -> Result<Outcome, NoOutcome> {
        let outcomes = self.command_all(&[(target, value)]).await?;
        Ok(outcomes[0])
    }

    /// Gives commands that one cycle takes together, in this order, and waits for the outcome of
    /// each: one can be rejected while the others are applied.
    ///
    /// While the queue is full they wait for room, behind those given earlier. A caller that
    /// drops the future before they are in the queue withdraws them; once they are in it, they
    /// are carried out whether or not anyone waits.
    pub async fn command_all(
        &self,
        commands: &[(TargetId, Value)],
    ) -> Result<Vec<Outcome>, NoOutcome> {
        let mut outcomes = Vec::with_capacity(commands.len());
        for answer in self.give(commands)? {
            // Without an answer its sender was dropped, which only the end does.
            outcomes.push(answer.await.unwrap_or(Err(NoOutcome::Ended))?);
        }
        Ok(outcomes)
    }

    /// Queues the commands or has them wait, and gives where the outcome of each arrives.
    fn give(
        &self,
        commands: &[(TargetId, Value)],
    ) -> Result<Vec<oneshot::Receiver<Result<Outcome, NoOutcome>>>, NoOutcome> {
        if commands.len() > self.shared.capacity {
            return Err(NoOutcome::TooManyTogether);
        }
        let mut sending = self.shared.sending();
        let sending = sending.as_mut().ok_or(NoOutcome::Ended)?;
        let (answers, outcomes) = commands.iter().map(|_| oneshot::channel()).unzip();
        let commands = commands.iter().map(|&(target, value)| {
            let id = sending.next_id;
            sending.next_id += 1;
            Command { id, target, value }
        });
        let given = Waiting {
            commands: commands.collect(),
            answers,
            until: Instant::now() + self.shared.limits.queue_wait,
        };
        let left = match sending.waiting.is_empty() {
            true => sending.queue(given).err(),
            false => Some(given),
        };
        sending.waiting.extend(left);
        Ok(outcomes)
    }
}

/// The reading thread: hands on what each period brought, until the realtime part ends.
fn read(
    mut updates: Updates,
    shared: &Shared,
    state: &watch::Sender<Arc<State>>,
    changes: &broadcast::Sender<ChangeNotice>,
) {
    while let Some(update) = updates.wait() {
        // Before the outcomes: a client that has its outcome reads a state at least as new.
        state.send_replace(Arc::new(update.state.clone()));
        // A send without anyone who follows the changes is no failure.
        if update.events_lost > 0 {
            let _ = changes.send(ChangeNotice::Missed(update.events_lost));
        }
        let mut sending = shared.sending();
        let Some(sending) = sending.as_mut() else { return };
        for event in update.events {
            match event {
                Event::Outcome { id, outcome, .. } => {
                    if let Some(answer) = sending.answers.remove(&id) {
                        // A client that stopped waiting does not get it.
                        let _ = answer.send(Ok(outcome));
                    }
                }
                Event::Changed {
                    target,
                    value,
                    period,
                } => {
                    let _ = changes.send(ChangeNotice::Changed {
                        target,
                        value,
                        period,
                    });
                }
                _ => {}
            }
        }
        sending.queue_waiting();
    }
    // Drops every answer still owed, which tells their clients of the end.
    *shared.sending() = None;
}
