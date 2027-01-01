//! The lines of a recording on their way to its file.
//!
//! In a period the lines go into memory that was allocated at the start, and the cycle never waits
//! for the thread that writes the file.

use flate2::Compression;
use flate2::write::GzEncoder;
use std::fmt::{self, Arguments, Debug, Display, Write as _};
use std::fs::File;
use std::io::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How many lines were lost, in the line that tells of it.
pub(crate) const LEFT_OUT: &str = "left-out";

/// How often the lines go to the file. A server that is killed loses those since the last time.
const WRITTEN_EVERY: Duration = Duration::from_millis(100);
/// Bytes of lines that wait for the file at most.
const WAITING: usize = 1 << 20;
/// Bytes of lines a thread of the realtime part holds at most, while others hand theirs over or the
/// file is behind.
const HELD: usize = 1 << 16;

/// What the threads that record share with the one that writes the file.
pub(crate) struct Shared {
    waiting: Mutex<String>,
    /// The period of the last exchange.
    pub(crate) period: AtomicU64,
    ends: AtomicBool,
}

impl Shared {
    pub(crate) fn new() -> Shared {
        let waiting = Mutex::new(String::with_capacity(WAITING));
        Shared { waiting, period: AtomicU64::new(0), ends: AtomicBool::new(false) }
    }

    /// Lets [`write_to`](Self::write_to) end once it has written what waits.
    pub(crate) fn end(&self) {
        self.ends.store(true, Ordering::Release);
    }

    fn waiting(&self) -> MutexGuard<'_, String> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes the file until the recording ends.
    pub(crate) fn write_to(&self, file: File) {
        let mut file = GzEncoder::new(file, Compression::default());
        let mut lines = String::with_capacity(WAITING);
        let mut written = Ok(());
        loop {
            let last = self.ends.load(Ordering::Acquire);
            std::mem::swap(&mut *self.waiting(), &mut lines);
            if written.is_ok() && !lines.is_empty() {
                // Flushed, so that a server that is killed leaves a file that reads up to here.
                written = file.write_all(lines.as_bytes()).and_then(|()| file.flush());
                if let Err(error) = &written {
                    tracing::error!("the recording ends here: {error}");
                }
            }
            lines.clear();
            if last {
                if let (Ok(()), Err(error)) = (written, file.finish()) {
                    tracing::error!("the end of the recording is missing: {error}");
                }
                return;
            }
            std::thread::park_timeout(WRITTEN_EVERY);
        }
    }
}

/// The lines of one thread that are not handed over yet.
pub(crate) struct Lines {
    text: String,
    held: usize,
    left_out: u64,
    pub(crate) shared: Arc<Shared>,
}

/// Fails where the text has no room left, and does not allocate in a thread of the realtime part.
impl fmt::Write for Lines {
    fn write_str(&mut self, more: &str) -> fmt::Result {
        if self.text.len() + more.len() > self.held {
            return Err(fmt::Error);
        }
        self.text.push_str(more);
        Ok(())
    }
}

impl Lines {
    pub(crate) fn new(shared: Arc<Shared>) -> Lines {
        Lines { text: String::with_capacity(HELD), held: HELD, left_out: 0, shared }
    }

    /// For a thread whose lines can be long, such as the description of a machine.
    pub(crate) fn of_any_length(shared: Arc<Shared>) -> Lines {
        Lines { text: String::new(), held: WAITING, left_out: 0, shared }
    }

    /// Tells in the recording that something before the next line is not in it.
    pub(crate) fn lost_some(&mut self) {
        self.left_out += 1;
    }

    /// Adds a line about the device at `position`, or about the whole ring with `-`.
    pub(crate) fn add(&mut self, position: impl Display, what: Arguments) {
        self.add_of(self.shared.period.load(Ordering::Relaxed), position, what);
    }

    /// The same, of another period than that of the last exchange.
    pub(crate) fn add_of(&mut self, period: u64, position: impl Display, what: Arguments) {
        let before = self.text.len();
        if writeln!(self, "{period} {position} {what}").is_err() {
            self.text.truncate(before);
            self.left_out += 1;
        }
    }

    /// Adds a call outside the period and hands it over.
    pub(crate) fn call(&mut self, position: impl Display, call: Arguments, answer: impl Debug) {
        self.add(position, format_args!("{call} -> {answer:02x?}"));
        self.hand_over();
    }

    pub(crate) fn hand_over(&mut self) {
        let shared = self.shared.clone();
        self.hand_over_to(&mut shared.waiting());
    }

    /// The same without waiting: the lines are kept until the next time where another thread
    /// hands over.
    pub(crate) fn hand_over_in_a_period(&mut self) {
        let shared = self.shared.clone();
        if let Ok(mut waiting) = shared.waiting.try_lock() {
            self.hand_over_to(&mut waiting);
        }
    }

    fn hand_over_to(&mut self, waiting: &mut String) {
        if waiting.len() + self.text.len() > WAITING {
            return;
        }
        waiting.push_str(&self.text);
        self.text.clear();
        match std::mem::take(&mut self.left_out) {
            0 => {}
            left_out => self.add('-', format_args!("{LEFT_OUT} {left_out}")),
        }
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        self.hand_over();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_find_no_room_are_left_out_and_counted() {
        let shared = Arc::new(Shared::new());
        shared.waiting().push_str(&"x".repeat(WAITING));
        let mut lines = Lines::new(shared.clone());
        let line = "y".repeat(HELD / 3);
        for _ in 0..5 {
            lines.add(0, format_args!("{line}"));
            lines.hand_over_in_a_period();
        }
        shared.waiting().clear();
        lines.hand_over_in_a_period();
        lines.hand_over_in_a_period();
        let handed_over = shared.waiting();
        assert_eq!(handed_over.lines().filter(|told| told.ends_with(&line)).count(), 2);
        assert_eq!(handed_over.lines().last(), Some(format!("0 - {LEFT_OUT} 3").as_str()));
    }
}
