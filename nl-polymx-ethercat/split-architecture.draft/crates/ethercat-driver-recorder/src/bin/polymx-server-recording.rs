//! `polymx-server` with a recording of its drives: every call their two drivers get while the
//! machine is used, for `ethercat-driver-recorder replay`. Its `main` is that of `polymx-machine`
//! with the drives' families wrapped.

#![forbid(unsafe_code)]

use clap::Parser;
use ethercat_driver_recorder::{DriverRecording, polymx::families_recorded};
use ethercat_frontend::Clients;
use ethercat_machine_file::Machine;
use ethercat_server::{Arguments, SimulatedRing, run};
use polymx_machine::{add_function_blocks, light_lift, second_light_higher_by, services_of_0_0_5};
use std::error::Error;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() -> Result<(), Box<dyn Error>> {
    let server = Arguments::parse();
    let record_in = server.record_in.as_ref().ok_or("--record-in is missing")?;
    let started_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let path = record_in.join(format!("drives-{started_at}.txt"));
    let problem = |error: std::io::Error| format!("{}: {error}", path.display());
    let (recording, _writer) = DriverRecording::start(&path).map_err(problem)?;
    std::fs::copy(&server.machine, path.with_extension("toml")).map_err(problem)?;
    eprintln!("the drives are recorded in {}", path.display());

    let file = Machine::load(&server.machine)?;
    let families = families_recorded(&recording);
    let mut config = file.config(&families);
    add_function_blocks(&file, &mut config);
    let second_light_higher_by = second_light_higher_by(&file)?;
    let abstractions = light_lift(&mut config, second_light_higher_by);
    let simulated = SimulatedRing::of_the_file(&families);
    let services_of_0_0_5 = |clients: &Clients| services_of_0_0_5(clients, &file, second_light_higher_by);
    Ok(run(config, &file, &server, abstractions, services_of_0_0_5, simulated)?)
}
