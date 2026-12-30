//! What an open page has of its own: how often it takes a target's reading, and the levels it
//! has this program toggle in place of a client the machine expects (a heartbeat, for one).
//! Both end when the page leaves; the levels also when the page stops saying that it is there.

use crate::json::{Given, GivenCommand};
use crate::machine::Machine;
use ethercat_grpc::proto::{outcome, outcomes, value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

/// The shortest time between two toggles a page can ask for.
pub const FASTEST: Duration = Duration::from_millis(10);

/// The most streams one browser may hold. A browser opens six connections to one address and
/// keeps every further request back until one is free: what is left is for the commands and for
/// the pages' own files.
pub const STREAMS_OF_A_BROWSER: usize = 4;

/// What a page is told about a level it has toggled: sent when the toggling starts, whenever
/// its commands start or stop being applied, and when it ended because the page did not say
/// that it is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub target: String,
    pub every: Duration,
    /// Whether the last toggle was applied.
    pub applied: bool,
    /// Where the toggling ended: how long the page had not said that it is there.
    pub silent_for: Option<Duration>,
}

struct Page {
    /// The browser the page is in, by the number the page says it has.
    browser: Option<u64>,
    told: mpsc::Sender<Told>,
    /// When the page last said that it is there.
    there_at: watch::Sender<Instant>,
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
pub struct Pages {
    /// How long a level goes on toggling for a page that does not say it is there.
    there_within: Duration,
    last: AtomicU64,
    open: Mutex<HashMap<u64, Page>>,
}

/// No page with this number has its stream open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoSuchPage;

/// The page's browser holds [`STREAMS_OF_A_BROWSER`] streams already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyOfABrowser;

impl Pages {
    pub fn new(there_within: Duration) -> Pages {
        Pages { there_within, last: AtomicU64::new(0), open: Mutex::default() }
    }

    /// A page of `browser` whose stream opened, taking a target's reading no more often than
    /// `at_most_every` until it asks otherwise. A page that names no browser is not counted.
    pub fn open(&self, browser: Option<u64>, at_most_every: Duration) -> Result<Opened, TooManyOfABrowser> {
        let mut open = self.open.lock().expect("no holder panics");
        let of_it = open.values().filter(|page| page.browser.is_some() && page.browser == browser);
        if of_it.count() >= STREAMS_OF_A_BROWSER {
            return Err(TooManyOfABrowser);
        }
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let (told, tells) = mpsc::channel(16);
        let (at_most_every, asked) = watch::channel(at_most_every);
        let there_at = watch::Sender::new(Instant::now());
        open.insert(number, Page { browser, told, there_at, toggling: HashMap::new(), at_most_every });
        Ok(Opened { number, tells, at_most_every: asked })
    }

    /// The page says that it is there: that somebody can see what it shows.
    pub fn is_there(&self, number: u64) -> Result<(), NoSuchPage> {
        let open = self.open.lock().expect("no holder panics");
        open.get(&number).ok_or(NoSuchPage)?.there_at.send_replace(Instant::now());
        Ok(())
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
        for (target, toggling) in page.into_iter().flat_map(|page| page.toggling) {
            if !toggling.is_finished() {
                tracing::warn!(target, page = number, "no longer toggled: the page's stream of readings ended");
            }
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
        if every.is_none() {
            tracing::info!(target, page = number, "no longer toggled: the page stopped it");
        }
        if let Some(every) = every {
            let every = every.max(FASTEST);
            page.there_at.send_replace(Instant::now());
            let there_at = page.there_at.subscribe();
            let there_within = self.there_within;
            let gone = move || Some(there_at.borrow().elapsed()).filter(|silent| *silent > there_within);
            let toggling = toggle(machine.clone(), target.to_owned(), every, gone, page.told.clone());
            let toggling = tokio::spawn(toggling);
            tracing::info!(target, page = number, ?every, "toggled for a page");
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

/// Toggles `target` until its page is `gone`: for how long it has been silent by then.
async fn toggle(
    machine: Machine,
    target: String,
    every: Duration,
    gone: impl Fn() -> Option<Duration>,
    told: mpsc::Sender<Told>,
) {
    let mut level = level(&machine, &target).await;
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_applied = None;
    loop {
        ticks.tick().await;
        if let Some(silent_for) = gone() {
            tracing::warn!(target, ?silent_for, "no longer toggled: its page did not say that it is there");
            // Where the page has left there is nobody to tell.
            let _ = told.send(Told { target, every, applied: false, silent_for: Some(silent_for) }).await;
            return;
        }
        level = !level;
        let given = GivenCommand { target: target.clone(), value: Given::Digital(level) };
        let answered = machine.command(vec![given.message()]).await.ok();
        let applied = matches!(
            answered.and_then(|answered| answered.is),
            Some(outcomes::Is::Outcome(outcome)) if matches!(outcome.is, Some(outcome::Is::Applied(_)))
        );
        if last_applied != Some(applied) {
            last_applied = Some(applied);
            let tell = Told { target: target.clone(), every, applied, silent_for: None };
            if told.send(tell).await.is_err() {
                return;
            }
        }
    }
}
