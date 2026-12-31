//! The cycle on the simulated ring for a test of what is above its port: the port goes to a front end,
//! and the test steps the cycle. No period passes by itself, so nothing waits for one.

use crate::SteppedClock;
use ethercat_port::Port;
use ethercat_realtime::{
    Config, Cycle, MailboxServer, RealtimeConfig, SimBus, SimDevice, SimHandle, StartError, Started, WakeUp, build,
};
use std::cell::{Cell, RefCell, RefMut};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tower_service::Service;

const GIVES_UP_AFTER: Duration = Duration::from_secs(20);

/// Dropping it ends the realtime part.
pub struct SteppedCycle {
    pub cycle: Cycle<SimBus>,
    /// The cycle's clock. Every step begins a period after the one before, and later after a
    /// [`stall`](SteppedCycle::stall).
    pub clock: SteppedClock,
    /// Carries out what was asked of the mailbox before every step, on the stepping thread.
    pub mailbox: Option<MailboxServer<SimBus>>,
    pub sim: SimHandle,
    pub period: Duration,
    reader_is_at: Box<dyn Fn() -> u64 + Send>,
}

impl SteppedCycle {
    pub fn start(
        config: Config,
        ring: Vec<Box<dyn SimDevice>>,
        realtime: &RealtimeConfig,
    ) -> Result<(Port, SteppedCycle), StartError> {
        let period = config.period();
        let (bus, sim) = SimBus::with_ring(ring, period);
        let Started { mut cycle, port, mailbox } = build(config, bus, realtime)?;
        let clock = SteppedClock::new();
        let timed_by = clock.clone();
        cycle.time_by(move || timed_by.now());
        Ok((
            port,
            SteppedCycle { cycle, clock, mailbox: Some(mailbox), sim, period, reader_is_at: Box::new(|| u64::MAX) },
        ))
    }

    /// From now on a period is over once the port's reader has it: `is_at` tells the last it has.
    pub fn waits_for_the_reader(&mut self, is_at: impl Fn() -> u64 + Send + 'static) {
        self.reader_is_at = Box::new(is_at);
    }

    pub fn step(&mut self) {
        self.serve_the_mailbox();
        self.step_with_the_mailbox_busy();
    }

    /// One period in which the mailbox thread is still at something it was given before.
    pub fn step_with_the_mailbox_busy(&mut self) {
        let before = (self.reader_is_at)();
        self.clock.pass(self.period);
        self.cycle.step(WakeUp::ON_TIME);
        let since = Instant::now();
        while before != u64::MAX && (self.reader_is_at)() <= before {
            assert!(since.elapsed() < GIVES_UP_AFTER, "the reader of the port never has the period");
            // Asleep and not yielding: with many tests at once the reader's thread needs the processor.
            std::thread::sleep(Duration::from_micros(20));
        }
    }

    /// The server is late for its next period by this time, in which the devices hear nothing.
    pub fn stall(&self, time: Duration) {
        self.clock.pass(time);
        self.sim.pass_without_a_frame(time);
    }

    /// From now on the mailbox does not wait for a step, nor a step for the mailbox.
    pub fn serves_the_mailbox_meanwhile(&mut self) {
        let mailbox = self.mailbox.take().expect("it does so already");
        std::thread::spawn(move || mailbox.serve());
    }

    pub fn serve_the_mailbox(&mut self) {
        if let Some(mailbox) = &mut self.mailbox {
            mailbox.serve_pending();
        }
    }

    pub fn steps(&mut self, count: usize) {
        (0..count).for_each(|_| self.step());
    }

    /// Steps until it is so.
    pub fn until(&mut self, what: &str, mut is_so: impl FnMut() -> bool) {
        let since = Instant::now();
        while !is_so() {
            assert!(since.elapsed() < GIVES_UP_AFTER, "it does not come to it: {what}");
            self.step();
        }
    }

    /// What comes of `awaited`. Periods pass meanwhile.
    pub async fn during<T>(&mut self, awaited: impl Future<Output = T>) -> T {
        crate::passing(|| self.step(), awaited).await
    }
}

/// A [`SteppedCycle`] for all that lets it step: the test, and the calls of its clients.
#[derive(Clone)]
pub struct SharedCycle {
    cycle: Rc<RefCell<Option<SteppedCycle>>>,
    stands_still: Rc<Cell<bool>>,
}

impl SharedCycle {
    pub fn new(cycle: SteppedCycle) -> SharedCycle {
        SharedCycle { cycle: Rc::new(RefCell::new(Some(cycle))), stands_still: Rc::default() }
    }

    pub fn cycle(&self) -> RefMut<'_, SteppedCycle> {
        RefMut::map(self.cycle.borrow_mut(), |cycle| cycle.as_mut().expect("the realtime part has not ended"))
    }

    pub fn realtime_part_ends(&self) {
        self.cycle.take();
    }

    /// From now on no period passes during a call.
    pub fn stands_still(&self) {
        self.stands_still.set(true);
    }

    fn step(&self) {
        if self.stands_still.get() {
            return;
        }
        if let Some(cycle) = &mut *self.cycle.borrow_mut() {
            cycle.step();
        }
    }

    /// What comes of `awaited`, such as the next message of a stream. Periods pass meanwhile.
    pub async fn during<T>(&self, awaited: impl Future<Output = T>) -> T {
        crate::passing(|| self.step(), awaited).await
    }

    /// A client's connection to a server over the cycle: periods pass while a call is under way.
    pub fn during_calls<Connection>(&self, connection: Connection) -> Stepping<Connection> {
        Stepping { connection, cycle: self.clone() }
    }
}

#[derive(Clone)]
pub struct Stepping<Connection> {
    connection: Connection,
    cycle: SharedCycle,
}

impl<Request, Connection> Service<Request> for Stepping<Connection>
where
    Connection: Service<Request, Response: 'static, Error: 'static, Future: 'static>,
{
    type Response = Connection::Response;
    type Error = Connection::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>>>>;

    fn poll_ready(&mut self, context: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.connection.poll_ready(context)
    }

    fn call(&mut self, request: Request) -> Self::Future {
        let (answer, cycle) = (self.connection.call(request), self.cycle.clone());
        Box::pin(async move { cycle.during(answer).await })
    }
}
