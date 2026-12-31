//! What the cycle does about a ring that is not whole: it has the mailbox thread look who is on
//! it, and set it up again when that is what is missing. The cycle goes on meanwhile.

use super::io::Core;
use crate::bus::{Bus, ExchangeError};
use crate::runtime::ring_mail::{RingAnswer, RingMail, RingTask};
use std::time::{Duration, Instant};

/// How long after a look or a set-up the next look is.
const LOOKS_APART: Duration = Duration::from_millis(500);

/// How many looks in a row have to find every device of the start on the ring, while no exchange
/// is whole, before the ring is set up again. A set-up resets every device, so a ring that only
/// came back in steps gets the time between them to become whole by itself.
const LOOKS_BEFORE_A_SET_UP: u32 = 2;

pub(crate) struct RingRestore<B: Bus> {
    mail: RingMail<B>,
    /// A look or a set-up was asked for and is not answered.
    under_way: bool,
    /// When the last of them was answered.
    answered: Option<Instant>,
    /// How many looks in a row found every device of the start there. Every exchange since came
    /// back incomplete.
    looks_with_everyone: u32,
    /// The ring was whole since a look was asked for last.
    was_whole: bool,
    /// Per declared device whether it answered at the last look; away while one is under way.
    answering: Vec<bool>,
}

impl<B: Bus> RingRestore<B> {
    pub fn new(mail: RingMail<B>, devices: usize) -> RingRestore<B> {
        RingRestore {
            mail,
            under_way: false,
            answered: None,
            looks_with_everyone: 0,
            was_whole: false,
            answering: vec![true; devices],
        }
    }

    /// Before the exchange of the period that started `at`: what came of the look or the set-up
    /// that was asked for. A set-up brings the bus back, and every device's driver begins anew.
    pub fn take_answer(&mut self, at: Instant, bus: &mut Option<B>, core: &mut Core) {
        let Some(answer) = self.mail.answer() else {
            // Nobody else can make the ring whole, and the machine is out of control or about to
            // be. The panic ends the process, so that its supervisor starts the server again.
            let gone = self.under_way && self.mail.abandoned();
            assert!(!gone, "the mailbox thread ended while the ring was looked at or set up");
            return;
        };
        self.under_way = false;
        self.answered = Some(at);
        self.looks_with_everyone = match answer {
            RingAnswer::Looked { answering, everyone_is_there } => {
                core.note_who_answers(answering.iter().copied());
                self.answering = answering;
                if everyone_is_there { self.looks_with_everyone + 1 } else { 0 }
            }
            RingAnswer::SetUp { bus: set_up, devices, mail } => {
                *bus = Some(set_up);
                let (devices, mail) = core.begin_anew(devices, mail);
                self.mail.ask(RingTask::Drop(devices, mail));
                0
            }
            RingAnswer::SetUpFailed => 0,
        };
    }

    /// After that period's exchange: asks for the next look or set-up where the frame came back
    /// and the ring is not whole. A set-up takes the power off the drives, so it needs control
    /// of the machine to be lost for want of a whole exchange, and every axis to have braked. It
    /// takes the bus along.
    pub fn after_exchange(
        &mut self,
        at: Instant,
        exchanged: Result<(), ExchangeError>,
        bus: &mut Option<B>,
        core: &mut Core,
    ) {
        if exchanged.is_ok() {
            self.was_whole = true;
            self.answering.fill(true);
            core.note_who_answers(std::iter::repeat(true));
        }
        if exchanged != Err(ExchangeError::Incomplete) {
            self.looks_with_everyone = 0;
            return;
        }
        let paused = |since: Instant| at.saturating_duration_since(since) >= LOOKS_APART;
        let task = if self.under_way {
            return;
        } else if self.looks_with_everyone >= LOOKS_BEFORE_A_SET_UP
            && core.control.no_whole_exchange()
            && !core.brakes_an_axis()
        {
            RingTask::SetUp(bus.take())
        } else if self.answered.is_none_or(paused) {
            let answering = std::mem::take(&mut self.answering);
            RingTask::Look { answering, was_whole: std::mem::take(&mut self.was_whole) }
        } else {
            return;
        };
        self.under_way = true;
        self.mail.ask(task);
    }
}
