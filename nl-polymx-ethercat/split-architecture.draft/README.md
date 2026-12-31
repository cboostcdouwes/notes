# Split architecture draft

The trial build of the split server. The design, with the reasons, is in `../server-architecture.md`; what is not final
in `../server-architecture.unsettled.md`. `BRIEF.md` and `REPORT.md` are the first build's and no longer describe this one.

## Build and test

    export CARGO_TARGET_DIR=<a directory outside the notes>
    export CARGO_BUILD_BUILD_DIR=$CARGO_TARGET_DIR   # only where cargo's config sets a build-dir
    cargo fmt --all
    cargo test --offline --workspace
    node --test crates/ethercat-debug-panel/tests/

The simulated ring and the simulated devices are behind the feature `simulated-ring`. A build of the whole workspace has
it on; a server built by itself has `--sim` only when asked:

    cargo build -p polymx-machine --features simulated-ring

The tests of one device crate alone need its features too:

    cargo test -p ethercat-devices-axis --features machine-file,simulated-ring

## Where to start reading

- `crates/polymx-machine/src/main.rs`: a machine's server, step by step; `machine.toml` beside it is the machine.
- `crates/ethercat-stock-server/README.md`: setting up a machine without code.
- `crates/ethercat-port/src/lib.rs`: what the realtime part and everything above it agree on.
- `crates/ethercat-realtime/src/lib.rs`: the realtime part, its modules by when their code runs.
- `crates/ethercat-grpc/proto/machine.proto`: the interface to clients.
- `python-client/README.md`: the Python client.
