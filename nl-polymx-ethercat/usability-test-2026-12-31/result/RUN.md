# Running the plate inspection cell

`machine.toml` runs on the framework's `ethercat-stock-server`; the machine has no server code of its own.
All commands are run from `repo/`.

## Build

```bash
export CARGO_TARGET_DIR=~/.cache/usability-test/target CARGO_BUILD_BUILD_DIR=~/.cache/usability-test/target \
       CARGO_BUILD_JOBS=6 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --offline -p ethercat-stock-server --features simulated-ring
SERVER=$CARGO_TARGET_DIR/debug/ethercat-stock-server
```

## Check

```bash
$SERVER ../result/machine.toml --check       # prints nothing and exits with 0 when the file is right
$SERVER ../result/machine.toml --describe    # every signal, with its unit and limits
(cd ../result/check && cargo test --offline)
```

Two tests are ignored. They fail on purpose: each shows a gap in the framework (`REPORT.md`, section 4).

## Simulated devices

```bash
RUST_LOG=info $SERVER ../result/machine.toml --sim --address 127.0.0.1:52117
python ../result/check/lift.py 127.0.0.1:52117   # in another shell; needs `pip install ./python-client`
```

All simulated inputs are off, `FlipperAtUp` too, so the sled moves only after a program sets
`SledFlipperProtection.bypass`.

## The real ring (not tried)

```bash
cargo build --offline --release -p ethercat-stock-server
sudo setcap cap_net_raw,cap_sys_nice,cap_ipc_lock+ep $CARGO_TARGET_DIR/release/ethercat-stock-server
RUST_LOG=info $CARGO_TARGET_DIR/release/ethercat-stock-server ../result/machine.toml \
    --interface <interface> --priority 80 --address <ip>:50051
```

- The capabilities are not in the framework's documentation: they are what a raw socket, `--priority` and locked memory
  normally need. 80 is an example.
- If the sled's drive did not hold 1024 encoder output pulses yet, the first start saves them, restarts the drive and
  ends with a message. Start the server again.
- Never set `SledFlipperProtection.bypass` on the machine: it lifts the rule that keeps the flipper off the sled.

## What a program has to do

- Write `Supervision.heartbeat` more often than every 200 ms, each time the opposite of what it reads there. Two
  programs that each keep a level of their own can cancel each other out.
- Send a move with speed changes in one group: `Sled.move_speed`, `SledProfile.at_1`, `.speed_1`, (`.at_2`, `.speed_2`,)
  `SledProfile.count`, then the move.
- Switch `SafetyEthercatSafe` on, also after the machine was quiet: it stays off until a program does.
- Stop a light before disabling it; a disable during a move is refused.
- After the power of a light's drive failed during a move, home that light. The server does not ask for it.
- After `LightLift` was homed, or a light was moved alone, the two are level only once the next `LightLift` move has ended.
