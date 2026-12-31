//! The front end over a cycle that a test plays, period by period.

use ethercat_frontend::{ClientLimits, Clients};
use ethercat_port::{Capacities, CycleEnd, Description, Reading, State, TargetId, TargetInfo, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) struct PlayedCycle {
    pub clients: Clients,
    end: CycleEnd,
    period: u64,
    readings: Vec<Reading>,
}

impl PlayedCycle {
    /// Over a machine with these targets, each with its first value.
    pub fn new(targets: Vec<(TargetInfo, Value)>, limits: ClientLimits) -> PlayedCycle {
        let (targets, first): (Vec<_>, Vec<_>) = targets.into_iter().unzip();
        let description = Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::from_millis(1),
            targets,
            devices: Vec::new(),
            functions: Vec::new(),
            ring_mismatches: Vec::new(),
        };
        let readings: Vec<Reading> = first.into_iter().map(|value| Reading { value, fresh_at: None }).collect();
        let initial = State { period: 0, at: Instant::now(), readings: readings.clone().into() };
        let (port, end, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
        let clients = ethercat_frontend::start(port, Vec::new(), limits).expect("no abstraction can be wrong");
        PlayedCycle { clients, end, period: 0, readings }
    }

    /// A period in which these targets get these values, until the front end has it.
    pub fn period_with(&mut self, changes: &[(TargetId, Value)]) {
        self.period += 1;
        for (target, value) in changes {
            self.end.changed(*target, *value, self.period);
            self.readings[usize::from(*target)] = Reading { value: *value, fresh_at: Some(self.period) };
        }
        let state = self.end.state_mut();
        state.period = self.period;
        state.readings.copy_from_slice(&self.readings);
        self.end.publish();
        until("the front end has the period", || self.clients.readings(&[]).0 == self.period);
    }

    /// Periods without a change, until it is so. Who asks to follow gets its first reading in the
    /// period after that.
    pub fn goes_on_until(&mut self, what: &str, is_so: impl Fn() -> bool) {
        until(what, || {
            self.period_with(&[]);
            is_so()
        });
    }
}

pub(crate) fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let begin = Instant::now();
    while !is_so() {
        assert!(begin.elapsed() < Duration::from_secs(20), "not within 20 s: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
