<!-- The porting agent's final report, as returned; model output, not reviewed line by line. -->

EK1960 port: report

The port is complete and `cargo test --offline --workspace --no-default-features` passes in my copy with no failures. I changed no shared code, so the diff file is empty. Clippy on the beckhoff crate (`--all-targets`) is clean.

## 1. Ported (all under `/tmp/claude-1000/s/312215487008/scratchpad/spike-ek1960/crates/ethercat-devices-beckhoff/`)
- `src/ek1960.rs`, 1044 lines (766 of code, then the unit tests):
  - `Ek1960Factory`. The model name is read from the profile's identity with `include_str!` of the absolute profile path, which makes it `"EK1960-0000"`. `is` compares the name the device reports.
  - Bind reads the `[[device]]` table (`inputs`, `outputs`, optional `stop_trigger`) and the signal tables (`channel`/`active_low`/`kind`, or `state`/`diag`/`at_stop`). Both use `deny_unknown_fields`.
  - Startup:
    - `PreOp`: reads 0x1C12/0x1C13 and the PDO mapping objects. Carried over verbatim: the entry catalogue, `locate`/`declared_field`/`layout`, `resolve_blocks`, and the mapping log lines (logged with `log::info!` at startup, which is off the cycle path).
    - `BeforeSafeOp`: takes the granted image sizes after checking they cover the mapped entries.
  - `decode`: standard inputs, block status, trigger edge (verbatim `TRIGGER_UNSEEN/LOW/HIGH`), the `at_stop` latch, and raise/clear of the `stop` condition.
  - `apply`: standard outputs only.
  - `encode`: `write_bits` into the 0xF788 field.
  - `EntryAddress` parsing is copied from 0.0.5 `machine.rs`.
  - The pure-function unit tests are ported.
- `src/ek1960_sim.rs`, 220 lines: `SimEk1960`.
  - Object dictionary: PDO assignment and mapping objects, plus 0x1008 and 0x1018:01.
  - Images are laid out bit by bit from the mapping, with padding.
  - Test API: `set_mapping`, `set_entry`, `set_input`, `set_block`, `output(channel)`, `sdo_reads()`.
  - The default project is the rig's safety program v5.
- `tests/ek1960.rs`, 544 lines: 31 integration tests on `Rig`, plus a test rule kind `output_needs_input`.
- `tests/machines/safety.toml`, 78 lines: EK1100, EK1960 (inputs 40, outputs 8, `stop_trigger`), EL2008, three inputs, two outputs, two live blocks, two `at_stop` blocks, and the gating rule.
- `src/lib.rs`: only the `mod`/`pub use` lines (`Ek1960Factory`, `STOP`, `SimEk1960`).
- `Cargo.toml`: added `log.workspace = true` and the dev-dependency on `ethercat-testkit`. `Cargo.lock` gained those two lines for this crate.

## 2. Tests
Command, run in the copy:
```
export CARGO_TARGET_DIR=/tmp/claude-1000/s/312215487008/scratchpad/target-ek1960
cargo test --offline --workspace --no-default-features
```

| Test binary | Passed |
|---|---|
| beckhoff lib unit tests | 21 |
| beckhoff `tests/ek1960.rs` | 31 |
| ls lib | 0 |
| `ix7nh` | 26 |
| port lib | 0 |
| `channels` | 6 |
| realtime lib | 2 |
| `cycle` | 24 |
| `no_alloc` | 1 |
| `runtime` | 5 |
| testkit lib | 0 |
| doc-tests | 0 |

The allocation test (`periods_with_a_stop_latch_commands_and_a_bus_failure_dont_allocate`) counts 0 allocations over 300 periods. Those periods include two stop latches, a command and bus failures.

Not ported: 0.0.5's `the_shipped_machine_file_takes_the_rigs_v5_mapping`. The real `config/machine.toml` is in the 0.0.5 format and cannot be loaded here.

## 3. Mutation checks (each restored afterwards; I checked with `cmp` that the file matched the original)
- **M1: the trigger ignores `active_low`.** `an_active_low_trigger_falls_when_its_bit_rises` failed.
- **M2: `at_stop` targets follow the live value every period.** 4 tests failed:
  - `a_falling_trigger_latches_..._raises_stop_once`
  - `a_trigger_low_from_the_first_exchange_records_no_stop`
  - `a_trigger_that_rises_or_stays_records_nothing`
  - `later_block_changes_do_not_alter_the_latched_values`
- **M3: `write_bits` ignores the bit offset.** `inputs_and_outputs_at_an_unaligned_bit_offset_read_and_write_their_own_bits` failed, and so did the unit test `bits_at_an_unaligned_offset_round_trip...`.
- **M4: the width check in `declared_field` is dropped.** Both `a_device_mapping_another_count_of_standard_{inputs,outputs}_stops_the_start_naming_the_device` failed, plus 3 unit tests.
- **M5: `stop` is raised in every low period.** 4 tests failed, including the allocation test (its edge count).
- **M6: the trigger channel is ignored.** This survived at first, because every test triggered on channel 0. I added `the_trigger_is_read_from_its_own_channel`, which then failed under M6.

## 4. Changes outside my own files
None. Nothing changed in `ethercat-port`, `ethercat-realtime`, `ethercat-testkit`, `ethercat-devices-ls` or `terminal.rs`. `/tmp/claude-1000/s/312215487008/scratchpad/diff-ek1960.patch` is therefore empty (0 bytes).

One copy of a value: `BECKHOFF = 0x2` is restated in `ek1960_sim.rs:19`. `terminal.rs` keeps its constant private and may not be changed. Urgency is low.

## 5. Lost function
**Stop record**
- **Sequence number:** no place for it. The `stop` condition has no payload, and counting raise events breaks when `events_lost > 0`.
- **The standard inputs of that cycle as one word:** not carried. A device-local option with no interface change: allow `at_stop = true` on channel signals, latched like the blocks. That matches 0.0.5's proto, which published these by signal name.
- **Cycle number:** only implicit. It is the `at_stop` targets' `fresh_at` and the condition event's `period`.
- **Acquisition time (`acquired_mono_ms`, `age_ms`):** no per-reading or per-event time. Only `State.at` exists, for the current period. A per-event time would need a new field on `Event::Condition`, which is not strictly additive for exhaustive matches.

**Other published surface**
- `input_value(EntryAddress)` for any mapped entry, and the whole input image watch: no target kind for a raw entry word. A small additive change would carry it: a read-only `TargetKind::Word` / `Value::Word(u64)`, with an `entry = "0xF100:01"` signal key.
- `input_entries`/`output_entries`: the `Description` has no per-device information. The entries are only in the startup log lines.
- Mapping lines: still logged at startup, but only to the process log, not through the port.
- Block change log lines: lost. Decode may not log, and the port has no change events for readings, so a client must diff successive `State`s.
- Watching the blocks only when they change: replaced by per-period publishing, so clients must diff.
- `DigitalIn::level(channel)` and the `u64` word watch for channels without a signal: unreadable. Only named signals have targets.
- `DigitalOut::set_masked`, an atomic write of several output channels: lost. Commands go to one target each. Two commands taken in the same period happen to leave in the same exchange, but nothing guarantees it.
- `state_name`: dropped, since it was only used by the log lines.
- Machine file checks dropped or changed:
  - "[safety] declares no blocks" is dropped: a `stop_trigger` without blocks is accepted, because the `stop` condition is still useful.
  - The trigger is optional.
  - Duplicate block entries are checked separately within the live blocks and within the `at_stop` blocks, because an `at_stop` signal repeats its block's entries by design.

## 6. Awkward fits
- **Image sizes:** the cycle requires `Device::image_sizes` to equal exactly what the ring mapped. The EK1960 only learns its layout at startup, and its sync manager carries bytes no entry claims (the rig's 16 bits of output padding). So the device adopts the granted sizes at `BeforeSafeOp`, after its own "covers the entries" check, which makes the cycle's equality check meaningless for this device.
- **`at_stop` freshness:** `fresh_at` is overloaded as the latch's period, and `None` stands for "no stop yet" (0.0.5's sequence 0). A client applying the general staleness rule (`fresh_at == period`) would show every `at_stop` reading as permanently stale.
- **Each block is written twice in the machine file:** once live, once `at_stop`, with the same entries.
- **`kind` as a selector:** the signal's `kind` key is a check-only field in the binder, but this device uses it to choose the direction (it compares it with `TargetKind::DigitalOut.name()`).
- **No payload on `stop`:** conditions are `&'static str` codes.
- **Stale block readings, the decided replacement:** while exchanges fail, the readings keep their old value and old `fresh_at`. This is a faithful replacement for 0.0.5's state 0 only for clients that honour `fresh_at` or `BusState.exchanging`. A client reading only `value` would see a stale RUN, which 0.0.5's requirement R5b ("never sees a stale one") forbade.
- **A stop during an outage:** a trigger that falls while exchanges fail is detected at the first good exchange and latches that cycle's blocks. This is the same as 0.0.5.
- **Rules cannot read blocks:** `View`/`Binder` have no accessor or handle for `SafetyBlock` readings, so a rule cannot gate on a block state. Reading an EK1960 input in a rule works, and gates an EL2008 output in the same period (tested).
- **Model names differ between crates:** the model name is the bus name `"EK1960-0000"`, whereas the terminals use `"EL2008"`. This follows the decision taken.

## 7. Assumptions in the simulated device
None of these is from the EK1960 manual, which documents no PDO objects.
- Every SDO write is refused with `ABORT_READ_ONLY`. The manual only says a change can put the controller in a permanent Fail-Stop; Fail-Stop is not modelled.
- The product code and revision are not documented and read 0.
- Object layout follows standard CoE (ETG.1000.6): assignment sub0 is a `u8` count and each sub N a `u16`; mapping sub0 is a `u8` count and each entry a `u32`.
- A subindex past the count is refused with 0x06090011.
- The sync manager image is all PDO bits, padding included, rounded up to whole bytes.
- An entry wider than 64 bits carries zeros. An unset entry reads 0.
- SAFE-OP is always accepted.
- The default project is the rig's v5 mapping, taken from the 0.0.5 driver's test comment quoting the rig's start-up log of 2026-12-09, including `F688:00`/`F788:00` as subindex 0.

## 8. Not verified
- No hardware.
- The EtherCrab bus (default feature) was not built.
- Whether the real ring grants the sync manager sizes including trailing padding.
- Whether the real device aborts writes, and with which code.
- Loading the real `machine.toml`.
- The text of the startup log lines is not asserted, apart from the ported unit test `the_log_shows_padding_as_padding`.
- Two scratch files I created outside the allowed paths (the PDF text dump and a mutation backup) have been deleted.
