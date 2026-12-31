//! Records a running server, and plays a recording as a server.

use clap::{Parser, Subcommand};
use ethercat_recorder::{Recording, RingLines, play, record};
use std::error::Error;
use std::fs::File;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tokio::net::TcpListener;

/// Records what a running EtherCAT server tells its clients, and plays it back.
#[derive(Debug, Parser)]
struct Arguments {
    #[command(subcommand)]
    does: Does,
}

#[derive(Debug, Subcommand)]
enum Does {
    /// Record a machine in a new file, until Ctrl-C or the server's end.
    Record {
        /// The gRPC interface of the machine's server.
        #[arg(long, value_name = "HOST:PORT")]
        server: String,
        file: PathBuf,
    },
    /// Serve a recording as the machine it is of, for the debug panel or any other client.
    Play {
        file: PathBuf,
        /// What the gRPC interface listens on.
        #[arg(long, value_name = "IP:PORT")]
        address: SocketAddr,
        /// The recording of the ring from the same time, which the server makes with `--record-in`. Its
        /// lines are printed as the playback passes them.
        #[arg(long, value_name = "FILE")]
        ring: Option<PathBuf>,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let done = match Arguments::parse().does {
        Does::Record { server, file } => recorded(&server, &file).await,
        Does::Play { file, address, ring } => played(&file, address, ring.as_deref()).await,
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("ethercat-recorder: {why}");
            ExitCode::FAILURE
        }
    }
}

async fn recorded(server: &str, file: &Path) -> Result<(), Box<dyn Error>> {
    println!("recording {server} in {}, until Ctrl-C", file.display());
    let why = record(server, file, asked_to_end()).await?;
    println!("the recording ended: {why}");
    Ok(())
}

async fn played(file: &Path, address: SocketAddr, ring: Option<&Path>) -> Result<(), Box<dyn Error>> {
    let recording = Recording::read(File::open(file)?).map_err(|why| format!("{}: {why}", file.display()))?;
    let ended = recording.ended.as_deref().unwrap_or("it was cut off");
    println!("the recording of {} ended: {ended}", recording.description.machine);
    let ring = match ring {
        Some(file) => Some(RingLines::read(File::open(file)?).map_err(|why| format!("{}: {why}", file.display()))?),
        None => None,
    };
    let listener = TcpListener::bind(address).await?;
    println!("gRPC interface on {}", listener.local_addr()?);
    Ok(play(recording, ring, listener).await?)
}

/// Completes when Ctrl-C is pressed.
async fn asked_to_end() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        eprintln!("ethercat-recorder: Ctrl-C does not end the recording: {error}");
        std::future::pending().await
    }
}
