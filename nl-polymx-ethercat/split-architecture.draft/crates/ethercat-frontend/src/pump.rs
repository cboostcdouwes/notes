//! The pump thread: the port's one reader. It never waits for a client or for the queue.

use crate::client::{CYCLE_DISPLAY_GROUP, ClientLimits, Clients, DescribedMachine, Message};
use crate::targets::FrontTarget;
use ethercat_port::{
    Command, CommandId, Commands, Description, Event, Mailbox, Outcome, Port, Reading, Reason,
    State, TargetId, TargetInfo, Updates, Value, Waited, bus_target,
};
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

pub(crate) type ClientId = u64;
/// The place of an abstraction among the front end's own targets, and what a command gives it.
pub(crate) type ToAbstraction = (usize, Value);
type Mail = tokio::sync::mpsc::Sender<Message>;

pub(crate) enum Request {
    Connect(ClientId, Mail, Arc<AtomicBool>),
    Disconnect(ClientId),
    /// With the fewest periods between two readings of the target.
    Follow(ClientId, TargetId, u64),
    Unfollow(ClientId, TargetId),
    /// A command that became no commands is applied.
    Applied(ClientId, CommandId),
}

/// A client's command whose parts are in the queue: applied when every part is.
struct Whole {
    left: usize,
    parts: Vec<(TargetId, Outcome)>,
    /// The first rejection among the parts, with its place in the client's call.
    rejected: Option<(Outcome, usize)>,
    client: ClientId,
    /// The abstraction the command was for and what it was given, if it was for one.
    front: Option<ToAbstraction>,
}

/// The port's one way in.
struct Sending {
    commands: Commands,
    last_id: CommandId,
}

pub(crate) struct Shared {
    /// The machine's targets, then the front end's own.
    pub(crate) description: Arc<Description>,
    /// The machine's targets alone, as the port describes them.
    machine: Arc<Description>,
    /// Taken by threads above the port only, for the submit alone.
    sending: Mutex<Sending>,
    /// The most commands the queue holds.
    pub(crate) capacity: usize,
    /// Per command in the queue: the client's command it is a part of, its target, and its
    /// place in the client's call.
    parts: Mutex<HashMap<CommandId, (CommandId, TargetId, usize)>>,
    wholes: Mutex<HashMap<CommandId, Whole>>,
    /// The latest published state.
    state: Mutex<Arc<State>>,
    targets: Vec<Box<dyn FrontTarget>>,
    pub(crate) mailbox: Mailbox,
    pub(crate) limits: ClientLimits,
    pub(crate) next_client: AtomicU64,
    /// Told at every published state, when the cycle has emptied the command queue.
    pub(crate) room: Notify,
    pub(crate) ended: AtomicBool,
}

impl Shared {
    pub(crate) fn state(&self) -> Arc<State> {
        self.state.lock().expect("no holder panics").clone()
    }

    pub(crate) fn of_the_machine(&self, target: TargetId) -> bool {
        usize::from(target) < self.machine.targets.len()
    }

    fn front(&self, target: TargetId) -> Option<usize> {
        let index = usize::from(target).checked_sub(self.machine.targets.len())?;
        (index < self.targets.len()).then_some(index)
    }

    pub(crate) fn reading(&self, target: TargetId, readings: &[Reading]) -> Option<Reading> {
        match self.front(target) {
            Some(front) => Some(self.targets[front].reading(readings)),
            None => readings.get(usize::from(target)).copied(),
        }
    }

    /// The machine's commands for a command to `target`, and the abstraction it was for with
    /// what it was given.
    pub(crate) fn parts(
        &self,
        target: TargetId,
        value: Value,
    ) -> Result<(Vec<(TargetId, Value)>, Option<ToAbstraction>), Reason> {
        if self.of_the_machine(target) {
            return Ok((vec![(target, value)], None));
        }
        let front = self.front(target).ok_or(Reason::UnknownTarget)?;
        let parts = self.targets[front].commands(value, &self.state().readings, &self.machine)?;
        match parts.iter().all(|(part, _)| self.of_the_machine(*part)) {
            true => Ok((parts, Some((front, value)))),
            false => Err(Reason::UnknownTarget),
        }
    }

    /// Puts the commands in the queue as one, if it has room for all. The id of the client's
    /// command, which its outcome carries.
    pub(crate) fn try_submit(
        &self,
        client: ClientId,
        parts: &[(TargetId, Value)],
        front: Option<ToAbstraction>,
        requests: &Sender<Request>,
    ) -> Option<CommandId> {
        let mut sending = self.sending.lock().expect("no holder panics");
        let mut next_id = || {
            sending.last_id += 1;
            sending.last_id
        };
        let id = next_id();
        if parts.is_empty() {
            let _ = requests.send(Request::Applied(client, id));
            return Some(id);
        }
        let queued: Vec<Command> = parts
            .iter()
            .map(|&(target, value)| Command { id: next_id(), target, value })
            .collect();
        // Before the submit: an outcome can come as soon as the commands are in the queue.
        let whole = Whole { left: queued.len(), parts: Vec::new(), rejected: None, client, front };
        self.wholes.lock().expect("no holder panics").insert(id, whole);
        // What an abstraction's command became is all at the place of that one command.
        let place = |index: usize| if front.is_some() { 0 } else { index };
        let of_this = queued.iter().enumerate().map(|(index, part)| (part.id, (id, part.target, place(index))));
        self.parts.lock().expect("no holder panics").extend(of_this);
        if sending.commands.submit_all(&queued).is_ok() {
            return Some(id);
        }
        self.wholes.lock().expect("no holder panics").remove(&id);
        let mut parts = self.parts.lock().expect("no holder panics");
        for part in &queued {
            parts.remove(&part.id);
        }
        None
    }
}

/// Why the front end did not start.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StartError {
    /// What the abstractions say they are made of does not fit the machine's targets.
    #[error("the abstractions do not fit the machine: {}", .0.join("; "))]
    MadeOf(Vec<String>),
    /// Abstractions that have the name of another target.
    #[error("the names are taken already: {}", .0.join(", "))]
    NameTaken(Vec<String>),
    #[error("the pump thread did not start: {0}")]
    Thread(#[from] io::Error),
}

/// The description clients get: the machine's targets, then the abstractions, with every
/// target an abstraction is made of described as a part of it.
fn with_abstractions(machine: &Description, targets: &[Box<dyn FrontTarget>]) -> Result<Description, StartError> {
    let mut described = machine.clone();
    let mut taken = Vec::new();
    for info in targets.iter().map(|target| target.info(machine)) {
        if described.target(&info.name).is_some() {
            taken.push(info.name.clone());
        }
        described.targets.push(info);
    }
    let mut problems = Vec::new();
    for (index, target) in targets.iter().enumerate() {
        let whole = machine.targets.len() + index;
        let name = described.targets[whole].name.clone();
        for part in target.made_of() {
            let already_of = match described.targets.get(usize::from(part)) {
                None => {
                    problems.push(format!("{name} is made of a target the machine lacks"));
                    continue;
                }
                Some(_) if usize::from(part) == whole => {
                    problems.push(format!("{name} is made of itself"));
                    continue;
                }
                Some(of) => of.part_of.map(|other| described.targets[usize::from(other)].name.clone()),
            };
            let of = &mut described.targets[usize::from(part)];
            match already_of {
                Some(other) => {
                    problems.push(format!("{name} is made of {}, which is a part of {other}", of.name));
                }
                None => of.part_of = Some(whole as TargetId),
            }
        }
    }
    match (problems.is_empty(), taken.is_empty()) {
        (false, _) => Err(StartError::MadeOf(problems)),
        (true, false) => Err(StartError::NameTaken(taken)),
        (true, true) => Ok(described),
    }
}

/// The machine as clients are told of it: `machine`'s targets followed by the abstractions
/// `targets`, and the groups the machine and the abstractions state for themselves. It takes a
/// description alone, so it also serves where no machine runs.
pub fn described(
    machine: &Description,
    targets: &[Box<dyn FrontTarget>],
) -> Result<DescribedMachine, StartError> {
    let description = Arc::new(with_abstractions(machine, targets)?);
    let of_the_cycle = |target: &TargetInfo| {
        let own = bus_target::ALL.contains(&target.name.as_str());
        (own || target.not_answering_device().is_some()).then(|| CYCLE_DISPLAY_GROUP.to_owned())
    };
    let of_its_block = |target: &TargetInfo| machine.function_block_of(target).map(|block| block.name.clone());
    let of_the_machine = |target: &TargetInfo| of_the_cycle(target).or_else(|| of_its_block(target));
    let display_groups = (machine.targets.iter().map(of_the_machine))
        .chain(targets.iter().map(|target| target.display_group()))
        .collect();
    Ok(DescribedMachine { description, display_groups, device_display_groups: Arc::new([]) })
}

/// Starts the pump thread, which runs until the realtime part ends: the front end has no stop
/// of its own, and its clients' messages end when the pump does. `targets` are the
/// machine's abstractions; they follow the machine's own targets in the description clients
/// get, which shows what each is made of as its parts.
pub fn start(
    port: Port,
    targets: Vec<Box<dyn FrontTarget>>,
    limits: ClientLimits,
) -> Result<Clients, StartError> {
    let Port { description, commands, updates, mailbox } = port;
    let described = described(&description, &targets)?;
    let shared = Arc::new(Shared {
        description: described.description().clone(),
        machine: description.clone(),
        capacity: commands.capacity(),
        sending: Mutex::new(Sending { commands, last_id: 0 }),
        parts: Mutex::default(),
        wholes: Mutex::default(),
        // Before the first published state: the one the cycle started with.
        state: Mutex::new(Arc::new(updates.last().clone())),
        targets,
        mailbox,
        limits,
        next_client: AtomicU64::new(0),
        room: Notify::new(),
        ended: AtomicBool::new(false),
    });
    let (requests, requested) = std::sync::mpsc::channel();
    let clients = Clients { shared: shared.clone(), requests, described };
    let pump = Pump {
        follows: shared.description.targets.iter().map(|_| Vec::new()).collect(),
        shared,
        clients: HashMap::new(),
        to_send: Vec::new(),
        dropped_changes: DroppedChanges::default(),
    };
    std::thread::Builder::new().name("pump".into()).spawn(move || pump.run(updates, requested))?;
    Ok(clients)
}

/// How long at least lies between two lines in the log about dropped changes.
const DROPPED_CHANGES_TOLD_EVERY: Duration = Duration::from_secs(1);

/// The changes the port dropped because the pump fell behind, and that no line in the log has
/// told of yet. The followers need nothing for them: they are told what differs from what they
/// were told last at every update. Lost for good is a change and its return in between.
#[derive(Default)]
struct DroppedChanges {
    untold: u64,
    told_at: Option<Instant>,
}

impl DroppedChanges {
    /// Counts what the port dropped since the last update, and gives how many to tell of now:
    /// all that are untold, once [`DROPPED_CHANGES_TOLD_EVERY`] has passed since the last line.
    fn to_tell(&mut self, dropped: u64, now: Instant) -> Option<u64> {
        self.untold += dropped;
        let due = self.told_at.is_none_or(|told_at| now.duration_since(told_at) >= DROPPED_CHANGES_TOLD_EVERY);
        if self.untold == 0 || !due {
            return None;
        }
        self.told_at = Some(now);
        Some(std::mem::take(&mut self.untold))
    }
}

/// One client following one target.
struct Follow {
    client: ClientId,
    /// The fewest periods between two readings it is told; 0 and 1 are every change.
    apart: u64,
    /// The reading it was told last, and in which period.
    told: (Reading, u64),
    /// The period of the first reading it was told, which holds every change up to it.
    from: u64,
}

impl Follow {
    fn every_change(apart: u64) -> bool {
        apart <= 1
    }
}

/// Whether two readings tell a follower something different: another value, or one that is
/// known where the other was not.
fn differs(reading: Reading, told: Reading) -> bool {
    reading.value != told.value || reading.fresh_at.is_some() != told.fresh_at.is_some()
}

/// How often a command that waits for room is looked at while the cycle publishes nothing: a
/// part of the time it may wait, and not without a pause.
fn looked_at_every(queue_wait: Duration) -> Duration {
    const SHORTEST: Duration = Duration::from_millis(10);
    (queue_wait / 4).max(SHORTEST)
}

struct Pump {
    shared: Arc<Shared>,
    clients: HashMap<ClientId, (Mail, Arc<AtomicBool>)>,
    /// Per target of the description, who follows it.
    follows: Vec<Vec<Follow>>,
    /// Commands of the pump's own that found no room yet; sent first at its next wake.
    to_send: Vec<(TargetId, Value)>,
    dropped_changes: DroppedChanges,
}

/// Tells every client that the front end has ended when it is dropped, so also when the pump
/// thread ends on a mistake in its code or an abstraction's: a command given after that would
/// be carried out without anyone hearing of it.
struct EndTold(Arc<Shared>);

impl Drop for EndTold {
    fn drop(&mut self) {
        self.0.ended.store(true, Ordering::Relaxed);
        self.0.room.notify_waiters();
    }
}

impl Pump {
    fn run(mut self, mut updates: Updates, requested: Receiver<Request>) {
        // Dropped before the clients' mail is, so no client whose messages have ended gives a
        // command yet.
        let _end_told = EndTold(self.shared.clone());
        let look = looked_at_every(self.shared.limits.queue_wait);
        loop {
            let update = match updates.wait_at_most(look) {
                Waited::Update(update) => update,
                Waited::Nothing => {
                    // No room was made, but a command may have waited for as long as it may.
                    self.shared.room.notify_waiters();
                    continue;
                }
                Waited::Ended => break,
            };
            let state = Arc::new(update.state.clone());
            let before = std::mem::replace(&mut *self.shared.state.lock().expect("no holder panics"), state.clone());
            let (now, readings) = (state.period, &state.readings);
            if let Some(dropped) = self.dropped_changes.to_tell(update.events_lost, Instant::now()) {
                tracing::warn!(
                    "the front end fell behind the cycle: {dropped} changes were dropped before it \
                     read them, up to period {now}"
                );
            }
            // Read after the update was taken and before its events: a client asks to be
            // connected before it gives a command, so whoever an outcome among these events is
            // for is known by now.
            for request in requested.try_iter() {
                self.request(request, &before, &state);
            }
            for event in update.events {
                match event {
                    Event::Outcome { id, outcome, period, .. } => self.outcome(id, outcome, period),
                    // Every change the port reports reaches those who asked for every change,
                    // also one that a later change in the same state has undone.
                    Event::Changed { target, value, period, .. } => {
                        // No fresher than the period it came in, also where it is told later.
                        let fresh_at = readings[usize::from(target)].fresh_at.map(|fresh_at| fresh_at.min(period));
                        let reading = Reading { value, fresh_at };
                        self.tell(target, reading, period, true);
                    }
                    _ => {}
                }
            }
            // What differs from what a follower was told last, and is due: a value the port
            // reports no changes of, such as a position; a follower with a rate; an
            // abstraction's reading; and what was lost below the port.
            for target in 0..self.follows.len() {
                if self.follows[target].is_empty() {
                    continue;
                }
                let target = target as TargetId;
                if let Some(reading) = self.shared.reading(target, readings) {
                    self.tell(target, reading, now, false);
                }
            }
            self.send_own();
            // The cycle took what was queued before it published this state.
            self.shared.room.notify_waiters();
        }
    }

    /// A client whose mail is full has stopped reading: it is disconnected, which ends its
    /// messages. No other client is touched.
    fn send(&mut self, client: ClientId, message: Message) {
        if let Some((mail, _)) = self.clients.get(&client)
            && mail.try_send(message).is_err()
        {
            self.disconnect(client);
        }
    }

    fn disconnect(&mut self, client: ClientId) {
        if let Some((_, disconnected)) = self.clients.remove(&client) {
            disconnected.store(true, Ordering::Relaxed);
        }
        self.follows.iter_mut().for_each(|of| of.retain(|follow| follow.client != client));
    }

    /// Tells the target's followers a reading that differs from what they were told last.
    /// `reported` is a change the port reported: it goes to those who follow every change.
    /// Any other goes to a follower once its periods apart have passed.
    fn tell(&mut self, target: TargetId, reading: Reading, period: u64, reported: bool) {
        let mut due = Vec::new();
        for follow in &mut self.follows[usize::from(target)] {
            let (told, at) = follow.told;
            let every_change = Follow::every_change(follow.apart);
            let now = if reported { every_change && period > follow.from } else { period >= at.saturating_add(follow.apart.max(1)) };
            if now && differs(reading, told) {
                follow.told = (reading, period);
                due.push(follow.client);
            }
        }
        for client in due {
            self.send(client, Message::Reading { target, reading, period });
        }
    }

    /// Carries out what a client asked for. The changes that came with the state `present`
    /// have not been told yet, and were made after the state `before`.
    fn request(&mut self, request: Request, before: &State, present: &State) {
        match request {
            Request::Connect(client, mail, disconnected) => {
                self.clients.insert(client, (mail, disconnected));
            }
            Request::Disconnect(client) => self.disconnect(client),
            Request::Follow(client, target, apart) => {
                // A target nobody has is followed by nobody.
                // Who follows every change is told those that came with this state after this,
                // so it starts from the reading before them, where one was published.
                let from = match Follow::every_change(apart) && before.period > 0 {
                    true => before,
                    false => present,
                };
                let Some(reading) = self.shared.reading(target, &from.readings) else { return };
                self.send(client, Message::Reading { target, reading, period: from.period });
                let follows = &mut self.follows[usize::from(target)];
                follows.retain(|follow| follow.client != client);
                follows.push(Follow { client, apart, told: (reading, from.period), from: from.period });
            }
            Request::Unfollow(client, target) => {
                if let Some(of) = self.follows.get_mut(usize::from(target)) {
                    of.retain(|follow| follow.client != client);
                }
            }
            Request::Applied(client, id) => {
                let applied = Message::Outcome { id, outcome: Outcome::Applied, period: present.period, rejected_command: None };
                self.send(client, applied)
            }
        }
    }

    fn outcome(&mut self, id: CommandId, outcome: Outcome, period: u64) {
        let part = self.shared.parts.lock().expect("no holder panics").remove(&id);
        let Some((of, target, place)) = part else { return };
        let mut wholes = self.shared.wholes.lock().expect("no holder panics");
        let Some(whole) = wholes.get_mut(&of) else { return };
        whole.parts.push((target, outcome));
        if outcome != Outcome::Applied && whole.rejected.is_none() {
            whole.rejected = Some((outcome, place));
        }
        whole.left -= 1;
        if whole.left > 0 {
            return;
        }
        let whole = wholes.remove(&of).expect("just seen");
        drop(wholes);
        if let (Some((front, value)), Some(_)) = (whole.front, whole.rejected) {
            self.to_send.extend(self.shared.targets[front].after_a_rejection(value, &whole.parts));
        }
        let (outcome, rejected_command) = match whole.rejected {
            Some((rejection, place)) => (rejection, Some(place)),
            None => (Outcome::Applied, None),
        };
        self.send(whole.client, Message::Outcome { id: of, outcome, period, rejected_command });
    }

    /// Sends the pump's own commands where the queue has room for them; never waits. Their
    /// outcomes go to nobody.
    fn send_own(&mut self) {
        if self.to_send.is_empty() {
            return;
        }
        let mut sending = self.shared.sending.lock().expect("no holder panics");
        // One by one, not as a group: each is to be taken whatever becomes of the others.
        let mut sent = 0;
        for &(target, value) in &self.to_send {
            let id = sending.last_id + 1;
            if sending.commands.submit(Command { id, target, value }).is_err() {
                break;
            }
            sending.last_id = id;
            sent += 1;
        }
        self.to_send.drain(..sent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_changes_are_told_of_at_once_and_then_together_once_the_time_between_lines_has_passed() {
        let mut dropped = DroppedChanges::default();
        let start = Instant::now();
        assert_eq!(dropped.to_tell(0, start), None);
        assert_eq!(dropped.to_tell(3, start), Some(3));
        let soon = start + DROPPED_CHANGES_TOLD_EVERY / 2;
        assert_eq!(dropped.to_tell(2, soon), None);
        assert_eq!(dropped.to_tell(5, soon), None);
        // Also in an update that dropped none itself.
        assert_eq!(dropped.to_tell(0, start + DROPPED_CHANGES_TOLD_EVERY), Some(7));
        assert_eq!(dropped.to_tell(0, start + 3 * DROPPED_CHANGES_TOLD_EVERY), None);
    }
}
