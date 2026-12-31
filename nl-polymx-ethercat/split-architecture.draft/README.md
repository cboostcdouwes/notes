# Split architecture draft

The trial build of the split server's design (`../server-architecture.md`). Until 2026-12-24 the folder was
`function-blocks.draft`, after its first purpose, which the next paragraph describes.

A copy of `../old/device-support-growth.redraft/` changed as `BRIEF.md` asks: rules became function
blocks written in code, virtual signals were added, the realtime crate takes a configuration built
in code, and the machine file is read by a crate of its own. Throwaway. Simulated ring only;
nothing here runs on the rig. What was built, the choices made and what is missing: `REPORT.md`.

## Build and test

    export CARGO_TARGET_DIR=<a directory outside the notes>
    export CARGO_BUILD_BUILD_DIR=$CARGO_TARGET_DIR   # only where cargo's config sets a build-dir
    cargo fmt --all                          # before every build; settings in rustfmt.toml
    cargo test --offline --workspace --no-default-features
    cargo build --offline --workspace        # EtherCrab bus: compiles, never run

In a workspace run every device crate has its `machine-file` feature on, because
`polymx-machine` and the tests ask for it. Without the feature, per crate:

    cargo test --offline -p ethercat-devices-beckhoff --no-default-features
    cargo tree --offline -p ethercat-realtime --no-default-features

The simulated bus and every simulated device are behind the feature `simulated-ring`, which each
crate's tests turn on for themselves. A machine's server has `--sim` only when built with it:

    cargo build --offline -p polymx-machine --bin polymx-server                            # refuses --sim
    cargo build --offline -p polymx-machine --bin polymx-server --features simulated-ring
    cargo test --offline -p ethercat-server --no-default-features    # the server without the feature

A workspace build has the feature on, because `ethercat-driver-recorder` and `polymx-demos` ask
for it.

A machine's `main`, on the simulated ring:

    cargo run --offline -p ethercat-machine-file --example clamp

## Where to read

- `crates/ethercat-realtime/src/lib.rs`: the realtime crate's modules, by when their code runs.
- `crates/ethercat-realtime/src/start/config.rs`: the configuration a machine builds in code: devices,
  virtual signals, `on_cycle`, `on_command`, `sequence`.
- `crates/ethercat-realtime/src/cycle/io.rs`: the handles and what a function is called with.
- `crates/ethercat-frontend/src/shared_port.rs`: one port for many clients; not accepted, to be replaced.
- `crates/ethercat-realtime/src/functions/utility.rs`: `mutually_exclusive` and `held_guard` as plain
  functions over the configuration.
- `crates/ethercat-realtime/src/cycle/mod.rs`: one period: where commands, `on_command` functions and
  cycle functions run, and how a command's outcome is decided.
- `crates/ethercat-realtime/src/device.rs`, `start/bind.rs`: what a device model is given.
- `crates/ethercat-machine-file/src/lib.rs`: the machine file and the device families it may name.
- `crates/ethercat-machine-file/examples/clamp.rs`: a machine's `main`.
- `crates/ethercat-machine-file/tests/cycle.rs`: one test per rule of the cycle.
- `crates/ethercat-devices-beckhoff/tests/in_code.rs`: a machine with no file.
- `crates/polymx-machine/tests/machine.rs`: the green lamp, the flipper hold and the ejector on the
  machine translated from the 0.0.5 files.
- `crates/ethercat-port/src/types.rs`: `Origin`, `FunctionInfo`, `Reason::Refused`.
