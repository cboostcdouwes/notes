//! `polymx-server` with a recording of its drives: every call their two drivers get while the
//! machine is used, for `ethercat-bus-recorder replay`. Its `main` is that of `polymx-machine`
//! with the drives' families wrapped.

#![forbid(unsafe_code)]

use clap::Parser;
use ethercat_bus_recorder::{DriverRecording, polymx::families_recorded};
use ethercat_frontend::Clients;
use ethercat_machine_file::Machine;
use ethercat_server::{Arguments, SimulatedRing, run};
use polymx_machine::{function_block_types, light_lift, services_of_0_0_5};
use std::error::Error;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Parser)]
struct RecordingArguments {
    #[command(flatten)]
    server: Arguments,

    /// The directory the recording is written in. Each start makes a new file, with a copy of
    /// the machine file beside it.
    #[arg(long, value_name = "DIRECTORY")]
    record_in: PathBuf,
}

fn main() -> Result<(), Box<dyn Error>> {
    let RecordingArguments { server, record_in } = RecordingArguments::parse();
    let started_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let path = record_in.join(format!("drives-{started_at}.txt"));
    let problem = |error: std::io::Error| format!("{}: {error}", path.display());
    let (recording, _writer) = DriverRecording::start(&path).map_err(problem)?;
    std::fs::copy(&server.machine, path.with_extension("toml")).map_err(problem)?;
    eprintln!("the drives are recorded in {}", path.display());

    let file = Machine::load(&server.machine)?;
    let families = families_recorded(&recording);
    let mut config = file.config(&families);
    file.function_blocks(&mut config, &function_block_types());
    let abstractions = light_lift(&mut config, &file);
    let simulated = SimulatedRing::of_the_file(&families);
    let services_of_0_0_5 = |clients: &Clients| services_of_0_0_5(clients, &file);
    Ok(run(config, &file, &server, abstractions, services_of_0_0_5, simulated)?)
}
