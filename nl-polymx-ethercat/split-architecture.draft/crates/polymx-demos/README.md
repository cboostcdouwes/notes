# polymx-demos

Demonstrations of function blocks on a few plain terminals of the PolyMX-QC ring, and two for a
bench on a development PC. Laid out as a machine's own server crate would be: a machine file
(`config/machine.toml` for the rig, `config/bench.toml` for the bench) and one binary per
demonstration. A binary's main file holds its function block and its tests, and its `main` loads
the machine file, adds the function block and starts. What has run on hardware is in
`RESULTS.md`; nothing has run on the rig.

`client_latency` serves its machine with the front end and gRPC. The others use `src/console.rs`
in place of a front end: it holds the port, sends each typed
line `<signal> on|off` as a command, and prints every outcome and every change of the signals the
demonstration watches, with its cycle and the cycles since the change before it. A line
`sdo <position> <index> <subindex>` (decimal, or hexadecimal with `0x`) reads an object of a declared
device through the port's mailbox and prints the reply's bytes or its error.

## The demonstrations

| Binary | Main file | What to type | What happens |
|---|---|---|---|
| `sorter` | `src/bin/sorter.rs` | `Eject on`, then pass something through the pallet sensor at A | `LoopOut` and the red lamp go on `--delay` cycles after the item left, for `--blast` cycles; `Eject` goes off. A second `Eject on` while one is pending is refused by the function block. |
| `comet` | `src/bin/comet.rs` | `Comet on`, `Comet off` | A bright spot runs along the three stack lamps and the two button lights and back, with a fading tail. The head stays on a lamp for `--step` cycles. |
| `blinker` | `src/bin/blinker.rs` | `Blink on`, `Blink off` | The virtual signal `Lamp` changes level every `--half` cycles. No terminal is involved, so it runs with either machine file. |
| `client_latency` | `src/bin/client_latency.rs` | Nothing: it ends by itself | A gRPC client in the same process gives `--rounds` commands, spread evenly over the cycle, and prints how long each took to its outcome and to the change it caused. A function block repeats the commanded signal in the followed one; both are virtual. Where the machine file has the output `BenchOutput`, the same is measured for that output, whose outcome comes once the terminal received the level. The cycle's own figures over the run follow each. |

The comet switches each lamp up to once per brightness frame (`FRAME` in `src/bin/comet.rs`, in
cycles). Whether the lamps take that is not checked.

## On the simulated ring

    cargo run --offline -p polymx-demos --bin sorter -- crates/polymx-demos/config/machine.toml --sim

A line that names a wired input sets that input's level in place of the field wiring, so
`PalletAtA on` and `PalletAtA off` let an item pass. The simulated ring has no loop wire: `LoopIn`
does not follow `LoopOut` there.

## On the bench

A ring that holds anything else than `config/bench.toml` declares is refused.

    blinker crates/polymx-demos/config/bench.toml --interface <interface> [--priority <1-99>]
    client_latency crates/polymx-demos/config/bench.toml --interface <interface> [--priority <1-99>]

started as a user that may open a raw socket, or on a development PC through `ethercat-launch`
(`capability-launcher.draft/` in the notes). `quit` or Ctrl-C ends `blinker` and prints the cycles run,
the failed exchanges, the overrun cycles and the longest the cycle functions took.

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
5. `quit` or Ctrl-C ends it: the closing commands are sent (the comet goes dark), the cycle stops,
   and the terminals' own watchdogs switch off whatever output was still on.
6. Start the production server again.

The start prints the machine as the port describes it. A declared position that holds another
device ends the demonstration before anything goes to OP.

## Tests

    cargo test --offline -p polymx-demos --no-default-features

One test per rule of each function block, in its main file, on the machine file's ring,
simulated. `src/testing.rs` is what the test modules share.
