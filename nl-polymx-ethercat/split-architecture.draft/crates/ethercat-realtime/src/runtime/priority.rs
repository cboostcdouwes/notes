//! Scheduling of the crate's threads under Linux.

use super::RealtimeConfig;
#[cfg(any(feature = "ethercrab", test))]
use std::sync::mpsc;
#[cfg(any(feature = "ethercrab", test))]
use std::thread::{self, JoinHandle};
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
use std::time::Duration;

#[cfg(target_os = "linux")]
pub(crate) fn setup_thread(config: &RealtimeConfig) -> Result<(), String> {
    use nix::sched::{CpuSet, sched_setaffinity};
    use nix::sys::mman::{MlockAllFlags, mlockall};
    if config.lock_memory {
        let all = MlockAllFlags::MCL_CURRENT | MlockAllFlags::MCL_FUTURE;
        mlockall(all).map_err(|error| format!("mlockall: {error}"))?;
    }
    if let Some(core) = config.core {
        let refused = |error| format!("pinning to core {core}: {error}");
        let mut cores = CpuSet::new();
        cores.set(core).map_err(refused)?;
        sched_setaffinity(nix::unistd::Pid::from_raw(0), &cores).map_err(refused)?;
    }
    if let Some(priority) = config.priority {
        set_fifo(priority)?;
    }
    Ok(())
}

/// Puts the calling thread under `SCHED_FIFO` at `priority`.
#[cfg(target_os = "linux")]
fn set_fifo(priority: i32) -> Result<(), String> {
    use thread_priority::{
        Error, RealtimeThreadSchedulePolicy, ThreadPriority, ThreadPriorityValue,
        ThreadSchedulePolicy,
    };
    let refused = |why: String| format!("SCHED_FIFO priority {priority}: {why}");
    let value = u8::try_from(priority).ok();
    let value = value.and_then(|value| ThreadPriorityValue::try_from(value).ok());
    let value = value.ok_or_else(|| refused("no priority of that policy".into()))?;
    thread_priority::set_thread_priority_and_policy(
        thread_priority::thread_native_id(),
        ThreadPriority::Crossplatform(value),
        ThreadSchedulePolicy::Realtime(RealtimeThreadSchedulePolicy::Fifo),
    )
    .map_err(|error| match error {
        Error::OS(code) => refused(std::io::Error::from_raw_os_error(code).to_string()),
        other => refused(other.to_string()),
    })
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

/// How often the process's threads are looked through for one by its name, and how long between
/// two looks: the kernel shows a thread's own name only once the thread has run.
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
const LOOKS_FOR_A_THREAD: u32 = 100;
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
const BETWEEN_LOOKS: Duration = Duration::from_millis(10);

/// Whether the thread of this process named `name` runs under a realtime policy at `priority`
/// or above; else why not. For a thread a library spawned, whose scheduling this crate cannot
/// set and can only read. A thread of that name that does not show within
/// [`LOOKS_FOR_A_THREAD`] looks counts as missing.
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
pub(crate) fn runs_realtime(name: &str, priority: i32) -> Result<(), String> {
    found_realtime(name, priority, LOOKS_FOR_A_THREAD, BETWEEN_LOOKS, threads_of_this_process)
}

/// [`runs_realtime`] over what `threads` gives at each look: the `stat` text of every thread.
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
fn found_realtime(
    name: &str,
    priority: i32,
    looks: u32,
    between_looks: Duration,
    mut threads: impl FnMut() -> Result<Vec<String>, String>,
) -> Result<(), String> {
    use nix::libc::{SCHED_FIFO, SCHED_RR};
    for look in 0..looks {
        if look > 0 {
            thread::sleep(between_looks);
        }
        for stat in threads()? {
            let thread = thread_stat(&stat)?;
            if thread.name != name {
                continue;
            }
            let realtime = [SCHED_FIFO, SCHED_RR].contains(&thread.policy);
            return match realtime && thread.priority >= priority {
                true => Ok(()),
                false => Err(format!(
                    "the {name} thread runs under scheduling policy {} at priority {}, \
                     not under a realtime policy at {priority} or above",
                    thread.policy, thread.priority
                )),
            };
        }
    }
    Err(format!("this process has no thread named {name}"))
}

/// A thread's name and scheduling, as the kernel tells them.
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
#[derive(Debug, PartialEq, Eq)]
struct ThreadStat {
    name: String,
    /// The policy's number, as in `sched.h`.
    policy: i32,
    /// The realtime priority; 0 under a policy that is not realtime.
    priority: i32,
}

/// Reads the text of a thread's `stat` file under `/proc`, whose fields `proc_pid_stat(5)`
/// numbers. The name is field 2, in parentheses, and may itself hold spaces and parentheses;
/// the fields after it are counted from the last closing one.
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
fn thread_stat(stat: &str) -> Result<ThreadStat, String> {
    const FIRST_AFTER_THE_NAME: usize = 3;
    const REALTIME_PRIORITY: usize = 40;
    const POLICY: usize = 41;
    let malformed = || format!("a thread's stat under /proc is not as proc_pid_stat(5) says: {stat:?}");
    let (opened, closed) = (stat.find('('), stat.rfind(')'));
    let (Some(opened), Some(closed)) = (opened, closed) else {
        return Err(malformed());
    };
    let name = stat.get(opened + 1..closed).ok_or_else(malformed)?;
    let after_the_name: Vec<&str> = stat[closed + 1..].split_ascii_whitespace().collect();
    let field = |number: usize| -> Result<i32, String> {
        let text = after_the_name.get(number - FIRST_AFTER_THE_NAME);
        text.and_then(|text| text.parse().ok()).ok_or_else(malformed)
    };
    Ok(ThreadStat {
        name: name.to_owned(),
        policy: field(POLICY)?,
        priority: field(REALTIME_PRIORITY)?,
    })
}

/// The `stat` text of every thread of this process.
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
fn threads_of_this_process() -> Result<Vec<String>, String> {
    const THREADS: &str = "/proc/self/task";
    let unreadable = |error: std::io::Error| format!("reading {THREADS}: {error}");
    let mut stats = Vec::new();
    for thread in std::fs::read_dir(THREADS).map_err(unreadable)? {
        let stat = thread.map_err(unreadable)?.path().join("stat");
        match std::fs::read_to_string(stat) {
            Ok(stat) => stats.push(stat),
            // The thread ended since it was listed.
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    || error.raw_os_error() == Some(nix::libc::ESRCH) => {}
            Err(error) => return Err(unreadable(error)),
        }
    }
    Ok(stats)
}

#[cfg(all(not(target_os = "linux"), any(feature = "ethercrab", test)))]
fn set_fifo(_priority: i32) -> Result<(), String> {
    tracing::warn!("realtime thread priority is Linux-only; running the thread without it");
    Ok(())
}

/// Without Linux the cycle runs as a plain thread: enough for testing, no timing guarantee.
#[cfg(not(target_os = "linux"))]
pub(crate) fn setup_thread(config: &RealtimeConfig) -> Result<(), String> {
    if config.lock_memory || config.core.is_some() || config.priority.is_some() {
        tracing::warn!("realtime thread setup is Linux-only; running the cycle without it");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{setup_thread, spawn_realtime};
    #[cfg(target_os = "linux")]
    use super::{
        BETWEEN_LOOKS, LOOKS_FOR_A_THREAD, ThreadStat, found_realtime, runs_realtime, thread_stat,
        threads_of_this_process,
    };
    use crate::RealtimeConfig;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    #[cfg(target_os = "linux")]
    use std::sync::mpsc;
    #[cfg(target_os = "linux")]
    use std::time::Duration;

    use thread_priority::{
        NormalThreadSchedulePolicy, RealtimeThreadSchedulePolicy, ThreadSchedulePolicy,
    };

    /// The policy and priority of the calling thread.
    #[cfg(target_os = "linux")]
    fn scheduling() -> (ThreadSchedulePolicy, i32) {
        let thread = thread_priority::thread_native_id();
        let (policy, params) = thread_priority::thread_schedule_policy_param(thread).unwrap();
        (policy, params.sched_priority)
    }

    #[cfg(target_os = "linux")]
    const FIFO: ThreadSchedulePolicy =
        ThreadSchedulePolicy::Realtime(RealtimeThreadSchedulePolicy::Fifo);

    #[test]
    #[cfg(target_os = "linux")]
    fn a_core_the_machine_cannot_have_is_refused() {
        let config = RealtimeConfig {
            core: Some(usize::MAX),
            ..RealtimeConfig::default()
        };
        let error = setup_thread(&config).expect_err("refused");
        assert!(error.contains("core"), "{error}");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_without_a_priority_runs_under_the_default_scheduler() {
        let handle = spawn_realtime("test", None, || {
            assert_eq!(
                scheduling().0,
                ThreadSchedulePolicy::Normal(NormalThreadSchedulePolicy::Other)
            )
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
            assert_eq!(scheduling(), (FIFO, 10))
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

    /// A thread's `stat` text with this name, policy and realtime priority, and the other
    /// fields as a thread at rest has them.
    #[cfg(target_os = "linux")]
    fn stat_of(name: &str, policy: i32, priority: i32) -> String {
        let before_the_priority = "S 1 2 2 0 -1 4194368 5 0 0 0 0 0 0 0 20 0 9 0 1000 2000 300 \
                                   18446744073709551615 1 1 0 0 0 0 0 0 0 0 0 0 -1 3";
        format!("4242 ({name}) {before_the_priority} {priority} {policy} 0 0 0 0 0 0 0 0 0 0 0")
    }

    /// Looks once, with `threads` as the process's threads.
    #[cfg(target_os = "linux")]
    fn looked_for(name: &str, priority: i32, threads: &[String]) -> Result<(), String> {
        found_realtime(name, priority, 1, Duration::ZERO, || Ok(threads.to_vec()))
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_under_a_realtime_policy_at_the_priority_or_above_is_accepted() {
        use nix::libc::{SCHED_FIFO, SCHED_RR};
        for policy in [SCHED_FIFO, SCHED_RR] {
            for priority in [80, 99] {
                let threads = [stat_of("cycle", SCHED_FIFO, 80), stat_of("helper", policy, priority)];
                assert_eq!(looked_for("helper", 80, &threads), Ok(()), "{policy} {priority}");
            }
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_under_the_default_policy_or_below_the_priority_is_refused() {
        use nix::libc::{SCHED_FIFO, SCHED_OTHER};
        for (policy, priority) in [(SCHED_OTHER, 0), (SCHED_FIFO, 79)] {
            let threads = [stat_of("cycle", SCHED_FIFO, 80), stat_of("helper", policy, priority)];
            let error = looked_for("helper", 80, &threads).expect_err("refused");
            assert!(error.contains("helper"), "{error}");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_that_never_shows_is_refused_after_the_looks_it_is_given() {
        let mut looked = 0;
        let looks = 7;
        let result = found_realtime("helper", 80, looks, Duration::ZERO, || {
            looked += 1;
            Ok(vec![stat_of("cycle", nix::libc::SCHED_FIFO, 80)])
        });
        let error = result.expect_err("refused");
        assert!(error.contains("helper"), "{error}");
        assert_eq!(looked, looks);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_that_shows_at_a_later_look_is_found_there() {
        let mut looked = 0;
        let result = found_realtime("helper", 80, 5, Duration::ZERO, || {
            looked += 1;
            // Until it first runs, a thread still has the name of the one that started it.
            let name = if looked < 3 { "starter" } else { "helper" };
            Ok(vec![stat_of(name, nix::libc::SCHED_FIFO, 80)])
        });
        assert_eq!(result, Ok(()));
        assert_eq!(looked, 3);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_stat_text_that_is_not_as_the_kernel_writes_it_is_an_error() {
        let whole = stat_of("helper", nix::libc::SCHED_FIFO, 80);
        // The policy and the eleven fields `stat_of` writes after it are gone.
        let cut_before_the_policy = whole.rsplitn(13, ' ').last().unwrap().to_owned();
        assert!(cut_before_the_policy.ends_with(" 80"), "{cut_before_the_policy}");
        let no_number = whole.replacen(" 80 ", " eighty ", 1);
        for malformed in ["", "4242 helper S 1 2", &cut_before_the_policy, &no_number] {
            assert!(thread_stat(malformed).is_err(), "{malformed:?}");
            let threads = [malformed.to_owned()];
            assert!(looked_for("helper", 80, &threads).is_err(), "{malformed:?}");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_name_with_spaces_and_parentheses_is_read_whole() {
        let stat = stat_of("a (b) c", nix::libc::SCHED_RR, 5);
        let read = ThreadStat { name: "a (b) c".into(), policy: nix::libc::SCHED_RR, priority: 5 };
        assert_eq!(thread_stat(&stat), Ok(read));
    }

    /// Runs `check` while a thread named `name`, spawned by `spawn`, is alive, and gives what
    /// that thread itself reads as its scheduling.
    #[cfg(target_os = "linux")]
    fn while_a_thread_lives<T>(
        name: &str,
        check: impl FnOnce((ThreadSchedulePolicy, i32)) -> T,
    ) -> T {
        let (read_tx, read_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new().name(name.into()).spawn(move || {
            read_tx.send(scheduling()).unwrap();
            // Until the check is over.
            let _ = done_rx.recv();
        });
        let result = check(read_rx.recv().unwrap());
        drop(done_tx);
        thread.unwrap().join().unwrap();
        result
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn what_proc_tells_of_a_thread_of_this_process_is_what_the_thread_reads_itself() {
        let name = "proc-reads-me";
        let (own, told) = while_a_thread_lives(name, |own| {
            // A listing taken while other tests' threads end can miss one, so it is looked
            // through again, as often as the start does.
            let told = (0..LOOKS_FOR_A_THREAD).find_map(|_| {
                let threads = threads_of_this_process().unwrap();
                let mut stats = threads.iter().map(|stat| thread_stat(stat).unwrap());
                let told = stats.find(|thread| thread.name == name);
                told.or_else(|| {
                    std::thread::sleep(BETWEEN_LOOKS);
                    None
                })
            });
            (own, told.expect("the thread is listed under its name"))
        });
        let default = ThreadSchedulePolicy::Normal(NormalThreadSchedulePolicy::Other);
        assert_eq!(own.0 == default, told.policy == nix::libc::SCHED_OTHER, "{own:?} {told:?}");
        assert_eq!(own.1, told.priority);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_of_this_process_without_a_realtime_priority_is_refused() {
        let name = "not-realtime";
        let result = while_a_thread_lives(name, |_| runs_realtime(name, 1));
        // Under the test runner's own scheduling, which is realtime only when asked for.
        let error = result.expect_err("refused");
        assert!(error.contains(name), "{error}");
    }

    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "needs CAP_SYS_NICE: run the test binary through ethercat-launch"]
    fn a_thread_started_by_a_realtime_thread_is_found_realtime_at_its_priority() {
        let name = "started-by-fifo";
        let (found_tx, found_rx) = mpsc::channel();
        let starter = spawn_realtime("fifo-starter", Some(10), move || {
            let found = while_a_thread_lives(name, |own| (own, runs_realtime(name, 10)));
            found_tx.send(found).unwrap();
        });
        starter.expect("spawned").join().unwrap();
        let (own, found) = found_rx.recv().unwrap();
        assert_eq!(own, (FIFO, 10));
        assert_eq!(found, Ok(()));
    }
}
