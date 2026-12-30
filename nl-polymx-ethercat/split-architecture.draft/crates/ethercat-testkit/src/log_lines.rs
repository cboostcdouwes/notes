//! The log as a test reads it: its lines by their level and their fields.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::{Arc, Mutex};
use tracing::field::{Field, Visit};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

#[derive(Debug, Clone)]
pub struct LogLine {
    pub level: Level,
    fields: BTreeMap<&'static str, String>,
}

impl LogLine {
    /// A field as the log shows it, a text without its quotes.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }
}

impl Visit for LogLine {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.fields.insert(field.name(), value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.fields.insert(field.name(), format!("{value:?}"));
    }
}

type Lines = Arc<Mutex<Vec<LogLine>>>;

/// The lines this repository's crates write on the thread that started it, at every level, until
/// it is dropped. What other threads write is not in it: a test has the code it reads the lines
/// of run on its own thread, as the tasks of `#[tokio::test]` do.
pub struct ReadLog {
    lines: Lines,
    _until_dropped: DefaultGuard,
}

impl ReadLog {
    pub fn start() -> ReadLog {
        let lines = Lines::default();
        let subscriber = tracing_subscriber::registry().with(Collected(lines.clone()));
        ReadLog { lines, _until_dropped: tracing::subscriber::set_default(subscriber) }
    }

    pub fn lines(&self) -> Vec<LogLine> {
        self.lines.lock().expect("no holder panics").clone()
    }

    /// The lines whose field `target` is this.
    pub fn lines_of(&self, target: &str) -> Vec<LogLine> {
        self.lines().into_iter().filter(|line| line.field("target") == Some(target)).collect()
    }
}

struct Collected(Lines);

impl<S: Subscriber> Layer<S> for Collected {
    fn on_event(&self, event: &Event, _: Context<S>) {
        // The libraries below write lines too.
        if event.metadata().target().starts_with("ethercat") {
            let mut line = LogLine { level: *event.metadata().level(), fields: BTreeMap::new() };
            event.record(&mut line);
            self.0.lock().expect("no holder panics").push(line);
        }
    }
}
