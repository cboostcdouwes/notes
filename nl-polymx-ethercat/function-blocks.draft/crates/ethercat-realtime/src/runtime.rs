//! The cycle thread around [`Cycle`]: pacing, realtime thread setup, start and stop.

use crate::bus::Bus;
use crate::config::Config;
use crate::cycle::{StartError, Started, build};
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
    /// The most periods either side of the port may leave unprocessed: the cycle its commands,
    /// the front end its events. The port's queues hold what those periods can bring, so a
    /// full queue is an error: a side fell further behind than the machine allows.
    // Provisional name.
    pub max_unprocessed_periods: usize,
    /// The requests the mailbox holds.
    pub mailbox_requests: usize,
}

impl RealtimeConfig {
    /// The sizes of the port's queues for a machine of which `reporting` targets report their
    /// changes: every period brings at most `max_commands_per_period` commands and their
    /// outcomes, and one change per reporting target.
    pub fn capacities(&self, reporting: usize) -> Capacities {
        Capacities {
            commands: self.max_commands_per_period * self.max_unprocessed_periods,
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

/// Starts the cycle thread, which builds the cycle from the configuration, and the mailbox
/// thread. Returns once the ring is up and the thread is set up, or with why not.
pub fn start<B: Bus>(
    config: Config,
    bus: B,
    realtime: RealtimeConfig,
) -> Result<(Port, CycleThread), StartError> {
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
                Ok(Started {
                    cycle,
                    port,
                    mailbox,
                }) => {
                    let _ = ready_tx.send(Ok((port, mailbox)));
                    cycle
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return;
                }
            };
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

    let (port, mailbox) = ready_rx
        .recv()
        .map_err(|_| StartError::Realtime("the cycle thread ended during setup".into()))??;
    let cycle = CycleThread { stop, handle };
    let mailbox = thread::Builder::new()
        .name("ethercat-mailbox".into())
        .spawn(move || mailbox.serve());
    if let Err(error) = mailbox {
        cycle.stop();
        return Err(StartError::Realtime(format!(
            "spawning the mailbox thread: {error}"
        )));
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
    }
    if let Some(priority) = config.priority {
        set_fifo(priority)?;
    }
    Ok(())
}

/// Puts the calling thread under `SCHED_FIFO` at `priority`.
#[cfg(target_os = "linux")]
fn set_fifo(priority: i32) -> Result<(), String> {
    // SAFETY: a plain libc call on the current thread with an initialised argument.
    let error = unsafe {
        // Zeroed, then one field: musl's `sched_param` has more fields than glibc's.
        let mut param: libc::sched_param = std::mem::zeroed();
        param.sched_priority = priority;
        libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_FIFO, &param)
    };
    if error != 0 {
        return Err(format!(
            "SCHED_FIFO priority {priority}: {}",
            std::io::Error::from_raw_os_error(error)
        ));
    }
    Ok(())
}

/// Spawns a thread that runs `body` under `SCHED_FIFO` at `priority`, or under the default
/// scheduler with `None`. Returns once the thread runs at its priority, or with why it could
/// not; `body` then never runs. Used by the real bus only.
#[cfg(any(feature = "ethercrab", test))]
pub(crate) fn spawn_realtime(
    name: &str,
    priority: Option<i32>,
    body: impl FnOnce() + Send + 'static,
) -> Result<JoinHandle<()>, String> {
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let set = match priority {
                Some(priority) => set_fifo(priority),
                None => Ok(()),
            };
            let started = set.is_ok();
            let _ = ready_tx.send(set);
            if started {
                body();
            }
        })
        .map_err(|error| format!("spawning the {name} thread: {error}"))?;
    ready_rx
        .recv()
        .map_err(|_| format!("the {name} thread ended during setup"))?
        .map_err(|error| format!("the {name} thread: {error}"))?;
    Ok(handle)
}

#[cfg(all(not(target_os = "linux"), any(feature = "ethercrab", test)))]
fn set_fifo(_priority: i32) -> Result<(), String> {
    log::warn!("realtime thread priority is Linux-only; running the thread without it");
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
    use super::{Pacer, spawn_realtime};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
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

    /// The policy and priority of the calling thread.
    #[cfg(target_os = "linux")]
    fn scheduling() -> (i32, i32) {
        let mut policy = 0;
        // SAFETY: zeroed, then filled in by the call; plain libc on the current thread.
        let mut param: libc::sched_param = unsafe { std::mem::zeroed() };
        let error =
            unsafe { libc::pthread_getschedparam(libc::pthread_self(), &mut policy, &mut param) };
        assert_eq!(error, 0);
        (policy, param.sched_priority)
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_without_a_priority_runs_under_the_default_scheduler() {
        let handle = spawn_realtime("test", None, || {
            assert_eq!(scheduling().0, libc::SCHED_OTHER)
        });
        handle
            .expect("spawned")
            .join()
            .expect("the body's assertion held");
    }

    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "needs CAP_SYS_NICE: run the test binary through ethercat-launch"]
    fn a_thread_with_a_priority_runs_its_body_under_sched_fifo_at_that_priority() {
        let handle = spawn_realtime("test", Some(10), || {
            assert_eq!(scheduling(), (libc::SCHED_FIFO, 10))
        });
        handle
            .expect("spawned")
            .join()
            .expect("the body's assertion held");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_that_cannot_get_its_priority_is_refused_and_its_body_never_runs() {
        let ran = Arc::new(AtomicBool::new(false));
        let body_ran = ran.clone();
        // Above SCHED_FIFO's highest priority, so refused with or without the capability.
        let result = spawn_realtime("test", Some(100), move || {
            body_ran.store(true, Ordering::SeqCst)
        });
        let error = result.err().expect("refused");
        assert!(error.contains("100"), "{error}");
        assert!(!ran.load(Ordering::SeqCst));
    }
}
