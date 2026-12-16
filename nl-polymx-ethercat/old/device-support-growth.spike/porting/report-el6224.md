<!-- The porting agent's final report, as returned; model output, not reviewed line by line. -->

## EL6224 + ILR1040 port: report

The port is complete. `cargo test --offline --workspace --no-default-features` passes in my copy with no failures and no warnings. Nothing in the shared crates changed. The answer to the stress question is **yes, for a sensor whose process data is 5 bytes long; no for any other length**. The master's PDO mapping is fixed to the ILR1040's shape: 32 + 8 + 8 bits per port, the last byte being the status byte (section 6).

### 1. Ported (all paths under `/tmp/claude-1000/s/312215487008/scratchpad/spike-el6224/crates/`)

| File | Lines | What it holds |
|---|---|---|
| `ethercat-devices-beckhoff/src/el6224.rs` | 522 | **Master.** `El6224Factory::new().with_sensor(..)`; model name and port count read with `include_str!` from `el6224.toml`. **Public sensor trait** `IoLinkSensor`: `model`, `settings() -> PortSettings`, `unit() -> Option<&str>`, `decode(process_data, status) -> Measurement`, `simulated()`. Also `pd_bytes`, the layout, the population check, PRE-OP mapping and assignment writes (verbatim from 0.0.5), OP port-settings writes, decode, the per-port condition, and 6 ported unit tests. |
| `ethercat-devices-beckhoff/src/el6224_sim.rs` | 462 | `SimEl6224` and the trait `SimIoLinkSensor`. Models the object dictionary the start-up touches, the refusals (abort codes), the input image computed from the assignment and mappings, and the port state (operate / COMSTOP / disabled). Test hooks: `unplug`, `plug`, `refuse_write`, `sensor::<S>(port)`. |
| `ethercat-devices-beckhoff/src/lib.rs` | 9 | Only the `mod` and `pub use` lines added. |
| `ethercat-devices-micro-epsilon/Cargo.toml` | 16 | New crate. Depends on the beckhoff crate; testkit is a dev-dependency. |
| `ethercat-devices-micro-epsilon/src/ilr1040.rs` | 103 | `Ilr1040`: port settings and identity from `ilr1040.toml`, big-endian i32 decode, `decode_quality` verbatim. |
| `ethercat-devices-micro-epsilon/src/ilr1040_sim.rs` | 49 | `SimIlr1040` (`distance`, `status`). Identity and process data length come from the profile. |
| `ethercat-devices-micro-epsilon/src/lib.rs` | 7 | mod and pub use lines. |
| `ethercat-devices-micro-epsilon/tests/el6224_ilr1040.rs` | 459 | 22 integration tests, including a second sensor model `Probe` defined only in the test file. |
| `ethercat-devices-micro-epsilon/tests/machines/distance.toml` | 27 | EK1100, then the EL6224 with `sensor = "ILR1040"`, `sensors = 3`, and three signals with `port = N`. |

How the simulated master gets its sensors: the master factory calls `simulated()` on the sensor model named in the machine file. The master's crate names no sensor model. Per-port sensor models were not done; the decision taken (one model for all ports) stands.

### 2. Tests
Command: `CARGO_TARGET_DIR=/tmp/claude-1000/s/312215487008/scratchpad/target-el6224 cargo test --offline --workspace --no-default-features`. Exit code 0.

| Test binary | Passed |
|---|---|
| beckhoff unit tests | 6 |
| ls `tests/ix7nh.rs` | 26 |
| micro-epsilon `tests/el6224_ilr1040.rs` | 22 |
| port `tests/channels.rs` | 6 |
| realtime unit tests | 2 |
| realtime `tests/cycle.rs` | 24 |
| realtime `tests/no_alloc.rs` | 1 |
| realtime `tests/runtime.rs` | 5 |
| everything else (other unit tests, doctests) | 0 tests |

- Nothing failed.
- Not run: clippy, and the default `ethercrab` feature build (the brief excludes it).

The 22 integration tests cover:
- each port reads its own distance and quality;
- a port out of operation reads `None` while the others keep reading, then comes back, with its condition raised once and cleared once;
- all four quality levels;
- the bit-5 mask test;
- a negative distance;
- a failed exchange leaves value and `fresh_at` unchanged;
- each populated port gets the sensor's settings, and port 3 gets none;
- zero sensors: no writes, and the machine starts;
- a refused PRE-OP write (`0x1C13:03`) and a refused OP write (`0x8010:24`) each stop the start with a `StartError::Bus` naming position 1 and the object;
- refused before the bus is touched (`StartError::Config`, no SDO writes): more sensors than ports, a signal on an unpopulated port, two signals on one port, an unknown sensor model, an unknown key in the device table, an unknown key in a signal table;
- the test-defined `Probe` model reads on the master, and its unit reaches the description;
- a sensor reporting another identity reads `None`;
- a sensor whose process data length the port's PDO doesn't carry is refused at bind;
- a bit-wise length is refused at bind;
- no allocation over 400 periods with quality changes, unplug/plug and failed exchanges.

### 3. Mutation checks
Each mutation was applied with sed, the tests run, and the file restored; a final diff against a saved copy confirmed both files were back.

| Mutation | Tests that failed |
|---|---|
| M1: quality mask `0b11 << 2` changed to `11 << 2` | `a_status_byte_with_bit_5_set_still_decodes_its_quality` |
| M2: `0x1A00` written into every `0x1C13` slot (the old rig bug) | `each_populated_port_reads_its_own_sensors_distance_and_quality`, `a_negative_distance_reads_negative`, `a_port_out_of_operation_…`, `a_sensor_model_defined_outside_every_crate_reads_on_the_master` |
| M3: port status check removed | `a_port_out_of_operation_…`, `a_sensor_reporting_another_identity_reads_no_measurement` |
| M4: condition raised every period instead of on the edge | `a_port_out_of_operation_…` |
| M5: an allocation added in decode | `periods_with_…_dont_allocate` |
| M6: OP-moment write failure ignored | `a_port_settings_write_the_master_refuses_stops_the_start_naming_the_device` |

### 4. Changes outside my own files
None to `ethercat-port`, `ethercat-realtime`, `ethercat-testkit`, `ethercat-devices-ls`, or the beckhoff crate's `terminal.rs` and `Cargo.toml`.

- The workspace `Cargo.lock` gained an entry for the new crate.
- The beckhoff `lib.rs` gained only its mod and pub use lines.

Both diffs are in `/tmp/claude-1000/s/312215487008/scratchpad/diff-el6224.patch`; it holds no other changes.

### 5. Lost function
- **Change-only wake-up of subscribers** (`watch::send_if_modified` with `reading_changed`). The port publishes every period, so a consumer must poll and compare value, quality and validity itself. Carrying it would need per-target change notification in the port.
- **`QualityStats`** (per-quality tallies, reading count, longest insufficient run, `quality_stats(port)`). There is no channel for it. Carrying it would need per-target statistics in the state, or a diagnostics readout a device can fill. `Quality::index/label/all/COUNT` existed only for these stats and were dropped.
- **Rationed debug log of the raw input image** (every 100 cycles). No logging is allowed on the cycle path and there is no raw-image channel. Carrying it would need an on-demand snapshot of a device's last inputs through the port.
- **`cycle` and `acquired_mono_ms` per reading.** `Reading::fresh_at` gives the period of the exchange that carried the reading. It does **not** replace these for `distance_sensor_impl.rs`:
  - `State.at` is the time at the *start* of a period, not when the exchange returned.
  - The front end only sees the latest state, so it cannot look up the time of an earlier `fresh_at` period unless it keeps its own period-to-time record of every state it saw (states can be skipped).
  - Computing `age_ms` as (now − fresh_at) × nominal period is exactly the method the timestamp knowledge note (AT-05) records as disproven: it misses stalls and overruns.
  - Lost: a monotonic time of the exchange's return attached to the reading. That is what `acquired_mono_ms` and `age_ms` are built on.
- **Getters with no place:** `sensor_profile()` and `sensors()`. Which sensor model is on a port is not published, because `TargetInfo` has no model field. `get_measurment(idx)` by port index becomes lookup by target name; the mapping from gRPC sensor index to name is the front end's job.
- **Faithful replacement used:** the consumer's warn/info lines on a validity flip are replaced by per-port conditions `port_N_out_of_operation`, raised and cleared on the edge with the period, at `Source::Device(position)`.

### 6. Awkward fits
- **Sensor plug-in boundary.** The PRE-OP mapping (`0x6000:01` 32 bits, `:02` 8 bits, `:03` 8 bits) is the ILR1040's shape but lives in the master. I added a bind-time refusal when the sensor's length plus the status byte differs from the bytes the mapping carries. **This is a new check; 0.0.5 would misread silently.** `Probe` therefore had to use a 5-byte length.
- **Unit: the decision could not be followed.** No source states the ILR1040's unit: not the profile, not either driver, not the proto, client or docs. The trait returns `Option<&'static str>`, ILR1040 returns `None`, and only `Probe` declares one (`"um"`). The ILR1040's scaling byte (`0x6000:02`) is ignored by 0.0.5 and has no place in `Measurement` (i32, no scale).
- **Condition codes are `&'static str` with no parameter.** Per-port codes need a static table of 8, which brings back a port-count bound: the old `MAX_PORTS` storage bound (`a_master_wider_than_the_readings_array_is_refused`) becomes "more ports than condition codes".
- **`Factory::simulated` runs before `bind`.** `SimBus::new` and `Rig::prepared` call it first and panic if it fails. So the simulated master must build even from a table the bind refuses: `sensor` and `sensors` are read twice, strictly in `bind` and leniently in `simulated`.
- **`Quality` is the port's five-value enum,** identical to the ILR1040's. Another sensor's grading must be squeezed into it; `Probe` maps a 1-bit flag onto Good/Insufficient.
- **Mapping entries name `0x6000` for every port.** The driver writes `0x6000:01..03` into `0x1A01` and `0x1A02` too, yet reads each port's own sensor on the rig. This is unresolved and carried verbatim; the simulated master assumes each port's PDO carries that port's data.
- **Status check vs its comment.** The 0.0.5 comment says "lower nibble is 3", but the code compares the whole byte (`& 0xFF`). I kept the behaviour (0x0B, operate with invalid data, and any error nibble read `None`) and corrected the comment.
- **Whose byte the status byte is.** The driver says the master appends it, but calls its quality bits "the sensor's semantics", and the 5-byte length is described as 4 bytes of measurement plus 1 of scaling. The trait passes `(process_data, status)` separately so it does not decide.
- **Refused OP write: behaviour change.** 0.0.5 `op_init` `unwrap`s, so a refused port-settings write panicked. Now it is an `Err` that stops the start naming the device and the object. PRE-OP errors keep 0.0.5's message format.
- **Model check by name only.** `Factory::is` matches the name, as 0.0.5 does, because the profile has no product code. `Moment::BeforeSafeOp` is unused.
- **0.0.5 tests not ported, because their rule moved to lost function:** the acquisition-stamp test, the change-stream test, the quality-stats test and the four `reading_changed` tests.
- **0.0.5 tests not ported for other reasons:**
  - `a_port_the_master_does_not_have_reads_as_no_measurement`: there is no access by index any more; a signal on an unpopulated port is refused at bind instead.
  - `a_fresh_master_publishes_an_all_empty_image`: the initial value is `Measurement(None)` with `fresh_at: None`, which is not asserted separately.

### 7. Assumptions in the simulated devices
No EL6224 or ILR1040 manual is among the sources.

Read from the sources:
- port status low bits are the mode (0 disabled, 3 operate, 4 COMSTOP), 0x08 marks invalid process data, the high nibble holds errors (from `docs/DIAGNOSTIC_CODES.md`);
- `0x1A80` carries F100:01–04;
- the master checks the configured identity against the sensor's.

Assumed:
- **Port input object `0x60n0`:** sub 1 is the first 32 bits of process data, sub 2 the next 8, sub 3 the status byte (named after the driver's comments). It exists only for 5 bytes of process data.
- **PDOs:**
  - `0x1A0n` carries port n's data whichever `0x60k0` its entries name;
  - at most 3 entries per port PDO;
  - mapping and assignment entries are writable only while their count is 0 (`0x06010003`) and only in PRE-OP (`0x08000022`);
  - bad entries are refused with `0x06040041`, an invalid assignment or count with `0x06090030`, a wrong length with `0x06070010`, an unknown subindex with `0x06090011`;
  - at power-on `0x1C13` assigns `0x1A80` alone, each `0x1A0n` maps its own `0x60n0:01-03`, and no output PDO is assigned.
- **Port state:**
  - a port takes its settings when `0x80n0:28` is written: mode 3 with a matching sensor gives operate, otherwise COMSTOP; any other mode leaves it disabled;
  - unplugging gives COMSTOP and plugging back returns to operate;
  - a port out of operation keeps its last process data bytes in the image;
  - ports come up instantly at OP, with no IO-Link start-up delay.
- **Identity:** product code `0x18503052` and revision are unread values; nothing checks them.
- **ILR1040:** the scaling byte is sent as 0; the status byte is set by the test as a whole byte.

### 8. Not verified
- No hardware.
- None of the assumptions above.
- The ILR1040's unit.
- The real master's handling of `0x6000` entries in other ports' PDOs.
- Whether port-settings writes in OP restart the port on the real device.
- On hardware, the first periods after OP will probably raise and then clear `port_N_out_of_operation` while IO-Link starts; the simulation does not show this.
- clippy and the `ethercrab` feature build were not run.
