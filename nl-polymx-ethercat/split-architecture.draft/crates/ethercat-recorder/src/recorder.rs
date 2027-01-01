//! The recorder a server runs with: one file, of what goes over its ring and of what its clients
//! read. The README has the form of it, and [`Recording`](crate::Recording) reads one.

use crate::lines::{Lines, Shared};
use crate::readings;
use crate::ring::RecordedBus;
use ethercat_frontend::Clients;
use ethercat_realtime::Bus;
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

/// A recording in a file of its own. Dropped, it writes what still waits: drop it after the cycle
/// has ended.
pub struct Recorder {
    shared: Arc<Shared>,
    readings: Option<Readings>,
    writer: Option<JoinHandle<()>>,
}

/// The thread that records what clients read.
struct Readings {
    thread: JoinHandle<()>,
    ends: oneshot::Sender<()>,
}

impl Recorder {
    /// Starts a recording in a new file in `directory`, named after the present time.
    pub fn start(directory: &Path) -> io::Result<Recorder> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let path = directory.join(format!("recording-{now}.txt.gz"));
        let file = File::create_new(&path)?;
        tracing::info!("the machine is recorded in {}", path.display());
        let shared = Arc::new(Shared::new());
        let writes = shared.clone();
        let writer = thread::Builder::new().name("recording".into()).spawn(move || writes.write_to(file))?;
        Ok(Recorder { shared, readings: None, writer: Some(writer) })
    }

    /// The bus, with every call to it recorded.
    pub fn ring<B: Bus>(&self, bus: B) -> RecordedBus<B> {
        RecordedBus::new(bus, Lines::new(self.shared.clone()))
    }

    /// Records the machine as clients are told of it, and from now on everything they can read.
    pub fn readings(&mut self, clients: Clients) -> io::Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build()?;
        let (ends, asked_to_end) = oneshot::channel();
        let lines = Lines::of_any_length(self.shared.clone());
        let record = move || runtime.block_on(readings::record(clients, lines, asked_to_end));
        let thread = thread::Builder::new().name("recorded-reads".into()).spawn(record)?;
        self.readings = Some(Readings { thread, ends });
        Ok(())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(Readings { thread, ends }) = self.readings.take() {
            // Fails where the readings ended before, with the cycle.
            let _ = ends.send(());
            let _ = thread.join();
        }
        self.shared.end();
        if let Some(writer) = self.writer.take() {
            writer.thread().unpark();
            let _ = writer.join();
        }
    }
}
