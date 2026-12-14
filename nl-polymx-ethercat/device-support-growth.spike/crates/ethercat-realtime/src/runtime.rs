//! The cycle thread around [`Cycle`]: pacing, realtime thread setup, start and stop.

use crate::bus::Bus;
use crate::cycle::{StartError, Started, build};
use crate::device::Devices;
use crate::machine::Machine;
use crate::rules::RuleKinds;
use ethercat_port::{Capacities, Port};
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
    /// Bounds the work in one period, so a flood of commands can't stretch it.
    pub max_commands_per_period: usize,
    pub capacities: Capacities,
}

impl Default for RealtimeConfig {
    fn default() -> Self {
        RealtimeConfig {
            priority: None,
            core: None,
            lock_memory: false,
            max_commands_per_period: 16,
            capacities: Capacities::default(),
        }
    }
}

/// The running cycle thread.
pub struct CycleThread {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

impl CycleThread {
    /// Asks the cycle to end after the current period.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn join(self) {
        // The cycle thread aborts the process on a panic, so it can only end normally.
        self.handle.join().expect("the cycle thread ended normally");
    }
}

/// Checks the ring against the machine, then starts the cycle thread and the mailbox thread.
pub fn start<B: Bus>(
    machine: Machine,
    bus: B,
    devices: &Devices,
    kinds: &RuleKinds,
    config: RealtimeConfig,
) -> Result<(Port, CycleThread), StartError> {
    let period = machine.period;
    let Started {
        mut cycle,
        port,
        mailbox,
    } = build(machine, bus, devices, kinds, &config)?;

    thread::Builder::new()
        .name("ethercat-mailbox".into())
        .spawn(move || mailbox.serve())
        .map_err(|error| StartError::Realtime(format!("spawning the mailbox thread: {error}")))?;

    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name("ethercat-cycle".into())
        .spawn(move || {
            if let Err(error) = setup_thread(&config) {
                let _ = ready_tx.send(Err(error));
                return;
            }
            let _ = ready_tx.send(Ok(()));
            // A panic on the cycle thread ends the process: the devices' watchdogs then take the
            // outputs to their safe state, and the supervisor restarts the server.
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut pacer = Pacer::new(period, Instant::now());
                while !stopped.load(Ordering::Relaxed) {
                    let (sleep, missed) = pacer.advance(Instant::now());
                    thread::sleep(sleep);
                    cycle.step(missed);
                }
            }));
            if ran.is_err() {
                std::process::abort();
            }
        })
        .map_err(|error| StartError::Realtime(format!("spawning the cycle thread: {error}")))?;

    match ready_rx.recv() {
        Ok(Ok(())) => Ok((port, CycleThread { stop, handle })),
        Ok(Err(error)) => Err(StartError::Realtime(error)),
        Err(_) => Err(StartError::Realtime(
            "the cycle thread ended during setup".into(),
        )),
    }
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
}

#[cfg(target_os = "linux")]
fn setup_thread(config: &RealtimeConfig) -> Result<(), String> {
    let errno = || std::io::Error::last_os_error();
    // SAFETY: plain libc calls on the current thread with initialised arguments.
    unsafe {
        if config.lock_memory && libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) != 0 {
            return Err(format!("mlockall: {}", errno()));
        }
        if let Some(core) = config.core {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            libc::CPU_SET(core, &mut set);
            if libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set) != 0 {
                return Err(format!("pinning to core {core}: {}", errno()));
            }
        }
        if let Some(priority) = config.priority {
            let param = libc::sched_param {
                sched_priority: priority,
            };
            let error = libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_FIFO, &param);
            if error != 0 {
                return Err(format!(
                    "SCHED_FIFO priority {priority}: {}",
                    std::io::Error::from_raw_os_error(error)
                ));
            }
        }
    }
    Ok(())
}

/// Without Linux the cycle runs as a plain thread: enough for testing, no timing guarantee.
#[cfg(not(target_os = "linux"))]
fn setup_thread(config: &RealtimeConfig) -> Result<(), String> {
    if config.lock_memory || config.core.is_some() || config.priority.is_some() {
        log::warn!("realtime thread setup is Linux-only; running the cycle without it");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Pacer;
    use std::time::{Duration, Instant};

    const PERIOD: Duration = Duration::from_millis(10);

    #[test]
    fn an_early_cycle_sleeps_until_the_next_deadline() {
        let start = Instant::now();
        let mut pacer = Pacer::new(PERIOD, start);
        assert_eq!(pacer.advance(start), (Duration::ZERO, 0));
        assert_eq!(
            pacer.advance(start + Duration::from_millis(3)),
            (Duration::from_millis(7), 0)
        );
    }

    #[test]
    fn missed_periods_are_counted_and_skipped_not_caught_up() {
        let start = Instant::now();
        let mut pacer = Pacer::new(PERIOD, start);
        pacer.advance(start);
        // The next deadline was start + 10 ms; at 35 ms the ones at 10 and 20 ms passed unrun.
        assert_eq!(
            pacer.advance(start + Duration::from_millis(35)),
            (Duration::ZERO, 2)
        );
        assert_eq!(
            pacer.advance(start + Duration::from_millis(36)),
            (Duration::from_millis(4), 0)
        );
    }
}
