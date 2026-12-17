//! The launcher, run inside a user namespace of its own (`unshare`), where it has every capability
//! when the namespace maps the caller to root and none when it does not. Its file capabilities are
//! not under test: those need root to install.

use std::path::Path;
use std::process::{Command, Output};

use capability_launcher::{
    CAPABILITIES, EXIT_NO_CAPABILITIES, EXIT_NOT_EXECUTABLE, EXIT_NOT_FOUND, EXIT_USAGE,
};

const LAUNCHER: &str = env!("CARGO_BIN_EXE_ethercat-launch");

fn launch(with_capabilities: bool, program: &[&str]) -> Output {
    let mut unshare = Command::new("unshare");
    unshare.arg("--user");
    if with_capabilities {
        unshare.arg("--map-root-user");
    }
    unshare.arg(LAUNCHER).args(program).output().expect("running unshare")
}

fn code(output: &Output) -> u8 {
    output.status.code().expect("ended by a signal") as u8
}

/// A set of `/proc/<pid>/status`, such as `CapAmb`.
fn set(status: &str, name: &str) -> u64 {
    let line = status.lines().find(|line| line.starts_with(name)).expect("the set is listed");
    u64::from_str_radix(line.split_whitespace().nth(1).unwrap(), 16).unwrap()
}

#[test]
fn the_program_starts_with_every_capability_ambient() {
    let output = launch(true, &["cat", "/proc/self/status"]);

    assert!(output.status.success());
    let ambient = set(&String::from_utf8(output.stdout).unwrap(), "CapAmb");
    for capability in &CAPABILITIES {
        assert_ne!(ambient & (1 << capability.number), 0, "{}", capability.name);
    }
}

#[test]
fn without_the_capabilities_the_program_is_not_started() {
    let made = Path::new(env!("CARGO_TARGET_TMPDIR")).join("made-by-the-program");
    let _ = std::fs::remove_file(&made);

    let output = launch(false, &["touch", made.to_str().unwrap()]);

    assert_eq!(code(&output), EXIT_NO_CAPABILITIES);
    assert!(!made.exists());
    let said = String::from_utf8(output.stderr).unwrap();
    for capability in &CAPABILITIES {
        assert!(said.contains(capability.name), "{}", capability.name);
    }
}

#[test]
fn the_program_gets_its_arguments_and_its_exit_code_is_the_launcher_s() {
    let output = launch(true, &["sh", "-c", "exit $1", "sh", "7"]);

    assert_eq!(code(&output), 7);
}

#[test]
fn without_a_program_the_launcher_ends_with_the_usage_code() {
    let output = launch(true, &[]);

    assert_eq!(code(&output), EXIT_USAGE);
}

#[test]
fn a_program_that_does_not_exist_ends_with_the_not_found_code() {
    let output = launch(true, &["/nonexistent/program"]);

    assert_eq!(code(&output), EXIT_NOT_FOUND);
}

#[test]
fn a_file_that_is_not_executable_ends_with_the_not_executable_code() {
    let output = launch(true, &[concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")]);

    assert_eq!(code(&output), EXIT_NOT_EXECUTABLE);
}
