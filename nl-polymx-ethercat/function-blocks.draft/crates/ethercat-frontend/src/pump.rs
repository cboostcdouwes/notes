//! The pump thread: the port's one reader. It never waits for a client or for the queue.

use crate::client::{ClientLimits, Clients, Message};
use crate::targets::FrontTarget;
use ethercat_port::{
    Command, CommandId, Commands, Description, Event, Mailbox, Outcome, Port, Reading, Reason,
    State, TargetId, Updates, Value,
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
    Follow(ClientId, TargetId),
    Unfollow(ClientId, TargetId),
    Every(ClientId, TargetId, u64),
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

/// Starts the pump thread, which runs until the realtime part ends. `targets` are the
/// machine's abstractions; they follow the machine's own targets in the description clients
/// get. An error is that the thread did not start.
pub fn start(
    port: Port,
    targets: Vec<Box<dyn FrontTarget>>,
    limits: ClientLimits,
) -> io::Result<Clients> {
    let Port { description, commands, updates, mailbox } = port;
    let machine_targets = description.targets.len();
    let mut with_front = (*description).clone();
    with_front.targets.extend(targets.iter().map(|target| target.info()));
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
    let clients = Clients { shared: shared.clone(), requests };
    let pump = Pump {
        followers: vec![Vec::new(); shared.description.targets.len()],
        told: vec![None; shared.targets.len()],
        shared,
        clients: HashMap::new(),
        every: Vec::new(),
        to_send: Vec::new(),
    };
    std::thread::Builder::new().name("pump".into()).spawn(move || pump.run(updates, requested))?;
    Ok(clients)
}

struct Pump {
    shared: Arc<Shared>,
    clients: HashMap<ClientId, (Mail, Arc<AtomicBool>)>,
    /// Per target of the description, who follows it.
    followers: Vec<Vec<ClientId>>,
    /// Per abstraction, the reading its followers were told last.
    told: Vec<Option<Reading>>,
    every: Vec<(ClientId, TargetId, u64)>,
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
                    Event::Outcome { id, outcome, period } => self.outcome(id, outcome, period),
                    Event::Changed { target, value, period } => {
                        let reading = Reading { value, fresh_at: readings[usize::from(target)].fresh_at };
                        self.tell(target, reading, period);
                    }
                    _ => {}
                }
            }
            if update.events_lost > 0 {
                // Changes were lost below the port: every follower gets the present reading.
                for target in 0..self.shared.machine_targets {
                    self.tell(target as TargetId, readings[target], now);
                }
            }
            for front in 0..self.told.len() {
                let target = (self.shared.machine_targets + front) as TargetId;
                if self.followers[usize::from(target)].is_empty() {
                    self.told[front] = None;
                    continue;
                }
                let reading = self.shared.targets[front].reading(readings);
                // A change as the port defines one: a position that moves is none.
                if self.told[front].is_none_or(|told| reading.value.changed(&told.value)) {
                    self.tell(target, reading, now);
                }
                self.told[front] = Some(reading);
            }
            for (client, target, periods) in self.every.clone() {
                if now % periods == 0
                    && let Some(reading) = self.shared.reading(target, readings)
                {
                    self.send(client, Message::Reading { target, reading, period: now });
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
        self.followers.iter_mut().for_each(|of| of.retain(|follower| *follower != client));
        self.every.retain(|(of, ..)| *of != client);
    }

    fn tell(&mut self, target: TargetId, reading: Reading, period: u64) {
        for follower in self.followers[usize::from(target)].clone() {
            self.send(follower, Message::Reading { target, reading, period });
        }
    }

    fn request(&mut self, request: Request, readings: &[Reading], now: u64) {
        match request {
            Request::Connect(client, mail, disconnected) => {
                self.clients.insert(client, (mail, disconnected));
            }
            Request::Disconnect(client) => self.disconnect(client),
            Request::Follow(client, target) => {
                // A target nobody has is followed by nobody.
                let Some(reading) = self.shared.reading(target, readings) else { return };
                self.send(client, Message::Reading { target, reading, period: now });
                let followers = &mut self.followers[usize::from(target)];
                if !followers.contains(&client) {
                    followers.push(client);
                }
            }
            Request::Unfollow(client, target) => {
                if let Some(of) = self.followers.get_mut(usize::from(target)) {
                    of.retain(|follower| *follower != client);
                }
            }
            Request::Every(client, target, periods) => {
                self.every.retain(|(of, what, _)| (*of, *what) != (client, target));
                if periods > 0 {
                    self.every.push((client, target, periods));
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
        let own: Vec<Command> = self
            .to_send
            .iter()
            .map(|&(target, value)| {
                sending.last_id += 1;
                Command { id: sending.last_id, target, value }
            })
            .collect();
        if sending.commands.submit_all(&own).is_ok() {
            self.to_send.clear();
        }
    }
}
