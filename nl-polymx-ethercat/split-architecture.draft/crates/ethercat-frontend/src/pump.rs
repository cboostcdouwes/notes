//! The pump thread: the port's one reader. It never waits for a client or for the queue.

use crate::client::{CYCLE_DISPLAY_GROUP, ClientLimits, Clients, Message};
use crate::targets::FrontTarget;
use ethercat_port::{
    Command, CommandId, Commands, Description, Event, Mailbox, Outcome, Port, Reading, Reason,
    State, TargetId, TargetInfo, Updates, Value, bus_target,
};
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

pub(crate) type ClientId = u64;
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
    client: ClientId,
    /// The abstraction the command was for, if it was for one.
    front: Option<usize>,
}

/// The port's one way in.
struct Sending {
    commands: Commands,
    last_id: CommandId,
}

pub(crate) struct Shared {
    /// The machine's targets, then the front end's own.
    pub(crate) description: Arc<Description>,
    /// How many of the description's targets are the machine's.
    machine_targets: usize,
    /// Taken by threads above the port only, for the submit alone.
    sending: Mutex<Sending>,
    /// The most commands the queue holds.
    pub(crate) capacity: usize,
    /// Per command in the queue: the client's command it is a part of, and its target.
    parts: Mutex<HashMap<CommandId, (CommandId, TargetId)>>,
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
        usize::from(target) < self.machine_targets
    }

    fn front(&self, target: TargetId) -> Option<usize> {
        let index = usize::from(target).checked_sub(self.machine_targets)?;
        (index < self.targets.len()).then_some(index)
    }

    pub(crate) fn reading(&self, target: TargetId, readings: &[Reading]) -> Option<Reading> {
        match self.front(target) {
            Some(front) => Some(self.targets[front].reading(readings)),
            None => readings.get(usize::from(target)).copied(),
        }
    }

    /// The machine's commands for a command to `target`, and the abstraction it was for.
    pub(crate) fn parts(
        &self,
        target: TargetId,
        value: Value,
    ) -> Result<(Vec<(TargetId, Value)>, Option<usize>), Reason> {
        if self.of_the_machine(target) {
            return Ok((vec![(target, value)], None));
        }
        let front = self.front(target).ok_or(Reason::UnknownTarget)?;
        let parts = self.targets[front].commands(value, &self.state().readings)?;
        match parts.iter().all(|(part, _)| self.of_the_machine(*part)) {
            true => Ok((parts, Some(front))),
            false => Err(Reason::UnknownTarget),
        }
    }

    /// Puts the commands in the queue as one, if it has room for all. The id of the client's
    /// command, which its outcome carries.
    pub(crate) fn try_submit(
        &self,
        client: ClientId,
        parts: &[(TargetId, Value)],
        front: Option<usize>,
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
        let whole = Whole { left: queued.len(), parts: Vec::new(), client, front };
        self.wholes.lock().expect("no holder panics").insert(id, whole);
        let of_this = queued.iter().map(|part| (part.id, (id, part.target)));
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
    #[error("the pump thread did not start: {0}")]
    Thread(#[from] io::Error),
}

/// The description clients get: the machine's targets, then the abstractions, with every
/// target an abstraction is made of described as a part of it.
fn described(machine: &Description, targets: &[Box<dyn FrontTarget>]) -> Result<Description, StartError> {
    let mut described = machine.clone();
    described.targets.extend(targets.iter().map(|target| target.info()));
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
    match problems.is_empty() {
        true => Ok(described),
        false => Err(StartError::MadeOf(problems)),
    }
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
    let machine_targets = description.targets.len();
    let with_front = described(&description, &targets)?;
    let of_the_cycle = |target: &TargetInfo| {
        bus_target::ALL.contains(&target.name.as_str()).then(|| CYCLE_DISPLAY_GROUP.to_owned())
    };
    let display_groups = (description.targets.iter().map(of_the_cycle))
        .chain(targets.iter().map(|target| target.display_group()))
        .collect();
    let shared = Arc::new(Shared {
        description: Arc::new(with_front),
        machine_targets,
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
    let clients = Clients { shared: shared.clone(), requests, display_groups };
    let pump = Pump {
        follows: shared.description.targets.iter().map(|_| Vec::new()).collect(),
        shared,
        clients: HashMap::new(),
        to_send: Vec::new(),
    };
    std::thread::Builder::new().name("pump".into()).spawn(move || pump.run(updates, requested))?;
    Ok(clients)
}

/// One client following one target.
struct Follow {
    client: ClientId,
    /// The fewest periods between two readings it is told; 0 and 1 are every change.
    apart: u64,
    /// The value it was told last, and in which period.
    told: (Value, u64),
}

struct Pump {
    shared: Arc<Shared>,
    clients: HashMap<ClientId, (Mail, Arc<AtomicBool>)>,
    /// Per target of the description, who follows it.
    follows: Vec<Vec<Follow>>,
    /// Commands of the pump's own that found no room yet; sent first at its next wake.
    to_send: Vec<(TargetId, Value)>,
}

impl Pump {
    fn run(mut self, mut updates: Updates, requested: Receiver<Request>) {
        while let Some(update) = updates.wait() {
            let state = Arc::new(update.state.clone());
            *self.shared.state.lock().expect("no holder panics") = state.clone();
            let (now, readings) = (state.period, &state.readings);
            for request in requested.try_iter() {
                self.request(request, readings, now);
            }
            for event in update.events {
                match event {
                    Event::Outcome { id, outcome, period, .. } => self.outcome(id, outcome, period),
                    // Every change the port reports reaches those who asked for every change,
                    // also one that a later change in the same state has undone.
                    Event::Changed { target, value, period, .. } => {
                        let reading = Reading { value, fresh_at: readings[usize::from(target)].fresh_at };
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
        self.shared.ended.store(true, Ordering::Relaxed);
        self.shared.room.notify_waiters();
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
            let every_change = follow.apart <= 1;
            let now = if reported { every_change } else { period >= at + follow.apart.max(1) };
            if now && reading.value != told {
                follow.told = (reading.value, period);
                due.push(follow.client);
            }
        }
        for client in due {
            self.send(client, Message::Reading { target, reading, period });
        }
    }

    fn request(&mut self, request: Request, readings: &[Reading], now: u64) {
        match request {
            Request::Connect(client, mail, disconnected) => {
                self.clients.insert(client, (mail, disconnected));
            }
            Request::Disconnect(client) => self.disconnect(client),
            Request::Follow(client, target, apart) => {
                // A target nobody has is followed by nobody.
                let Some(reading) = self.shared.reading(target, readings) else { return };
                self.send(client, Message::Reading { target, reading, period: now });
                let follows = &mut self.follows[usize::from(target)];
                follows.retain(|follow| follow.client != client);
                follows.push(Follow { client, apart, told: (reading.value, now) });
            }
            Request::Unfollow(client, target) => {
                if let Some(of) = self.follows.get_mut(usize::from(target)) {
                    of.retain(|follow| follow.client != client);
                }
            }
            Request::Applied(client, id) => {
                self.send(client, Message::Outcome { id, outcome: Outcome::Applied, period: now })
            }
        }
    }

    fn outcome(&mut self, id: CommandId, outcome: Outcome, period: u64) {
        let part = self.shared.parts.lock().expect("no holder panics").remove(&id);
        let Some((of, target)) = part else { return };
        let mut wholes = self.shared.wholes.lock().expect("no holder panics");
        let Some(whole) = wholes.get_mut(&of) else { return };
        whole.parts.push((target, outcome));
        whole.left -= 1;
        if whole.left > 0 {
            return;
        }
        let whole = wholes.remove(&of).expect("just seen");
        drop(wholes);
        let applied = |(_, outcome): &(TargetId, Outcome)| *outcome == Outcome::Applied;
        let rejected = whole.parts.iter().find(|part| !applied(part));
        if let (Some(front), Some(_)) = (whole.front, rejected)
            && whole.parts.iter().any(applied)
        {
            self.to_send.extend(self.shared.targets[front].after_a_rejection(&whole.parts));
        }
        let outcome = rejected.map_or(Outcome::Applied, |(_, outcome)| *outcome);
        self.send(whole.client, Message::Outcome { id: of, outcome, period });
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
