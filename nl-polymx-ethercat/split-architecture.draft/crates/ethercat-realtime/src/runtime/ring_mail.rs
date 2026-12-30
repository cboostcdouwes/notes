//! What the cycle asks of the mailbox thread while the ring is not whole: to look who is on it,
//! and to set it up again. The cycle asks for one of the two at a time and goes on; the answer
//! reaches it in a later period. Neither direction allocates or blocks on the cycle thread.

use super::device_mail::DeviceMail;
use crate::device::DeviceSlot;
use ethercat_port::{MailboxWake, WakesWhenDropped};

pub(crate) enum RingTask<B> {
    /// Look which devices are on the ring, without changing anything there.
    Look {
        /// Per declared device whether it answered when it was looked at last. The answer
        /// brings it back.
        answering: Vec<bool>,
        /// The ring was whole since the task before.
        was_whole: bool,
    },
    /// Set the ring up again. The bus comes with it, so nobody else uses the ring meanwhile, and
    /// stays with the mailbox thread until a set-up succeeds: `None` for a further try.
    SetUp(Option<B>),
    /// Drop what a set-up replaced, for which the cycle thread has no time.
    Drop(Vec<DeviceSlot>, DeviceMail),
}

pub(crate) enum RingAnswer<B> {
    Looked {
        /// Per declared device whether it answers by its address; as it came where no frame
        /// came back.
        answering: Vec<bool>,
        /// As many devices are on the ring as at the start.
        everyone_is_there: bool,
    },
    /// The ring is in OP, every device as after a start.
    SetUp {
        bus: B,
        /// The declared devices with new drivers.
        devices: Vec<DeviceSlot>,
        mail: DeviceMail,
    },
    /// The mailbox thread logged why.
    SetUpFailed,
}

/// The cycle's end.
pub(crate) struct RingMail<B> {
    tasks: rtrb::Producer<RingTask<B>>,
    answers: rtrb::Consumer<RingAnswer<B>>,
    /// Last field, so it is dropped after `tasks`: the woken mailbox thread then sees that the
    /// cycle is gone.
    wake: WakesWhenDropped,
}

/// The mailbox thread's end.
pub(crate) struct RingMailEnd<B> {
    tasks: rtrb::Consumer<RingTask<B>>,
    answers: rtrb::Producer<RingAnswer<B>>,
    /// The mailbox thread makes itself the thread this wakes.
    pub wake: MailboxWake,
}

pub(crate) fn ring_mail<B>(wake: MailboxWake) -> (RingMail<B>, RingMailEnd<B>) {
    // What a set-up replaced can still be waiting to be dropped when the next look is asked for.
    let (tasks_in, tasks_out) = rtrb::RingBuffer::new(2);
    let (answers_in, answers_out) = rtrb::RingBuffer::new(1);
    let mail = RingMail {
        tasks: tasks_in,
        answers: answers_out,
        wake: WakesWhenDropped(wake.clone()),
    };
    let end = RingMailEnd { tasks: tasks_out, answers: answers_in, wake };
    (mail, end)
}

impl<B> RingMail<B> {
    pub fn ask(&mut self, task: RingTask<B>) {
        let asked = self.tasks.push(task);
        assert!(asked.is_ok(), "one look or set-up is under way at a time, and the queue holds one more task");
        self.wake.0.wake();
    }

    pub fn answer(&mut self) -> Option<RingAnswer<B>> {
        self.answers.pop().ok()
    }

    /// Whether the mailbox thread is gone.
    pub fn abandoned(&self) -> bool {
        self.answers.is_abandoned()
    }
}

impl<B> RingMailEnd<B> {
    pub fn task(&mut self) -> Option<RingTask<B>> {
        self.tasks.pop().ok()
    }

    /// Whether the cycle is gone.
    pub fn abandoned(&self) -> bool {
        self.tasks.is_abandoned()
    }

    pub fn answer(&mut self, answer: RingAnswer<B>) {
        // The cycle is gone when its end is: nobody waits for the answer then.
        let _ = self.answers.push(answer);
    }
}
