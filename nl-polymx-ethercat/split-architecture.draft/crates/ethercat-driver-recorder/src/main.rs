//! Gives what `polymx-server-recording` recorded to this build's drivers. See the README.

#![forbid(unsafe_code)]

use ethercat_driver_recorder::replay;
use ethercat_machine_file::Machine;
use polymx_machine::families;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: ethercat-driver-recorder replay <recording of the drives> <its machine.toml> <out>";

/// The exit code when these drivers do otherwise than the recorded ones.
const DIFFERENT: u8 = 1;
/// The exit code when the tool could not do what was asked.
const FAILED: u8 = 2;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let done = match &arguments[..] {
        [command, recording, machine, out] if command == "replay" => {
            replay_file(recording.as_ref(), machine.as_ref(), out.as_ref())
        }
        _ => Err(USAGE.into()),
    };
    done.unwrap_or_else(|problem| {
        eprintln!("{problem}");
        ExitCode::from(FAILED)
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
