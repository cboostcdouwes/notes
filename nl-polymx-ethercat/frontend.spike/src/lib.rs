//! Throwaway spike of K1 (`../frontend.md`): one pump thread above the port. It reads the port,
//! gives each client only what it asked for, keeps the front end's own targets, and runs the
//! machine's behaviours on that same thread, polled after every published state.

pub mod delivery;

use ethercat_port::{Command, Commands, Description, Event, Outcome, Port, TargetId, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll, Waker};
use std::thread;

/// What a client is sent: the outcome of its own command, and the values of what it follows.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Outcome { id: u64, outcome: Outcome, period: u64 },
    Value { target: String, value: Value, period: u64 },
}

/// Who gets a command's outcome.
enum Waiter {
    Client(mpsc::Sender<Message>),
    Behaviour,
}

struct Shared {
    description: Arc<Description>,
    /// The port's one way in, with the next command's id.
    commands: Mutex<(Commands, u64)>,
    waiters: Mutex<HashMap<u64, Waiter>>,
}

impl Shared {
    fn next_id(&self) -> u64 {
        let mut commands = self.commands.lock().unwrap();
        commands.1 += 1;
        commands.1
    }

    /// Submits from the caller's own thread, so a command waits for no pump.
    fn submit(&self, target: TargetId, value: Value, waiter: Waiter) -> u64 {
        let mut commands = self.commands.lock().unwrap();
        commands.1 += 1;
        let id = commands.1;
        self.waiters.lock().unwrap().insert(id, waiter);
        commands.0.submit(Command { id, target, value }).expect("room in the command queue");
        id
    }
}

enum Request {
    Follow(String, mpsc::Sender<Message>),
    /// A command to a target of the front end's own.
    Front { id: u64, name: String, value: Value, reply: mpsc::Sender<Message> },
}

/// Makes clients. A transport holds one and makes a client per connection.
#[derive(Clone)]
pub struct Clients {
    shared: Arc<Shared>,
    requests: mpsc::Sender<Request>,
}

pub struct Client {
    shared: Arc<Shared>,
    requests: mpsc::Sender<Request>,
    sender: mpsc::Sender<Message>,
    pub messages: mpsc::Receiver<Message>,
}

impl Clients {
    pub fn client(&self) -> Client {
        let (sender, messages) = mpsc::channel();
        Client { shared: self.shared.clone(), requests: self.requests.clone(), sender, messages }
    }
}

impl Client {
    /// Gives a command to a target of the machine or of the front end; its outcome comes as a
    /// message with the id returned.
    pub fn command(&self, name: &str, value: Value) -> u64 {
        match self.shared.description.target(name) {
            Some(target) => self.shared.submit(target, value, Waiter::Client(self.sender.clone())),
            None => {
                let id = self.shared.next_id();
                let (name, reply) = (name.to_owned(), self.sender.clone());
                self.requests.send(Request::Front { id, name, value, reply }).unwrap();
                id
            }
        }
    }

    /// From now on the target's value comes as a message: at once, and on every change.
    pub fn follow(&self, name: &str) {
        self.requests.send(Request::Follow(name.to_owned(), self.sender.clone())).unwrap();
    }
}

struct IoState {
    shared: Arc<Shared>,
    period: Cell<u64>,
    readings: RefCell<Vec<Value>>,
    outcomes: RefCell<HashMap<u64, Outcome>>,
    /// The front end's own targets, by name.
    front: RefCell<HashMap<String, Value>>,
    front_changed: RefCell<Vec<String>>,
}

/// What a behaviour is given: the machine as of the latest published state.
#[derive(Clone)]
pub struct Io(Rc<IoState>);

impl Io {
    pub fn target(&self, name: &str) -> TargetId {
        self.0.shared.description.target(name).unwrap_or_else(|| panic!("no target {name}"))
    }

    pub fn period(&self) -> u64 {
        self.0.period.get()
    }

    /// Gives a command and waits for its outcome.
    pub async fn set(&self, target: TargetId, value: Value) -> Outcome {
        let id = self.0.shared.submit(target, value, Waiter::Behaviour);
        poll_fn(|_| match self.0.outcomes.borrow_mut().remove(&id) {
            Some(outcome) => Poll::Ready(outcome),
            None => Poll::Pending,
        })
        .await
    }

    /// Waits until a target reads this value.
    pub async fn until(&self, target: TargetId, value: Value) {
        let reads = || self.0.readings.borrow()[usize::from(target)] == value;
        poll_fn(|_| if reads() { Poll::Ready(()) } else { Poll::Pending }).await
    }

    pub fn set_front(&self, name: &str, value: Value) {
        self.0.front.borrow_mut().insert(name.to_owned(), value);
        self.0.front_changed.borrow_mut().push(name.to_owned());
    }

    /// Waits until a target of the front end's own has this value.
    pub async fn until_front(&self, name: &str, value: Value) {
        let has = || self.0.front.borrow().get(name) == Some(&value);
        poll_fn(|_| if has() { Poll::Ready(()) } else { Poll::Pending }).await
    }
}

pub type Running = Pin<Box<dyn Future<Output = ()>>>;
/// A behaviour of the machine: called once on the pump thread, it gives the future that is
/// polled there after every published state.
pub type Behaviour = Box<dyn FnOnce(Io) -> Running + Send>;

/// Starts the pump thread, which runs until the realtime part ends.
pub fn pump(port: Port, front: Vec<(&'static str, Value)>, behaviours: Vec<Behaviour>) -> Clients {
    let Port { description, commands, mut updates, .. } = port;
    let shared = Arc::new(Shared {
        description,
        commands: Mutex::new((commands, 0)),
        waiters: Mutex::new(HashMap::new()),
    });
    let (requests, requested) = mpsc::channel();
    let clients = Clients { shared: shared.clone(), requests };
    thread::Builder::new().name("pump".into()).spawn(move || {
        let front = front.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
        let io = Io(Rc::new(IoState {
            shared: shared.clone(),
            period: Cell::new(0),
            readings: RefCell::default(),
            outcomes: RefCell::default(),
            front: RefCell::new(front),
            front_changed: RefCell::default(),
        }));
        let mut running: Vec<Running> = behaviours.into_iter().map(|start| start(io.clone())).collect();
        let mut followers: HashMap<String, Vec<mpsc::Sender<Message>>> = HashMap::new();
        let tell = |followers: &HashMap<String, Vec<mpsc::Sender<Message>>>, name: &str, value, period| {
            for follower in followers.get(name).into_iter().flatten() {
                // A client that is gone gets nothing.
                let _ = follower.send(Message::Value { target: name.to_owned(), value, period });
            }
        };
        let mut context = Context::from_waker(Waker::noop());
        while let Some(update) = updates.wait() {
            let now = update.state.period;
            io.0.period.set(now);
            let values = update.state.readings.iter().map(|reading| reading.value);
            io.0.readings.replace(values.collect());
            for event in update.events {
                match event {
                    Event::Outcome { id, outcome, period } => {
                        match shared.waiters.lock().unwrap().remove(&id) {
                            Some(Waiter::Client(client)) => {
                                let _ = client.send(Message::Outcome { id, outcome, period });
                            }
                            Some(Waiter::Behaviour) => {
                                io.0.outcomes.borrow_mut().insert(id, outcome);
                            }
                            None => {}
                        }
                    }
                    Event::Changed { target, value, period } => {
                        let name = &shared.description.targets[usize::from(target)].name;
                        tell(&followers, name, value, period);
                    }
                    _ => {}
                }
            }
            for request in requested.try_iter() {
                match request {
                    Request::Follow(name, client) => {
                        let present = match shared.description.target(&name) {
                            Some(target) => Some(io.0.readings.borrow()[usize::from(target)]),
                            None => io.0.front.borrow().get(&name).copied(),
                        };
                        if let Some(value) = present {
                            let message = Message::Value { target: name.clone(), value, period: now };
                            let _ = client.send(message);
                        }
                        followers.entry(name).or_default().push(client);
                    }
                    Request::Front { id, name, value, reply } => {
                        io.set_front(&name, value);
                        let outcome = Outcome::Applied;
                        let _ = reply.send(Message::Outcome { id, outcome, period: now });
                    }
                }
            }
            running.retain_mut(|behaviour| behaviour.as_mut().poll(&mut context).is_pending());
            for name in io.0.front_changed.take() {
                let value = io.0.front.borrow()[&name];
                tell(&followers, &name, value, now);
            }
        }
    })
    .expect("the pump thread starts");
    clients
}
