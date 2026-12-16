# The three porting tasks, as given to the agents

Each task goes with `brief.md`. The paths are those of the session that wrote them.

## Port ECOMODUL driver

You are porting one existing EtherCAT driver onto a new device interface, as part of a stress test of that interface. Read the shared brief first and follow it exactly: `/tmp/claude-1000/s/312215487008/scratchpad/porting-brief.md`.

Your workspace copy: `/tmp/claude-1000/s/312215487008/scratchpad/spike-jat`
Your target directory: `/tmp/claude-1000/s/312215487008/scratchpad/target-jat`
Your diff file: `/tmp/claude-1000/s/312215487008/scratchpad/diff-jat.patch`

## Your driver: the JAT ECOMODUL two-axis servo amplifier

Source: `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/src/drivers/ecomodul.rs` (2150 lines, about 1336 before its tests). Profile: `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/ecomodul.toml`. It uses `EdgeLatch` from `drivers/ix7nh.rs`, `sdo_write` from `drivers/mod.rs`, and profile parsing from `profile.rs`. Background on the device from bench work: `/home/cboost/Cboost/Notes/nl-polymx-ethercat/ecomodul/HANDOFF.md` (read-only).

Create a new crate `crates/ethercat-devices-jat` in your copy (model the `Cargo.toml` on `crates/ethercat-devices-ls/Cargo.toml`), with:
- `src/ecomodul.rs`: the port (factory `EcomodulFactory`, model name `ECOMODUL`; `Factory::is` by the name the device reports, read from the profile's identity);
- `src/ecomodul_sim.rs`: the simulated device `SimEcomodul`;
- `tests/ecomodul.rs` and a machine file under `tests/machines/`.

Decisions already taken (do not reopen; report if one turns out not to work):
- One device, two axes. Each axis is one signal of the device with `axis = 1` or `axis = 2` in its signal table, declared as a `TargetKind::Axis` target. An axis without a signal is driven read-only/disabled as the 0.0.5 driver does for an axis without control.
- The axis's unit is the drive's increments: declare it with `DeviceBinder::unit(local, "inc")`. Positions in `AxisCommand`/`AxisReading` are increments, speeds increments per second. The µm conversion and the coordination of the two lights (0.0.5's `server/src/light_lift_impl.rs`) are machine logic above the port and are NOT part of your task; but do say in your report what that logic would need from the port that it does not get (for example two axes commanded in one period, or a reading it used).
- The per-axis configuration is 0.0.5's `AxisConfig` (with `HomingConfig`, `EndStopCurrent`, `InputSwitches`), read from the device's `[[device]]` table in the machine file. Choose the table shape (for example one `[[device.axis]]` per axis) and keep `validate()`.
- Command mapping onto the port's closed `AxisCommand`: `Enable`, `Disable`, `Home`, `Stop`, `ResetFault` map to the driver's methods; `MoveTo { position, speed: None, acceleration: None }` maps to `move_to`; a `MoveTo` with `Some` speed or acceleration is refused with `Reason::Device("fixed_speed")` because this drive's speed is written once at start-up; `Hold`, `Resume`, `MoveProfile` are refused with `Reason::Device("unsupported")`. `MotionError` variants become `Reason::OutOfRange` or `Reason::Device("<snake_case name>")`.
- Reading mapping onto `AxisReading`: decide it from `AxisStatus` and `Motion` (`AxisState::Disabled` exists for a power stage that is off), `torque: None`, `safe_torque_off: None`, `fault_code` from the error code while faulted. Whatever `AxisStatus`/`Motion` carry that `AxisReading` cannot (raw statusword, mode, `enabled` against `powered`, `homing_failed`, the kept last fault code) goes into your report under lost function, or becomes a condition where that is a faithful replacement (say which).
- Check what the 0.0.5 driver does with commands and outputs while the exchange fails and keep that behaviour; `Device::accepts_without_exchange` exists for a command that must be taken during a bus failure.

The simulated device must model at least: the object dictionary the start-up touches (axis count 0x3000, per-axis objects at the 0x800 offset, mappings 0x1600/0x1610 and 0x1A00/0x1A10, assignments, scale, input functions, homing objects, quick stop option, software limits) with what the real device refuses or does not keep; process data laid out from the mapping; per axis the CiA-402 power state machine including Quick Stop, homing with the homing error bit, profile position with the setpoint handshake, faults with an error code and reset on a rising edge. Tests should include: both axes home and move independently; a move before enable and before homing is refused; stop brakes and stays powered and does not resume; disable drops power; a fault on one axis leaves the other running and is raised once as a condition with its code readable, and reset; a start-up setting that cannot be verified blocks motion (and the start still succeeds or fails exactly as in 0.0.5); a wrong axis count on the device stops the start naming the device; machine file errors (bad axis number, two signals on one axis, invalid config) are refused before the bus is touched; a failed exchange; no allocation.

Work until the port is complete and `cargo test --offline --workspace --no-default-features` passes in your copy, then write the final message exactly as section "Your final message" of the brief asks.

## Port EK1960 driver

You are porting one existing EtherCAT driver onto a new device interface, as part of a stress test of that interface. Read the shared brief first and follow it exactly: `/tmp/claude-1000/s/312215487008/scratchpad/porting-brief.md`.

Your workspace copy: `/tmp/claude-1000/s/312215487008/scratchpad/spike-ek1960`
Your target directory: `/tmp/claude-1000/s/312215487008/scratchpad/target-ek1960`
Your diff file: `/tmp/claude-1000/s/312215487008/scratchpad/diff-ek1960.patch`

## Your driver: the Beckhoff EK1960 TwinSAFE compact controller

Source: `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/src/drivers/ek1960.rs` (1375 lines, about 790 before its tests). Profile: `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/ek1960.toml`. Related: `machine.rs` (the `[safety]` table, `SafetySpec`, `SafetyBlockSpec`, `EntryAddress`, `InputSpec`), `profile.rs`, the gRPC side that consumes the driver in `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/src/safety_impl.rs` and `server/proto/safety.proto`, the real machine file `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/config/machine.toml` (device 9 and its `[safety]` table), device notes in `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/docs/devices/ek1960`, and the design notes `/home/cboost/Cboost/Notes/nl-polymx-ethercat/safety-function-block-status.md` (all read-only).

The driver does not write a mapping: it reads the device's PDO assignment and mapping objects at start-up (the safety project decides them), builds a catalogue of entries, locates the standard inputs (0xF688) and standard outputs (0xF788) and the function blocks' state and diagnosis entries in the image, and refuses a device whose layout does not match what the machine file declares.

Add to the existing crate `crates/ethercat-devices-beckhoff` in your copy:
- `src/ek1960.rs`: the port (factory `Ek1960Factory`, model name read from the profile's identity; `Factory::is` by the reported name);
- `src/ek1960_sim.rs`: the simulated device `SimEk1960`;
- `tests/ek1960.rs` and a machine file under `tests/machines/`;
- in `src/lib.rs` only the `mod` and `pub use` lines for these.
Do not change `src/terminal.rs`. The crate has no dev-dependency on `ethercat-testkit` yet; add it (path dependency) in the crate's `Cargo.toml`.

Decisions already taken (do not reopen; report if one turns out not to work):
- The device's `[[device]]` table carries what 0.0.5's `[[subdevice]]` entry carries (`inputs`, `outputs` counts) plus, optionally, `stop_trigger = "<signal name>"` naming one of its own input signals (0.0.5's `[safety] trigger`).
- Signals of the device, told apart by their table's keys:
  - `channel = N` (optional `active_low`) on a standard input → `TargetKind::DigitalIn`; the kind is chosen with the signal's `kind` key when a channel number exists on both sides (`kind = "digital_out"` for a standard output → `TargetKind::DigitalOut`), default input;
  - `state = "0xF188:0F"`, `diag = "0xF18C:0F"` (0.0.5's `[[safety.block]]` rows, the signal's name being the block's name) → `TargetKind::SafetyBlock`, read as `Value::SafetyBlock(BlockStatus { state, diag })`;
  - a safety block signal with `at_stop = true` reads that block's status as of the cycle in which the stop trigger last fell (state 0 before any stop). This is the stand-in for 0.0.5's stop record, whose block table is latched at the trigger's falling edge.
- At the trigger's falling edge the device also raises the condition `stop`, and clears it when the trigger is high again. A trigger that is low from the first exchange records no stop (as in 0.0.5).
- While exchanges fail the block readings must not look current: they keep their old `fresh_at` (the device is not called in decode then). 0.0.5 reported state 0 in that case; say in the report whether freshness is a faithful replacement.
- Everything of the stop record that these targets cannot carry (the sequence number, the standard inputs of that cycle as one word, the cycle and acquisition time) and the driver's other published surface (`input_value(EntryAddress)` for any mapped entry, `input_entries`/`output_entries`, the mapping lines logged at start-up, block change log lines) goes into your report under lost function, each with what the port or interface lacks. Do not invent a channel for them, except: if you see a small additive interface change that would carry one of them properly, describe it in the report rather than building it.

The simulated device must model: a safety project's mapping exposed through the PDO assignment and mapping objects (configurable by the test: which PDOs, which entries with which bit widths and padding, where the standard inputs/outputs and the block info entries sit), read-only objects, the image built from it with bit offsets that are not byte aligned, standard inputs and block states settable by the test, standard outputs readable by the test. Tests should include: inputs and outputs at a bit offset that is not byte aligned read and write the right bits; a device that maps another count of standard inputs or outputs than the machine file declares stops the start naming the device; a block whose entry the project does not map stops the start; block state and diagnosis are read from their entries; a falling trigger latches the block table into the `at_stop` targets and raises `stop` once, and later block changes do not alter the latched values; a trigger low from the start records nothing; an output command is carried by the next exchange and refused for an input; the port's rules can read an EK1960 input (write a small rule kind in the test that forces a plain EL2008 output off while an EK1960 input is not high, to show a safety status bit gating an output in the same period); a failed exchange leaves the readings stale; machine file errors (channel beyond the declared count, a block address that does not parse, `at_stop` without a trigger, unknown key) are refused before the bus is touched; no allocation in periods that include a stop being latched (0.0.5 allocates there; the port must not).

Work until the port is complete and `cargo test --offline --workspace --no-default-features` passes in your copy, then write the final message exactly as section "Your final message" of the brief asks.

## Port EL6224 and ILR1040

You are porting one existing EtherCAT driver onto a new device interface, as part of a stress test of that interface. Read the shared brief first and follow it exactly: `/tmp/claude-1000/s/312215487008/scratchpad/porting-brief.md`.

Your workspace copy: `/tmp/claude-1000/s/312215487008/scratchpad/spike-el6224`
Your target directory: `/tmp/claude-1000/s/312215487008/scratchpad/target-el6224`
Your diff file: `/tmp/claude-1000/s/312215487008/scratchpad/diff-el6224.patch`

## Your driver: the Beckhoff EL6224 IO-Link master with ILR1040 distance sensors on its ports

Sources: `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/src/drivers/el6224.rs` (455 lines) and `drivers/ilr1040.rs` (204 lines). Profiles: `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/el6224.toml` and `ilr1040.toml`. Related: `profile.rs` (how a profile describes an IO-Link master's ports and an IO-Link device), `machine.rs` (`sensors = 3` on the subdevice), the gRPC side that consumes it in `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/src/distance_sensor_impl.rs` and `server/proto/distancesensor.proto`, the real machine file `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/config/machine.toml` (device 7), and notes in `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/docs/knowledge/ilr-acquisition-timestamps.md` and `ilr-artifact-handover.md` (all read-only).

This driver has two layers: the master (image layout, the port settings block written at start-up) and the sensor on each port (the numbers written into that block, the meaning of the bytes read out). The 0.0.5 file says so itself. The stress question for you: can a sensor model be added without touching the master's code, by a crate of another manufacturer?

Build:
- In the existing crate `crates/ethercat-devices-beckhoff` of your copy: `src/el6224.rs` (the master: factory `El6224Factory`, model name read from the master profile's identity; a public trait for an IO-Link sensor model that the master's factory is given, for example `El6224Factory::new().with_sensor(...)`: the sensor's model name, what it contributes to the port settings at start-up, its process data length, and how its bytes decode into a reading) and `src/el6224_sim.rs` (the simulated master `SimEl6224`, with simulated sensors on its ports); in `src/lib.rs` only the `mod` and `pub use` lines for these. Do not change `src/terminal.rs`. Add `ethercat-testkit` as a path dev-dependency where you need it.
- A new crate `crates/ethercat-devices-micro-epsilon` that depends on the beckhoff crate for the sensor trait and holds the ILR1040 sensor model (`src/ilr1040.rs`: quality decoding and whatever else is the sensor's), with the integration tests (`tests/el6224_ilr1040.rs`, machine file under `tests/machines/`).
Decide for yourself where the simulated sensor lives and how the simulated master gets it; the rule is that the master's crate names no sensor model.

Decisions already taken (do not reopen; report if one turns out not to work):
- The master's `[[device]]` table names the sensor model fitted to its ports and how many ports are populated, as 0.0.5 does (`sensors = 3`, one model for all ports). If per-port models fall out naturally from your trait, do that instead and say so.
- Each populated port is one signal of the device with `port = N` in its signal table, declared as a `TargetKind::Measurement` target and read as `Value::Measurement(Option<Measurement>)`: `None` while the master exchanges but the port is not in operation (0.0.5's `None` reading), `Some { value, quality }` otherwise, `Quality` being the port's enum. The unit is declared with `DeviceBinder::unit(local, ...)`; take it from what the sensor profile or the driver's comments say the measurement's unit is, and say where you read it.
- 0.0.5 attaches the cycle number and a monotonic acquisition time to every reading; the port has `Reading::fresh_at` (the period of the exchange that carried it). Say in the report whether that replaces them for the consumer in `distance_sensor_impl.rs` (`acquired_mono_ms`, `age_ms`), and what is lost.
- The quality statistics (`QualityStats`: per-quality tallies, longest poor run), the rationed debug log of the raw image, and the change-only wake-up of subscribers have no channel in the port. Do not invent one. Report each under lost function with what would carry it; if a condition is a faithful replacement for part of it (for example a port dropping out of operation), use one and say so.

The simulated master must model: the object dictionary the start-up touches (the port settings blocks, what the master refuses), the image layout per port for the configured process data length, the port status byte (in operation or not) and the sensor's bytes, with the simulated sensor supplying distance and status. Tests should include: each populated port reads its own sensor's distance and quality; a port not in operation reads no measurement while the others keep reading, and comes back; every quality level decodes (port the mask test from `ilr1040.rs`: a status byte with bit 5 set must not turn every quality into unknown); a negative distance; more sensors than the master has ports is refused before the bus is touched, as are a signal on an unpopulated port, two signals on one port, an unknown sensor model and an unknown key; a start-up write the master refuses stops the start naming the device (or is tolerated, exactly as 0.0.5 does); a failed exchange leaves the readings stale; a second sensor model defined inside the test file (not in any crate) works on the master without changing the master's code; no allocation.

Work until the port is complete and `cargo test --offline --workspace --no-default-features` passes in your copy, then write the final message exactly as section "Your final message" of the brief asks.
