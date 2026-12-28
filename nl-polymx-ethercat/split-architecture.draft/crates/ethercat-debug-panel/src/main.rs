//! The debug panel as a program: a web page for the machine whose server it is pointed at.

use clap::Parser;
use ethercat_debug_panel::{Machine, PanelOptions, Schematic, panel};
use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// A debug panel for a machine on the generic EtherCAT server, as a web page.
#[derive(Debug, Parser)]
struct Arguments {
    /// The gRPC interface of the machine's server, as HOST:PORT.
    #[arg(long, value_name = "HOST:PORT")]
    server: String,

    /// What the page is served on. Only this computer reaches the default.
    #[arg(long, value_name = "IP:PORT", default_value = "127.0.0.1:8080")]
    listen: SocketAddr,

    /// The least time between two readings of one target on the page, in milliseconds.
    #[arg(long, value_name = "MS", default_value_t = PanelOptions::default().at_most_every.as_millis() as u64)]
    at_most_every_ms: u64,

    /// A drawing of the machine, as an SVG file whose elements name the targets they show.
    #[arg(long, value_name = "FILE")]
    schematic: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    match serve(Arguments::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("ethercat-debug-panel: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Serves the panel until the program is asked to end.
async fn serve(arguments: Arguments) -> Result<(), Box<dyn Error>> {
    let schematic = match &arguments.schematic {
        Some(path) => {
            let read = Schematic::of_file(path);
            Some(read.map_err(|why| format!("{} is not served: {why}", path.display()))?)
        }
        None => None,
    };
    let options = PanelOptions {
        at_most_every: Duration::from_millis(arguments.at_most_every_ms),
        schematic,
        ..PanelOptions::default()
    };
    let machine = Machine::at(&arguments.server)?;
    let listener = tokio::net::TcpListener::bind(arguments.listen).await?;
    println!("debug panel on http://{} for the machine at {}", listener.local_addr()?, arguments.server);
    let asked_to_end = async { drop(tokio::signal::ctrl_c().await) };
    axum::serve(listener, panel(machine, options)).with_graceful_shutdown(asked_to_end).await?;
    Ok(())
}
