//! The threads around [`Cycle`](crate::Cycle): the cycle thread with its pacing, start and stop,
//! and below this module the mailbox thread, the queues between the two, and the threads'
//! priorities.

pub(crate) mod device_mail;
pub(crate) mod mailbox;
pub(crate) mod priority;
pub(crate) mod ring_mail;

use crate::bus::Bus;
use crate::cycle::WakeUp;
use crate::start::config::Config;
use crate::start::{StartError, Started, build};
use ethercat_port::{Capacities, Port};
use priority::setup_thread;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct RealtimeConfig {
    /// `SCHED_FIFO` priority for the cycle thread (Linux only).
    pub priority: Option<i32>,
    /// The core the cycle thread is pinned to (Linux only).
    pub core: Option<usize>,
    /// Lock all memory, current and future, so the cycle never page-faults (Linux only).
    pub lock_memory: bool,
    /// The most commands one period reads, which bounds its work: the command queue holds that
    /// many, and a period reads all that are queued. A front end with more to submit waits for
    /// the next period.
    pub max_commands_per_period: usize,
    /// The most periods the front end may leave events unprocessed. The events queue holds what
    /// those periods can bring, so a full one is an error: the front end fell further behind
    /// than the machine allows.
    // Provisional name.
    pub max_unprocessed_periods: usize,
    /// The requests the mailbox holds.
    pub mailbox_requests: usize,
}

impl RealtimeConfig {
    /// The sizes of the port's queues for a machine of which `reporting` targets report their
    /// changes: every period reads at most `max_commands_per_period` commands and brings their
    /// outcomes, and one change per reporting target.
    pub fn capacities(&self, reporting: usize) -> Capacities {
        Capacities {
            commands: self.max_commands_per_period,
            events: (self.max_commands_per_period + reporting) * self.max_unprocessed_periods,
            mailbox: self.mailbox_requests,
        }
    }
}

impl Default for RealtimeConfig {
    fn default() -> Self {
        RealtimeConfig {
            priority: None,
            core: None,
            lock_memory: false,
            max_commands_per_period: 16,
            max_unprocessed_periods: 16,
            mailbox_requests: 8,
        }
    }
}

/// How long a cycle that is to end goes on at most until its axes are switched off: longer than
/// an axis takes to brake, and with the time the front end's calls get well below the 10 s after
/// which Docker kills a process it told to end.
const ENDS_WITHIN: Duration = Duration::from_secs(4);

/// The running cycle thread.
pub struct CycleThread {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

impl CycleThread {
    /// Asks the cycle to end. It first puts the machine in its start state, as after a loss of
    /// control: every output at the value it starts with, every axis stopped and switched off.
    /// It ends once an exchange has carried that, and after `ENDS_WITHIN` at the latest, as on
    /// a ring that does not exchange.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn join(self) {
        // The cycle thread aborts the process on a panic, so it can only end normally.
        self.handle.join().expect("the cycle thread ended normally");
    }
}

/// Runs what the ring's exchange cannot go on without, and ends the process where it panics: the
/// devices' watchdogs then take the outputs to their safe state, and the supervisor starts the
/// server again.
pub(crate) fn or_end_the_process(body: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).is_err() {
        std::process::abort();
    }
}

/// Starts the cycle thread, which builds the cycle from the configuration, and the mailbox
/// thread. Returns once the ring is up and the thread is set up, or with why not.
pub fn start<B: Bus>(config: Config, bus: B, realtime: RealtimeConfig) -> Result<(Port, CycleThread), StartError> {
    let period = config.period();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name("ethercat-cycle".into())
        .spawn(move || {
            let built = build(config, bus, &realtime).and_then(|started| {
                setup_thread(&realtime).map_err(StartError::Realtime)?;
                Ok(started)
            });
            let mut cycle = match built {
                Ok(Started { cycle, port, mailbox }) => {
                    let _ = ready_tx.send(Ok((port, mailbox)));
                    cycle
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return;
                }
            };
            or_end_the_process(|| {
                let mut pacer = Pacer::new(period, Instant::now());
                let mut end_by: Option<Instant> = None;
                loop {
                    if stopped.load(Ordering::Relaxed) {
                        cycle.end();
                        let end_by = *end_by.get_or_insert_with(|| Instant::now() + ENDS_WITHIN);
                        if cycle.at_rest() || Instant::now() >= end_by {
                            break;
                        }
                    }
                    let (sleep, missed) = pacer.advance(Instant::now());
                    thread::sleep(sleep);
                    let late = pacer.late(Instant::now());
                    cycle.step(WakeUp { missed, late });
                }
            });
        })
        .map_err(|error| StartError::Realtime(format!("spawning the cycle thread: {error}")))?;

    let (port, mailbox) =
        ready_rx.recv().map_err(|_| StartError::Realtime("the cycle thread ended during setup".into()))??;
    let cycle = CycleThread { stop, handle };
    let mailbox = thread::Builder::new().name("ethercat-mailbox".into()).spawn(move || mailbox.serve());
    if let Err(error) = mailbox {
        cycle.stop();
        return Err(StartError::Realtime(format!("spawning the mailbox thread: {error}")));
    }
    Ok((port, cycle))
}

/// Absolute deadlines one period apart, so the cycle doesn't drift.
pub(crate) struct Pacer {
    period: Duration,
    next: Instant,
}

impl Pacer {
    pub fn new(period: Duration, now: Instant) -> Pacer {
        Pacer { period, next: now }
    }

    /// How long to sleep before the next period starts, and how many whole periods passed
    /// unrun. Missed periods are skipped, not caught up.
    pub fn advance(&mut self, now: Instant) -> (Duration, u64) {
        let late = now.saturating_duration_since(self.next);
        let missed = (late.as_nanos() / self.period.as_nanos()) as u64;
        self.next += self.period * missed as u32;
        let sleep = self.next.saturating_duration_since(now);
        self.next += self.period;
        (sleep, missed)
    }

    /// How long after its planned time the period that `advance` last gave starts at `now`.
    pub fn late(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.next - self.period)
    }
}

#[cfg(test)]
mod tests {
    use super::Pacer;
    use rstest::rstest;
    use std::time::{Duration, Instant};

    /// Each row is one period of 10 ms after the other, in milliseconds since the start: when
    /// the cycle asks for it, how long it then sleeps and how many periods it missed; and when it
    /// wakes, and how late that is.
    #[rstest]
    #[case::on_time(&[((0, 0, 0), (0, 0)), ((3, 7, 0), (10, 0)), ((19, 1, 0), (20, 0))])]
    #[case::woken_late(&[((0, 0, 0), (0, 0)), ((3, 7, 0), (12, 2)), ((13, 7, 0), (20, 0))])]
    #[case::worked_too_long(&[((0, 0, 0), (0, 0)), ((14, 0, 0), (14, 4)), ((15, 5, 0), (20, 0))])]
    // The periods of 10 and 20 ms passed unrun: they are skipped and not caught up.
    #[case::missed_two(&[((0, 0, 0), (0, 0)), ((35, 0, 2), (35, 5)), ((36, 4, 0), (40, 0))])]
    fn a_period_starts_at_its_multiple_of_the_period_or_as_soon_after_it_as_the_cycle_can(
        #[case] periods: &[((u64, u64, u64), (u64, u64))],
    ) {
        let ms = Duration::from_millis;
        let start = Instant::now();
        let mut pacer = Pacer::new(ms(10), start);
        for ((asked, sleeps, missed), (wakes, late)) in periods {
            assert_eq!(pacer.advance(start + ms(*asked)), (ms(*sleeps), *missed), "asked at {asked}");
            assert_eq!(pacer.late(start + ms(*wakes)), ms(*late), "woken at {wakes}");
        }
    }
}
