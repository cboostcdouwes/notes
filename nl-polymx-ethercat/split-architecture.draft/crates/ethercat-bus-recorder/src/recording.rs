//! The wrapper: a [`Bus`] that passes every call to the bus it wraps and keeps what was asked and
//! answered. The realtime part gets the wrapped bus's own answers, so it runs as on a plain bus.

use crate::record::{Call, Record, Step, Trace};
use ethercat_realtime::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// How far a start through the wrapper gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    /// The wrapper refuses every [`Step`] without calling the bus: the start ends after the
    /// devices' PRE-OP calls, the ring stays in PRE-OP and no output is driven.
    PreOp,
    /// Every step is passed on.
    Op,
}

pub struct Recording<B: Bus> {
    inner: B,
    until: Until,
    /// Exchanges to record once the ring is in OP.
    periods: usize,
    shared: Arc<Mutex<Shared>>,
}

pub struct RecordingMailbox<M: BusMailbox> {
    inner: M,
    shared: Arc<Mutex<Shared>>,
}

/// Reads what a [`Recording`] has recorded, from any thread, also after the start consumed it.
#[derive(Clone)]
pub struct TraceHandle {
    shared: Arc<Mutex<Shared>>,
}

struct Shared {
    /// Every call outside the exchanges, in call order.
    records: Vec<Record>,
    /// How many devices the discovery found.
    devices: u16,
    /// The exchanges, from OP on.
    cyclic: Option<Cyclic>,
}

impl Shared {
    fn push(&mut self, position: Option<u16>, call: Call) {
        self.records.push(Record { position, call });
    }
}

/// A thread that panicked while recording leaves the records as far as they got.
fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<B: Bus> Recording<B> {
    /// Wraps `inner`. Once the ring is in OP the first `periods` exchanges are recorded with
    /// the images around them.
    pub fn new(inner: B, until: Until, periods: usize) -> (Recording<B>, TraceHandle) {
        let shared = Arc::new(Mutex::new(Shared {
            records: Vec::new(),
            devices: 0,
            cyclic: None,
        }));
        let handle = TraceHandle {
            shared: shared.clone(),
        };
        let recording = Recording {
            inner,
            until,
            periods,
            shared,
        };
        (recording, handle)
    }

    fn step(
        &mut self,
        step: Step,
        pass: impl FnOnce(&mut B) -> Result<(), BusError>,
    ) -> Result<(), BusError> {
        if self.until == Until::PreOp {
            lock(&self.shared).push(None, Call::Refused(step));
            return Err(BusError("the bus recorder ends the start in PRE-OP".into()));
        }
        let result = pass(&mut self.inner);
        let call = Call::Step {
            step,
            result: result.clone(),
        };
        lock(&self.shared).push(None, call);
        result
    }
}

impl<B: Bus> Bus for Recording<B> {
    type Mailbox = RecordingMailbox<B::Mailbox>;

    fn simulated(&self) -> bool {
        self.inner.simulated()
    }

    fn discover(&mut self, declared: &[u16]) -> Result<Vec<Identity>, BusError> {
        let result = self.inner.discover(declared);
        let shared = &mut *lock(&self.shared);
        shared.push(
            None,
            Call::Discover(result.as_ref().map(drop).map_err(Clone::clone)),
        );
        shared.devices = 0;
        for (position, identity) in (0..).zip(result.iter().flatten()) {
            shared.push(Some(position), Call::Identity(identity.clone()));
            shared.devices = position + 1;
        }
        result
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        let result = self.inner.sdo_read(position, index, sub);
        let call = Call::SdoRead {
            index,
            sub,
            result: result.clone(),
        };
        lock(&self.shared).push(Some(position), call);
        result
    }

    fn sdo_write(
        &mut self,
        position: u16,
        index: u16,
        sub: u8,
        data: &[u8],
    ) -> Result<(), MailboxError> {
        let result = self.inner.sdo_write(position, index, sub, data);
        let call = Call::SdoWrite {
            index,
            sub,
            data: data.to_vec(),
            result: result.clone(),
        };
        lock(&self.shared).push(Some(position), call);
        result
    }

    fn register_write(&mut self, position: u16, address: u16, data: &[u8]) -> Result<(), BusError> {
        let result = self.inner.register_write(position, address, data);
        let call = Call::RegisterWrite {
            address,
            data: data.to_vec(),
            result: result.clone(),
        };
        lock(&self.shared).push(Some(position), call);
        result
    }

    fn map_process_data(&mut self) -> Result<(), BusError> {
        self.step(Step::MapProcessData, B::map_process_data)
    }

    fn go_safe_op(&mut self) -> Result<(), BusError> {
        self.step(Step::SafeOp, B::go_safe_op)
    }

    /// Once in OP, asks the wrapped bus for every device's image sizes and reserves the memory
    /// for the exchanges to record, so that recording one doesn't allocate.
    fn go_op(&mut self) -> Result<(), BusError> {
        self.step(Step::Op, B::go_op)?;
        let devices = lock(&self.shared).devices;
        let sizes: Vec<(usize, usize)> = (0..devices)
            .map(|position| self.inner.image_sizes(position))
            .collect();
        lock(&self.shared).cyclic = Some(Cyclic::new(&sizes, self.periods));
        Ok(())
    }

    fn image_sizes(&self, position: u16) -> (usize, usize) {
        let (inputs, outputs) = self.inner.image_sizes(position);
        lock(&self.shared).push(Some(position), Call::ImageSizes { inputs, outputs });
        (inputs, outputs)
    }

    fn pdi_len(&self) -> usize {
        self.inner.pdi_len()
    }

    fn max_devices(&self) -> usize {
        self.inner.max_devices()
    }

    fn exchange(&mut self) -> Result<(), ExchangeError> {
        let result = self.inner.exchange();
        if let Some(cyclic) = &mut lock(&self.shared).cyclic {
            cyclic.exchanged(result);
        }
        result
    }

    fn read_inputs(&mut self, position: u16, into: &mut [u8]) {
        self.inner.read_inputs(position, into);
        if let Some(cyclic) = &mut lock(&self.shared).cyclic {
            cyclic.read(position, into);
        }
    }

    fn write_outputs(&mut self, position: u16, from: &[u8]) {
        self.inner.write_outputs(position, from);
        if let Some(cyclic) = &mut lock(&self.shared).cyclic {
            cyclic.written(position, from);
        }
    }

    fn mailbox(&self) -> RecordingMailbox<B::Mailbox> {
        RecordingMailbox {
            inner: self.inner.mailbox(),
            shared: self.shared.clone(),
        }
    }
}

impl<M: BusMailbox> BusMailbox for RecordingMailbox<M> {
    // Not recorded, as the register reads below: with these the server looks who is on a ring
    // that is not whole.
    fn count_devices(&mut self) -> Result<usize, MailboxError> {
        self.inner.count_devices()
    }

    fn register_read(&mut self, position: u16, address: u16, bytes: usize) -> Result<Vec<u8>, MailboxError> {
        self.inner.register_read(position, address, bytes)
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        let result = self.inner.sdo_read(position, index, sub);
        let call = Call::MailboxSdoRead {
            index,
            sub,
            result: result.clone(),
        };
        lock(&self.shared).push(Some(position), call);
        result
    }

    /// Recorded as a write of the start is: a driver's write to its own device.
    fn sdo_write(
        &mut self,
        position: u16,
        index: u16,
        sub: u8,
        data: &[u8],
    ) -> Result<(), MailboxError> {
        let result = self.inner.sdo_write(position, index, sub, data);
        let call = Call::SdoWrite {
            index,
            sub,
            data: data.to_vec(),
            result: result.clone(),
        };
        lock(&self.shared).push(Some(position), call);
        result
    }
}

impl TraceHandle {
    /// Everything recorded so far: the calls outside the exchanges in call order, then the
    /// recorded exchanges, each between the output images staged for it and the input images
    /// read after it.
    pub fn trace(&self) -> Trace {
        let shared = lock(&self.shared);
        let mut records = shared.records.clone();
        if let Some(cyclic) = &shared.cyclic {
            cyclic.records(&mut records);
        }
        Trace { records }
    }
}

/// The exchanges recorded since OP, in memory reserved in full when the ring got there.
struct Cyclic {
    /// How many exchanges are recorded.
    periods: usize,
    /// Every exchange since OP, recorded or not.
    exchanges: usize,
    /// The answers of the recorded exchanges so far.
    results: Vec<Result<(), ExchangeError>>,
    /// Per recorded exchange, what was read after it.
    inputs: Images,
    /// Per recorded exchange, what was staged for it.
    outputs: Images,
}

impl Cyclic {
    /// `sizes`: per ring position the bytes `(inputs, outputs)` of its images.
    fn new(sizes: &[(usize, usize)], periods: usize) -> Cyclic {
        Cyclic {
            periods,
            exchanges: 0,
            results: Vec::with_capacity(periods),
            inputs: Images::new(sizes.iter().map(|(inputs, _)| *inputs), periods),
            outputs: Images::new(sizes.iter().map(|(_, outputs)| *outputs), periods),
        }
    }

    fn exchanged(&mut self, result: Result<(), ExchangeError>) {
        if self.results.len() < self.periods {
            self.results.push(result);
        }
        self.exchanges += 1;
    }

    fn read(&mut self, position: u16, image: &[u8]) {
        if let Some(exchange) = self.exchanges.checked_sub(1) {
            self.inputs.keep(exchange, position, image);
        }
    }

    fn written(&mut self, position: u16, image: &[u8]) {
        self.outputs.keep(self.exchanges, position, image);
    }

    fn records(&self, into: &mut Vec<Record>) {
        for (exchange, result) in self.results.iter().enumerate() {
            into.extend(self.outputs.records(exchange, Call::Outputs));
            into.push(Record {
                position: None,
                call: Call::Exchange(*result),
            });
            into.extend(self.inputs.records(exchange, Call::Inputs));
        }
    }
}

/// One image per recorded exchange and ring position.
struct Images {
    /// Where each position's image starts within one exchange's bytes, and where the last ends.
    starts: Vec<usize>,
    bytes: Vec<u8>,
    /// Per exchange and position, whether its image was kept.
    kept: Vec<bool>,
}

impl Images {
    fn new(sizes: impl Iterator<Item = usize>, periods: usize) -> Images {
        let mut starts = vec![0];
        for size in sizes {
            starts.push(starts[starts.len() - 1] + size);
        }
        Images {
            bytes: vec![0; periods * starts[starts.len() - 1]],
            kept: vec![false; periods * (starts.len() - 1)],
            starts,
        }
    }

    fn positions(&self) -> usize {
        self.starts.len() - 1
    }

    fn range(&self, exchange: usize, position: usize) -> std::ops::Range<usize> {
        let exchange_starts = exchange * self.starts[self.positions()];
        exchange_starts + self.starts[position]..exchange_starts + self.starts[position + 1]
    }

    /// Keeps the image when its exchange is one of the recorded ones and it has the size its
    /// position was reserved. Does not allocate.
    fn keep(&mut self, exchange: usize, position: u16, image: &[u8]) {
        let position = usize::from(position);
        if position >= self.positions() {
            return;
        }
        let range = self.range(exchange, position);
        if range.len() != image.len() {
            return;
        }
        let image_of = exchange * self.positions() + position;
        if let Some(kept) = self.kept.get_mut(image_of) {
            self.bytes[range].copy_from_slice(image);
            *kept = true;
        }
    }

    /// The images kept for one exchange, in ring order.
    fn records(
        &self,
        exchange: usize,
        call: impl Fn(Vec<u8>) -> Call,
    ) -> impl Iterator<Item = Record> {
        let first = exchange * self.positions();
        (0u16..)
            .zip(&self.kept[first..first + self.positions()])
            .filter(|(_, kept)| **kept)
            .map(move |(position, _)| Record {
                position: Some(position),
                call: call(self.bytes[self.range(exchange, usize::from(position))].to_vec()),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Sender, channel};

    /// A bus of two devices that tells what it was called with and answers every call with a
    /// value of its own.
    struct Told {
        calls: Sender<String>,
    }

    const IDENTITIES: [(&str, u32); 2] = [("first", 11), ("second device", 12)];
    const SIZES: [(usize, usize); 2] = [(2, 1), (0, 3)];
    const READ: [u8; 3] = [0xde, 0xad, 0x01];
    const ABORT: MailboxError = MailboxError::Abort(0x0601_0002);

    fn refusal(what: &str) -> BusError {
        BusError(format!("{what} refused"))
    }

    impl Told {
        fn tell(&self, call: String) {
            self.calls.send(call).expect("the test listens");
        }
    }

    impl Bus for Told {
        type Mailbox = Told;

        fn simulated(&self) -> bool {
            true
        }

        fn discover(&mut self, _declared: &[u16]) -> Result<Vec<Identity>, BusError> {
            self.tell("discover".into());
            let identity = |(name, product): &(&str, u32)| Identity {
                name: (*name).into(),
                vendor: 1,
                product: *product,
                revision: 3,
            };
            Ok(IDENTITIES.iter().map(identity).collect())
        }

        fn sdo_read(
            &mut self,
            position: u16,
            index: u16,
            sub: u8,
        ) -> Result<Vec<u8>, MailboxError> {
            self.tell(format!("sdo_read {position} {index} {sub}"));
            match position {
                0 => Ok(READ.to_vec()),
                _ => Err(ABORT),
            }
        }

        fn sdo_write(
            &mut self,
            position: u16,
            index: u16,
            sub: u8,
            data: &[u8],
        ) -> Result<(), MailboxError> {
            self.tell(format!("sdo_write {position} {index} {sub} {data:?}"));
            match position {
                0 => Ok(()),
                _ => Err(ABORT),
            }
        }

        fn register_write(
            &mut self,
            position: u16,
            address: u16,
            data: &[u8],
        ) -> Result<(), BusError> {
            self.tell(format!("register_write {position} {address} {data:?}"));
            match position {
                0 => Ok(()),
                _ => Err(refusal("register")),
            }
        }

        fn map_process_data(&mut self) -> Result<(), BusError> {
            self.tell("map_process_data".into());
            Ok(())
        }

        fn go_safe_op(&mut self) -> Result<(), BusError> {
            self.tell("go_safe_op".into());
            Err(refusal("SAFE-OP"))
        }

        fn go_op(&mut self) -> Result<(), BusError> {
            self.tell("go_op".into());
            Ok(())
        }

        /// Not told: the wrapper asks every device's sizes itself when the ring reaches OP.
        fn image_sizes(&self, position: u16) -> (usize, usize) {
            SIZES[usize::from(position)]
        }

        fn pdi_len(&self) -> usize {
            usize::MAX
        }

        fn max_devices(&self) -> usize {
            usize::MAX
        }

        fn exchange(&mut self) -> Result<(), ExchangeError> {
            self.tell("exchange".into());
            Err(ExchangeError::Incomplete)
        }

        fn read_inputs(&mut self, position: u16, into: &mut [u8]) {
            self.tell(format!("read_inputs {position}"));
            into.fill(0x50 + position as u8);
        }

        fn write_outputs(&mut self, position: u16, from: &[u8]) {
            self.tell(format!("write_outputs {position} {from:?}"));
        }

        fn mailbox(&self) -> Told {
            Told {
                calls: self.calls.clone(),
            }
        }
    }

    impl BusMailbox for Told {
        fn count_devices(&mut self) -> Result<usize, MailboxError> {
            Ok(1)
        }

        fn sdo_read(
            &mut self,
            position: u16,
            index: u16,
            sub: u8,
        ) -> Result<Vec<u8>, MailboxError> {
            Bus::sdo_read(self, position, index, sub)
        }

        fn sdo_write(
            &mut self,
            position: u16,
            index: u16,
            sub: u8,
            data: &[u8],
        ) -> Result<(), MailboxError> {
            Bus::sdo_write(self, position, index, sub, data)
        }
    }

    /// Every kind of call once or more, in the order a start and two periods make them. Returns
    /// what the calls answered.
    fn calls<B: Bus>(bus: &mut B) -> Vec<String> {
        let mut answers = Vec::new();
        let mut answer = |answer: String| answers.push(answer);
        answer(format!("{:?}", bus.discover(&[0, 1])));
        for position in 0..2 {
            answer(format!("{:?}", bus.sdo_read(position, 0x1018, 1)));
            answer(format!("{:?}", bus.sdo_write(position, 0x1c12, 0, &[4, 5])));
            answer(format!("{:?}", bus.register_write(position, 0x0816, &[1])));
        }
        answer(format!("{:?}", bus.map_process_data()));
        answer(format!("{:?}", bus.image_sizes(1)));
        answer(format!("{:?}", bus.go_safe_op()));
        answer(format!("{:?}", bus.go_op()));
        answer(format!("{:?}", bus.mailbox().sdo_read(0, 0x6000, 2)));
        for period in 0..2u8 {
            answer(format!("{:?}", bus.exchange()));
            let mut inputs = [0; 2];
            bus.read_inputs(0, &mut inputs);
            answer(format!("{inputs:?}"));
            bus.write_outputs(0, &[period]);
            bus.write_outputs(1, &[period, 2, 3]);
        }
        answers
    }

    fn told() -> (Told, std::sync::mpsc::Receiver<String>) {
        let (calls, received) = channel();
        (Told { calls }, received)
    }

    #[test]
    fn every_call_reaches_the_bus_as_it_was_made_and_its_answer_comes_back_unchanged() {
        let (mut plain, plain_calls) = told();
        let plain_answers = calls(&mut plain);
        drop(plain);

        let (wrapped, wrapped_calls) = told();
        let (mut wrapped, _handle) = Recording::new(wrapped, Until::Op, 2);
        let wrapped_answers = calls(&mut wrapped);
        drop(wrapped);

        assert_eq!(wrapped_answers, plain_answers);
        let (plain_calls, wrapped_calls): (Vec<_>, Vec<_>) =
            (plain_calls.iter().collect(), wrapped_calls.iter().collect());
        assert_eq!(wrapped_calls, plain_calls);
    }

    #[test]
    fn every_call_is_recorded_with_its_position_its_data_and_its_answer() {
        let (bus, _calls) = told();
        let (mut bus, handle) = Recording::new(bus, Until::Op, 2);
        calls(&mut bus);

        let at = |position, call| Record { position, call };
        let mut expected = vec![at(None, Call::Discover(Ok(())))];
        for (position, (name, product)) in (0..).zip(IDENTITIES) {
            let identity = Identity {
                name: name.into(),
                vendor: 1,
                product,
                revision: 3,
            };
            expected.push(at(Some(position), Call::Identity(identity)));
        }
        let read = [Ok(READ.to_vec()), Err(ABORT)];
        let registered = [Ok(()), Err(refusal("register"))];
        for (position, (read, registered)) in (0..).zip(read.into_iter().zip(registered)) {
            let written = read.clone().map(drop);
            expected.extend([
                at(
                    Some(position),
                    Call::SdoRead {
                        index: 0x1018,
                        sub: 1,
                        result: read,
                    },
                ),
                at(
                    Some(position),
                    Call::SdoWrite {
                        index: 0x1c12,
                        sub: 0,
                        data: vec![4, 5],
                        result: written,
                    },
                ),
                at(
                    Some(position),
                    Call::RegisterWrite {
                        address: 0x0816,
                        data: vec![1],
                        result: registered,
                    },
                ),
            ]);
        }
        let (inputs, outputs) = SIZES[1];
        expected.extend([
            at(
                None,
                Call::Step {
                    step: Step::MapProcessData,
                    result: Ok(()),
                },
            ),
            at(Some(1), Call::ImageSizes { inputs, outputs }),
            at(
                None,
                Call::Step {
                    step: Step::SafeOp,
                    result: Err(refusal("SAFE-OP")),
                },
            ),
            at(
                None,
                Call::Step {
                    step: Step::Op,
                    result: Ok(()),
                },
            ),
            at(
                Some(0),
                Call::MailboxSdoRead {
                    index: 0x6000,
                    sub: 2,
                    result: Ok(READ.to_vec()),
                },
            ),
            // The first exchange carries no outputs: none were staged before it.
            at(None, Call::Exchange(Err(ExchangeError::Incomplete))),
            at(Some(0), Call::Inputs(vec![0x50, 0x50])),
            at(Some(0), Call::Outputs(vec![0])),
            at(Some(1), Call::Outputs(vec![0, 2, 3])),
            at(None, Call::Exchange(Err(ExchangeError::Incomplete))),
            at(Some(0), Call::Inputs(vec![0x50, 0x50])),
        ]);
        assert_eq!(handle.trace().records, expected);
    }

    #[test]
    fn exchanges_after_the_configured_number_are_not_recorded() {
        let (bus, _calls) = told();
        let (mut bus, handle) = Recording::new(bus, Until::Op, 1);
        calls(&mut bus);
        let trace = handle.trace();
        assert_eq!(trace.exchanges(), 1);
        let images = |record: &&Record| matches!(record.call, Call::Inputs(_) | Call::Outputs(_));
        // What the one recorded exchange was followed by; the outputs staged after it belong
        // to the next.
        let images: Vec<_> = trace.records.iter().filter(images).collect();
        assert_eq!(
            images,
            [&Record {
                position: Some(0),
                call: Call::Inputs(vec![0x50, 0x50])
            }]
        );
    }

    #[test]
    fn until_pre_op_every_step_after_the_pre_op_calls_is_refused_without_reaching_the_bus() {
        let (bus, calls) = told();
        let (mut bus, handle) = Recording::new(bus, Until::PreOp, 2);
        bus.discover(&[0, 1]).unwrap();
        bus.sdo_read(0, 0x1018, 1).unwrap();
        let before: Vec<String> = calls.try_iter().collect();
        assert!(!before.is_empty());

        assert!(bus.map_process_data().is_err());
        assert!(bus.go_safe_op().is_err());
        assert!(bus.go_op().is_err());
        assert_eq!(calls.try_iter().count(), 0);

        let trace = handle.trace();
        let refused: Vec<_> = trace
            .records
            .iter()
            .filter_map(|record| match record.call {
                Call::Refused(step) => Some(step),
                _ => None,
            })
            .collect();
        assert_eq!(refused, [Step::MapProcessData, Step::SafeOp, Step::Op]);
        assert!(trace.refused());
        assert_eq!(trace.exchanges(), 0);
    }
}
