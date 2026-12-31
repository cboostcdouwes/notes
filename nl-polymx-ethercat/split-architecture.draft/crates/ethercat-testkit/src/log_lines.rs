//! The log as a test reads it: its lines by their level and their fields.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::{Arc, LazyLock, Mutex};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing::subscriber::{DefaultGuard, NoSubscriber};
use tracing::{Dispatch, Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::{LookupSpan, Scope};

#[derive(Debug, Clone, Default)]
struct Fields(BTreeMap<&'static str, String>);

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name(), value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0.insert(field.name(), format!("{value:?}"));
    }
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub level: Level,
    fields: Fields,
}

impl LogLine {
    /// A field of the line, or of a span it was written in, as the log shows it, a text without
    /// its quotes.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.0.get(name).map(String::as_str)
    }
}

type Lines = Arc<Mutex<Vec<LogLine>>>;

/// A log that takes no line, there for as long as the process. While there is one log alone,
/// `tracing` asks the thread that comes to a line first whether its log takes it, and leaves the
/// line out for good where that thread, such as another test's, has none.
static BESIDE_EVERY_LOG: LazyLock<Dispatch> = LazyLock::new(|| Dispatch::new(NoSubscriber::default()));

/// The lines this repository's crates write on the thread that started it, at every level, until
/// it is dropped. What other threads write is not in it: a test has the code it reads the lines
/// of run on its own thread, as the tasks of `#[tokio::test]` do.
pub struct ReadLog {
    lines: Lines,
    _until_dropped: DefaultGuard,
}

impl ReadLog {
    pub fn start() -> ReadLog {
        LazyLock::force(&BESIDE_EVERY_LOG);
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

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Collected {
    fn on_new_span(&self, attributes: &Attributes, id: &Id, context: Context<S>) {
        let mut fields = Fields::default();
        attributes.record(&mut fields);
        context.span(id).expect("a new span is there").extensions_mut().insert(fields);
    }

    fn on_event(&self, event: &Event, context: Context<S>) {
        // The libraries below write lines too.
        let written_by = event.metadata().target();
        if !["ethercat", "polymx"].iter().any(|crates| written_by.starts_with(crates)) {
            return;
        }
        let mut fields = Fields::default();
        for span in context.event_scope(event).into_iter().flat_map(Scope::from_root) {
            fields.0.extend(span.extensions().get::<Fields>().cloned().unwrap_or_default().0);
        }
        event.record(&mut fields);
        self.0.lock().expect("no holder panics").push(LogLine { level: *event.metadata().level(), fields });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAMP: &str = "Lamp";

    fn write_a_line() {
        tracing::info!(target = LAMP, "switched");
    }

    #[test]
    fn a_line_is_read_also_where_a_thread_without_a_log_wrote_it_first() {
        let log = ReadLog::start();
        std::thread::spawn(write_a_line).join().unwrap();
        write_a_line();
        assert_eq!(log.lines_of(LAMP).len(), 1);
    }
}
