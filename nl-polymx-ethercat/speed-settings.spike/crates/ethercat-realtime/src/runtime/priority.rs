//! Scheduling of the crate's threads under Linux.

use super::RealtimeConfig;
#[cfg(any(feature = "ethercrab", test))]
use std::sync::mpsc;
#[cfg(any(feature = "ethercrab", test))]
use std::thread::{self, JoinHandle};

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

#[cfg(all(not(target_os = "linux"), any(feature = "ethercrab", test)))]
fn set_fifo(_priority: i32) -> Result<(), String> {
    log::warn!("realtime thread priority is Linux-only; running the thread without it");
    Ok(())
}

/// Without Linux the cycle runs as a plain thread: enough for testing, no timing guarantee.
#[cfg(not(target_os = "linux"))]
pub(crate) fn setup_thread(config: &RealtimeConfig) -> Result<(), String> {
    if config.lock_memory || config.core.is_some() || config.priority.is_some() {
        log::warn!("realtime thread setup is Linux-only; running the cycle without it");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{setup_thread, spawn_realtime};
    use crate::RealtimeConfig;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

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
}
