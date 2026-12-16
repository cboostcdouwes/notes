# Spike handoff (2026-12-14)

Stress test of the device interface (design O1/O3 of `../device-support-growth.md`): port the
0.0.5 drivers of the current machine onto it. Simulated ring only; nothing here runs on the
rig. The 0.0.5 repo and the prototype are read-only sources.

## Build and test

    export CARGO_TARGET_DIR=<a directory outside the notes>
    cargo test --offline --workspace --no-default-features   # all pass
    cargo build --offline -p ethercat-realtime               # EtherCrab bus: compiles, never run

## Done

- `crates/ethercat-realtime`: `device.rs` (the interface), staged `Bus`, model-blind
  `machine.rs`, cycle through the interface, `SimBus` with start-up access,
  `ethercrab_bus.rs` adapted to the staged start-up (compiles, never run).
- `crates/ethercat-port`: unit-neutral axis vocabulary (`TargetInfo::unit`), `Enable`,
  `Disable`, `AxisState::Disabled`, optional speed/acceleration/torque; kinds `Measurement`
  and `SafetyBlock`.
- `crates/ethercat-devices-beckhoff`: terminals as data rows, EK1960, EL6224 with a sensor
  trait. `crates/ethercat-devices-ls`: iX7NH. `crates/ethercat-devices-jat`: ECOMODUL.
  `crates/ethercat-devices-micro-epsilon`: ILR1040. Each with a simulated device and tests.
- `crates/ethercat-testkit`: stepped cycle on a simulated ring, allocation counter.
- `crates/polymx-machine`: the machine's list of factories, and its machine file translated
  at test time from 0.0.5's `config/machine.toml`, `axis.toml` and `light-lift.toml`; the
  whole ring in one test file.
- 224 tests pass (2026-12-14). The results are written up in `../device-support-growth.md`,
  section *The spike*; the per-driver detail is in `porting/report-*.md`.

## Open

1. Nothing ran on the rig. The EtherCrab bus's staged start-up is untested.
2. The three ports written by agents are checked by their tests and diffs, not line by line.
3. The ten places where the interface did not fit, and what the port can't carry: listed in
   the log; none is fixed here.
4. Not ported: the gRPC crate (the new kinds have no wire form), the light lift's two-axis
   coordination, 0.0.5's supervision and fallback.

## Findings from the first drive (the log's section *The spike* has the complete list)

- The prototype's bus had no start-up stages; the iX7NH needs SDO writes, a register write and
  the granted image size at three moments (`Moment`).
- Machine-file validation splits in two: what the loader sees, what only a factory can see.
- One interface method was added for the drive: `accepts_without_exchange` (a Stop during a
  bus failure).
- The range check moved into the device and now runs after the rules' `admit`.
- A device marks its readings fresh itself (`Io::set`/`touch`).
- Log lines on the 0.0.5 cycle path became conditions; start-up notices ("power cycle
  required") have no channel.
- A rule that reads an input stops the axis when the exchange fails, because the input is
  then not fresh: the prototype's freshness rule gives this for free.
- Device crates need a shared test rig (the testkit crate; the K8 add-on in small).
- The interface lives in `ethercat-realtime`, so a device crate depends on the crate that can
  pull in EtherCrab; an interface crate of its own would cut that.
- The second axis type does not fit the first one's vocabulary (µm against mm, explicit
  enable, fixed speed, no torque): the axis kind was widened, with per-device refusals.
- The distance sensors and the safety function blocks each needed a new kind: three device
  families, three port changes.
- No place in the port, seen before porting: the EK1960 stop record (a snapshot latched at an
  edge, with the inputs word and a sequence number), sensor quality tallies, reading any
  mapped entry for diagnostics, 0.0.5's output supervision and fallback (absent from the
  prototype), the light lift's two-axis coordination (machine logic above the port).
- The IO-Link sensor is another manufacturer's than its master: a crate per manufacturer needs
  a sensor trait across crates.
- The gRPC crate is not in the spike: the new kinds have no wire form yet.
