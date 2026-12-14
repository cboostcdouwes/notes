use crate::types::{Command, CommandId, Description, Event, Outcome, State, TargetId, Value};
use crate::{MailboxEnd, Port, mailbox};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, Thread};

/// Sizes of the bounded channels.
#[derive(Debug, Clone, Copy)]
pub struct Capacities {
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the command queue is full")
    }
}

impl std::error::Error for Full {}

/// Creates both ends. `initial` sets the shape of every published [`State`]: the cycle thread
/// overwrites it in place and never allocates a new one.
pub fn port(
    description: Arc<Description>,
    initial: State,
    capacities: Capacities,
) -> (Port, CycleEnd, MailboxEnd) {
    let (command_tx, command_rx) = rtrb::RingBuffer::new(capacities.commands);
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
        state: state_in,
        events: event_tx,
        reserved: 0,
        lost,
        reader: WakeReader(reader),
    };
    (port, cycle, mailbox_end)
}

pub struct Commands {
    queue: rtrb::Producer<Command>,
}

impl Commands {
    /// Never blocks. `Full` means the command was not queued and will not take effect.
    pub fn submit(&mut self, command: Command) -> Result<(), Full> {
        self.queue.push(command).map_err(|_| Full)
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
    /// Blocks until the cycle thread has published a newer period. `None` once the cycle has
    /// ended and everything it published was read.
    ///
    /// Always call it from the same thread: the cycle wakes the thread that called it first.
    pub fn wait(&mut self) -> Option<Update<'_>> {
        let reader = self.reader.get_or_init(thread::current);
        assert_eq!(
            reader.id(),
            thread::current().id(),
            "Updates::wait called from a second thread"
        );
        while !self.state.update() {
            if self.events.is_abandoned() {
                return None;
            }
            // A publish between `update` and `park` leaves the unpark token set, so this returns.
            thread::park();
        }
        Some(Update {
            state: self.state.output_buffer(),
            events: Events(&mut self.events),
            events_lost: self.lost.swap(0, Ordering::Relaxed),
        })
    }
}

pub struct Update<'a> {
    /// The latest period; earlier ones may have been skipped.
    pub state: &'a State,
    /// Every event since the previous call, in order.
    pub events: Events<'a>,
    /// Changes dropped since the previous call because this side fell behind. Outcomes are
    /// never dropped.
    pub events_lost: u64,
}

pub struct Events<'a>(&'a mut rtrb::Consumer<Event>);

impl Iterator for Events<'_> {
    type Item = Event;
    fn next(&mut self) -> Option<Event> {
        self.0.pop().ok()
    }
}

/// The cycle thread's end. Every method is wait-free and allocation-free.
pub struct CycleEnd {
    commands: rtrb::Consumer<Command>,
    state: triple_buffer::Input<State>,
    events: rtrb::Producer<Event>,
    /// Event slots held for the outcomes of popped commands.
    reserved: usize,
    lost: Arc<AtomicU64>,
    /// Last field, so it is dropped after `events`: a woken reader then sees the end.
    reader: WakeReader,
}

impl CycleEnd {
    /// Pops a command only when an event slot can be reserved for its outcome, so the outcome of
    /// every popped command is guaranteed a place.
    pub fn pop_command(&mut self) -> Option<Command> {
        if self.events.slots() <= self.reserved {
            return None;
        }
        let command = self.commands.pop().ok()?;
        self.reserved += 1;
        Some(command)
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
