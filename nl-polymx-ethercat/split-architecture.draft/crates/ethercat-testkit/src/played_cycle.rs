//! The cycle's end of the port, played by a test: for what the real cycle never sends, or not when a
//! test needs it. For everything else a test of what is above the port takes a
//! [`SteppedCycle`](crate::stepped_cycle::SteppedCycle), which is the real one.
//!
//! It holds no rule of the cycle: a command it says was applied changes no reading.

use ethercat_port::{
    Capacities, CommandId, CycleEnd, Description, FunctionInfo, Outcome, Port, Reading, State, TargetId, TargetInfo,
    Value, port,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A machine of these targets and nothing else, with a period of a millisecond.
pub fn machine_of(targets: Vec<TargetInfo>) -> Description {
    machine_with_blocks(targets, &[])
}

/// The same, which runs function blocks of these names.
pub fn machine_with_blocks(targets: Vec<TargetInfo>, blocks: &[&str]) -> Description {
    Description {
        machine: "played".to_owned(),
        simulated: true,
        boot_id: 0,
        fingerprint: 0,
        period: Duration::from_millis(1),
        targets,
        devices: Vec::new(),
        functions: blocks.iter().map(|block| FunctionInfo { name: (*block).to_owned() }).collect(),
        ring_mismatches: Vec::new(),
    }
}

/// Dropping it ends the realtime part.
pub struct PlayedCycle {
    /// For what a test sends in an order or a number of its own.
    pub end: CycleEnd,
    pub period: u64,
    /// What the targets read from the next period on. A change made here is one the cycle does not report.
    pub readings: Vec<Reading>,
    unanswered: Vec<CommandId>,
}

impl PlayedCycle {
    /// A machine of these targets, each with what it reads first.
    pub fn new(targets: Vec<(TargetInfo, Value)>) -> (Port, PlayedCycle) {
        let (targets, first): (Vec<_>, Vec<_>) = targets.into_iter().unzip();
        PlayedCycle::with(machine_of(targets), first, Capacities::default())
    }

    pub fn with(machine: Description, first: Vec<Value>, capacities: Capacities) -> (Port, PlayedCycle) {
        let readings: Vec<Reading> = first.into_iter().map(|value| Reading { value, fresh_at: None }).collect();
        let initial = State { period: 0, at: Instant::now(), readings: readings.clone().into() };
        let (port, end, _mailbox) = port(Arc::new(machine), initial, capacities);
        (port, PlayedCycle { end, period: 0, readings, unanswered: Vec::new() })
    }

    /// A period in which these targets come to read this, one after the other.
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
    }

    /// The commands that came since this was asked last.
    pub fn sent(&mut self) -> Vec<(TargetId, Value)> {
        self.end.read_commands();
        let queued: Vec<_> = std::iter::from_fn(|| self.end.pop_command()).map(|queued| queued.command).collect();
        self.unanswered.extend(queued.iter().map(|command| command.id));
        queued.iter().map(|command| (command.target, command.value)).collect()
    }

    /// A period with an outcome for every command that has none, in the order they were sent.
    pub fn comes_to(&mut self, outcomes: &[Outcome]) {
        self.sent();
        assert_eq!(self.unanswered.len(), outcomes.len(), "commands to answer");
        for (id, outcome) in self.unanswered.drain(..).zip(outcomes) {
            self.end.outcome(id, *outcome, self.period + 1);
        }
        self.period_with(&[]);
    }

    /// Holds this thread until the port's reader has come to the last period: `is_at` tells the last it
    /// has.
    pub fn waits_for_the_reader(&self, is_at: impl Fn() -> u64) {
        until("the port's reader has the period", || is_at() >= self.period);
    }
}

/// Holds this thread until it is so.
pub fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let since = Instant::now();
    while !is_so() {
        assert!(since.elapsed() < Duration::from_secs(20), "not within 20 s: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
