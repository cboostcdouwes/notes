//! Scheduling of the crate's threads under Linux.

use super::RealtimeConfig;
#[cfg(any(feature = "ethercrab", test))]
use std::thread;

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
        Error, RealtimeThreadSchedulePolicy, ThreadPriority, ThreadPriorityValue, ThreadSchedulePolicy,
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

/// Runs `body` on a thread of its own, under `SCHED_FIFO` at `priority` or under the default
/// scheduler with `None`, and gives what it returns. Every thread `body` starts runs at that
/// priority too: a thread starts with the scheduling of the one that starts it. Where the
/// priority cannot be had, `body` never runs. Used by the real bus only.
#[cfg(any(feature = "ethercrab", test))]
pub(crate) fn run_at_priority<T: Send + 'static>(
    priority: Option<i32>,
    body: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let thread = thread::Builder::new().name("ethercat-start".into()).spawn(move || {
        if let Some(priority) = priority {
            set_fifo(priority)?;
        }
        Ok(body())
    });
    let thread = thread.map_err(|error| format!("spawning a thread that starts others: {error}"))?;
    thread.join().map_err(|_| "the thread that starts others panicked".to_owned())?
}

/// The realtime priority of the calling thread; 0 under a policy that is not realtime.
#[cfg(all(target_os = "linux", any(feature = "ethercrab", test)))]
pub(crate) fn priority_of_this_thread() -> Result<i32, String> {
    thread_priority::thread_schedule_policy_param(thread_priority::thread_native_id())
        .map(|(_, params)| params.sched_priority)
        .map_err(|error| format!("reading a thread's priority: {error}"))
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{run_at_priority, setup_thread};
    use crate::RealtimeConfig;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use thread_priority::{NormalThreadSchedulePolicy, RealtimeThreadSchedulePolicy, ThreadSchedulePolicy};

    /// The policy and priority of the calling thread and of one it starts.
    fn scheduling_with_a_started_thread_s() -> [(ThreadSchedulePolicy, i32); 2] {
        let own = || {
            let thread = thread_priority::thread_native_id();
            let (policy, params) = thread_priority::thread_schedule_policy_param(thread).unwrap();
            (policy, params.sched_priority)
        };
        [own(), std::thread::spawn(own).join().unwrap()]
    }

    #[test]
    fn a_core_the_machine_cannot_have_is_refused() {
        let config = RealtimeConfig { core: Some(usize::MAX), ..RealtimeConfig::default() };
        let error = setup_thread(&config).expect_err("refused");
        assert!(error.contains("core"), "{error}");
    }

    #[test]
    fn without_a_priority_a_thread_and_those_it_starts_run_under_the_default_scheduler() {
        let other = ThreadSchedulePolicy::Normal(NormalThreadSchedulePolicy::Other);
        assert_eq!(run_at_priority(None, scheduling_with_a_started_thread_s), Ok([(other, 0); 2]));
    }

    #[test]
    #[ignore = "needs CAP_SYS_NICE: run the test binary through ethercat-launch"]
    fn with_a_priority_a_thread_and_those_it_starts_run_under_sched_fifo_at_it() {
        let fifo = ThreadSchedulePolicy::Realtime(RealtimeThreadSchedulePolicy::Fifo);
        assert_eq!(run_at_priority(Some(10), scheduling_with_a_started_thread_s), Ok([(fifo, 10); 2]));
    }

    #[test]
    fn a_thread_that_cannot_get_its_priority_is_refused_and_its_body_never_runs() {
        let ran = Arc::new(AtomicBool::new(false));
        let body_ran = ran.clone();
        // Above SCHED_FIFO's highest priority, so refused with or without the capability.
        let result = run_at_priority(Some(100), move || body_ran.store(true, Ordering::SeqCst));
        let error = result.expect_err("refused");
        assert!(error.contains("100"), "{error}");
        assert!(!ran.load(Ordering::SeqCst));
    }
}
