//! The mailbox thread: everything SDO once the cycle runs. Blocking; never on the cycle thread.

use super::device_mail::DeviceMailEnd;
use crate::bus::BusMailbox;
use ethercat_port::MailboxEnd;
use std::sync::mpsc::TryRecvError;

/// Serves the SDO requests of the port's mailbox and the SDO transfers the devices ask for,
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
                    let (device, index, sub) = (request.device, request.index, request.sub);
                    let reply = match &request.write {
                        Some(data) => {
                            let written = self.bus.sdo_write(device, index, sub, data);
                            written.map(|()| Vec::new())
                        }
                        None => self.bus.sdo_read(device, index, sub),
                    };
                    // The requester may have given up waiting; its reply then has no reader.
                    let _ = request.reply.send(reply);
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
