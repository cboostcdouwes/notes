//! What a recording holds, of a ring the test plays: one device that gives back its outputs.

use ethercat_bus_recorder::{RecordedBus, Recording};
use ethercat_realtime::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;

const POSITION: u16 = 1;

/// These outputs make the exchange fail: the wrapped ring is reached only through the bus.
const FAILS: [u8; 2] = [0xff, 0xff];

#[derive(Default)]
struct Echo {
    image: [u8; 2],
}

struct EchoMailbox;

impl Bus for Echo {
    type Mailbox = EchoMailbox;

    fn simulated(&self) -> bool {
        true
    }
    fn discover(&mut self, _: &[u16]) -> Result<Vec<Identity>, BusError> {
        Ok(Vec::new())
    }
    fn sdo_read(&mut self, _: u16, _: u16, _: u8) -> Result<Vec<u8>, MailboxError> {
        Ok(vec![0x0a, 0])
    }
    fn sdo_write(&mut self, _: u16, _: u16, _: u8, _: &[u8]) -> Result<(), MailboxError> {
        Ok(())
    }
    fn register_write(&mut self, _: u16, _: u16, _: &[u8]) -> Result<(), BusError> {
        Ok(())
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
    fn exchange(&mut self) -> Result<(), ExchangeError> {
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
    fn sdo_read(&mut self, _: u16, _: u16, _: u8) -> Result<Vec<u8>, MailboxError> {
        Err(MailboxError::Abort(0x0602_0000))
    }
    fn sdo_write(&mut self, _: u16, _: u16, _: u8, _: &[u8]) -> Result<(), MailboxError> {
        Ok(())
    }
}

/// The lines of what `asks` asks of the ring once its process data is mapped.
fn recorded(test: &str, asks: impl FnOnce(&mut RecordedBus<Echo>)) -> Vec<String> {
    let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir(&directory).unwrap();
    let recording = Recording::start(&directory).unwrap();
    let mut bus = recording.of(Echo::default());
    bus.discover(&[POSITION]).unwrap();
    bus.map_process_data().unwrap();
    asks(&mut bus);
    drop(bus);
    drop(recording);
    let file = std::fs::read_dir(&directory).unwrap().next().unwrap().unwrap().path();
    let text = std::fs::read_to_string(file).unwrap();
    let mapped = |line: &&str| !line.contains(" map-process-data ");
    text.lines().skip_while(mapped).skip(1).map(str::to_owned).collect()
}

fn period(bus: &mut RecordedBus<Echo>, outputs: [u8; 2]) {
    bus.write_outputs(POSITION, &outputs);
    let exchanged = bus.exchange();
    if exchanged.is_ok() {
        bus.read_inputs(POSITION, &mut [0; 2]);
    }
}

#[test]
fn an_image_is_recorded_with_its_exchange_where_it_differs_from_the_last() {
    let lines = recorded("images", |bus| {
        for outputs in [[0, 0], [0, 0], [0x1f, 0], [0x1f, 0]] {
            period(bus, outputs);
        }
    });
    assert_eq!(lines, ["0 1 outputs [00, 00]", "1 1 inputs [00, 00]", "2 1 outputs [1f, 00]", "3 1 inputs [1f, 00]"]);
}

#[test]
fn an_exchange_is_recorded_where_it_fails_and_where_it_succeeds_again() {
    let lines = recorded("exchanges", |bus| {
        for outputs in [[0, 0], FAILS, FAILS, [0, 0]] {
            period(bus, outputs);
        }
    });
    let exchanges: Vec<&String> = lines.iter().filter(|line| line.contains("exchange")).collect();
    assert_eq!(exchanges, ["2 - exchange -> Err(NoResponse)", "4 - exchange -> Ok(())"]);
}

#[test]
fn what_is_asked_outside_the_period_is_recorded_with_its_answer() {
    let lines = recorded("asked", |bus| {
        bus.sdo_read(POSITION, 0x605a, 0).unwrap();
        bus.go_op().unwrap_err();
        bus.exchange().unwrap();
        bus.mailbox().sdo_read(POSITION, 0x2000, 1).unwrap_err();
    });
    let [read, op, beside] = &lines[..] else { panic!("{lines:?}") };
    assert_eq!(read, "0 1 sdo-read 0x605a:00 -> Ok([0a, 00])");
    assert!(op.starts_with("0 - op -> Err(") && op.contains("refused"), "{op}");
    assert!(beside.starts_with("1 1 sdo-read 0x2000:01 -> Err(Abort("), "{beside}");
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
            period(bus, number.to_le_bytes());
        }
        assert_eq!(CALLS.get(), before);
    });
}
