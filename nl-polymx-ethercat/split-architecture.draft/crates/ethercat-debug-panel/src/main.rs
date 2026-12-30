//! The debug panel as a program: a web page for the machine whose server it is pointed at.

use clap::Parser;
use ethercat_debug_panel::{Machine, PanelOptions, Schematic, panel};
use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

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

    /// A name the page is opened under, beside this computer's addresses and `localhost`. Given
    /// once for each name; a browser that names another is refused.
    #[arg(long, value_name = "NAME")]
    host_name: Vec<String>,

    /// A drawing of the machine, as an SVG file whose elements name the targets they show.
    #[arg(long, value_name = "FILE")]
    schematic: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt().with_writer(std::io::stderr).init();
    match serve(Arguments::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("ethercat-debug-panel: {why}");
            ExitCode::FAILURE
        }
    }
}

/// How long the requests under way get to end once the program is asked to. A page's stream of
/// readings never ends by itself.
const REQUESTS_END_WITHIN: Duration = Duration::from_secs(1);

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
        host_names: arguments.host_name.clone(),
        schematic,
        ..PanelOptions::default()
    };
    let machine = Machine::at(&arguments.server)?;
    let listener = tokio::net::TcpListener::bind(arguments.listen).await?;
    println!("debug panel on http://{} for the machine at {}", listener.local_addr()?, arguments.server);
    let ending = Arc::new(Notify::new());
    let told = ending.clone();
    let asked_to_end = async move {
        drop(tokio::signal::ctrl_c().await);
        told.notify_one();
    };
    let serving = axum::serve(listener, panel(machine, options)).with_graceful_shutdown(asked_to_end);
    let out_of_time = async {
        ending.notified().await;
        tokio::time::sleep(REQUESTS_END_WITHIN).await;
    };
    tokio::select! {
        served = async { serving.await } => served?,
        () = out_of_time => {}
    }
    Ok(())
}
