//! The bus whose calls are recorded: what the server asks of its ring and what the ring answers.
//! It passes every call on, so the realtime part runs as without it.

use crate::lines::Lines;
use ethercat_realtime::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
use std::sync::atomic::Ordering;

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

impl<B> RecordedBus<B> {
    pub(crate) fn new(bus: B, lines: Lines) -> RecordedBus<B> {
        RecordedBus { bus, lines, declared: Vec::new(), images: Vec::new(), exchanged: Ok(()) }
    }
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

    fn exchange(&mut self, period: u64) -> Result<(), ExchangeError> {
        let exchanged = self.bus.exchange(period);
        self.lines.shared.period.store(period, Ordering::Relaxed);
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
