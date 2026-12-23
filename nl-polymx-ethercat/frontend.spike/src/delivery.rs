//! Throwaway spike of the first front end (`../frontend.md`): delivery to clients and targets
//! of the machine's own, without behaviours. A command is turned into the machine's commands on
//! the caller's thread and goes into the queue at once; values and outcomes come through the
//! pump thread, which never waits.

use crate::Message;
use ethercat_port::{
    Command, Commands, Description, Event, Outcome, Port, Reason, TargetId, Value,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// A target the machine's crate makes of the machine's targets.
pub trait FrontTarget: Send + Sync {
    /// The commands that carry out a command to this target, taken by one cycle together, or
    /// why it is refused before anything is sent. Runs on the caller's thread, with the
    /// readings of the latest published state.
    fn commands(&self, value: Value, readings: &[Value]) -> Result<Vec<(TargetId, Value)>, Reason>;
    /// What is sent when one of those commands was rejected and another was applied; `parts`
    /// are their targets with the outcome of each.
    fn after_a_rejection(&self, _parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        Vec::new()
    }
    /// Its value, made of the latest readings. Runs on the pump thread, only while a client
    /// follows the target.
    fn value(&self, readings: &[Value]) -> Value;
}

/// How long clients may keep things waiting.
#[derive(Debug, Clone, Copy)]
pub struct ClientLimits {
    /// How many unread messages a client may have before it is disconnected.
    pub unread: usize,
    /// How long a command waits for room in the command queue.
    pub queue_wait: Duration,
}

/// Why a command was not given to the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotGiven {
    /// Refused by the front target's own check.
    Rejected(Reason),
    /// The command queue had no room within the time clients may wait.
    QueueFull,
}

type ClientId = u64;
type Mail = mpsc::SyncSender<Message>;

/// A client's command whose parts are under way: applied when every part is.
struct Whole {
    left: usize,
    parts: Vec<(TargetId, Outcome)>,
    client: ClientId,
    /// The front target the command was for, if it was for one.
    front: Option<String>,
}

struct Shared {
    description: Arc<Description>,
    /// The port's one way in, with the last id given.
    commands: Mutex<(Commands, u64)>,
    /// Per command in the queue: the client's command it is a part of, and its target.
    parts: Mutex<HashMap<u64, (u64, TargetId)>>,
    wholes: Mutex<HashMap<u64, Whole>>,
    /// The readings of the latest published state, for a front target's commands.
    readings: Mutex<Vec<Value>>,
    targets: HashMap<String, Box<dyn FrontTarget>>,
    limits: ClientLimits,
    next_client: AtomicU64,
}

enum Request {
    Connect(ClientId, Mail),
    Disconnect(ClientId),
    Follow(ClientId, String),
    Unfollow(ClientId, String),
    /// The target's value every so many periods.
    Every(ClientId, String, u64),
    /// A command that became no commands is applied.
    Applied(ClientId, u64),
}

#[derive(Clone)]
pub struct Clients {
    shared: Arc<Shared>,
    requests: mpsc::Sender<Request>,
}

pub struct Client {
    id: ClientId,
    shared: Arc<Shared>,
    requests: mpsc::Sender<Request>,
    /// Ends when the client was disconnected for not reading.
    pub messages: mpsc::Receiver<Message>,
}

impl Clients {
    pub fn client(&self) -> Client {
        let (mail, messages) = mpsc::sync_channel(self.shared.limits.unread);
        let id = self.shared.next_client.fetch_add(1, Ordering::Relaxed);
        self.requests.send(Request::Connect(id, mail)).unwrap();
        Client { id, shared: self.shared.clone(), requests: self.requests.clone(), messages }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Disconnect(self.id));
    }
}

impl Client {
    /// Gives a command; its outcome comes as a message with the id returned. While the command
    /// queue is full it waits, in the order the commands were given.
    pub fn command(&self, name: &str, value: Value) -> Result<u64, NotGiven> {
        let shared = &self.shared;
        let readings = shared.readings.lock().unwrap().clone();
        let front = shared.targets.get(name);
        let parts = match (shared.description.target(name), front) {
            (Some(target), _) => Ok(vec![(target, value)]),
            (None, Some(front)) => front.commands(value, &readings),
            (None, None) => Err(Reason::UnknownTarget),
        };
        let parts = parts.map_err(NotGiven::Rejected)?;

        // Held while waiting for room, so that no later command goes ahead of this one.
        let mut commands = shared.commands.lock().unwrap();
        commands.1 += 1;
        let id = commands.1;
        if parts.is_empty() {
            self.requests.send(Request::Applied(self.id, id)).unwrap();
            return Ok(id);
        }
        let queued: Vec<Command> = parts
            .iter()
            .map(|(target, value)| {
                commands.1 += 1;
                Command { id: commands.1, target: *target, value: *value }
            })
            .collect();
        let whole = Whole {
            left: queued.len(),
            parts: Vec::new(),
            client: self.id,
            front: front.map(|_| name.to_owned()),
        };
        shared.wholes.lock().unwrap().insert(id, whole);
        let of_this = queued.iter().map(|part| (part.id, (id, part.target)));
        shared.parts.lock().unwrap().extend(of_this);
        let until = Instant::now() + shared.limits.queue_wait;
        while commands.0.submit_all(&queued).is_err() {
            if Instant::now() >= until {
                shared.wholes.lock().unwrap().remove(&id);
                let mut parts = shared.parts.lock().unwrap();
                queued.iter().for_each(|part| drop(parts.remove(&part.id)));
                return Err(NotGiven::QueueFull);
            }
            thread::sleep(Duration::from_micros(100));
        }
        Ok(id)
    }

    /// From now on the target's value comes as a message: at once, and on every change.
    pub fn follow(&self, name: &str) {
        self.requests.send(Request::Follow(self.id, name.to_owned())).unwrap();
    }

    pub fn unfollow(&self, name: &str) {
        self.requests.send(Request::Unfollow(self.id, name.to_owned())).unwrap();
    }

    /// From now on the target's value comes as a message every `periods` periods.
    pub fn every(&self, name: &str, periods: u64) {
        self.requests.send(Request::Every(self.id, name.to_owned(), periods)).unwrap();
    }
}

/// What the pump thread keeps.
struct Pump {
    shared: Arc<Shared>,
    clients: HashMap<ClientId, Mail>,
    followers: HashMap<String, Vec<ClientId>>,
    /// The followed front targets, with the value their followers were told last.
    told: HashMap<String, Value>,
    every: Vec<(ClientId, String, u64)>,
    /// Commands of the pump's own that found no room yet; sent first at its next wake.
    to_send: Vec<(TargetId, Value)>,
}

impl Pump {
    /// A client whose mail is full has stopped reading: it is disconnected, which ends its
    /// `messages`.
    fn send(&mut self, client: ClientId, message: Message) {
        if let Some(mail) = self.clients.get(&client)
            && mail.try_send(message).is_err()
        {
            self.disconnect(client);
        }
    }

    fn disconnect(&mut self, client: ClientId) {
        self.clients.remove(&client);
        self.followers.values_mut().for_each(|of| of.retain(|follower| *follower != client));
        self.every.retain(|(of, ..)| *of != client);
    }

    fn tell(&mut self, name: &str, value: Value, period: u64) {
        for follower in self.followers.get(name).cloned().unwrap_or_default() {
            self.send(follower, Message::Value { target: name.to_owned(), value, period });
        }
    }

    fn value(&self, name: &str, readings: &[Value]) -> Option<Value> {
        match self.shared.description.target(name) {
            Some(target) => Some(readings[usize::from(target)]),
            None => self.shared.targets.get(name).map(|front| front.value(readings)),
        }
    }

    fn request(&mut self, request: Request, readings: &[Value], now: u64) {
        match request {
            Request::Connect(client, mail) => drop(self.clients.insert(client, mail)),
            Request::Disconnect(client) => self.disconnect(client),
            Request::Follow(client, name) => {
                let Some(value) = self.value(&name, readings) else { return };
                self.send(client, Message::Value { target: name.clone(), value, period: now });
                if self.shared.targets.contains_key(&name) {
                    self.told.entry(name.clone()).or_insert(value);
                }
                self.followers.entry(name).or_default().push(client);
            }
            Request::Unfollow(client, name) => {
                if let Some(of) = self.followers.get_mut(&name) {
                    of.retain(|follower| *follower != client);
                }
            }
            Request::Every(client, name, periods) => self.every.push((client, name, periods.max(1))),
            Request::Applied(client, id) => {
                self.send(client, Message::Outcome { id, outcome: Outcome::Applied, period: now })
            }
        }
    }

    fn outcome(&mut self, id: u64, outcome: Outcome, period: u64) {
        let Some((of, target)) = self.shared.parts.lock().unwrap().remove(&id) else { return };
        let mut wholes = self.shared.wholes.lock().unwrap();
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
        if let (Some(front), Some(_)) = (&whole.front, rejected)
            && whole.parts.iter().any(applied)
        {
            self.to_send.extend(self.shared.targets[front].after_a_rejection(&whole.parts));
        }
        let outcome = rejected.map_or(Outcome::Applied, |(_, outcome)| *outcome);
        self.send(whole.client, Message::Outcome { id: of, outcome, period });
    }

    /// Sends the pump's own commands where the queue is free and has room; never waits.
    fn send_own(&mut self) {
        if self.to_send.is_empty() {
            return;
        }
        let Ok(mut commands) = self.shared.commands.try_lock() else { return };
        let own: Vec<Command> = self
            .to_send
            .iter()
            .map(|(target, value)| {
                commands.1 += 1;
                Command { id: commands.1, target: *target, value: *value }
            })
            .collect();
        if commands.0.submit_all(&own).is_ok() {
            self.to_send.clear();
        }
    }
}

/// Starts the pump thread, which runs until the realtime part ends.
pub fn pump(port: Port, targets: Vec<(&'static str, Box<dyn FrontTarget>)>, limits: ClientLimits) -> Clients {
    let Port { description, commands, mut updates, .. } = port;
    let shared = Arc::new(Shared {
        description,
        commands: Mutex::new((commands, 0)),
        parts: Mutex::default(),
        wholes: Mutex::default(),
        // Before the first published state: the readings the cycle started with.
        readings: Mutex::new(updates.last().readings.iter().map(|r| r.value).collect()),
        targets: targets.into_iter().map(|(name, target)| (name.to_owned(), target)).collect(),
        limits,
        next_client: AtomicU64::new(0),
    });
    let (requests, requested) = mpsc::channel();
    let clients = Clients { shared: shared.clone(), requests };
    thread::Builder::new().name("pump".into()).spawn(move || {
        let mut pump = Pump {
            shared,
            clients: HashMap::new(),
            followers: HashMap::new(),
            told: HashMap::new(),
            every: Vec::new(),
            to_send: Vec::new(),
        };
        while let Some(update) = updates.wait() {
            let now = update.state.period;
            let readings: Vec<Value> = update.state.readings.iter().map(|r| r.value).collect();
            pump.shared.readings.lock().unwrap().clone_from(&readings);
            for request in requested.try_iter() {
                pump.request(request, &readings, now);
            }
            for event in update.events {
                match event {
                    Event::Outcome { id, outcome, period } => pump.outcome(id, outcome, period),
                    Event::Changed { target, value, period } => {
                        let name = pump.shared.description.targets[usize::from(target)].name.clone();
                        pump.tell(&name, value, period);
                    }
                    _ => {}
                }
            }
            if update.events_lost > 0 {
                // Changes were lost below the port: every follower gets the present value.
                for name in pump.followers.keys().cloned().collect::<Vec<_>>() {
                    if let Some(value) = pump.value(&name, &readings) {
                        pump.tell(&name, value, now);
                    }
                }
            }
            for name in pump.told.keys().cloned().collect::<Vec<_>>() {
                let value = pump.shared.targets[&name].value(&readings);
                // A change as the port defines one: a position that moves is none.
                if value.changed(&pump.told[&name]) {
                    pump.tell(&name, value, now);
                }
                pump.told.insert(name, value);
            }
            for (client, name, periods) in pump.every.clone() {
                if now % periods == 0
                    && let Some(value) = pump.value(&name, &readings)
                {
                    pump.send(client, Message::Value { target: name, value, period: now });
                }
            }
            pump.send_own();
        }
    })
    .expect("the pump thread starts");
    clients
}
