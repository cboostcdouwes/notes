use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

use capability_launcher::{EXIT_NO_CAPABILITIES, EXIT_NOT_EXECUTABLE, EXIT_NOT_FOUND, EXIT_USAGE};

const NAME: &str = env!("CARGO_BIN_NAME");

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let Some(program) = arguments.next() else {
        eprintln!("usage: {NAME} <program> [argument]...");
        return ExitCode::from(EXIT_USAGE);
    };
    if let Err(error) = capability_launcher::raise() {
        eprintln!("{NAME}: {error}");
        return ExitCode::from(EXIT_NO_CAPABILITIES);
    }
    // Returns only when the program could not be executed.
    let error = Command::new(&program).args(arguments).exec();
    eprintln!("{NAME}: {}: {error}", program.to_string_lossy());
    ExitCode::from(match error.kind() {
        ErrorKind::NotFound => EXIT_NOT_FOUND,
        _ => EXIT_NOT_EXECUTABLE,
    })
}
