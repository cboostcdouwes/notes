use crate::types::{Command, CommandId, Description, Event, Outcome, State, TargetId, Value};
use crate::{MailboxEnd, Port, mailbox};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

/// Sizes of the bounded channels.
#[derive(Debug, Clone, Copy)]
pub struct Capacities {
    /// The most commands one cycle takes: a cycle takes every command that is queued.
    pub commands: usize,
    /// Outcomes and changes. Also bounds how many commands can await their outcome.
    pub events: usize,
    pub mailbox: usize,
}

impl Default for Capacities {
    fn default() -> Self {
        Capacities {
            commands: 64,
            events: 256,
            mailbox: 8,
        }
    }
}

/// `submit` refused the command: it was not queued and will not take effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the command queue is full")]
pub struct Full;

/// Creates both ends. `initial` sets the shape of every published [`State`]: the cycle thread
/// overwrites it in place and never allocates a new one.
pub fn port(
    description: Arc<Description>,
    initial: State,
    capacities: Capacities,
) -> (Port, CycleEnd, MailboxEnd) {
    assert!(
        capacities.events >= capacities.commands,
        "the events queue holds an outcome for every command one cycle takes"
    );
    let (command_tx, command_rx) = rtrb::RingBuffer::<Queued>::new(capacities.commands);
    let (event_tx, event_rx) = rtrb::RingBuffer::new(capacities.events);
    let (state_in, state_out) = triple_buffer::triple_buffer(&initial);
    let (mailbox, mailbox_end) = mailbox(capacities.mailbox);
    let lost = Arc::new(AtomicU64::new(0));
    let reader = Arc::new(OnceLock::new());

    let port = Port {
        description,
        commands: Commands { queue: command_tx },
        updates: Updates {
            state: state_out,
            events: event_rx,
            lost: lost.clone(),
            reader: reader.clone(),
        },
        mailbox,
    };
    let cycle = CycleEnd {
        commands: command_rx,
        taken: 0,
        state: state_in,
        events: event_tx,
        reserved: 0,
        lost,
        reader: WakeReader(reader),
    };
    (port, cycle, mailbox_end)
}

/// A command as the queue holds it.
#[derive(Clone, Copy)]
struct Queued {
    command: Command,
    follows_in_group: bool,
}

/// A command the cycle took.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Taken {
    pub command: Command,
    /// It was submitted together with the command taken before it, and after it: the cycle
    /// rejects it when an earlier command of that group was rejected.
    pub follows_in_group: bool,
}

pub struct Commands {
    queue: rtrb::Producer<Queued>,
}

impl Commands {
    /// The most commands the queue holds, so the most that can be submitted together.
    pub fn capacity(&self) -> usize {
        self.queue.buffer().capacity()
    }

    /// Never blocks. `Full` means the command was not queued and will not take effect.
    pub fn submit(&mut self, command: Command) -> Result<(), Full> {
        let alone = Queued { command, follows_in_group: false };
        self.queue.push(alone).map_err(|_| Full)
    }

    /// Queues every one of the commands or none of them, as one group, and never blocks. One
    /// cycle takes them all, in this order. Each has an outcome of its own. When one is
    /// rejected, every later one of the group is rejected too, as
    /// [`Reason::EarlierOfGroupRejected`](crate::Reason::EarlierOfGroupRejected), and does not
    /// reach its target; the ones before it stay applied. Commands that are to be taken whatever
    /// becomes of the others are submitted one by one.
    pub fn submit_all(&mut self, commands: &[Command]) -> Result<(), Full> {
        let chunk = self.queue.write_chunk_uninit(commands.len());
        let group = commands.iter().enumerate().map(|(place, &command)| Queued {
            command,
            follows_in_group: place > 0,
        });
        chunk.map_err(|_| Full)?.fill_from_iter(group);
        Ok(())
    }
}

pub struct Updates {
    state: triple_buffer::Output<State>,
    events: rtrb::Consumer<Event>,
    lost: Arc<AtomicU64>,
    /// The thread the cycle unparks after each publish; set by the first `wait`.
    reader: Arc<OnceLock<Thread>>,
}

impl Updates {
    /// The state the last [`wait`](Self::wait) gave, and before the first one the state the
    /// cycle started with, in which no exchange has brought a reading yet.
    pub fn last(&self) -> &State {
        self.state.output_buffer()
    }

    /// Blocks until the cycle thread has published a newer period. `None` once the cycle has
    /// ended and everything it published was read.
    ///
    /// Always call it from the same thread: the cycle wakes the thread that called it first.
    pub fn wait(&mut self) -> Option<Update<'_>> {
        self.newer(None).then(|| self.update())
    }

    /// As [`wait`](Self::wait), but blocks for no longer than `at_most`: for a reader that has
    /// something to do also when the cycle publishes nothing.
    pub fn wait_at_most(&mut self, at_most: Duration) -> Waited<'_> {
        let until = Instant::now() + at_most;
        match self.newer(Some(until)) {
            true => Waited::Update(self.update()),
            false if self.events.is_abandoned() => Waited::Ended,
            false => Waited::Nothing,
        }
    }

    /// Waits for a newer period, `until` that moment where one is given. Whether there is one:
    /// without, the cycle has ended or the time is over.
    fn newer(&mut self, until: Option<Instant>) -> bool {
        let reader = self.reader.get_or_init(thread::current);
        assert_eq!(
            reader.id(),
            thread::current().id(),
            "Updates::wait called from a second thread"
        );
        while !self.state.update() {
            if self.events.is_abandoned() {
                return false;
            }
            // A publish between `update` and `park` leaves the unpark token set, so this returns.
            match until.map(|until| until.saturating_duration_since(Instant::now())) {
                None => thread::park(),
                Some(Duration::ZERO) => return false,
                Some(left) => thread::park_timeout(left),
            }
        }
        true
    }

    fn update(&mut self) -> Update<'_> {
        // Counted after the state was taken: every event of the state's period is among them.
        let reported = self.events.slots();
        Update {
            state: self.state.output_buffer(),
            events: Events { queue: &mut self.events, left: reported },
            events_lost: self.lost.swap(0, Ordering::Relaxed),
        }
    }
}

/// What came of [`Updates::wait_at_most`].
pub enum Waited<'a> {
    Update(Update<'a>),
    /// The cycle published nothing in that time.
    Nothing,
    /// The cycle has ended and everything it published was read.
    Ended,
}

/// The port at one moment: what the cycle had published and reported when
/// [`Updates::wait`] returned.
pub struct Update<'a> {
    /// The latest period; earlier ones may have been skipped.
    pub state: &'a State,
    /// Every event the cycle had reported by then and that no earlier update gave, in order.
    /// One it reports later comes with the next update, also while these are still read. So a
    /// reader that looks at something else after `wait` returned and before it reads the
    /// events, such as who has asked to be told, has seen everything that came before any of
    /// these events did.
    pub events: Events<'a>,
    /// Changes dropped since the previous call because this side fell behind. Outcomes are
    /// never dropped.
    pub events_lost: u64,
}

pub struct Events<'a> {
    queue: &'a mut rtrb::Consumer<Event>,
    /// How many of the update's events are not read yet.
    left: usize,
}

impl Iterator for Events<'_> {
    type Item = Event;
    fn next(&mut self) -> Option<Event> {
        self.left = self.left.checked_sub(1)?;
        self.queue.pop().ok()
    }
}

/// The cycle thread's end. Every method is wait-free and allocation-free.
pub struct CycleEnd {
    commands: rtrb::Consumer<Queued>,
    /// The commands of this cycle that [`pop_command`](Self::pop_command) has not given yet.
    taken: usize,
    state: triple_buffer::Input<State>,
    events: rtrb::Producer<Event>,
    /// Event slots held for the outcomes of popped commands.
    reserved: usize,
    lost: Arc<AtomicU64>,
    /// Last field, so it is dropped after `events`: a woken reader then sees the end.
    reader: WakeReader,
}

impl CycleEnd {
    /// Takes every command that is queued now as this cycle's commands, and gives how many.
    /// Takes none while the events queue has no room for an outcome of each: the outcome of
    /// every taken command is guaranteed a place, and commands submitted together are taken
    /// together.
    pub fn take_commands(&mut self) -> usize {
        let queued = self.commands.slots();
        let free = self.events.slots().saturating_sub(self.reserved);
        if queued <= free {
            self.reserved += queued;
            self.taken += queued;
            return queued;
        }
        0
    }

    /// The next of the commands [`take_commands`](Self::take_commands) took.
    pub fn pop_command(&mut self) -> Option<Taken> {
        if self.taken == 0 {
            return None;
        }
        self.taken -= 1;
        let Queued { command, follows_in_group } = self.commands.pop().ok()?;
        Some(Taken { command, follows_in_group })
    }

    /// Reports the outcome of a popped command, in the slot reserved for it.
    pub fn outcome(&mut self, id: CommandId, outcome: Outcome, period: u64) {
        assert!(
            self.reserved > 0,
            "an outcome for a command that was never popped"
        );
        self.reserved -= 1;
        let pushed = self.events.push(Event::Outcome {
            id,
            outcome,
            period,
        });
        assert!(pushed.is_ok(), "a reserved event slot was taken");
    }

    /// Reports a changed target, or counts the report as lost when only reserved slots are
    /// free. The state still carries the value.
    pub fn changed(&mut self, target: TargetId, value: Value, period: u64) {
        if self.events.slots() <= self.reserved {
            self.lost.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let pushed = self.events.push(Event::Changed {
            target,
            value,
            period,
        });
        assert!(pushed.is_ok(), "a free event slot was taken");
    }

    /// The buffer the next [`publish`](Self::publish) sends. It holds an older period's data,
    /// so overwrite every field.
    pub fn state_mut(&mut self) -> &mut State {
        self.state.input_buffer_mut()
    }

    pub fn publish(&mut self) {
        self.state.publish();
        self.reader.wake();
    }
}

struct WakeReader(Arc<OnceLock<Thread>>);

impl WakeReader {
    fn wake(&self) {
        if let Some(reader) = self.0.get() {
            reader.unpark();
        }
    }
}

impl Drop for WakeReader {
    fn drop(&mut self) {
        self.wake();
    }
}
