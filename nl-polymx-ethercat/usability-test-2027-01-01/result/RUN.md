# Running the plate inspection cell

The stock server refuses `machine.toml`: the flipper protection and the light lift are code, in the crate
`repo/crates/plate-cell-server`. `result/plate-cell-server` is a copy of it; to use it in another checkout of the framework,
put it in `crates/`. Commands are given from `repo/`; add `--offline` and the settings of `TASK.md` in the test environment.
`target/` below is your `CARGO_TARGET_DIR`.

    M=crates/plate-cell-server

## Check

    cargo run -p plate-cell-server -- $M/machine.toml --check       # exit 0 and "has no problems"
    cargo run -p plate-cell-server -- $M/machine.toml --describe    # every target by heading, with limits and blocks
    cargo test -p plate-cell-server                                 # the rules of MACHINE.md on simulated devices

## On simulated devices

    cargo build -p plate-cell-server --features simulated-ring
    cargo build -p ethercat-debug-panel
    target/debug/plate-cell-server $M/machine.toml --sim --address 127.0.0.1:23001
    target/debug/ethercat-debug-panel --server 127.0.0.1:23001 --listen 127.0.0.1:23002 --schematic $M/machine.svg

Open http://127.0.0.1:23002. The simulated flipper follows its valves; every other input stays as it is.
`python try_the_cell.py 127.0.0.1:23001 20` drives the cell through its rules and then keeps it alive for 20 s. Start it on
a server that was just started: its first step expects a sled without a reference.

## On the real ring

    cargo build --release -p plate-cell-server
    target/release/plate-cell-server $M/machine.toml --interface <NAME> --address 127.0.0.1:50051 --priority <1-99> --core <N>

**Never run: there was no ring.** I expect it to need root or `CAP_NET_RAW`, and `CAP_SYS_NICE` and `CAP_IPC_LOCK` for
`--priority`; I found no documentation of that. Before the first move, check by hand:

- `FlipperAtUp`, `FlipperAtDown`, `RobotGripperPressed` and both homing sensors read what the machine does;
- each light goes *down* when it homes, and the sled toward the start;
- `SledFlipperProtection` refuses `FlipperDown` with the sled at 600 mm.

## What a program has to do

- Change `Supervision.heartbeat` more often than every 200 ms. Otherwise the cell is quiet and refuses commands.
- After every start of the server: enable and home `Sled` and `LightLift`.
- Change the speed of a sled move on the way: send `SledProfile.at_1`, `.speed_1`, `.at_2`, `.speed_2`, `.count` and the
  `move_to` of `Sled` in one call. Two changes is the most.
- Send a command to `LightLift` or one of its parts in a call of its own.

## Switching the flipper protection off

Set `SledFlipperProtection.bypass` on, or click "switch the flipper protection off" on the drawing.
`Sled.flipper_protection_off` is raised while it is off. Set `bypass` off to protect again.
**A restart of the server switches the protection on again.**
