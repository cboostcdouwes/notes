//! Plays a recording as a server.

use clap::Parser;
use ethercat_recorder::{Recording, play};
use std::error::Error;
use std::fs::File;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use tokio::net::TcpListener;

/// Serves a recording as the machine it is of, for the debug panel or any other client.
#[derive(Debug, Parser)]
struct Arguments {
    /// What a server wrote with `--record-in`.
    recording: PathBuf,

    /// What the gRPC interface listens on.
    #[arg(long, value_name = "IP:PORT")]
    address: SocketAddr,

    /// Print what went over the ring as the playback passes it.
    #[arg(long)]
    ring: bool,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match played(&Arguments::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("ethercat-playback: {why}");
            ExitCode::FAILURE
        }
    }
}

async fn played(Arguments { recording, address, ring }: &Arguments) -> Result<(), Box<dyn Error>> {
    let read = Recording::read(File::open(recording)?).map_err(|why| format!("{}: {why}", recording.display()))?;
    if read.left_out > 0 {
        println!("the recorder could not keep up: at least {} lines are missing", read.left_out);
    }
    let listener = TcpListener::bind(address).await?;
    println!("gRPC interface on {}", listener.local_addr()?);
    Ok(play(read, *ring, listener).await?)
}
