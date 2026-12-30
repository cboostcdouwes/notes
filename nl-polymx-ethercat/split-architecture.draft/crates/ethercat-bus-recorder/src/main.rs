//! `record` starts the PolyMX machine through the recording wrapper and writes what was
//! recorded; `compare` compares two such files; `replay` gives what `polymx-server-recording`
//! recorded to this build's drivers. See the README.

#![forbid(unsafe_code)]

use ethercat_bus_recorder::{Recording, Trace, Until, compare, polymx, replay};
use ethercat_machine_file::Machine;
use ethercat_realtime::{Bus, Config, RealtimeConfig, SimBus, start};
use polymx_machine::families;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  ethercat-bus-recorder record (--sim | --interface <name>) [--until pre-op|op] [--periods <n>]
                               --out <file> <machine.toml> <axis.toml> <light-lift.toml>
  ethercat-bus-recorder compare <a> <b>
  ethercat-bus-recorder replay <recording of the drives> <its machine.toml> <out>";

/// The exit code when the recordings differ, or when a start didn't end as asked.
const DIFFERENT: u8 = 1;
/// The exit code when the tool could not do what was asked.
const FAILED: u8 = 2;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let done = match arguments.split_first() {
        Some((command, rest)) if command == "record" => record(rest),
        Some((command, [a, b])) if command == "compare" => compare_files(a.as_ref(), b.as_ref()),
        Some((command, [recording, machine, out])) if command == "replay" => {
            replay_file(recording.as_ref(), machine.as_ref(), out.as_ref())
        }
        _ => Err(USAGE.into()),
    };
    done.unwrap_or_else(|problem| {
        eprintln!("{problem}");
        ExitCode::from(FAILED)
    })
}

enum Ring {
    Simulated,
    Interface(String),
}

struct Options {
    ring: Ring,
    until: Until,
    periods: usize,
    out: PathBuf,
    /// The 0.0.5 server's `machine.toml`, `axis.toml` and `light-lift.toml`.
    files: [PathBuf; 3],
}

fn options(arguments: &[String]) -> Result<Options, String> {
    let (mut until, mut periods, mut out) = (Until::PreOp, 0, None);
    let (mut rings, mut files) = (Vec::new(), Vec::new());
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        let mut value = || {
            let value = arguments.next();
            value.ok_or_else(|| format!("{argument} needs a value\n{USAGE}"))
        };
        match argument.as_str() {
            "--sim" => rings.push(Ring::Simulated),
            "--interface" => rings.push(Ring::Interface(value()?.clone())),
            "--until" => {
                until = match value()?.as_str() {
                    "pre-op" => Until::PreOp,
                    "op" => Until::Op,
                    other => return Err(format!("--until {other}: not pre-op or op\n{USAGE}")),
                }
            }
            "--periods" => {
                let value = value()?;
                let number = value.parse();
                periods = number.map_err(|_| format!("--periods {value}: not a number"))?;
            }
            "--out" => out = Some(PathBuf::from(value()?)),
            option if option.starts_with("--") => return Err(format!("{option}?\n{USAGE}")),
            file => files.push(PathBuf::from(file)),
        }
    }
    let missing = || USAGE.to_owned();
    // Exactly one ring, so that no order of the options opens an interface unasked.
    let [ring] = <[Ring; 1]>::try_from(rings).map_err(|_| missing())?;
    Ok(Options {
        ring,
        until,
        periods,
        out: out.ok_or_else(missing)?,
        files: files.try_into().map_err(|_| missing())?,
    })
}

fn record(arguments: &[String]) -> Result<ExitCode, String> {
    let options = options(arguments)?;
    let [machine, axis, light_lift] = &options.files;
    let (config, machine) = polymx::load(machine, axis, light_lift)?;
    let (trace, ended) = match &options.ring {
        Ring::Simulated => {
            let ring = families().simulated_ring(&machine).map_err(|missing| {
                let missing: Vec<String> = missing.iter().map(ToString::to_string).collect();
                missing.join("; ")
            })?;
            let (bus, _sim) = SimBus::with_ring(ring, config.period());
            run(config, bus, &options)
        }
        Ring::Interface(interface) => on_interface(interface, config, &options)?,
    };

    let out = options.out.display();
    std::fs::write(&options.out, trace.to_string()).map_err(|error| format!("{out}: {error}"))?;
    let reached = match trace.refused() {
        true => "the start was ended in PRE-OP".to_owned(),
        false => format!("{} exchanges", trace.exchanges()),
    };
    println!("{out}: {} records, {reached}", trace.records.len());
    Ok(match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::from(DIFFERENT)
        }
    })
}

/// Starts the machine through the wrapper and stops it once the exchanges asked for were made.
/// Returns what was recorded, and why the start didn't end as asked if it didn't.
fn run<B: Bus>(config: Config, bus: B, options: &Options) -> (Trace, Result<(), String>) {
    let (bus, handle) = Recording::new(bus, options.until, options.periods);
    let started = match start(config, bus, RealtimeConfig::default()) {
        Ok((mut port, cycle)) => {
            let mismatches = port.description.ring_mismatches.join("; ");
            let periods = options.periods as u64;
            // On a ring that is not the machine's the cycle runs without exchanges.
            while mismatches.is_empty()
                && port
                    .updates
                    .wait()
                    .is_some_and(|update| update.state.period < periods)
            {}
            cycle.stop();
            cycle.join();
            match mismatches.is_empty() {
                true => Ok(()),
                false => Err(format!("the ring is not the machine's: {mismatches}")),
            }
        }
        Err(error) => Err(error.to_string()),
    };
    let trace = handle.trace();
    // The wrapper's own refusal is the start error that `--until pre-op` asks for.
    let ended = if trace.refused() { Ok(()) } else { started };
    (trace, ended)
}

#[cfg(feature = "ethercrab")]
fn on_interface(
    interface: &str,
    config: Config,
    options: &Options,
) -> Result<(Trace, Result<(), String>), String> {
    let bus = ethercat_realtime::EthercrabBus::open(interface, None)
        .map_err(|error| error.to_string())?;
    Ok(run(config, bus, options))
}

#[cfg(not(feature = "ethercrab"))]
fn on_interface(
    _interface: &str,
    _config: Config,
    _options: &Options,
) -> Result<(Trace, Result<(), String>), String> {
    Err("--interface needs a build with the ethercrab feature".into())
}

fn compare_files(a: &Path, b: &Path) -> Result<ExitCode, String> {
    let read = |path: &Path| -> Result<Trace, String> {
        let problem = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
        let text = std::fs::read_to_string(path).map_err(|error| problem(&error))?;
        text.parse().map_err(|error| problem(&error))
    };
    let comparison = compare(&read(a)?, &read(b)?);
    print!("{comparison}");
    Ok(match comparison.differences.is_empty() {
        true => ExitCode::SUCCESS,
        false => ExitCode::from(DIFFERENT),
    })
}

/// Writes the recording as this build's drivers would have made it to `out`.
fn replay_file(recording: &Path, machine: &Path, out: &Path) -> Result<ExitCode, String> {
    let problem = |path: &Path, error: std::io::Error| format!("{}: {error}", path.display());
    let text = std::fs::read_to_string(recording).map_err(|error| problem(recording, error))?;
    let file = Machine::load(machine).map_err(|error| error.to_string())?;
    let replayed = replay(&text, &file, file.config(&families()))?;
    std::fs::write(out, &replayed.text).map_err(|error| problem(out, error))?;
    print!("{replayed}");
    Ok(match replayed.otherwise.is_empty() {
        true => ExitCode::SUCCESS,
        false => ExitCode::from(DIFFERENT),
    })
}
