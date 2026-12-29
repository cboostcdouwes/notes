//! The mailbox thread: every transfer with a device once the cycle runs, of its objects (SDO)
//! and of its registers. Blocking; never on the cycle thread.

use super::device_mail::DeviceMailEnd;
use crate::bus::BusMailbox;
use ethercat_port::{MailboxEnd, Transfer};
use std::sync::mpsc::TryRecvError;

/// Serves the transfers the port's mailbox asks for and the SDO transfers the devices ask for,
/// one at a time, off the cycle thread.
pub struct MailboxServer<M> {
    bus: M,
    end: MailboxEnd,
    devices: DeviceMailEnd,
}

enum Served {
    Something,
    Nothing,
    /// Nothing, and nobody is left to ask.
    Ended,
}

impl<M: BusMailbox> MailboxServer<M> {
    pub(crate) fn new(bus: M, end: MailboxEnd, devices: DeviceMailEnd) -> MailboxServer<M> {
        MailboxServer { bus, end, devices }
    }

    /// Blocks until every [`ethercat_port::Mailbox`] is dropped and the cycle is gone.
    pub fn serve(mut self) {
        self.end.wake.serve_here();
        self.devices.wake.serve_here();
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
        while let Some(transfer) = self.devices.transfer() {
            let (position, index, sub) = (transfer.position, transfer.index, transfer.sub);
            let read = match transfer.write {
                true => {
                    let data = &transfer.data[..usize::from(transfer.len)];
                    let written = self.bus.sdo_write(position, index, sub, data);
                    written.map(|()| Vec::new())
                }
                false => self.bus.sdo_read(position, index, sub),
            };
            self.devices.answer(&transfer, read);
            served = Served::Something;
        }
        loop {
            match self.end.requests.try_recv() {
                Ok(request) => {
                    let device = request.device;
                    let written = |written: Result<(), _>| written.map(|()| Vec::new());
                    let reply = match &request.transfer {
                        Transfer::ReadObject { index, sub } => self.bus.sdo_read(device, *index, *sub),
                        Transfer::WriteObject { index, sub, data } => {
                            written(self.bus.sdo_write(device, *index, *sub, data))
                        }
                        Transfer::ReadRegisters { address, bytes } => {
                            self.bus.register_read(device, *address, *bytes)
                        }
                        Transfer::WriteRegisters { address, data } => {
                            written(self.bus.register_write(device, *address, data))
                        }
                    };
                    (request.answered)(reply);
                    served = Served::Something;
                }
                Err(TryRecvError::Empty) => return served,
                Err(TryRecvError::Disconnected) => {
                    return match served {
                        Served::Nothing if self.devices.abandoned() => Served::Ended,
                        served => served,
                    };
                }
            }
        }
    }
}
