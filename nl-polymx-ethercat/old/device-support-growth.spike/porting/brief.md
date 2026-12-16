# Porting brief: one 0.0.5 driver onto the device interface

## What this is

A stress test of a design, not production code. A split EtherCAT server has a realtime core
(`ethercat-realtime`: one cycle thread that exchanges process data, decodes, applies commands,
runs protection rules, encodes) and a port to the front end (`ethercat-port`: commands in,
state and events out, closed set of target kinds). The design under test: every device is
reached only through the device interface in `crates/ethercat-realtime/src/device.rs`
(`Factory`, `Device`, `Io`, `Startup`, `Moment`, `DeviceBinder`). The question is whether the
existing drivers of the 0.0.5 server fit behind it, and what the core and the port lack when
they don't. One drive (iX7NH) and the plain terminals are already ported and are the worked
examples. Your job is one more driver. What does NOT fit is as valuable as what does: report
it precisely instead of hiding it behind a workaround.

## Your workspace

You work in your own copy of the spike workspace (path in your task). Nobody else touches it.
Build and test, always with your own target directory (path in your task):

    export CARGO_TARGET_DIR=<your target dir>
    cargo test --offline --workspace --no-default-features

`--no-default-features` is required: the default feature builds an EtherCrab bus that is not
adapted yet. `--offline` is required: no new external dependencies; use only crates already
in `Cargo.lock` (serde, toml, log, indexmap, rtrb, triple_buffer).

## Read first

1. `crates/ethercat-realtime/src/device.rs` - the interface. Read every doc comment.
2. `crates/ethercat-realtime/src/bus.rs`, `sim.rs` - the bus and the simulated ring
   (`SimDevice`).
3. `crates/ethercat-port/src/types.rs` - target kinds, values, reasons, conditions.
4. `crates/ethercat-realtime/src/cycle.rs` - skim `build`, `bring_up`, `step`: when each
   interface method is called.
5. `crates/ethercat-realtime/src/machine.rs` - the machine file: `[[device]]` tables
   (position, model, the rest goes to the factory) and `[signal.<name>]` tables (device,
   optional kind, optional group, the rest goes to the device).
6. The worked examples: `crates/ethercat-devices-ls/src/ix7nh.rs` (port of a 2363-line
   driver), `ix7nh_sim.rs` (its simulated drive), `tests/ix7nh.rs`, `tests/machines/slide.toml`;
   `crates/ethercat-devices-beckhoff/src/terminal.rs`.
7. `crates/ethercat-testkit/src/lib.rs` - the test rig (`Rig`, `CountingAllocator`).

## Sources (read-only, never modify)

The 0.0.5 server: `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/src/`
(drivers in `drivers/`, the old driver trait in `subdevice.rs`, profile parsing in
`profile.rs`, machine file parsing in `machine.rs`), profiles in
`/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/`, the real machine
files in `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/config/`, device notes in
`/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/docs/`. Nothing under
`/home/cboost/Cboost/PolyMX-QC` or `/home/cboost/Cboost/nl-cboost-ethercat-lib` may be
changed. Read the driver you port in full, including its tests: they say which rules matter.

## Rules for the port

- Carry the driver's logic over verbatim where it can be (state machines, checks, refusals,
  comments that explain why). Only the edges change:
  - start-up (`init`, `pre_op_pdi_init`, `op_init`) becomes `Device::startup` at the three
    `Moment`s, through `Startup` (SDO read/write, register write, granted image sizes);
  - what the driver published (watch channels, atomics, getters) becomes readings set through
    `Io::set` in `decode`; a reading that this period's exchange carried is marked by
    `set`/`touch` in decode;
  - the driver's command methods become `Device::apply`; a refusal is a `Reason`;
  - faults and log lines on the cycle path become conditions, raised and cleared on the edge
    (`Io::raise`/`Io::clear`);
  - `decode`, `apply`, `encode` must not allocate, block, lock or log.
- No Tokio, no async, no locks in the device: the cycle thread owns it (`&mut self`).
- Values of one machine come from the machine file: the device's `[[device]]` table through
  `DeviceBinder::config`, per-signal values through `Signal::config`, both with
  `#[serde(deny_unknown_fields)]`. A machine file problem is an `Err` from `Factory::bind`,
  before the bus is touched.
- Constants of the model that live in a 0.0.5 profile file are read from that file with
  `include_str!` of its absolute path, never copied into code. Never restate a value that
  already lives somewhere; read it.
- The simulated device (`SimDevice`) is written from the device's documented behaviour, not
  from the driver: object dictionary, what the device refuses (with abort codes), process data
  layout, the behaviour the driver relies on. It must refuse what the real device refuses.
  Its `exchange` must not allocate either. State every assumption about the device's behaviour
  that you could not read from a document or from the driver's comments.
- Comments describe the current code only, no history. Prose only where a reader would act
  wrongly without it.
- Tests (integration tests on the simulated ring through `Rig`): one per rule, named for the
  rule; assert outcomes (readings, command outcomes, conditions, exchanged images, start
  errors), never log text or message wording beyond the key value; cover the errors (refused
  start, refused commands, device faults, a failed exchange); one test that periods of real
  work do not allocate (`Rig::step_counting_allocations`, needs the `CountingAllocator` as
  `#[global_allocator]` in the test file). Port the driver's own unit tests where the rule
  they check still exists.
- Mutation check: for at least three tests, break the driver in the way the test should
  catch, see it fail, restore. Report which.

## Changes outside your own files

Avoid them. When the interface, the port or the cycle genuinely cannot express something the
driver does, first decide whether the function can be left out and reported. If the port is
not possible without it, make the smallest additive change in your copy (a new method with a
default, a new variant, a new field), keep every existing test passing, and record it. Do not
restructure shared code and do not change existing signatures. Every such change is a finding
and will be reviewed as a diff against the base copy at
`/tmp/claude-1000/s/312215487008/scratchpad/spike-base`.

## Not allowed

No hardware, no servers started, no network. No git commands that write. No files outside
your workspace copy and your target directory, except your diff file.

## Your final message (it is the only thing that comes back; make it complete)

1. Ported: files with line counts; what each holds.
2. Tests: the exact command, the counts per test binary, every failure with its output. Say
   plainly if anything fails or was not run.
3. Mutation checks: mutation, the tests that failed, restored.
4. Changes outside your own files: per change the file, what, and why the driver could not be
   ported without it. Also save `diff -ru <base> <your copy>` limited to the shared crates
   (`ethercat-port`, `ethercat-realtime`, `ethercat-testkit`, and files of other device crates)
   to the diff file named in your task.
5. Lost function: everything the 0.0.5 driver offers that has no place behind the interface
   or in the port (published values, diagnostics, statistics, log lines an operator relies
   on, timestamps, records), each with what is missing.
6. Awkward fits: where the interface forced a detour, a duplicated check, an ordering problem,
   a value squeezed into a kind that does not quite mean it.
7. Assumptions about the device's behaviour in the simulated device.
8. Not verified.
