//! The pages that are open, and the levels this program toggles for each in place of a client the
//! machine expects (a heartbeat, for one). A level's toggling ends when its page leaves, and when
//! the page stops saying that it is there.

use crate::machine::Machine;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// The shortest time between two toggles a page can ask for.
pub const FASTEST: Duration = Duration::from_millis(10);

/// The most pages one browser may have open. A browser opens six connections to one address and
/// keeps every further request back until one is free, and each page's readings hold one: what is
/// left is for the commands and for the pages' own files.
pub const PAGES_OF_A_BROWSER: usize = 4;

/// What a page is told about a level it has toggled.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Toggling {
    every_ms: u64,
    /// Whether the last toggle was applied; absent before the first outcome.
    applied: Option<bool>,
    /// Where the toggling ended: how long the page had not said that it is there.
    silent_ms: Option<u64>,
}

struct ToggledLevel {
    toggling: watch::Receiver<Toggling>,
    task: JoinHandle<()>,
}

impl Drop for ToggledLevel {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Page {
    /// The browser the page is in, by the number the page says it has.
    browser: Option<u64>,
    /// How many streams of readings it holds: two for a moment while it changes to another rate.
    streams: usize,
    /// When the page last said that it is there.
    there_at: watch::Sender<Instant>,
    levels: HashMap<String, ToggledLevel>,
}

/// The pages that are open, by the number each gave itself.
pub struct Pages {
    /// How long a level goes on toggling for a page that does not say it is there.
    there_within: Duration,
    open: Mutex<HashMap<u64, Page>>,
}

/// No page with this number has its readings open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoSuchPage;

/// The page's browser has [`PAGES_OF_A_BROWSER`] others open already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyOfABrowser;

/// A page's stream of readings is open for as long as this is kept. The page has left when its
/// last one is dropped: every level it had toggled then stays as it is.
pub struct OpenStream {
    pages: Arc<Pages>,
    page: u64,
}

impl Drop for OpenStream {
    fn drop(&mut self) {
        let mut open = self.pages.open.lock().expect("no holder panics");
        let page = open.get_mut(&self.page).expect("a page is open while it has a stream");
        page.streams -= 1;
        if page.streams > 0 {
            return;
        }
        for (target, level) in &page.levels {
            if !level.task.is_finished() {
                tracing::warn!(target, page = self.page, "no longer toggled: the page's stream of readings ended");
            }
        }
        open.remove(&self.page);
    }
}

impl Pages {
    pub fn new(there_within: Duration) -> Pages {
        Pages { there_within, open: Mutex::default() }
    }

    /// A stream of readings for the page of this number in `browser`. A page that names no browser
    /// is not counted.
    pub fn open(self: &Arc<Pages>, page: u64, browser: Option<u64>) -> Result<OpenStream, TooManyOfABrowser> {
        let mut open = self.open.lock().expect("no holder panics");
        let others = open
            .iter()
            .filter(|(number, other)| **number != page && other.browser.is_some() && other.browser == browser);
        if others.count() >= PAGES_OF_A_BROWSER {
            return Err(TooManyOfABrowser);
        }
        let opened = open.entry(page).or_insert_with(|| Page {
            browser,
            streams: 0,
            there_at: watch::Sender::new(Instant::now()),
            levels: HashMap::new(),
        });
        opened.streams += 1;
        Ok(OpenStream { pages: self.clone(), page })
    }

    /// The page says that it is there: that its script runs. Tells it how the levels it has
    /// toggled fare, and once of each whose toggling ended because the page was silent.
    pub fn is_there(&self, page: u64) -> Result<BTreeMap<String, Toggling>, NoSuchPage> {
        let mut open = self.open.lock().expect("no holder panics");
        let page = open.get_mut(&page).ok_or(NoSuchPage)?;
        page.there_at.send_replace(Instant::now());
        let mut told = BTreeMap::new();
        page.levels.retain(|target, level| {
            let toggling = *level.toggling.borrow();
            told.insert(target.clone(), toggling);
            toggling.silent_ms.is_none()
        });
        Ok(told)
    }

    /// Toggles `target` every `every` for the page, from now on; `None` stops it.
    pub fn stand_in(
        &self,
        number: u64,
        machine: &Machine,
        target: String,
        every: Option<Duration>,
    ) -> Result<(), NoSuchPage> {
        let mut open = self.open.lock().expect("no holder panics");
        let page = open.get_mut(&number).ok_or(NoSuchPage)?;
        let Some(every) = every else {
            page.levels.remove(&target);
            tracing::info!(target, page = number, "no longer toggled: the page stopped it");
            return Ok(());
        };
        let every = every.max(FASTEST);
        page.there_at.send_replace(Instant::now());
        let there_at = page.there_at.subscribe();
        let there_within = self.there_within;
        let gone = move || Some(there_at.borrow().elapsed()).filter(|silent| *silent > there_within);
        let (told, toggling) =
            watch::channel(Toggling { every_ms: every.as_millis() as u64, applied: None, silent_ms: None });
        // One that toggled at another interval ends before this one starts.
        page.levels.remove(&target);
        tracing::info!(target, page = number, ?every, "toggled for a page");
        let task = tokio::spawn(toggle(machine.clone(), target.clone(), every, gone, told));
        page.levels.insert(target, ToggledLevel { toggling, task });
        Ok(())
    }
}

/// What the machine's server answers to `message`; null where it does not carry the call out.
async fn answer(machine: &Machine, call: &str, message: Value) -> Value {
    let call = machine.call(call).expect("the interface has this call");
    let message = call.message(message).expect("it is this call's message");
    call.answered(message).await.unwrap_or_default()
}

/// Toggles `target` until its page is `gone`: for how long it has been silent by then. Starts from
/// the level it holds; from off where that cannot be read.
async fn toggle(
    machine: Machine,
    target: String,
    every: Duration,
    gone: impl Fn() -> Option<Duration>,
    told: watch::Sender<Toggling>,
) {
    let read = answer(&machine, "Read", json!({ "targets": [target] })).await;
    let mut level = read["readings"][0]["reading"]["value"]["boolean"] == true;
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        if let Some(silent_for) = gone() {
            tracing::warn!(target, ?silent_for, "no longer toggled: its page did not say that it is there");
            told.send_modify(|told| told.silent_ms = Some(silent_for.as_millis() as u64));
            return;
        }
        level = !level;
        let command = json!({ "target": target, "value": { "boolean": level } });
        let outcome = answer(&machine, "Command", json!({ "commands": [command] })).await;
        let applied = outcome.is_object() && outcome.get("rejection").is_none();
        told.send_modify(|told| told.applied = Some(applied));
    }
}
