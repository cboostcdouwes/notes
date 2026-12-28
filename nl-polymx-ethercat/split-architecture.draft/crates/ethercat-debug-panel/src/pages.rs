//! What an open page has of its own: how often it takes a target's reading, and the levels it
//! has this program toggle in place of a client the machine expects (a heartbeat, for one).
//! Both end when the page leaves.

use crate::json::{Given, GivenCommand};
use crate::machine::Machine;
use ethercat_grpc::proto::{outcome, outcomes, value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

/// The shortest time between two toggles a page can ask for.
pub const FASTEST: Duration = Duration::from_millis(10);

/// What a page is told about a level it has toggled: sent when the toggling starts and
/// whenever its commands start or stop being applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub target: String,
    pub every: Duration,
    /// Whether the last toggle was applied.
    pub applied: bool,
}

struct Page {
    told: mpsc::Sender<Told>,
    toggling: HashMap<String, JoinHandle<()>>,
    /// The least time between two readings of one target that the page is sent.
    at_most_every: watch::Sender<Duration>,
}

/// What a page's stream is handed when it opens.
pub struct Opened {
    /// The page's number, by which it asks for anything of its own.
    pub number: u64,
    /// What the page is to be told about the levels it has toggled.
    pub tells: mpsc::Receiver<Told>,
    /// The least time between two readings of one target, as the page last asked for it.
    pub at_most_every: watch::Receiver<Duration>,
}

/// The pages that are open, by the number each got with its stream of readings.
#[derive(Default)]
pub struct Pages {
    last: AtomicU64,
    open: Mutex<HashMap<u64, Page>>,
}

/// No page with this number has its stream open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoSuchPage;

impl Pages {
    /// A page whose stream opened, taking a target's reading no more often than `at_most_every`
    /// until it asks otherwise.
    pub fn open(&self, at_most_every: Duration) -> Opened {
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let (told, tells) = mpsc::channel(16);
        let (at_most_every, asked) = watch::channel(at_most_every);
        let page = Page { told, toggling: HashMap::new(), at_most_every };
        self.open.lock().expect("no holder panics").insert(number, page);
        Opened { number, tells, at_most_every: asked }
    }

    /// The page takes a target's reading no more often than `at_most_every` from now on.
    pub fn read_at_most_every(&self, number: u64, at_most_every: Duration) -> Result<(), NoSuchPage> {
        let open = self.open.lock().expect("no holder panics");
        let page = open.get(&number).ok_or(NoSuchPage)?;
        page.at_most_every.send_replace(at_most_every);
        Ok(())
    }

    /// The page left: every level it had toggled stays as it is.
    pub fn close(&self, number: u64) {
        let page = self.open.lock().expect("no holder panics").remove(&number);
        for toggling in page.into_iter().flat_map(|page| page.toggling.into_values()) {
            toggling.abort();
        }
    }

    /// Toggles `target` every `every` for the page, from now on; `None` stops it.
    pub fn stand_in(
        &self,
        number: u64,
        machine: &Machine,
        target: &str,
        every: Option<Duration>,
    ) -> Result<(), NoSuchPage> {
        let mut open = self.open.lock().expect("no holder panics");
        let page = open.get_mut(&number).ok_or(NoSuchPage)?;
        if let Some(before) = page.toggling.remove(target) {
            before.abort();
        }
        if let Some(every) = every {
            let every = every.max(FASTEST);
            let toggling = tokio::spawn(toggle(machine.clone(), target.to_owned(), every, page.told.clone()));
            page.toggling.insert(target.to_owned(), toggling);
        }
        Ok(())
    }
}

/// The level `target` holds now; off where that cannot be read.
async fn level(machine: &Machine, target: &str) -> bool {
    let read = machine.read(vec![target.to_owned()]).await.ok();
    let reading = read.and_then(|read| read.readings.into_iter().next()).and_then(|told| told.reading);
    matches!(reading.and_then(|reading| reading.value).and_then(|value| value.is), Some(value::Is::Digital(true)))
}

async fn toggle(machine: Machine, target: String, every: Duration, told: mpsc::Sender<Told>) {
    let mut level = level(&machine, &target).await;
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_applied = None;
    loop {
        ticks.tick().await;
        level = !level;
        let given = GivenCommand { target: target.clone(), value: Given::Digital(level) };
        let answered = machine.command(vec![given.message()]).await.ok();
        let applied = matches!(
            answered.and_then(|answered| answered.is),
            Some(outcomes::Is::Outcome(outcome)) if matches!(outcome.is, Some(outcome::Is::Applied(_)))
        );
        if last_applied != Some(applied) {
            last_applied = Some(applied);
            let tell = Told { target: target.clone(), every, applied };
            if told.send(tell).await.is_err() {
                return;
            }
        }
    }
}
