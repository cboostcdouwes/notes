//! What a recording of the ring holds, of a ring the test plays: one device that gives back its outputs.

use ethercat_realtime::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
use ethercat_recorder::{RecordedBus, RingRecording};
use flate2::read::GzDecoder;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const POSITION: u16 = 1;

/// These outputs make the exchange fail: the wrapped ring is reached only through the bus.
const FAILS: [u8; 2] = [0xff, 0xff];

#[derive(Default)]
struct Echo {
    image: [u8; 2],
}

struct EchoMailbox;

/// The one object the device has.
const READABLE: u16 = 0x605a;

impl Bus for Echo {
    type Mailbox = EchoMailbox;

    fn simulated(&self) -> bool {
        true
    }
    fn discover(&mut self, _: &[u16]) -> Result<Vec<Identity>, BusError> {
        Ok(Vec::new())
    }
    fn map_process_data(&mut self) -> Result<(), BusError> {
        Ok(())
    }
    fn go_safe_op(&mut self) -> Result<(), BusError> {
        Ok(())
    }
    fn go_op(&mut self) -> Result<(), BusError> {
        Err(BusError("refused".into()))
    }
    fn image_sizes(&self, _: u16) -> (usize, usize) {
        (self.image.len(), self.image.len())
    }
    fn pdi_len(&self) -> usize {
        self.image.len()
    }
    fn max_devices(&self) -> usize {
        1
    }
    fn exchange(&mut self, _: u64) -> Result<(), ExchangeError> {
        if self.image == FAILS { Err(ExchangeError::NoResponse) } else { Ok(()) }
    }
    fn read_inputs(&mut self, _: u16, into: &mut [u8]) {
        into.copy_from_slice(&self.image);
    }
    fn write_outputs(&mut self, _: u16, from: &[u8]) {
        self.image.copy_from_slice(from);
    }
    fn mailbox(&self) -> EchoMailbox {
        EchoMailbox
    }
}

impl BusMailbox for EchoMailbox {
    fn count_devices(&mut self) -> Result<usize, MailboxError> {
        Ok(1)
    }
    fn sdo_read(&mut self, _: u16, index: u16, _: u8) -> Result<Vec<u8>, MailboxError> {
        match index {
            READABLE => Ok(vec![0x0a, 0]),
            _ => Err(MailboxError::Abort(0x0602_0000)),
        }
    }
    fn sdo_write(&mut self, _: u16, _: u16, _: u8, _: &[u8]) -> Result<(), MailboxError> {
        Ok(())
    }
}

/// An empty directory.
fn directory_for(test: &str) -> PathBuf {
    let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir(&directory).unwrap();
    directory
}

/// What can be read of the one recording in `directory`, and whether its end is there.
fn read(directory: &Path) -> (String, io::Result<usize>) {
    let file = std::fs::read_dir(directory).unwrap().next().unwrap().unwrap().path();
    let mut text = Vec::new();
    let end = GzDecoder::new(File::open(file).unwrap()).read_to_end(&mut text);
    (String::from_utf8(text).unwrap(), end)
}

/// The lines of what `asks` asks of the ring once its process data is mapped.
fn recorded(test: &str, asks: impl FnOnce(&mut RecordedBus<Echo>)) -> Vec<String> {
    let directory = directory_for(test);
    let recording = RingRecording::start(&directory).unwrap();
    let mut bus = recording.of(Echo::default());
    bus.discover(&[POSITION]).unwrap();
    bus.map_process_data().unwrap();
    asks(&mut bus);
    drop(bus);
    drop(recording);
    let (text, end) = read(&directory);
    end.unwrap();
    let mapped = |line: &&str| !line.contains(" map-process-data ");
    text.lines().skip_while(mapped).skip(1).map(str::to_owned).collect()
}

fn period(bus: &mut RecordedBus<Echo>, number: u64, outputs: [u8; 2]) {
    bus.write_outputs(POSITION, &outputs);
    let exchanged = bus.exchange(number);
    if exchanged.is_ok() {
        bus.read_inputs(POSITION, &mut [0; 2]);
    }
}

#[test]
fn an_image_is_recorded_with_its_period_where_it_differs_from_the_last() {
    let lines = recorded("images", |bus| {
        for (number, outputs) in (1..).zip([[0, 0], [0, 0], [0x1f, 0], [0x1f, 0]]) {
            period(bus, number, outputs);
        }
    });
    assert_eq!(lines, ["0 1 outputs [00, 00]", "1 1 inputs [00, 00]", "2 1 outputs [1f, 00]", "3 1 inputs [1f, 00]"]);
}

#[test]
fn an_exchange_is_recorded_where_it_fails_and_where_it_succeeds_again() {
    let lines = recorded("exchanges", |bus| {
        // While the ring is set up again, periods pass without an exchange.
        for (number, outputs) in [(1, [0, 0]), (2, FAILS), (3, FAILS), (9, [0, 0])] {
            period(bus, number, outputs);
        }
    });
    let exchanges: Vec<&String> = lines.iter().filter(|line| line.contains("exchange")).collect();
    assert_eq!(exchanges, ["2 - exchange -> Err(NoResponse)", "9 - exchange -> Ok(())"]);
}

#[test]
fn what_is_asked_outside_the_period_is_recorded_with_its_answer() {
    let lines = recorded("asked", |bus| {
        bus.devices().sdo_read(POSITION, READABLE, 0).unwrap();
        bus.go_op().unwrap_err();
        bus.exchange(1).unwrap();
        bus.mailbox().sdo_read(POSITION, 0x2000, 1).unwrap_err();
    });
    let [read, op, beside] = &lines[..] else { panic!("{lines:?}") };
    assert_eq!(read, "0 1 sdo-read 0x605a:00 -> Ok([0a, 00])");
    assert!(op.starts_with("0 - op -> Err(") && op.contains("refused"), "{op}");
    assert!(beside.starts_with("1 1 sdo-read 0x2000:01 -> Err(Abort("), "{beside}");
}

#[test]
fn a_recording_that_was_not_ended_can_be_read_up_to_what_was_written() {
    let directory = directory_for("not_ended");
    let recording = RingRecording::start(&directory).unwrap();
    let mut bus = recording.of(Echo::default());
    bus.devices().sdo_read(POSITION, READABLE, 0).unwrap();
    let begin = Instant::now();
    let end = loop {
        let (text, end) = read(&directory);
        if text.contains("0x605a:00") {
            break end;
        }
        assert!(begin.elapsed() < Duration::from_secs(20), "{text}");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(end.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
}

struct Counting;

thread_local! {
    static CALLS: Cell<u64> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.with(|calls| calls.set(calls.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        CALLS.with(|calls| calls.set(calls.get() + 1));
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Invariant check: the behaviour it protects, a period without latency spikes, can't be asserted
/// reliably.
#[test]
fn a_recorded_period_neither_allocates_nor_frees() {
    recorded("allocations", |bus| {
        let before = CALLS.get();
        for number in 0..5_000_u16 {
            period(bus, number.into(), number.to_le_bytes());
        }
        assert_eq!(CALLS.get(), before);
    });
}
