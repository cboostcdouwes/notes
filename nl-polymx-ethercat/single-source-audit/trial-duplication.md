# Hand-copied facts in the trial (`split-architecture.draft/`)

Audit of 2026-12-28, on the user's question "how much duplication is present in the draft?", by the method of
`../single-source-interdependencies.md` (the audit of 0.0.5). Made by a subagent that only read; nothing was
built or changed. State of the trial: after the configuration was built, while the stop-detection keys were
being moved onto the axis's signal (no inconsistency from that move was seen).

C = certain (both places read), L = likely (from a grep). Paths are relative to
`split-architecture.draft/crates/` unless they start with `/`. Counts in tests are approximate.

## Summary

Far less than in 0.0.5, and of a different kind. The signal set, limits, interlocks, scales and the interface
version each have one source, and no test asserts a count of machine-file entries. What remains is mostly lists
inside the code, a few 0.0.5 values retyped in the translation tool, test constants that copy the test machine
files, and a stale `README.md` and `REPORT.md`. Part of the drop is only because the trial has no Python client,
no deployment files and no user documentation yet, and those held much of 0.0.5's duplication.

Findings (table rows): names 8, values 7, lists 9, logic 7, test data 8, documentation 6.

The five that hurt most when a copy is missed:

1. The translation tool retypes three values of 0.0.5: the sled's encoder output count, the heartbeat's quiet
   time and the period. Nothing compares them with their sources.
2. The port's enums and the proto's enums are joined by catch-all arms. A new kind, reason, refusal, state,
   feature or quantity compiles and is sent to clients as "unspecified".
3. The rule "where a move by a distance ends" is written three times.
4. `move_profile` has its own list of the commands that move an axis. A new one would get past the block's
   refusal after a failed change.
5. `polymx-demos/config/machine.toml` retypes the rig's positions and channels by hand. A rewiring would drive
   the wrong output.

## Counted for the final code only

Added on 2026-12-28 on the user's word: "make sure only the final code as it would be after the refactor is
counted". A re-sorting of the rows below by Claude, not a second reading of the code.

Not final, and left out of this count:

- The translation from 0.0.5's files: `translate` and everything in `polymx-machine/src/lib.rs` that only it
  uses, the binary `polymx-translate`, and the tests that compare with 0.0.5's configuration. It goes once
  PolyMX's machine file is kept by hand.
- `polymx-demos`, another session's demos.
- The trial's own leftovers: `README.md`, `REPORT.md`, `BRIEF.md`, `machines/demo.toml`.

| Kind | All rows | Final code only | What drops out |
|---|---|---|---|
| Names | 8 | 7, two of them smaller | Function block type names (only the translation wrote them again). Smaller: model names and machine-file keys, where the translation's copies go and `simulated_ring`'s stay |
| Values | 7 | 3 | The encoder output count, the quiet time and the period (translation); the priority's range (demos). Left: the torque's unit, a safety block's states, the unit `"inc"` twice |
| Lists | 9 | 9 | Nothing: all are in generic code |
| Logic | 7 | 6, one of them smaller | The log and start helpers copied in the demos. Smaller: a simulated device per position, two places where there were three |
| Test data | 8 | 6 | The translation's rules derived again; the path to 0.0.5's configuration |
| Documentation | 6 | 1 | The trial's README and REPORT, the old demo machine file. Left: the proto's comments |
| **Total** | **45** | **32** | |

Of the five that hurt most, two drop out (the translation's retyped values, the demos' machine file). Three
remain, all in generic code: the port's lists joined to the proto's by catch-all arms; the end of a move by a
distance worked out three times; `move_profile`'s own list of moving commands. Next after them: an axis's
parts listed in five places with the compiler guarding one; the homing methods' numbers in several lists; the
names of a function block's signals without constants.

Fixed on 2026-12-28, in the trial: the three in generic code and the two rows on homing methods. The port's
lists are held complete by a derive (the crate `strum`) and one array per enum whose values carry data, which
does not compile until a new kind is in it; a test walks them and fails when a value reaches the interface as
"unspecified". The end of a move by a distance is one function. `move_profile` asks the command. A driver
states only its own homing methods and which standard ones its drive has; what a method needs is decided from
the method.

### How much of the rest is in tests

Asked on 2026-12-28, for what is left of the 32 once the three in generic code and the two rows on homing
methods are fixed (27 rows). Sorted by Claude from the rows below.

| Where the copies are | Rows | Which |
|---|---|---|
| Only in tests | 9 | All six of *Test data*; the names `stop` and `out_of_operation`; the names of a block's signals; the hand list in the conversion's round-trip test |
| Partly in tests | 4 | `at_stop` and `quality` (one accessor each in PolyMX's crate, the rest test literals); a safety block's states (a proto comment and test constants); a simulated device per position (PolyMX's crate and a test helper) |
| In the server's code or its comments | 14 | Of weight: model names and machine-file keys in PolyMX's `simulated_ring`; the quantities of the file's `limits`; an axis's parts in five places; the order of the iX7NH's conditions; the refusal checks written per driver. Low: the names `halt_unconfirmed` and the ECOMODUL's inputs; the torque's unit; `"inc"` twice; the order of the cycle's own targets; a doc comment that lists the block types; the loader's period check; folding an axis's limits; the proto's comments |

## 1. Names stated more than once

Counts are of independent literals, outside tests / in tests.

| Fact | Source | Copies | Guard | Disposition |
|---|---|---|---|---|
| `at_stop` (C) | `AT_STOP`, `ethercat-devices-beckhoff/src/ek1960.rs:41` (private) | 2 outside tests: `polymx-machine/src/lib.rs:95`. Tests: about 10 in the `ek1960` tests | PolyMX's tests fail | Export the constant |
| `quality` (C) | `ethercat-devices-iolink/src/ilr1040.rs:47` | 2 outside tests: `polymx-machine/src/lib.rs:91`. Tests: `el6224_ilr1040.rs:26,606` | Tests | Export |
| `stop`, `out_of_operation` (L) | `ek1960.rs:37`, `el6224.rs:54` (private) | 1 outside tests each. Tests: `.stop` in `ek1960.rs:18` and `polymx-machine/tests/machine.rs:39`; `out_of_operation` 12 in the two `el6224_*` tests | Tests | Export |
| Model names (C) | `BUS_NAME` / `models()` | `"ECOMODUL"` twice in one file (`ecomodul/mod.rs:37,1692`); `"iX7NH"` `ix7nh/mod.rs:1532`; `polymx-machine/src/lib.rs:45-80` matches `"iX7NH"`, `"ECOMODUL"`, `"EK1960-0000"`, `"EL6224"`, and writes `"ILR1040"` (`:465`, source `ilr1040.rs:30`) and `"EK1100"` (`:412`, also `polymx-demos/src/lib.rs:38`) | `--check` test for names in the file; a `match` arm that falls to a plain terminal has none | Use `models()` or a public constant |
| `halt_unconfirmed`; the ECOMODUL's input names (L) | `ix7nh/mod.rs:347`; `ecomodul/mod.rs:218-220` | 1 and 2 outside tests (`:266-268`, matching the field names) | None for the error text | Low |
| A block's signals: `heartbeat`, `alive`, `failed`, `at_N`, `speed_N`, `count` (C) | `format!` in `ethercat-realtime/src/functions/utility.rs:165-180,496-497`; no constant | 1 outside tests each. Tests: `heartbeat`/`alive` in 3 files each; `at_N`/`speed_N` in `ix7nh.rs`, `ecomodul.rs`, `polymx-machine/tests/machine.rs:362` | Tests fail | Public constants, as `axis_part` |
| Function block type names (C) | `ethercat-machine-file/src/lib.rs:267-280` | `mutually_exclusive`, `move_profile`, `fallback` again in `polymx-machine/src/lib.rs:281,289,328` | `--check` test | Constants |
| Machine-file key names (C) | The serde fields of the loader and the factories | Written again as literals by the translation tool (`polymx-machine/src/lib.rs`, throughout), read again by `simulated_ring` (`:45-80`) | Unknown keys are refused, plus the `--check` test; `simulated_ring` fails at run | Acceptable for a translation tool |

One constant and no independent literal outside tests: `axis_part::*`, `bus_target::*`, `axis_condition::*`,
the version's metadata key (restated in a proto comment), `Sled`, `Light1`/`Light2`, `SledProfile`,
`Supervision`.

## 2. Values stated more than once

| Fact | Source | Copies | Guard | Disposition |
|---|---|---|---|---|
| The sled's encoder output count (C) | `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/ix7nh.toml:59` | `polymx-machine/src/lib.rs:122` | None | Read it, or state it in the machine file kept by hand |
| The heartbeat's quiet time (C) | 0.0.5's `server/lib/src/sessions.rs:7` (`DEFAULT_LEASE`) | `polymx-machine/src/lib.rs:42` | None | Same |
| The period (C) | 0.0.5's `server/src/main.rs:195` | `polymx-machine/src/lib.rs:38` | None | Same |
| The priority's range (C) | `ethercat-server/src/arguments.rs:40` region | `polymx-demos/src/console.rs:25` usage text, `polymx-demos/README.md` | None; the demos' parser does not hold to it | Demos only |
| The torque's unit, 0.1 % of rated (C) | `TORQUE_UNIT`, `ethercat-realtime/src/start/mod.rs:482` | 9 lines in `.rs` and `.proto`, mostly comments; a division in `ecomodul/mod.rs`, `current()` | None | Low: a fixed unit of the drive profile |
| A safety block's states 0 to 6 (C) | `ethercat-port/src/types.rs:238` (a comment, no enum) | `machine.proto:160`; test constants in the `ek1960` tests | None | Make it an enum |
| Queue sizes, client limits, probe and end times, the address, deadlines | One definition each | None found | | |

The interface version is only in `proto/INTERFACE_VERSION`. The unit `"inc"` is twice in
`ecomodul/mod.rs:1556,1735` (L, low).

Simulated devices are not counted: by design each is a second statement written from the manual. They import a
few constants of their driver (`BUS_NAME`, `PORTS`, `IO_LINK_MODE`, `SETTINGS`, `STATUS_OCTET`), so those are
not independent statements.

## 3. Lists that must agree

| Fact | Source | Copies | Guard | Disposition |
|---|---|---|---|---|
| Target kinds, features, quantities, states, reasons, refusals (C) | `ethercat-port/src/types.rs` | `machine.proto`; `ethercat-grpc/src/convert.rs:68-210` | The enums are `non_exhaustive`, so the conversion has catch-all arms (`:77,86,97,133,190,209`); no test found | A test over all variants, or drop `non_exhaustive` |
| Axis commands, directions (C) | `types.rs` | `convert.rs` both ways, both drivers | The compiler (exhaustive); the round-trip test `convert.rs:275-290` lists the 11 by hand | Fine except the hand list |
| The quantities of the file's `limits` (C) | `types.rs`, `Quantity` | `ethercat-machine-file/src/lib.rs:455-484` | None | Add to the variant test |
| Axis parts (C) | `axis_part`, `types.rs:530-560` | The `AxisParts` struct and its builder (`start/config.rs`), an array in `cycle/io.rs` `split_axes`, the unit and conversion list in `start/mod.rs`, `OfParts` (`conversion/axis.rs`), the names in a proto comment | The compiler for the builder only | One table of part, kind, unit, value |
| The order of the iX7NH's conditions (C) | `CONDITIONS`, `ix7nh/mod.rs:343` | Index constants `:336-342` | Tests | An enum |
| The order of the cycle's own targets (C) | `CYCLES_OWN`, `start/config.rs:95` | Indexes `:90-93` | The array's length; tests | Low |
| Homing method numbers (C) | `ix7nh::homing_number` `:91`, `ecomodul::homing_number` `:165` | `HOMING_METHODS` `:86`, `homes_on_stopper` `:116`, `uses_end_stop` `:200`, `uses_zero_speed` `:195` | Tests, partly (L) | Derive from the method's variant |
| The named homing methods (C) | The `HomingMethod` enum | `named_homing_methods()`, `cia402.rs:109` | None for a new variant: it reads back as drive-specific | A test, or derive |
| Function block types (C) | `every_machines()`, `ethercat-machine-file/src/lib.rs:267-290` | Its doc comment `:262-264`; the functions in `utility.rs` | None for the comment | Drop the names from the comment |

Device models between the factories and the machine files are guarded at the start: an unknown model is
reported.

## 4. Logic written twice

| Rule | Places | Guard | Disposition |
|---|---|---|---|
| Where a move by a distance ends (C) | `cycle/io.rs:133`, `conversion/axis.rs:171`, `functions/utility.rs:381` | Tests of the first two | One function |
| Which commands move an axis (C) | `utility.rs:364`, a `matches!` | `AxisCommand::feature()`, `types.rs:378`, says it already | Use `feature().is_some()` |
| The refusal checks for home, move, follow, hold (C) | `ix7nh/mod.rs` `home`/`accept_move`/`follow`/`hold`; `ecomodul/mod.rs` `home`/`ready`/`hold` | Partly by the testkit's `axis_rules`, which covers moves only | A shared readiness check in `interface.rs` |
| `PrintedLog` and `start_on_interface` (C) | `ethercat-server/src/running.rs:48-82`; `polymx-demos/src/console.rs:98-148` | None | The demos reuse the server's |
| A simulated device per declared position (C) | `polymx-machine/src/lib.rs:45`, `polymx-demos/src/lib.rs:34`, `ethercat-machine-file/tests/common/mod.rs:47` | None | Low |
| A period above 0 (C) | `ethercat-machine-file/src/lib.rs:500`, `start/config.rs:141` | Tests | The loader's check is redundant |
| Folding an axis's limits of one quantity (C) | 3 times in `start/mod.rs` | Tests | A helper |

## 5. Test data that restates configuration

| Fact | Source | Copies | Guard | Disposition |
|---|---|---|---|---|
| Safety entries and channels (C) | `ethercat-devices-beckhoff/tests/machines/safety.toml` | `tests/ek1960.rs`: `S11`, `LIGHT_CURTAIN`, `TRIGGER`, `LOCK_FAULT`, `ACK` | The test fails | Read from the file |
| Signal names and positions (C) | The test machine files | `el6224_ilr1040.rs` `SIGNALS`, `MASTER`; `ix7nh.rs` `DOOR`, `DRIVE`; `ecomodul.rs` `LIGHT`, `MODULE` | Tests fail | Derive |
| The door block's entry (C) | 0.0.5's `config/machine.toml:630-632` | `polymx-machine/tests/machine.rs:483` | The test fails | Look it up in the translated file |
| The `Start` signal's wiring as a text to replace (C) | The translated file | `machine.rs:514` | An assertion catches it | Edit the parsed table |
| The ILR1040's quality shift (C) | `ilr1040.rs:22` | `machine.rs:426`, `el6224_ilr1040.rs:100` | Tests | These act as the simulated device's second statement; low |
| The translation's rules derived again (C) | `translate()` | `machine.rs`: `supervised_in_0_0_5`, the scale and limit tests, and one test that only checks a name agrees | | Keep the behaviour tests; drop the name one |
| The slide's setup in code and in a file (C) | `ix7nh.rs`, `slide_setup(1)` | `with_setup()` | The test compares the two: it tests that file and code are equivalent | Keep |
| The absolute path to 0.0.5's configuration (C) | | 3: `polymx-machine/tests/{machine.rs:26,server.rs:15}`, `ethercat-bus-recorder/tests/polymx.rs:20` | Tests fail | One constant or an environment variable |

Outside tests: `polymx-demos/config/machine.toml` retypes the rig's positions and channels, as its own header
says. The ring check catches a wrong model; nothing catches a wrong channel.

## 6. Documentation

| Fact | Where | State | Disposition |
|---|---|---|---|
| Test counts and result lines per binary | `REPORT.md`, top table | Copies; crate names in it no longer exist | Drop |
| Signatures and behaviour of the calls | `REPORT.md`, "The calls a machine's code uses", "Choices of my own" | Stale | Drop, or mark as a dated record |
| Device crates parse profile files | `REPORT.md`, "Did not fit" 1 | Stale | Same |
| The module list | `README.md`, "Where to read" | Stale: names a file that is gone, and two function blocks where there are four | Point to `lib.rs` |
| `machines/demo.toml` | Its header and `[rule.*]` | The old format; names a binary that is a library now | Delete or convert (the owner's call) |
| Proto comments list the axis parts, the safety states, the metadata key | `machine.proto` | Copies of `types.rs` and `service.rs:20` | Accept for an interface file, or name the source |

## Against the audit of 0.0.5, section by section

| Section of `single-source-interdependencies.md` | In the trial |
|---|---|
| 1.1 Signal set | Gone: the machine file only. One copy left: the demos' `machine.toml` |
| 1.2 Entry counts | Gone |
| 1.3 Ring layout | Gone from documents and `main`; moved to the demos' `machine.toml` |
| 1.4 Simulated against physical file | Gone: the simulation is built from the one file |
| 1.5 Interlocks | Gone: function blocks of the file |
| 2 Terminal models | Moved: the profiles are a table in `terminal.rs` and the drivers; no copies in documents |
| 3.1 Sled envelope | Gone: stated on the signal and served by `Describe` |
| 3.2 Light-lift configuration | Gone (translated) |
| 4.1 API version | Gone: one file |
| 4.2 Package version | Not examined beyond the trial's `Cargo.toml` files; no Docker or compose copies exist |
| 4.3 Toolchain pins | None found: no Dockerfiles or CI in the trial |
| 5 Deployment defaults | Gone, except the lease's time, which moved to PolyMX's quiet time |
| 6 Server constants in client and documents | Gone with the client; enum numbers now live in the proto and `convert.rs` |
| 7 Test infrastructure | Mostly gone (the testkit); small: the configuration path three times, a second rig in `ethercat-machine-file/tests/common/mod.rs` |
| 8 Document indexes | Gone |
| 9 Agreement tests | Nearly gone; the translation tests and one name test remain |

Not covered in depth: the sources of `ethercat-bus-recorder` and `ethercat-frontend` (grep only), the simulated
devices' files, and most of the large test files.
