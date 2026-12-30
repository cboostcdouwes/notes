//! The mailbox thread: everything that waits for the ring once the cycle runs. Every transfer
//! with a device, of its objects (SDO) and of its registers, and, while the ring is not whole,
//! the look who is on it and its set-up. Blocking; never on the cycle thread.

use super::device_mail::{DeviceMailEnd, device_mail};
use super::ring_mail::{RingAnswer, RingMailEnd, RingTask};
use crate::bus::{Bus, BusMailbox, MailboxError};
use crate::start::set_up_log::SetUpLog;
use crate::start::{DeclaredRing, RingUp};
use ethercat_port::{MailboxEnd, MailboxRequest, SdoReply, Transfer};
use tracing::Level;
use std::sync::mpsc::TryRecvError;

/// Serves the transfers the port's mailbox asks for, the SDO transfers the devices ask for and
/// what the cycle asks about a ring that is not whole, one at a time, off the cycle thread.
pub struct MailboxServer<B: Bus> {
    pub(crate) mailbox: B::Mailbox,
    pub(crate) end: MailboxEnd,
    pub(crate) devices: DeviceMailEnd,
    pub(crate) ring: RingMailEnd<B>,
    pub(crate) declared: DeclaredRing,
    /// How many devices were on the ring at the start.
    pub(crate) found_at_the_start: usize,
    /// The bus of a ring whose set-up failed, until the next one.
    pub(crate) not_set_up: Option<B>,
    pub(crate) log: SetUpLog,
}

enum Served {
    Something,
    Nothing,
    /// Nothing, and nobody is left to ask.
    Ended,
}

/// The register a look reads of each device: what sort of EtherCAT controller it has, which
/// every device answers in every state.
const CONTROLLER_TYPE: u16 = 0x0000;

impl<B: Bus> MailboxServer<B> {
    /// Blocks until every [`ethercat_port::Mailbox`] is dropped and the cycle is gone.
    pub fn serve(mut self) {
        self.end.wake.serve_here();
        self.ring.wake.serve_here();
        loop {
            match self.pass() {
                Served::Something => {}
                // A request queued since the pass has left the wake-up set, so this returns.
                Served::Nothing => std::thread::park(),
                Served::Ended => return,
            }
        }
    }

    /// Carries out what was asked for so far and returns, for a caller that steps the cycle
    /// itself.
    pub fn serve_pending(&mut self) {
        while let Served::Something = self.pass() {}
    }

    fn pass(&mut self) -> Served {
        let mut served = Served::Nothing;
        while let Some(task) = self.ring.task() {
            self.carry_out(task);
            served = Served::Something;
        }
        // The drivers that asked while the ring is not set up are replaced with the next set-up
        // that succeeds, and their queue with them.
        while self.not_set_up.is_none()
            && let Some(transfer) = self.devices.transfer()
        {
            let (position, index, sub) = (transfer.position, transfer.index, transfer.sub);
            let read = match transfer.write {
                true => {
                    let data = &transfer.data[..usize::from(transfer.len)];
                    let written = self.mailbox.sdo_write(position, index, sub, data);
                    written.map(|()| Vec::new())
                }
                false => self.mailbox.sdo_read(position, index, sub),
            };
            self.devices.answer(&transfer, read);
            served = Served::Something;
        }
        loop {
            match self.end.requests.try_recv() {
                Ok(request) => {
                    let reply = self.transfer(&request);
                    (request.answered)(reply);
                    served = Served::Something;
                }
                Err(TryRecvError::Empty) => return served,
                Err(TryRecvError::Disconnected) => {
                    return match served {
                        Served::Nothing if self.ring.abandoned() => Served::Ended,
                        served => served,
                    };
                }
            }
        }
    }

    fn transfer(&mut self, request: &MailboxRequest) -> SdoReply {
        if self.not_set_up.is_some() {
            return Err(being_set_up());
        }
        let device = request.device;
        let written = |written: Result<(), _>| written.map(|()| Vec::new());
        match &request.transfer {
            Transfer::ReadObject { index, sub } => self.mailbox.sdo_read(device, *index, *sub),
            Transfer::WriteObject { index, sub, data } => {
                written(self.mailbox.sdo_write(device, *index, *sub, data))
            }
            Transfer::ReadRegisters { address, bytes } => {
                self.mailbox.register_read(device, *address, *bytes)
            }
            Transfer::WriteRegisters { address, data } => {
                written(self.mailbox.register_write(device, *address, data))
            }
        }
    }

    fn carry_out(&mut self, task: RingTask<B>) {
        match task {
            RingTask::Look { answering, was_whole } => {
                if was_whole {
                    self.log.ring_was_whole();
                }
                let answer = self.look(answering);
                self.ring.answer(answer);
            }
            RingTask::SetUp(bus) => {
                let bus = bus.or(self.not_set_up.take());
                let answer = self.set_up(bus.expect("the bus is here or comes with the task"));
                self.refuse_what_waits();
                self.ring.answer(answer);
            }
            RingTask::Drop(devices, mail) => drop((devices, mail)),
        }
    }

    /// Who is on the ring now. A device that lost its supply has lost its address too, and so
    /// counts as one that is there without answering by it once it is back.
    fn look(&mut self, mut answering: Vec<bool>) -> RingAnswer<B> {
        let there = self.mailbox.count_devices();
        if there.is_ok() {
            for (answers, position) in answering.iter_mut().zip(self.declared.positions()) {
                *answers = self.mailbox.register_read(position, CONTROLLER_TYPE, 1).is_ok();
            }
        }
        let everyone_is_there = there.is_ok_and(|there| there >= self.found_at_the_start);
        RingAnswer::Looked { answering, everyone_is_there }
    }

    /// Sets the ring up as the start did, with drivers that begin anew. One that fails leaves
    /// the ring without a cycle that exchanges with it.
    fn set_up(&mut self, mut bus: B) -> RingAnswer<B> {
        self.log.line(
            Level::WARN,
            format_args!("the ring did not become whole by itself: it is set up again, which resets every device on it"),
        );
        let error = match self.declared.set_up(&mut bus, &mut self.log) {
            Ok(RingUp { devices, mismatches, .. }) if mismatches.is_empty() => {
                self.log.line(Level::WARN, format_args!("the ring is set up again"));
                self.mailbox = bus.mailbox();
                let (mail, end) = device_mail(devices.len(), self.ring.wake.clone());
                self.devices = end;
                return RingAnswer::SetUp { bus, devices, mail };
            }
            Ok(RingUp { mismatches, .. }) => mismatches.join("; "),
            Err(error) => error,
        };
        self.log.line(
            Level::ERROR,
            format_args!("the ring could not be set up again, which is tried until it can: {error}"),
        );
        self.not_set_up = Some(bus);
        RingAnswer::SetUpFailed
    }

    /// Answers every request that waited while the ring was set up: it was meant for the ring as
    /// it was before.
    fn refuse_what_waits(&mut self) {
        while let Ok(request) = self.end.requests.try_recv() {
            (request.answered)(Err(being_set_up()));
        }
    }
}

fn being_set_up() -> MailboxError {
    MailboxError::Bus("the ring is being set up again".into())
}
