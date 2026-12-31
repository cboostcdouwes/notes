//! The start of a machine's server and its end: the ring, the realtime part, the front end and
//! the gRPC interface.

use crate::control_losses::log_control_losses;
use crate::falling_behind::log_falling_behind;
use crate::machine_changes::log_machine_changes;
use crate::written_log::write_log;
use crate::{Arguments, SimulatedRing};
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{ClientLimits, Clients};
use ethercat_grpc::{ExtraServices, ServeError, ServiceOptions, serve};
use ethercat_machine_file::Machine;
use ethercat_port::Port;
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, StartError, check};
use ethercat_recorder::RingRecording;
use std::net::TcpListener;

/// Why a server did not run, or ended.
#[derive(thiserror::Error)]
#[non_exhaustive]
pub enum RunError {
    #[error("{0}")]
    Start(#[from] StartError),
    #[error("{0}")]
    FrontEnd(#[from] ethercat_frontend::StartError),
    #[error("the ring is not the machine's: {}", .0.join("; "))]
    RingMismatch(Vec<String>),
    #[error("built without the `simulated-ring` feature: `--sim` is not available")]
    NoSimulatedRing,
    #[error("the machine's simulated ring: {}", .0.join("; "))]
    SimulatedRing(Vec<String>),
    #[error("built without the `ethercrab` feature: `--interface` is not available")]
    NoRealRing,
    #[error("{what}: {error}")]
    Io { what: &'static str, error: std::io::Error },
    #[error("which lines the log holds, in `RUST_LOG`: {0}")]
    LogFilter(#[from] tracing_subscriber::filter::FromEnvError),
    #[error("{0}")]
    Serving(#[from] ServeError),
    #[error("the realtime part or the front end ended without being asked to")]
    EndedUnasked,
}

/// As a `main` that returns it prints it: the message, not the structure.
impl std::fmt::Debug for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

fn io(what: &'static str) -> impl FnOnce(std::io::Error) -> RunError {
    move |error| RunError::Io { what, error }
}

/// Whether this build can run on a real ring.
fn real_ring_in_this_build() -> Result<(), RunError> {
    match cfg!(feature = "ethercrab") {
        true => Ok(()),
        false => Err(RunError::NoRealRing),
    }
}

/// Starts the realtime part on this bus, recorded where it is asked for.
#[cfg(any(feature = "ethercrab", feature = "simulated-ring"))]
pub(crate) fn start_on(
    bus: impl ethercat_realtime::Bus,
    config: Config,
    realtime: RealtimeConfig,
    recording: Option<&RingRecording>,
) -> Result<(Port, CycleThread), RunError> {
    Ok(match recording {
        Some(recording) => {
            let started = ethercat_realtime::start(config, recording.of(bus), realtime)?;
            recording.belongs_to(started.0.description.boot_id);
            started
        }
        None => ethercat_realtime::start(config, bus, realtime)?,
    })
}

#[cfg(feature = "ethercrab")]
fn start_on_interface(
    interface: &str,
    config: Config,
    realtime: RealtimeConfig,
    recording: Option<&RingRecording>,
) -> Result<(Port, CycleThread), RunError> {
    let bus = ethercat_realtime::EthercrabBus::open(interface, realtime.priority)
        .map_err(|error| StartError::Bus(error.to_string()))?;
    start_on(bus, config, realtime, recording)
}

#[cfg(not(feature = "ethercrab"))]
fn start_on_interface(
    _interface: &str,
    _config: Config,
    _realtime: RealtimeConfig,
    _recording: Option<&RingRecording>,
) -> Result<(Port, CycleThread), RunError> {
    Err(RunError::NoRealRing)
}

/// Runs a machine's server until the process is asked to end (SIGINT, SIGTERM) or the realtime
/// part ends.
///
/// - `config`: the machine's configuration, complete.
/// - `file`: its machine file, for what the file states beside the configuration: the sizes of the realtime part's queues, the clients' limits, the groups its signals are
///   shown in.
/// - `abstractions`: the front end's own targets that the machine's code makes, in the order clients
///   are told of them.
/// - `extra_services`: makes the gRPC services the machine has beside the interface, from the
///   handle every service reaches the machine through. `|_| ExtraServices::default()` for none.
/// - `simulated`: what `--sim` runs on in place of a ring.
///
/// With `--check` it reports what the start refuses before it touches a ring, or that there is nothing, and returns:
/// nothing is opened and nothing runs. With `--describe`, where the build has it, it writes the
/// machine's description and returns likewise. Otherwise it first refuses a ring this build cannot run
/// on, then binds the address, so that one that is taken stops the start before the machine
/// runs, and prints the address it listens on.
///
/// How it ends, once the process is asked to or the realtime part is gone:
/// 1. The gRPC interface accepts no new call, ends every stream of readings, and gives the calls
///    under way their time (`ethercat_grpc::serve`). The cycle still runs, so a command that
///    was given gets its answer.
/// 2. The cycle puts the machine in its start state, as after a loss of control: every output
///    at the value it starts with, every axis stopped and switched off. It goes on until an
///    exchange has carried that, for a few seconds at most (`CycleThread::stop`), also where
///    the front end ended by itself, and is waited for. Function blocks run until then.
/// 3. The cycle ends. Nothing takes the ring out of OP: the exchange stops, and the devices'
///    watchdogs let go of what is still on.
/// 4. With the cycle the port ends, and with the port the front end, which has no stop of its
///    own: its pump thread ends, every client's messages end and its commands are not queued
///    any more. The mailbox thread ends once the last client is dropped. These threads are
///    not waited for: `run` returns, and the process ends with `main`.
pub fn run(
    mut config: Config,
    file: &Machine,
    arguments: &Arguments,
    abstractions: Vec<Box<dyn FrontTarget>>,
    extra_services: impl FnOnce(&Clients) -> ExtraServices,
    simulated: SimulatedRing,
) -> Result<(), RunError> {
    write_log()?;
    if abstractions.is_empty() && !file.abstraction.is_empty() {
        config.problem(format_args!("abstraction: this server makes none, and the file has a table for one"));
    }
    if arguments.check {
        check(config)?;
        println!("{} has no problems", arguments.machine.display());
        return Ok(());
    }
    #[cfg(feature = "describe")]
    if arguments.describe {
        return crate::describe::write(config, file, &abstractions);
    }
    match &arguments.interface {
        Some(_) => real_ring_in_this_build()?,
        None => SimulatedRing::in_this_build()?,
    }
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        file = %arguments.machine.display(),
        interface = arguments.interface,
        simulated = arguments.sim,
        period = ?config.period(),
        priority = arguments.priority,
        core = arguments.core,
        debug_objects = arguments.debug_objects,
        "the server starts"
    );
    let listener = TcpListener::bind(arguments.address).map_err(io("binding the address"))?;
    let realtime = file.realtime(RealtimeConfig {
        priority: arguments.priority,
        core: arguments.core,
        lock_memory: arguments.priority.is_some(),
        ..RealtimeConfig::default()
    });
    let recording = arguments.record_in.as_deref().map(RingRecording::start).transpose();
    let recording = recording.map_err(io("starting the recording of the ring"))?;
    // The handle of a simulated ring is kept until the end.
    let (port, cycle, _simulated_ring) = match &arguments.interface {
        Some(interface) => {
            let (port, cycle) = start_on_interface(interface, config, realtime, recording.as_ref())?;
            (port, cycle, None)
        }
        None => {
            let (port, cycle, ring) = simulated.start(config, file, realtime, recording.as_ref())?;
            (port, cycle, Some(ring))
        }
    };
    let mismatches = port.description.ring_mismatches.clone();
    let served = match mismatches.is_empty() {
        true => clients(port, file, abstractions).and_then(|clients| {
            let extra_services = extra_services(&clients);
            serving(clients, extra_services, arguments, listener)
        }),
        false => Err(RunError::RingMismatch(mismatches)),
    };
    cycle.stop();
    cycle.join();
    tracing::info!("the cycle has ended");
    served
}

/// The front end on the port, with the limits and the display groups the file states.
fn clients(port: Port, file: &Machine, abstractions: Vec<Box<dyn FrontTarget>>) -> Result<Clients, RunError> {
    let mut limits = ClientLimits::default();
    if let Some(unread) = file.client_limits.unread {
        limits = limits.unread(unread);
    }
    if let Some(milliseconds) = file.client_limits.queue_wait_ms {
        limits = limits.queue_wait(std::time::Duration::from_millis(milliseconds));
    }
    let clients = ethercat_frontend::start(port, abstractions, limits)?;
    let clients = clients.with_display_groups(&file.display_groups());
    Ok(clients.with_device_display_groups(&file.device_display_groups()))
}

/// The machine as clients are told of it, with the display groups the file states, put together
/// without a ring: what only the ring tells is not in it.
#[cfg(feature = "describe")]
pub(crate) fn described_without_a_ring(
    config: Config,
    file: &Machine,
    abstractions: &[Box<dyn FrontTarget>],
) -> Result<ethercat_frontend::DescribedMachine, RunError> {
    let machine = ethercat_realtime::described(config)?;
    let described = ethercat_frontend::described(&machine, abstractions)?;
    let described = described.with_display_groups(&file.display_groups());
    Ok(described.with_device_display_groups(&file.device_display_groups()))
}

/// Serves the gRPC interface until the process is asked to end or the realtime part ends.
/// `serve` then ends the clients' streams of readings and lets the calls under way end, while
/// the cycle still runs: a command that was queued gets its answer. An end nobody asked for is
/// an error, so that whoever supervises the process starts it again.
fn serving(
    clients: Clients,
    extra_services: ExtraServices,
    arguments: &Arguments,
    listener: TcpListener,
) -> Result<(), RunError> {
    let listening_on = listener.local_addr().map_err(io("reading the bound address"))?;
    let options = ServiceOptions::default().object_access(arguments.debug_objects);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(io("starting the runtime of the gRPC interface"))?;
    runtime.block_on(async {
        let asked_to_end = asked_to_end().map_err(io("listening for the signals that end the server"))?;
        let watched = clients.clone();
        let mut ended_unasked = false;
        let until = async {
            tokio::select! {
                signal = asked_to_end => tracing::info!("{signal}: the server ends"),
                () = watched.ended() => ended_unasked = true,
            }
        };
        println!("gRPC interface on {listening_on}");
        tokio::spawn(log_falling_behind(clients.clone()));
        tokio::spawn(log_control_losses(clients.clone()));
        tokio::spawn(log_machine_changes(clients.clone()));
        serve(clients, options, extra_services, listener, until).await?;
        match ended_unasked {
            true => Err(RunError::EndedUnasked),
            false => Ok(()),
        }
    })
}

/// Completes when the process is asked to end, with the signal that did.
#[cfg(unix)]
fn asked_to_end() -> std::io::Result<impl Future<Output = &'static str>> {
    use tokio::signal::unix::{SignalKind, signal};
    let (mut interrupt, mut terminate) = (signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?);
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => "SIGINT",
            _ = terminate.recv() => "SIGTERM",
        }
    })
}

#[cfg(not(unix))]
fn asked_to_end() -> std::io::Result<impl Future<Output = &'static str>> {
    Ok(async {
        // An error leaves nothing to wait for; the realtime part's end still ends the server.
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
        "Ctrl-C"
    })
}
