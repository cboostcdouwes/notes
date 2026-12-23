//! Throwaway spike of the first front end (`../frontend.md`, round 2): delivery to clients and
//! targets of the machine's own, without behaviours. A command is turned into the machine's
//! commands on the caller's thread and goes into the queue at once; values and outcomes come
//! through the pump thread.

use crate::Message;
use ethercat_port::{
    Command, Commands, Description, Event, Outcome, Port, Reason, TargetId, Value,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

/// How many unread messages a client may have before it is disconnected.
const UNREAD: usize = 1024;

/// A target the machine's crate makes of the machine's targets.
pub trait FrontTarget: Send + Sync {
    /// The commands that carry out a command to this target, taken by one cycle together. Runs
    /// on the caller's thread, with the readings of the latest published state.
    fn commands(&self, value: Value, readings: &[Value]) -> Result<Vec<(TargetId, Value)>, Reason>;
    /// What is sent when one of those commands was rejected and another was applied.
    fn after_a_rejection(&self) -> Vec<(TargetId, Value)> {
        Vec::new()
    }
    /// Its value, made of the latest readings. Runs on the pump thread, only while a client
    /// follows the target.
    fn value(&self, readings: &[Value]) -> Value;
}

type Mail = mpsc::SyncSender<Message>;

enum Waiter {
    Client(Mail),
    /// One of the commands a front target's command became; the id of that command.
    Part(u64),
}

/// A front target's command whose parts are under way: applied when every part is.
struct Joined {
    left: usize,
    applied: usize,
    outcome: Outcome,
    client: Mail,
    /// The front target the command was for, if it was for one.
    front: Option<String>,
}

struct Shared {
    description: Arc<Description>,
    /// The port's one way in, with the last id given.
    commands: Mutex<(Commands, u64)>,
    waiters: Mutex<HashMap<u64, Waiter>>,
    joined: Mutex<HashMap<u64, Joined>>,
    /// The readings of the latest published state, for a front target's commands.
    readings: Mutex<Vec<Value>>,
    targets: HashMap<String, Box<dyn FrontTarget>>,
}

enum Request {
    Follow(String, Mail),
}

#[derive(Clone)]
pub struct Clients {
    shared: Arc<Shared>,
    requests: mpsc::Sender<Request>,
}

pub struct Client {
    shared: Arc<Shared>,
    requests: mpsc::Sender<Request>,
    mail: Mail,
    /// Ends when the client was disconnected for not reading.
    pub messages: mpsc::Receiver<Message>,
}

impl Clients {
    pub fn client(&self) -> Client {
        let (mail, messages) = mpsc::sync_channel(UNREAD);
        Client { shared: self.shared.clone(), requests: self.requests.clone(), mail, messages }
    }
}

impl Client {
    /// Gives a command; its outcome comes as a message with the id returned.
    pub fn command(&self, name: &str, value: Value) -> u64 {
        let shared = &self.shared;
        let readings = shared.readings.lock().unwrap().clone();
        let mut commands = shared.commands.lock().unwrap();
        let mut next_id = || {
            commands.1 += 1;
            commands.1
        };
        let id = next_id();
        let parts = match (shared.description.target(name), shared.targets.get(name)) {
            (Some(target), _) => Ok(vec![(target, value)]),
            (None, Some(front)) => front.commands(value, &readings),
            (None, None) => Err(Reason::UnknownTarget),
        };
        let parts = match parts {
            Ok(parts) => parts,
            Err(reason) => {
                let outcome = Outcome::Rejected(reason);
                let _ = self.mail.try_send(Message::Outcome { id, outcome, period: 0 });
                return id;
            }
        };
        let parts: Vec<Command> = parts
            .into_iter()
            .map(|(target, value)| Command { id: next_id(), target, value })
            .collect();
        let mut waiters = shared.waiters.lock().unwrap();
        waiters.extend(parts.iter().map(|part| (part.id, Waiter::Part(id))));
        let joined = Joined {
            left: parts.len(),
            applied: 0,
            outcome: Outcome::Applied,
            client: self.mail.clone(),
            front: shared.targets.contains_key(name).then(|| name.to_owned()),
        };
        shared.joined.lock().unwrap().insert(id, joined);
        commands.0.submit_all(&parts).expect("room in the command queue");
        id
    }

    /// From now on the target's value comes as a message: at once, and on every change.
    pub fn follow(&self, name: &str) {
        self.requests.send(Request::Follow(name.to_owned(), self.mail.clone())).unwrap();
    }
}

/// Starts the pump thread, which runs until the realtime part ends.
pub fn pump(port: Port, targets: Vec<(&'static str, Box<dyn FrontTarget>)>) -> Clients {
    let Port { description, commands, mut updates, .. } = port;
    let shared = Arc::new(Shared {
        description,
        commands: Mutex::new((commands, 0)),
        waiters: Mutex::default(),
        joined: Mutex::default(),
        // Before the first published state: the readings the cycle started with.
        readings: Mutex::new(updates.last().readings.iter().map(|r| r.value).collect()),
        targets: targets.into_iter().map(|(name, target)| (name.to_owned(), target)).collect(),
    });
    let (requests, requested) = mpsc::channel();
    let clients = Clients { shared: shared.clone(), requests };
    thread::Builder::new().name("pump".into()).spawn(move || {
        let mut followers: HashMap<String, Vec<Mail>> = HashMap::new();
        // The followed front targets, with the value their followers were told last.
        let mut told: HashMap<String, Value> = HashMap::new();
        // A client whose mail is full or gone is dropped from the target: it is disconnected.
        let tell = |followers: &mut HashMap<String, Vec<Mail>>, name: &str, value, period| {
            let Some(mails) = followers.get_mut(name) else { return };
            let message = Message::Value { target: name.to_owned(), value, period };
            mails.retain(|mail| mail.try_send(message.clone()).is_ok());
        };
        while let Some(update) = updates.wait() {
            let now = update.state.period;
            let readings: Vec<Value> = update.state.readings.iter().map(|r| r.value).collect();
            shared.readings.lock().unwrap().clone_from(&readings);
            let mut to_stop = Vec::new();
            for event in update.events {
                match event {
                    Event::Outcome { id, outcome, period } => {
                        let Some(Waiter::Part(of)) = shared.waiters.lock().unwrap().remove(&id)
                        else {
                            continue;
                        };
                        let mut joined = shared.joined.lock().unwrap();
                        let whole = joined.get_mut(&of).expect("a part has its whole");
                        whole.left -= 1;
                        match outcome {
                            Outcome::Applied => whole.applied += 1,
                            _ if whole.outcome == Outcome::Applied => whole.outcome = outcome,
                            _ => {}
                        }
                        if whole.left == 0 {
                            let whole = joined.remove(&of).expect("just seen");
                            let outcome = whole.outcome;
                            if let (Some(front), true) = (&whole.front, outcome != Outcome::Applied)
                                && whole.applied > 0
                            {
                                to_stop.extend(shared.targets[front].after_a_rejection());
                            }
                            let _ = whole.client.try_send(Message::Outcome { id: of, outcome, period });
                        }
                    }
                    Event::Changed { target, value, period } => {
                        let name = &shared.description.targets[usize::from(target)].name;
                        tell(&mut followers, name, value, period);
                    }
                    _ => {}
                }
            }
            if !to_stop.is_empty() {
                let mut commands = shared.commands.lock().unwrap();
                let parts: Vec<Command> = to_stop
                    .into_iter()
                    .map(|(target, value)| {
                        commands.1 += 1;
                        Command { id: commands.1, target, value }
                    })
                    .collect();
                commands.0.submit_all(&parts).expect("room in the command queue");
            }
            for Request::Follow(name, mail) in requested.try_iter() {
                let present = match shared.description.target(&name) {
                    Some(target) => Some(readings[usize::from(target)]),
                    None => shared.targets.get(&name).map(|front| front.value(&readings)),
                };
                let Some(value) = present else { continue };
                let _ = mail.try_send(Message::Value { target: name.clone(), value, period: now });
                if shared.targets.contains_key(&name) {
                    told.insert(name.clone(), value);
                }
                followers.entry(name).or_default().push(mail);
            }
            for (name, last) in &mut told {
                let value = shared.targets[name].value(&readings);
                // A change as the port defines one: a position that moves is none.
                if value.changed(last) {
                    tell(&mut followers, name, value, now);
                }
                *last = value;
            }
        }
    })
    .expect("the pump thread starts");
    clients
}
