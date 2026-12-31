# polymx-demos

Demonstrations of function blocks on a few plain terminals of the PolyMX-QC ring, and two for a
bench on a development PC. Laid out as a machine's own server crate would be: a machine file
(`config/machine.toml` for the rig, `config/bench.toml` for the bench) and one binary per
demonstration. A binary's main file holds its function block and its tests, and its `main` runs
the normal server (`ethercat-server`) with it, so every demonstration has that server's arguments
(`--help`), log and gRPC interface. What has run on hardware is in `RESULTS.md`; nothing has run on
the rig.

A client gives the commands and shows the signals. With the debug panel, beside a running
demonstration:

    cargo run --offline -p ethercat-debug-panel -- --server 127.0.0.1:50051

and its page at the address it prints.

## The demonstrations

| Binary | Main file | What to set | What happens |
|---|---|---|---|
| `sorter` | `src/bin/sorter.rs` | `Eject` on, then pass something through the pallet sensor at A | `LoopOut` and the red lamp go on `--delay` cycles after the item left, for `--blast` cycles; `Eject` goes off. A second `Eject` on while one is pending is refused by the function block. |
| `comet` | `src/bin/comet.rs` | `Comet` | A bright spot runs along the three stack lamps and the two button lights and back, with a fading tail. The head stays on a lamp for `--step` cycles. |
| `blinker` | `src/bin/blinker.rs` | `Blink` | The virtual signal `Lamp` changes level every `--half` cycles. No terminal is involved, so it runs with either machine file. |
| `repeater` | `src/bin/repeater.rs` | Nothing: `client_latency` commands it | The virtual signal `Returned` repeats the virtual signal `Sent`. |

`client_latency` (`src/bin/client_latency.rs`) is no server but a client of a running one, at
`--address`. It sends `--rounds` commands, spread evenly over the cycle, to the digital target
`--commanded`, and prints how long each took to its outcome and to the change of `--followed`,
with the cycle's own figures over the run. Without the two it uses the repeater's signals. The
outcome of a command to an output comes once the terminal received the level.

The comet switches each lamp up to once per brightness frame (`FRAME` in `src/bin/comet.rs`, in
cycles). Whether the lamps take that is not checked.

## On the simulated ring

    cargo run --offline -p polymx-demos --bin sorter -- crates/polymx-demos/config/machine.toml --sim

Nothing sets the level of a wired input there, so no item passes the sorter's sensor outside its
tests, and `LoopIn` does not follow `LoopOut`.

## On the bench

A ring that holds anything else than `config/bench.toml` declares is refused.

    blinker crates/polymx-demos/config/bench.toml --interface <interface> [--priority <1-99>]
    repeater crates/polymx-demos/config/bench.toml --interface <interface> [--priority <1-99>]

started as a user that may open a raw socket, or on a development PC through `ethercat-launch`
(`capability-launcher.draft/` in the notes). Ctrl-C ends them. Beside the repeater, once for its
signals and once for the output:

    client_latency
    client_latency --commanded BenchOutput --followed BenchOutput

## On the rig

The machine file declares five terminals and sets `allow_undeclared_devices`: every other device on
the ring stays in PRE-OP. The terminals at ring positions 3 and 4 also carry valve and vacuum
outputs. The file does not name them, so they stay off.

1. Stop the production server: the demonstration is a second master.
2. Keep the safety tripped.
3. Build a static binary and copy it with the machine file:

       cargo build --offline --release -p polymx-demos --target x86_64-unknown-linux-musl

4. As a user that may open a raw socket, on the interface the production server is started with:

       ./sorter machine.toml --interface <interface> [--priority <1-99>]

   `--priority` runs the cycle thread and the TX/RX thread under `SCHED_FIFO` with all memory
   locked, and needs the rights for both.
   The gRPC interface is reached from that computer only, unless `--address` says otherwise.
5. Ctrl-C ends it: every output goes to the level it starts with, off, and then the cycle stops.
6. Start the production server again.

A declared position that holds another device ends the demonstration before anything goes to OP.

## Tests

    cargo test --offline -p polymx-demos --no-default-features

One test per rule of each function block, in its main file, on the machine file's ring,
simulated. `src/testing.rs` is what the test modules share.
