//! Records what a server asks of its ring and what the ring answers, while the server is in normal
//! use. [`RecordedBus`] wraps any [`Bus`] and passes every call on, so the realtime part runs as
//! without it. The README has the form of a recording.
//!
//! In a period the lines go into memory that was allocated at the start, and the cycle never waits
//! for the thread that writes the file.

#![forbid(unsafe_code)]

use ethercat_realtime::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
use flate2::Compression;
use flate2::write::GzEncoder;
use std::fmt::{self, Arguments, Debug, Display, Write as _};
use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How often the lines go to the file. A server that is killed loses those since the last time.
const WRITTEN_EVERY: Duration = Duration::from_millis(100);
/// Bytes of lines that wait for the file at most.
const WAITING: usize = 1 << 20;
/// Bytes of lines one thread holds at most, while others hand theirs over or the file is behind.
const HELD: usize = 1 << 16;

/// A recording in a file of its own. Dropped, it writes what still waits: drop it after the bus.
pub struct Recording {
    shared: Arc<Shared>,
    writer: Option<JoinHandle<()>>,
}

struct Shared {
    waiting: Mutex<String>,
    /// The exchanges with the ring since the start.
    exchanges: AtomicU64,
    ends: AtomicBool,
}

impl Shared {
    fn waiting(&self) -> MutexGuard<'_, String> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_to(&self, file: File) {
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
                    tracing::error!("the recording of the ring ends here: {error}");
                }
            }
            lines.clear();
            if last {
                if let (Ok(()), Err(error)) = (written, file.finish()) {
                    tracing::error!("the end of the recording of the ring is missing: {error}");
                }
                return;
            }
            std::thread::park_timeout(WRITTEN_EVERY);
        }
    }
}

impl Recording {
    /// Starts a recording in a new file in `directory`, named after the present time.
    pub fn start(directory: &Path) -> io::Result<Recording> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let file = File::create_new(directory.join(format!("ring-{now}.txt.gz")))?;
        let shared = Arc::new(Shared {
            waiting: Mutex::new(String::with_capacity(WAITING)),
            exchanges: AtomicU64::new(0),
            ends: AtomicBool::new(false),
        });
        let writes = shared.clone();
        let writer = std::thread::Builder::new().name("recording".into()).spawn(move || writes.write_to(file))?;
        Ok(Recording { shared, writer: Some(writer) })
    }

    /// The bus, with every call to it recorded.
    pub fn of<B: Bus>(&self, bus: B) -> RecordedBus<B> {
        RecordedBus {
            bus,
            lines: Lines::new(self.shared.clone()),
            declared: Vec::new(),
            images: Vec::new(),
            exchanged: Ok(()),
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.shared.ends.store(true, Ordering::Release);
        if let Some(writer) = self.writer.take() {
            writer.thread().unpark();
            let _ = writer.join();
        }
    }
}

/// The lines of one thread that are not handed over yet.
struct Lines {
    text: String,
    left_out: u64,
    shared: Arc<Shared>,
}

/// Fails where the text has no room left, and never allocates.
impl fmt::Write for Lines {
    fn write_str(&mut self, more: &str) -> fmt::Result {
        if self.text.len() + more.len() > HELD {
            return Err(fmt::Error);
        }
        self.text.push_str(more);
        Ok(())
    }
}

impl Lines {
    fn new(shared: Arc<Shared>) -> Lines {
        Lines { text: String::with_capacity(HELD), left_out: 0, shared }
    }

    /// Adds a line about the device at `position`, or about the whole ring with `-`.
    fn add(&mut self, position: impl Display, what: Arguments) {
        let before = self.text.len();
        let exchanges = self.shared.exchanges.load(Ordering::Relaxed);
        if writeln!(self, "{exchanges} {position} {what}").is_err() {
            self.text.truncate(before);
            self.left_out += 1;
        }
    }

    /// Adds a call outside the period and hands it over.
    fn call(&mut self, position: impl Display, call: Arguments, answer: impl Debug) {
        self.add(position, format_args!("{call} -> {answer:02x?}"));
        self.hand_over();
    }

    fn hand_over(&mut self) {
        let shared = self.shared.clone();
        self.hand_over_to(&mut shared.waiting());
    }

    /// The same without waiting: the lines are kept until the next time where another thread
    /// hands over.
    fn hand_over_in_a_period(&mut self) {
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
            left_out => self.add('-', format_args!("left-out {left_out}")),
        }
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        self.hand_over();
    }
}

/// A bus whose calls are recorded.
pub struct RecordedBus<B> {
    bus: B,
    lines: Lines,
    /// The positions of the devices that take part.
    declared: Vec<u16>,
    /// Per ring position the images recorded last.
    images: Vec<Images>,
    /// What the last exchange gave.
    exchanged: Result<(), ExchangeError>,
}

#[derive(Default)]
struct Images {
    inputs: Vec<u8>,
    outputs: Vec<u8>,
}

/// Keeps an image in place of the last one, and tells whether it is another.
fn replaces(last: &mut Vec<u8>, image: &[u8]) -> bool {
    let differs = last != image;
    if differs {
        last.clear();
        last.extend_from_slice(image);
    }
    differs
}

impl<B: Bus> Bus for RecordedBus<B> {
    type Mailbox = RecordedMailbox<B::Mailbox>;

    fn simulated(&self) -> bool {
        self.bus.simulated()
    }

    fn discover(&mut self, declared: &[u16]) -> Result<Vec<Identity>, BusError> {
        let found = self.bus.discover(declared);
        self.lines.call('-', format_args!("discover {declared:?}"), found.as_ref().map(Vec::len));
        for (position, identity) in found.iter().flatten().enumerate() {
            self.lines.call(position, format_args!("identity"), identity);
        }
        declared.clone_into(&mut self.declared);
        found
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        let answer = self.bus.sdo_read(position, index, sub);
        self.lines.call(position, format_args!("sdo-read {index:#06x}:{sub:02x}"), &answer);
        answer
    }

    fn sdo_write(&mut self, position: u16, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError> {
        let answer = self.bus.sdo_write(position, index, sub, data);
        self.lines.call(position, format_args!("sdo-write {index:#06x}:{sub:02x} {data:02x?}"), &answer);
        answer
    }

    fn register_write(&mut self, position: u16, address: u16, data: &[u8]) -> Result<(), BusError> {
        let answer = self.bus.register_write(position, address, data);
        self.lines.call(position, format_args!("register-write {address:#06x} {data:02x?}"), &answer);
        answer
    }

    fn map_process_data(&mut self) -> Result<(), BusError> {
        let answer = self.bus.map_process_data();
        self.lines.call('-', format_args!("map-process-data"), &answer);
        if answer.is_ok() {
            self.images.clear();
            for &position in &self.declared {
                let (inputs, outputs) = self.bus.image_sizes(position);
                self.images.resize_with(self.images.len().max(usize::from(position) + 1), Images::default);
                self.images[usize::from(position)] =
                    Images { inputs: Vec::with_capacity(inputs), outputs: Vec::with_capacity(outputs) };
            }
        }
        answer
    }

    fn go_safe_op(&mut self) -> Result<(), BusError> {
        let answer = self.bus.go_safe_op();
        self.lines.call('-', format_args!("safe-op"), &answer);
        answer
    }

    fn go_op(&mut self) -> Result<(), BusError> {
        let answer = self.bus.go_op();
        self.lines.call('-', format_args!("op"), &answer);
        answer
    }

    fn image_sizes(&self, position: u16) -> (usize, usize) {
        self.bus.image_sizes(position)
    }

    fn pdi_len(&self) -> usize {
        self.bus.pdi_len()
    }

    fn max_devices(&self) -> usize {
        self.bus.max_devices()
    }

    fn exchange(&mut self) -> Result<(), ExchangeError> {
        let exchanged = self.bus.exchange();
        self.lines.shared.exchanges.fetch_add(1, Ordering::Relaxed);
        if std::mem::replace(&mut self.exchanged, exchanged) != exchanged {
            self.lines.add('-', format_args!("exchange -> {exchanged:?}"));
        }
        self.lines.hand_over_in_a_period();
        exchanged
    }

    fn read_inputs(&mut self, position: u16, into: &mut [u8]) {
        self.bus.read_inputs(position, into);
        if replaces(&mut self.images[usize::from(position)].inputs, into) {
            self.lines.add(position, format_args!("inputs {into:02x?}"));
        }
    }

    fn write_outputs(&mut self, position: u16, from: &[u8]) {
        self.bus.write_outputs(position, from);
        if replaces(&mut self.images[usize::from(position)].outputs, from) {
            self.lines.add(position, format_args!("outputs {from:02x?}"));
        }
    }

    fn mailbox(&self) -> RecordedMailbox<B::Mailbox> {
        RecordedMailbox { mailbox: self.bus.mailbox(), lines: Lines::new(self.lines.shared.clone()) }
    }
}

/// The access beside the cycle, recorded.
pub struct RecordedMailbox<M> {
    mailbox: M,
    lines: Lines,
}

impl<M: BusMailbox> BusMailbox for RecordedMailbox<M> {
    fn count_devices(&mut self) -> Result<usize, MailboxError> {
        let answer = self.mailbox.count_devices();
        self.lines.call('-', format_args!("count-devices"), &answer);
        answer
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        let answer = self.mailbox.sdo_read(position, index, sub);
        self.lines.call(position, format_args!("sdo-read {index:#06x}:{sub:02x}"), &answer);
        answer
    }

    fn sdo_write(&mut self, position: u16, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError> {
        let answer = self.mailbox.sdo_write(position, index, sub, data);
        self.lines.call(position, format_args!("sdo-write {index:#06x}:{sub:02x} {data:02x?}"), &answer);
        answer
    }

    fn register_read(&mut self, position: u16, address: u16, bytes: usize) -> Result<Vec<u8>, MailboxError> {
        let answer = self.mailbox.register_read(position, address, bytes);
        self.lines.call(position, format_args!("register-read {address:#06x}"), &answer);
        answer
    }

    fn register_write(&mut self, position: u16, address: u16, data: &[u8]) -> Result<(), MailboxError> {
        let answer = self.mailbox.register_write(position, address, data);
        self.lines.call(position, format_args!("register-write {address:#06x} {data:02x?}"), &answer);
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_find_no_room_are_left_out_and_counted() {
        let shared = Arc::new(Shared {
            waiting: Mutex::new("x".repeat(WAITING)),
            exchanges: AtomicU64::new(0),
            ends: AtomicBool::new(false),
        });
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
        assert_eq!(handed_over.lines().last(), Some("0 - left-out 3"));
    }
}
