//! The start of a machine's server and its end: the ring, the realtime part, the front end and
//! the gRPC interface.

use crate::Arguments;
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{ClientLimits, Clients};
use ethercat_grpc::{ServeError, ServiceOptions, serve};
use ethercat_machine_file::Machine;
use ethercat_port::Port;
use ethercat_realtime::{
    Config, CycleThread, RealtimeConfig, SimBus, SimDevice, StartError, check, start,
};
use std::net::TcpListener;
use std::time::Duration;
use tokio::sync::Notify;

/// How long the calls under way get to end once the server was asked to end. A client that
/// has stopped answering is not waited for any longer.
const CALLS_END_WITHIN: Duration = Duration::from_secs(2);

/// Why a server did not run, or ended.
#[derive(thiserror::Error)]
#[non_exhaustive]
pub enum RunError {
    #[error("{0}")]
    Start(#[from] StartError),
    #[error("the ring is not the machine's: {}", .0.join("; "))]
    RingMismatch(Vec<String>),
    #[error("the arguments ask for the simulated ring, and the machine gave no simulated devices")]
    NoSimulatedDevices,
    #[error("built without the `ethercrab` feature: only the simulated ring is available")]
    NoRealRing,
    #[error("{what}: {error}")]
    Io {
        what: &'static str,
        error: std::io::Error,
    },
    #[error("{0}")]
    Serving(#[from] ServeError),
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

/// Prints what the realtime part logs, such as the devices it leaves in PRE-OP.
struct PrintedLog;

impl log::Log for PrintedLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("{}: {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}

#[cfg(feature = "ethercrab")]
fn start_on_interface(
    interface: &str,
    config: Config,
    realtime: RealtimeConfig,
) -> Result<(Port, CycleThread), RunError> {
    let bus = ethercat_realtime::EthercrabBus::open(interface, realtime.priority)
        .map_err(|error| StartError::Bus(error.to_string()))?;
    Ok(start(config, bus, realtime)?)
}

#[cfg(not(feature = "ethercrab"))]
fn start_on_interface(
    _interface: &str,
    _config: Config,
    _realtime: RealtimeConfig,
) -> Result<(Port, CycleThread), RunError> {
    Err(RunError::NoRealRing)
}

/// Runs a machine's server until the process is asked to end (SIGINT, SIGTERM) or the realtime
/// part ends.
///
/// - `config`: the machine's configuration, complete.
/// - `file`: its machine file, for what the file states beside the configuration: the sizes of
///   the realtime part's queues, the clients' limits, the groups its signals are shown in.
/// - `abstractions`: the front end's own targets of this machine.
/// - `simulated`: the machine's devices simulated, which `--sim` runs on in place of a ring.
///
/// With `--check` it reports what the start refuses before it touches a ring and returns:
/// nothing is opened and nothing runs. Otherwise it binds the address first, so that one that
/// is taken stops the start before the machine runs, and prints the address it listens on.
pub fn run(
    config: Config,
    file: &Machine,
    arguments: &Arguments,
    abstractions: Vec<Box<dyn FrontTarget>>,
    simulated: Option<Vec<Box<dyn SimDevice>>>,
) -> Result<(), RunError> {
    // Fails only when a logger is installed already, which then prints instead.
    if log::set_logger(&PrintedLog).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    if arguments.check {
        return Ok(check(config)?);
    }
    let listener = TcpListener::bind(arguments.address).map_err(io("binding the address"))?;
    let realtime = file.realtime(RealtimeConfig {
        priority: arguments.priority,
        core: arguments.core,
        lock_memory: arguments.priority.is_some(),
        ..RealtimeConfig::default()
    });
    // The handle of a simulated ring is kept until the end.
    let (port, cycle, _simulated_ring) = match (&arguments.interface, simulated) {
        (Some(interface), _) => {
            let (port, cycle) = start_on_interface(interface, config, realtime)?;
            (port, cycle, None)
        }
        (None, Some(devices)) => {
            let (bus, ring) = SimBus::with_ring(devices, config.period());
            let (port, cycle) = start(config, bus, realtime)?;
            (port, cycle, Some(ring))
        }
        (None, None) => return Err(RunError::NoSimulatedDevices),
    };
    let mismatches = port.description.ring_mismatches.clone();
    let served = match mismatches.is_empty() {
        true => clients(port, file, abstractions)
            .and_then(|clients| serving(clients, arguments, listener, &cycle)),
        false => Err(RunError::RingMismatch(mismatches)),
    };
    cycle.stop();
    cycle.join();
    served
}

/// The front end on the port, with the limits and the display groups the file states.
fn clients(
    port: Port,
    file: &Machine,
    abstractions: Vec<Box<dyn FrontTarget>>,
) -> Result<Clients, RunError> {
    let mut limits = ClientLimits::default();
    if let Some(unread) = file.client_limits.unread {
        limits = limits.unread(unread);
    }
    if let Some(queue_wait) = file.client_limits.queue_wait {
        limits = limits.queue_wait(queue_wait);
    }
    let clients = ethercat_frontend::start(port, abstractions, limits).map_err(io("starting the front end"))?;
    Ok(clients.with_display_groups(&file.display_groups()))
}

/// Serves the gRPC interface until the process is asked to end or the realtime part ends.
/// Then the cycle is told to stop, which ends every client's stream of readings, and the calls
/// under way get [`CALLS_END_WITHIN`] to end.
fn serving(
    clients: Clients,
    arguments: &Arguments,
    listener: TcpListener,
    cycle: &CycleThread,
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
        // A client that follows nothing is sent nothing; its messages end with the realtime part.
        let mut watching = clients.client();
        let realtime_ended = async move { while watching.next().await.is_some() {} };
        let ending = Notify::new();
        let until = async {
            tokio::select! {
                () = asked_to_end => {}
                () = realtime_ended => {}
            }
            cycle.stop();
            ending.notify_one();
        };
        let out_of_time = async {
            ending.notified().await;
            tokio::time::sleep(CALLS_END_WITHIN).await;
        };
        println!("gRPC interface on {listening_on}");
        tokio::select! {
            served = serve(clients, options, listener, until) => Ok(served?),
            () = out_of_time => Ok(()),
        }
    })
}

/// Completes when the process is asked to end.
#[cfg(unix)]
fn asked_to_end() -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let (mut interrupt, mut terminate) = (signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?);
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

#[cfg(not(unix))]
fn asked_to_end() -> std::io::Result<impl Future<Output = ()>> {
    Ok(async {
        // An error leaves nothing to wait for; the realtime part's end still ends the server.
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    })
}
