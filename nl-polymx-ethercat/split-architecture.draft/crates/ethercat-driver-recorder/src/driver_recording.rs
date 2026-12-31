//! Records a driver's calls while the server runs on the ring: [`Recorded`] wraps the factory of
//! a device family, and each of its drivers passes every call on and keeps it. The driver, the
//! ring and the cycle get what they get without it.
//!
//! In a period a call is copied into a queue that was allocated at the start; a thread of its own
//! writes the file. A call the queue has no room for is left out, and the file says how many are.

use crate::driver_calls::{Bytes, Call};
use ethercat_port::{Reason, Value};
use ethercat_realtime::{
    AxisTargetSetup, Binder, BusError, Capabilities, Device, DeviceIo, Factory, Identity, Local, MailboxError, Moment,
    SdoError, SimDevice, SimulatedFamily, Startup, TargetSetup,
};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// Calls a driver's queue holds: a drive has two or three in a period.
const QUEUE: usize = 8192;
/// How often what is queued goes to the file. What was not written is lost with a killed server.
const WRITTEN_EVERY: Duration = Duration::from_millis(100);

/// One recording, of every driver whose factory is wrapped for it.
#[derive(Clone)]
pub struct DriverRecording {
    drivers: Arc<Mutex<Vec<QueuedCalls>>>,
}

/// What one driver's calls wait in for the writing thread.
struct QueuedCalls {
    /// The driver as the file names it.
    name: String,
    model: String,
    calls: rtrb::Consumer<Call>,
    left_out: Arc<AtomicU64>,
    left_out_written: u64,
}

/// The thread that writes the recording. Dropped, it writes what is queued and ends.
pub struct RecordingWriter {
    ends: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DriverRecording {
    /// Starts a recording in a new file. A file that is there already is an error.
    pub fn start(path: &Path) -> io::Result<(DriverRecording, RecordingWriter)> {
        let mut file = BufWriter::new(File::create_new(path)?);
        let recording = DriverRecording { drivers: Arc::default() };
        let ends = Arc::new(AtomicBool::new(false));
        let (drivers, asked_to_end) = (recording.drivers.clone(), ends.clone());
        let write = move || {
            let mut writes = true;
            loop {
                let last = asked_to_end.load(Ordering::Acquire);
                let mut drivers = drivers.lock().unwrap_or_else(PoisonError::into_inner);
                // The queues are emptied also when nothing can be written any more.
                for driver in drivers.iter_mut() {
                    if let Err(error) = driver.write(&mut file, writes) {
                        tracing::error!("the recording of the drives ends here: {error}");
                        writes = false;
                    }
                }
                drop(drivers);
                if writes && let Err(error) = file.flush() {
                    tracing::error!("the recording of the drives ends here: {error}");
                    writes = false;
                }
                if last {
                    return;
                }
                std::thread::park_timeout(WRITTEN_EVERY);
            }
        };
        let thread = std::thread::Builder::new().name("drive recording".into()).spawn(write)?;
        Ok((recording, RecordingWriter { ends, thread: Some(thread) }))
    }

    /// The end a new driver of `model` puts its calls in.
    fn of_a_driver(&self, model: &str) -> CallQueue {
        let mut drivers = self.drivers.lock().unwrap_or_else(PoisonError::into_inner);
        let before = drivers.iter().filter(|driver| driver.model == model).count();
        let (calls_in, calls) = rtrb::RingBuffer::new(QUEUE);
        let left_out = Arc::new(AtomicU64::new(0));
        drivers.push(QueuedCalls {
            name: driver_name(model, before),
            model: model.to_owned(),
            calls,
            left_out: left_out.clone(),
            left_out_written: 0,
        });
        CallQueue { calls: Arc::new(Mutex::new(calls_in)), left_out }
    }
}

/// How a recording names the driver of the `nth` device of a model, in ring order.
pub fn driver_name(model: &str, nth: usize) -> String {
    format!("{model}#{nth}")
}

impl QueuedCalls {
    fn write(&mut self, file: &mut impl Write, writes: bool) -> io::Result<()> {
        while let Ok(call) = self.calls.pop() {
            if writes {
                writeln!(file, "{} {call}", self.name)?;
            }
        }
        let left_out = self.left_out.load(Ordering::Relaxed);
        let new = left_out - std::mem::replace(&mut self.left_out_written, left_out);
        if writes && new > 0 {
            writeln!(file, "{} left-out {new}", self.name)?;
        }
        Ok(())
    }
}

impl Drop for RecordingWriter {
    fn drop(&mut self) {
        self.ends.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// A driver's end of its queue. The copies of the driver share it; one of them is called at a
/// time.
#[derive(Clone)]
struct CallQueue {
    calls: Arc<Mutex<rtrb::Producer<Call>>>,
    left_out: Arc<AtomicU64>,
}

impl CallQueue {
    /// Never waits. `None` is a call with more bytes than one holds.
    fn put(&self, call: Option<Call>) {
        let put = call.and_then(|call| self.calls.try_lock().ok()?.push(call).ok());
        if put.is_none() {
            self.left_out.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// A device family whose drivers' calls are recorded.
#[derive(Clone)]
pub struct Recorded<F> {
    family: F,
    recording: DriverRecording,
}

impl<F> Recorded<F> {
    pub fn new(family: F, recording: &DriverRecording) -> Recorded<F> {
        Recorded { family, recording: recording.clone() }
    }
}

impl<F: Factory> Factory for Recorded<F> {
    type Config = F::Config;
    type Wiring = F::Wiring;

    fn models(&self) -> Vec<&'static str> {
        self.family.models()
    }

    fn is(&self, model: &str, found: &Identity) -> bool {
        self.family.is(model, found)
    }

    fn bind(&self, model: &str, config: F::Config, binder: &mut Binder<F::Wiring>) -> Result<Box<dyn Device>, String> {
        let driver = self.family.bind(model, config, binder)?;
        Ok(Box::new(RecordedDriver { driver, calls: self.recording.of_a_driver(model) }))
    }
}

impl<F: SimulatedFamily> SimulatedFamily for Recorded<F> {
    fn simulated(&self, model: &str, config: &F::Config) -> Result<Box<dyn SimDevice>, String> {
        self.family.simulated(model, config)
    }
}

#[derive(Clone)]
struct RecordedDriver {
    driver: Box<dyn Device>,
    calls: CallQueue,
}

impl Device for RecordedDriver {
    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        self.calls.put(Some(Call::Startup(moment)));
        let mut bus = RecordedStartup { bus, calls: &self.calls };
        let answer = self.driver.startup(moment, &mut bus);
        self.calls.put(Some(Call::StartupEnds(answer.clone())));
        answer
    }

    fn configure(&mut self, target: Local, setup: &TargetSetup) -> Result<(), String> {
        self.driver.configure(target, setup)
    }

    fn configure_axis(&mut self, axis: Local, setup: &AxisTargetSetup) -> Result<Capabilities, String> {
        self.driver.configure_axis(axis, setup)
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        let period = io.period();
        self.calls.put(Bytes::of(inputs).map(|inputs| Call::Decode { period, inputs }));
        self.driver.decode(inputs, io);
    }

    fn sdo_done(&mut self, index: u16, sub: u8, answer: Result<&[u8], SdoError>, io: &mut DeviceIo) {
        let period = io.period();
        let kept = match answer {
            Ok(bytes) => Bytes::of(bytes).map(Ok),
            Err(error) => Some(Err(error)),
        };
        self.calls.put(kept.map(|answer| Call::SdoDone { period, index, sub, answer }));
        self.driver.sdo_done(index, sub, answer, io);
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let (period, rates) = (io.period(), io.move_rates());
        let answer = self.driver.apply(target, value, io);
        self.calls.put(Some(Call::Apply { period, target, value, rates, answer }));
        answer
    }

    fn accepts_without_exchange(&self, target: Local, value: &Value) -> bool {
        self.driver.accepts_without_exchange(target, value)
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        self.driver.encode(outputs);
        self.calls.put(Bytes::of(outputs).map(Call::Encode));
    }
}

struct RecordedStartup<'a> {
    bus: &'a mut dyn Startup,
    calls: &'a CallQueue,
}

impl Startup for RecordedStartup<'_> {
    fn log(&mut self, level: tracing::Level, line: std::fmt::Arguments) {
        self.bus.log(level, line);
    }

    fn identity(&self) -> &Identity {
        self.bus.identity()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        let answer = self.bus.sdo_read(index, sub);
        self.calls.put(Some(Call::SdoRead { index, sub, answer: answer.clone() }));
        answer
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError> {
        let answer = self.bus.sdo_write(index, sub, data);
        let data = data.to_vec();
        self.calls.put(Some(Call::SdoWrite { index, sub, data, answer: answer.clone() }));
        answer
    }

    fn register_write(&mut self, address: u16, data: &[u8]) -> Result<(), BusError> {
        let answer = self.bus.register_write(address, data);
        let data = data.to_vec();
        self.calls.put(Some(Call::RegisterWrite { address, data, answer: answer.clone() }));
        answer
    }

    fn image_sizes(&self) -> (usize, usize) {
        let (inputs, outputs) = self.bus.image_sizes();
        self.calls.put(Some(Call::ImageSizes(inputs, outputs)));
        (inputs, outputs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_the_queue_has_no_room_for_are_counted_in_the_file() {
        let path = std::env::temp_dir().join(format!("drives-{}.txt", std::process::id()));
        let (recording, writer) = DriverRecording::start(&path).unwrap();
        let calls = recording.of_a_driver("model");
        let too_many = 5;
        {
            // The writing thread empties no queue meanwhile.
            let _held = recording.drivers.lock().unwrap();
            for _ in 0..QUEUE + too_many {
                calls.put(Bytes::of(&[1, 2]).map(Call::Encode));
            }
        }
        drop(writer);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(text.lines().count(), QUEUE + 1);
        assert_eq!(text.lines().last(), Some(&*format!("model#0 left-out {too_many}")));
    }
}
