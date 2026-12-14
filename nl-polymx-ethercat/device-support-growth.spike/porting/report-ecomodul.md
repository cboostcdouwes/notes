<!-- The porting agent's final report, as returned; model output, not reviewed line by line. -->

## ECOMODUL port: final report

The port is complete. `cargo test --offline --workspace --no-default-features` passes in `/tmp/claude-1000/s/312215487008/scratchpad/spike-jat`, with no warnings. No shared crate was changed.

### 1. Ported (new crate `crates/ethercat-devices-jat`)
All paths are under `/tmp/claude-1000/s/312215487008/scratchpad/spike-jat/crates/ethercat-devices-jat/`.

- **`Cargo.toml`** (16 lines): modelled on the ls crate. Its dev-dependency is ethercat-testkit only.
- **`src/lib.rs`** (7 lines): exports `EcomodulFactory` and `SimEcomodul`.
- **`src/ecomodul.rs`** (2071 lines: 1434 of driver, 636 of unit tests). Contents:
  - The identity name comes from the 0.0.5 profile through `include_str!`.
  - `AxisConfig`, `HomingConfig`, `EndStopCurrent` and `InputSwitches` are kept with `validate()`, now `Deserialize` with `deny_unknown_fields`.
  - `DriveState`, `AxisStatus`, `Command`, `Phase` and `Control` (the motion state machine) are carried over verbatim.
  - The PRE-OP `init` is verbatim, through `Startup`.
  - Commands map to `apply`, readings and conditions are set in `decode`, and the image is written in `encode`.
  - Edge changes made to the logic:
    - The command methods moved from `Ecomodul` closures onto `Control`, and take the last status as an argument.
    - `RX_BYTES`/`TX_BYTES` are now derived by a `const fn` from the entry tables, which replaces the "widths add up" test.
    - `Control` gained `power_lost`.
    - The `fault_code` field, which kept the last code, was dropped because nothing publishes it.
    - `MotionError` lost `NoSuchAxis` and `ReadOnly`, which can no longer happen.
- **`src/ecomodul_sim.rs`** (722 lines): `SimEcomodul`. It covers:
  - the object dictionary: axis count and node IDs (0x3000), axis switch 0x3001, the per-axis 0x6000 objects at 0x800 offsets, mappings 0x1600/0x1610 and 0x1A00/0x1A10, assignments, scale, Quick Stop option, software limits, homing objects, and 0x2169/0x2170/0x2699 behind the axis switch;
  - refusals with abort codes for range, length, read-only, mapping state and unmappable entries;
  - test hooks: refuse a write, accept a write without keeping it, set the axis count, inject a fault, fail the next homing run, drop power;
  - process data laid out at SAFE-OP from the assignment and mapping;
  - per axis: CiA-402 power states including Quick Stop Active, homing with bit 13, Profile Position with setpoint acknowledge, and faults with an error code cleared by a reset on a rising edge.
  - `exchange` does not allocate.
- **`tests/machines/lights.toml`** (50 lines): one ECOMODUL with `[device.axis.1]`/`[device.axis.2]` tables (plus `.homing` and `.inputs`), and signals `Light1` (axis 1) and `Light2` (axis 2).
- **`tests/ecomodul.rs`** (545 lines): 32 rig tests.

Table shape: one `[device.axis.<n>]` table per axis, and `axis = n` in the signal table. If no axis is configured at all, the device is read-only, as 0.0.5's `Ecomodul::new` was.

### 2. Tests
Command:
```
CARGO_TARGET_DIR=/tmp/claude-1000/s/312215487008/scratchpad/target-jat cargo test --offline --workspace --no-default-features
```
All passed, 0 failed:

| Binary | Passed |
|---|---|
| ethercat_devices_jat (unit) | 38 |
| tests/ecomodul.rs | 32 |
| ix7nh | 26 |
| cycle | 24 |
| channels | 6 |
| runtime | 5 |
| ethercat_realtime (unit) | 2 |
| no_alloc | 1 |
| beckhoff, ls, port and testkit unit binaries, 6 doc-test binaries | 0 each |

I checked that each machine-file and start-error test fails for its intended reason by printing the error messages.

**Driver unit tests not ported:**
- No counterpart in the port:
  - the watch and publish tests (published only when changed, refused command publishes nothing, read-only driver publishes status without motion);
  - `output_ready`;
  - `NoSuchAxis` (bind now refuses an axis 3 instead).
- Lost function:
  - "fault code outlasts the reset";
  - the `EdgeLatch` raise counts and first/last cycle.
- Not reachable on the rig without failing the start:
  - "an axis without process data does not clear its fault" (the logic is kept but untested).
- Moved to rig tests instead:
  - "queued command is published before any cycle";
  - "fault counted once per occurrence on its own axis" (as condition edges).

### 3. Mutation checks
Each mutation was restored afterwards and the source diffed clean.

| Mutation | Tests that failed |
|---|---|
| Edge raises the condition every period | the 4 condition tests (fault, homing error, power lost, unsignalled axis fault) |
| `stop()` no longer enters Stopping | unit `stop_brakes_with_quick_stop…`; rig `a_stop_brakes_with_quick_stop_stays_powered_and_does_not_resume` |
| Setup verification result ignored | `an_unverified_quick_stop_option…`, `a_position_scale_the_module_does_not_keep…` |
| `accepts_without_exchange` returns false | `a_failed_exchange_keeps_the_outputs…` |
| Steps without a fresh decode | `a_failed_exchange_keeps_the_outputs…` |
| Axis-count check disabled | `a_module_with_another_axis_count…` |
| Reset request not consumed | only the 2 unit tests (see below) |

The rig fault test does not catch the reset-request mutation: the simulated drive leaves Fault after one pulse, so no second pulse is ever sent.

When a unit test fails, plain `cargo test` stops before the rig tests run. I reran those two mutations with `--no-fail-fast`.

### 4. Changes outside my own files
- None in the shared crates or the other device crates. `/tmp/claude-1000/s/312215487008/scratchpad/diff-jat.patch` is therefore empty (0 bytes).
- The workspace `Cargo.lock` gained the `ethercat-devices-jat` package entry. This is not a shared crate and was generated by cargo.

### 5. Lost function
- **Raw status:** `AxisStatus` (raw statusword, mode display, raw velocity, the error code while not faulted, and a fault reported with code 0).
- **Motion state:**
  - `enabled` versus `powered`: an axis that is enabled but still walking up also reads Disabled.
  - `homed` while Disabled: the reference is kept across power loss, but the reading cannot show it.
  - `Activity::Stopping` is folded into Moving.
- **Fault code after reset:** the last fault code kept after a reset (`fault_code()`).
- **Fault counters:** `EdgeLatch` raises, first_cycle and last_cycle. Conditions carry only the edge period, and conditions are droppable events (handoff safety gap 4).
- **Profile fault rows:** the `[[fault]]` rows (text, severity) used by the light lift's `fault_text` and by `faults_impl` have no place in the port.
- **Unsignalled axis:** the status of an axis without a signal (its position and state). Only its fault condition remains.
- **State-change log:** the per-axis CiA-402 state-change log lines (`log_state_change`). There is no event type for them.
- **Faithful replacements by conditions:**
  - the homing error log becomes `axis_N_homing_failed`, cleared when the next homing run starts;
  - the "lost its power stage" warning becomes `axis_N_power_lost`, cleared by Enable;
  - axis faults become `axis_N_drive_fault`.
- **Other API:** the `profile()` accessor and the `new_simulated` mode are gone (the latter is no longer needed).
- **What the light-lift machine logic would need from the port:**
  - Both-or-neither commands to the two axes. Today it rolls back by stopping an axis that already accepted. The port has one target per command, with outcomes arriving later, so there is no group command or atomic rollback.
  - homed and powered separately. Its NotHomed/Disabled order cannot be rebuilt, because the reading puts Disabled first.
  - The fault text from the profile.

  It does get what it needs for positions of both axes, speed for the reset precondition, and faulted state.

### 6. Awkward fits
- **The motion step runs in `encode`, which has no `Io`.**
  - Why there: it keeps command latency at one exchange and keeps 0.0.5's behaviour that the outputs freeze while the exchange fails. In 0.0.5 the driver was not run on a failed exchange.
  - Cost: conditions set by the step (homing failed, power lost) are raised in the next decode, one period late, and the reading lags the step by a period.
  - The alternative, stepping in `decode`, adds a period of latency and makes "Applied" claim an exchange that did not carry the command.
- **Applied during a bus failure.** A command taken during a failure is reported Applied at the first good exchange, but that exchange carries the frozen image. The command's effect goes out one exchange later (the rig test shows this).
- **Every command is accepted during a bus failure.** `accepts_without_exchange` returns true for all commands, as 0.0.5 did, so the cycle's NotExchanging guard never applies to this device.
- **Conditions are per device, not per target.** The axis number is baked into literal codes (`axis_1_…`, `axis_2_…`). The 4- and 8-axis variants would need more literals, and a client has to parse the code to tie it to a target.
- **Exact image-size check.** The cycle requires exact image sizes, while 0.0.5 tolerated a short image per axis. I kept the tolerance by returning the sizes the ring granted at BeforeSafeOp, which makes the cycle's check meaningless for this device.
- **AxisState mapping:** Error > Homing > Moving > Disabled (not powered) > NotHomed > Idle. "Disabled" carries both "off" and "switching on". The velocity unit is converted on an assumption (raw / 64).
- **No startup condition.** `Startup` cannot raise a condition, so "setup unverified" shows only as a startup log line and as a `setup_unverified` refusal.
- **Duplicated machine-file checks.** The factory checks configs against signals itself: a second signal on an axis, and an axis table without a signal. This sits beside the binder's own "no use for signal" check.
- **Local-to-axis lookup.** `apply` gets a `Local`, and the axis is found by search.
- **Second copy of device constants.** The simulated device restates the object and PDO offsets independently of the driver, by design.

### 7. Assumptions in the simulated device
- Mapping entries are written only while the mapping's count is 0, and assignment entries likewise.
- A PDO of axis n maps only axis n's objects, at subindex 0 and at the object's own width. A mapping count above 8 is refused.
- At delivery the mappings are empty and the assignments count 8 over 2 subindices (as the bench unit was). SAFE-OP is refused for an assignment the module cannot lay out.
- Node IDs are 0x11 and 0x12, and 0x3001 refuses any other value. 0x2169/0x2170 are u32 and 0x2699 is u16, one copy per axis.
- Value ranges are taken from the driver's comments (velocity up to 2^29-1, acceleration 1..=2^29-1, homing methods, 0x2699, 0x608F). The Quick Stop option range 0..=8 is assumed.
- Quick Stop options 5 to 8 stay in Quick Stop Active and take Enable Operation back. Any other option drops to Switch On Disabled at standstill. A Quick Stop discards the setpoint.
- Statusword patterns are 0x50/0x31/0x33/0x37/0x17/0x18 (bits 4 and 5 as in the bench statuswords).
- 0x606C is in inc/64 s.
- A homing run takes 20 exchanges at the switch speed and ends at position 0. A failing run sets bit 13 after the same time.
- Fault and loss of power stop the axis dead. The fault code is cleared on reset.
- The mode display follows the requested mode (1 or 6) in any power state. 0x607D is stored but not enforced.
- Factory values are invented: 0x605A=2, 0x608F:01=4096, and so on. The identity values come from the profile comment.
- The drive takes a new setpoint without bit 5 only at standstill.

### 8. Not verified
- No hardware, and no EtherCrab bus.
- The short-image path: the logic is kept, but no rig test reaches it.
- The 4- and 8-axis variants beyond the count refusal.
- The real ECOMODUL's actual abort codes, default values, Quick Stop behaviour and velocity unit.
- Persistence of 0x2169 across a power cycle (only "accepted but not kept" is modelled).
- The light-lift machine logic itself, which was out of scope.

