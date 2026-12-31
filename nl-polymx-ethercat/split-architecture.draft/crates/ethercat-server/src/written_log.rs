//! Where the server's log goes, and which lines it holds.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::{FromEnvError, LevelFilter};
use tracing_subscriber::util::SubscriberInitExt;

/// Writes the log to standard error, from here on: the lines of this repository's crates and of
/// the libraries, the EtherCAT master among them. `RUST_LOG` says which, in the form
/// [`EnvFilter`] describes: a level per crate or module, or for one device. Without it, every
/// line from `info` up; `info,[device{position=2}]=debug` adds the changes of that device's inputs; `info,ethercat_frontend=debug` adds the commands clients send over and
/// over, such as a heartbeat. Without its `info` the lines of commands do not say who sent them,
/// which other crates tell.
///
/// At `trace` the EtherCAT master writes about ten lines for every exchange, on the cycle's own
/// thread, which waits until each is written: for a bench, not for a machine that works.
pub(crate) fn write_log() -> Result<(), FromEnvError> {
    let lines = EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env()?;
    let log = tracing_subscriber::fmt().with_env_filter(lines).with_writer(std::io::stderr).finish();
    // Fails only where the process has a log already, which then takes the lines.
    let _ = log.try_init();
    Ok(())
}
