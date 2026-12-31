//! Whether the server controls the machine, and why not. Three things take control away: no
//! whole exchange for too long, a cycle that is to end, and a function that asks for the start
//! state. While any of them holds, the machine stays in its start state.

use crate::bus::ExchangeError;
use ethercat_port::{FunctionId, NotReached};
use std::time::{Duration, Instant};

pub(crate) struct Control {
    /// How long after the last whole exchange control of the machine is lost.
    lost_after: Duration,
    /// When the last period whose exchange was whole started.
    last_whole: Option<Instant>,
    /// Why the last exchange carried no command to every device; `None` where it was whole.
    failed: Option<NotReached>,
    /// The cycle is to end.
    ends: bool,
    /// The first function that asked for the start state since the last look.
    asked_by: Option<FunctionId>,
    /// As the last look found it.
    held: HeldBy,
}

/// What holds the machine in its start state. Each of them, when it begins, puts it there once.
#[derive(Clone, Copy)]
struct HeldBy {
    /// There was no whole exchange yet, or none for too long: why, for as long as there is none.
    no_whole_exchange: Option<NotReached>,
    /// The cycle is to end.
    the_end: bool,
    /// The function that asked for it in the period before.
    a_function: Option<FunctionId>,
}

impl Control {
    /// Before the first exchange, with why there was none. Everything has the value it starts
    /// with: a start does not put it there.
    pub fn new(lost_after: Duration, no_exchange_because: NotReached) -> Control {
        Control {
            lost_after,
            last_whole: None,
            failed: None,
            ends: false,
            asked_by: None,
            held: HeldBy { no_whole_exchange: Some(no_exchange_because), the_end: false, a_function: None },
        }
    }

    /// Holds the machine in its start state from the next look on.
    pub fn end(&mut self) {
        self.ends = true;
    }

    /// Whether the cycle is to end.
    pub fn ends(&self) -> bool {
        self.ends
    }

    /// Holds the machine in its start state in the next period, on behalf of this function where
    /// it is the first to ask in this one.
    pub fn ask_for_start_state(&mut self, function: FunctionId) {
        self.asked_by.get_or_insert(function);
    }

    /// Looks at the start of a period, before its exchange, whether the server controls the
    /// machine in it. Gives why not where something takes control away that did not in the
    /// period before: the machine has to be put in its start state then.
    pub fn look(&mut self, at: Instant) -> Option<NotReached> {
        let before = self.held;
        let too_long = |whole| at.saturating_duration_since(whole) >= self.lost_after;
        // A period can also start too late after a whole exchange.
        let because = before.no_whole_exchange.or(self.failed).unwrap_or(NotReached::ServerLate);
        self.held = HeldBy {
            no_whole_exchange: self.last_whole.is_none_or(too_long).then_some(because),
            the_end: self.ends,
            a_function: self.asked_by.take(),
        };
        let begins = self.held.no_whole_exchange.is_some() && before.no_whole_exchange.is_none()
            || self.held.the_end && !before.the_end
            || self.held.a_function.is_some() && before.a_function.is_none();
        self.lost_because().filter(|_| begins)
    }

    /// Notes what came of the exchange of the period that started `at`.
    pub fn exchanged(&mut self, result: Result<(), ExchangeError>, at: Instant) {
        self.failed = match result {
            Ok(()) => None,
            Err(ExchangeError::Incomplete) => Some(NotReached::DevicesMissing),
            Err(ExchangeError::NoResponse | ExchangeError::Bus) => Some(NotReached::NoFrame),
        };
        if result.is_ok() {
            self.last_whole = Some(at);
        }
    }

    /// Whether this period's exchange failed.
    pub fn exchange_failed(&self) -> bool {
        self.failed.is_some()
    }

    /// Whether there was no whole exchange for too long when this period started.
    pub fn no_whole_exchange(&self) -> bool {
        self.held.no_whole_exchange.is_some()
    }

    /// Why the server does not control the machine in this period.
    pub fn lost_because(&self) -> Option<NotReached> {
        let HeldBy { no_whole_exchange, the_end, a_function } = self.held;
        let the_end = the_end.then_some(NotReached::ServerEnds);
        no_whole_exchange.or(the_end).or(a_function.map(NotReached::AskedFor))
    }

    /// What keeps commands from the devices in this period, once its exchange was made: control
    /// is lost, or the exchange failed.
    pub fn not_reached(&self) -> Option<NotReached> {
        self.lost_because().or(self.failed)
    }
}
