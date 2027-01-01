# Simplifications of `split-architecture.draft` (2026-12-30, 11:01 to 13:02)

Built as prototypes in scratch copies; the draft is unchanged and nothing is decided. All idea names and new type names are provisional.

**Copies:** `~/.cache/split-draft-ideas/`. `base` is the draft of this morning. `all-10` has every idea below, except the ones marked "not in all-10", the crate for 0.0.5's interface and the test ideas. Compare with `diff -r base/crates all-10/crates`, or one idea with the copy named in its row; each copy builds on the one of the row or area before it.
**Details per area:** `~/.cache/split-draft-ideas/out/{devices,front,axis,machine,tests}.md`, with code before and after.

## Verdict

- **About a quarter of the code can go without the server losing a feature:** 24 570 → 17 602 lines. With the same formatting on both it is 25 %, not 28 %. The demos, the panel and the recorder do lose some; the tables say which.
- **What moves the machine shrinks by a third:** drivers, cycle, function blocks and bus, 7 191 → 4 908 lines.
- **The largest gain for review is one axis state machine** instead of one per drive (drivers and shared axis code 2 975 → 1 770). It is also the largest risk: it has only run on simulated drives.
- **The first pull request stands on its own.** Core and 0.0.5's interface build and pass their 863 tests without the new interface present (copy `pr-1`): 14 150 lines, against 18 286 for the same part today.
- **The draft itself grew today** by 834 lines of code and 1 069 of tests (logging, setting the ring up again). Only two ideas below save more than that, so freezing its scope before the review matters as much as any of them.
- Everything ran on simulated devices only: no bench, rig or real drive.

## What it adds up to

| | base | all-10 | |
|---|---:|---:|---:|
| Code lines, as written | 24 570 | 17 602 | −28 % |
| Code lines, both formatted alike | 26 652 | 20 054 | **−25 %** |
| Test lines, as written | 24 089 | 19 262 | −20 % |
| Comment lines | 5 015 | 3 967 | −21 % |
| Structs, enums and traits | 383 | 299 | −84 |
| Functions | 1 456 | 1 181 | −275 |
| Longest function, lines | 365 | 95 | |
| Tests passed / failed / ignored | 1194 / 0 / 4 | 960 / 0 / 1 | |
| Clippy warnings | 48 | 25 | |

The Python client's 10 tests pass against `all-10` too. Twelve runs of its whole suite gave one failure, in a new axis rule: the test estimated the drive's scale from a position rounded to whole mm. With the exact scale it passes 2 000 random sequences on both drives.

By how closely it has to be read (code lines):

| | base | all-10 |
|---|---:|---:|
| Drivers | 4 654 | 2 798 |
| Cycle, function blocks, bus, threads | 2 537 | 2 110 |
| Start, machine file, PolyMX's own | 3 947 | 2 891 |
| Port, front end, gRPC | 2 526 | 2 158 |
| 0.0.5's interface | 2 475 | 2 416 |
| Simulated devices | 2 647 | 1 883 |
| Panel, recorder, demos, test kit, Python | 5 784 | 3 346 |

What a new device costs, in code lines:

| | base | all-10 |
|---|---|---|
| Digital terminal of a known shape | 6 | 1 |
| Analog terminal with status bits | does not fit the table | 8 |
| IO-Link sensor, with its simulation | 86 | about 20 |
| CiA 402 drive | 983 and 1 125 today | at least 95, plus 104 simulated |
| Second machine with a lift of two axes | about 240 of Rust | 3 lines of TOML |

## Ideas, in the order I would take them

"Lines" is code / test. "Cost" is what gets worse or behaves differently. "Conflicts" are places to merge by hand when only this idea goes into the draft of 12:32; where an idea builds on an earlier one, some of them disappear once that one is in.

### Take: little against them

Approved by the user on 2026-12-30: take all of these. The others are still open.

| Idea | What is unified or gone | Lines | Cost | Copy | Conflicts |
|---|---|---|---|---|---:|
| **One record per target** | About 15 parallel lists indexed by target become one record | −405 / −23 | | `core-records` | 34 |
| **Threads inherit their priority** | The start no longer reads the priorities of threads from `/proc` | −135 / −233 | Check on the rig with its real privileges | `core-threads` | 5 |
| **One CoE module** | Reading, writing and mapping of objects once, for four drivers and their simulated devices | −479 / −16 | Two simulated abort codes became less specific; put those back | `devices-1-coe` | 23 |
| **One way to say where a value sits in process data** | Seven types and eleven functions of the EK1960; its driver 563 → 282 | −214 / −200 | Slower bit by bit, not measured on the cycle. It is the safety terminal: review apart, start on the bench | `devices-2-places` | 7 |
| **A narrower driver interface** | What only axes need moves out of `device.rs` (287 → 159 to read for a terminal) | −48 / −16 | Two ways to give outputs | `devices-4-interface` | 22 |
| **A call has an answer, a follow has readings** | One mailbox with both mixed, which every user filtered by id | −169 / −134 | | `front-calls` | 7 |
| **One simulated CiA 402 drive** | Two simulated drives share all but their object tables | −349 / 0 | A misreading of CiA 402 would now be in both | `axis-1-sim` | 9 |
| **Demos on the normal server** | The demos' own console, arguments and logging | part of −484 | No typed commands or simulated inputs; README not updated | `machine-5-servers-from-files` | 5 |
| **Smaller core ones** | `Control` and `Timing` as types; reading a number where a level is meant is a compile error; one device access for start and running | −102 / −23 | | `core-control`, `core-handles`, `core-bus` | 12, 12, 11 |

### Take after your decision

Approved by the user on 2026-12-30. For the recorder in place of the idea below: the recording of the drives and its replay stay, in
a crate and a third pull request of their own, because they help to write simulated devices for new hardware. The recording of the ring and
its comparison go once the simulated and the real ring no longer need comparing.
- The panel passes gRPC on as JSON: the heartbeat a page toggles has to stop when that page hangs. The copy goes on toggling.
- Machine file read directly: accepted, with its change of the file format.
- One axis state machine: after the comparison with the machine's recording.
- A device is a table: the simulated device has the device's exact behavior and the driver the handling, each its own
  responsibility. They share only the layout of the process data. The copy does not meet this yet: its simulated profile sensor no longer
  switches its channel off when the control signal says so. That comes back before merging.

| Idea | What is unified or gone | Lines | Decision it reopens, and cost | Copy | Conflicts |
|---|---|---|---|---|---:|
| **One axis state machine, a drive is data** | Five overlapping state machines become one; steps of a move 11 + 8 → 5; iX7NH 983 → 271, ECOMODUL 1 125 → 320 | about −1 200 / −1 340 | "Work on two devices does not meet in the same code": a fix for one drive now runs in both. Stop, Halt and homing go out differently. **First compare it with the verified driver**, see below | `axis-2-driver` | 22 |
| **One set of axis rules, run on every drive** | 103 tests become 39 rules run on each drive; needs the two above | 0 / −594 | None. Of 30 deliberate faults it finds 23, the old integration tests 19 | `axis-3-rules` | 32 |
| **Refusals and states carry their own words** | Nine proto enums and four tables of sentences | −429 / −123 | 0.0.5's clients see other refusal texts, the same status codes. Proto carries strings, so a misspelt word compiles | `front-words` | 3 |
| **The panel passes gRPC on as JSON** | Its Rust 1 684 → 242 | −788 / −492 | The page's own logic has no tests | `front-panel` | 10 |
| **A device is a table, its simulated twin follows from it** | Four IO-Link traits, the terminals' shapes | −425 / −125 | "A simulated device is written from the manual, not from the driver": hand-written bytes from the manual must be the independent check | `devices-3-tables` | 6 |
| **One kind of number** | Whole and decimal numbers are one value | −128 / −27 | "Values are whole or with decimals" | `core-number` | 18 |
| **Conditions and codes are numbers with names** | Five kinds of value → three; safety block states included | −87 / −47 | How states look in the new interface | `core-codes` | 14 |
| **Machine file read directly** | Its second set of structs | −235 / −15 | File format accepted 2026-12-28: `scale = { unit, device, units }`, fallback as `set` / `hold` / `stop`. Errors per table one at a time | `core-file` | 17 |
| **Drop the translation of 0.0.5's configuration** | The translator, its program, 768 lines of old configuration | −458 / −208 | "The full machine's file is still translated"; a later change in 0.0.5's files is copied by hand | `machine-1-file-by-hand` | 3 for both |
| **Small recorder, `diff` compares** | Its own format and comparison; 1 126 → 188 | −938 / −1 002 | Fewer comparisons. Alternative: keep it and leave it out of the review, no server crate uses it | `machine-1-file-by-hand` | 3 for both |
| **Several axes as one, stated in the file** | PolyMX's `light_lift.rs` | −24 / −113 | "No generic code reads the abstraction table". Stays above the port | `machine-3-axis-group` | 8 |

### Found last

- **0.0.5's interface in a crate of its own:** approved by the user on 2026-12-30.
- **The simulated drives use the shared object dictionary:** approved by the user on 2026-12-30 on two conditions. Only simulated devices use the dictionary, but driver and simulated device
  share how a number, a mapping entry and (EK1960) a place in the process data are written. So:
  1. A simulated device can override each refusal of the standard with what its manual or a measurement says. The copy `axis-coe` cannot yet for all of them.
  2. Each simulated drive answers the recorded start-up as the machine's drive did, in a test that uses no shared code. Built on the draft:
     [patch](split-architecture.evidence/simulated-drives-answer-the-recorded-start-up.patch). It found that the real iX7NH refuses a write to 0x1C33:01 (read-only), which
     the simulated one took; repaired in the patch. It covers only what the server asks at its start.
- **A level is inverted or not:** replaced by one `Conversion<T>`, see below the table.

| Idea | What is unified or gone | Lines | Cost | Copy | Conflicts |
|---|---|---|---|---|---:|
| **A level is inverted or not** | The trait for conversions a machine writes itself. A pure function from level to level can only pass it on or invert it (the rest are constants), so a flag says all of it. `invert`, `scale` and `scale_axis` replace the generic `convert`, like `limit` and `limit_axis` | −54 / 0 | "A level takes `Inverted`, or one the machine writes itself" (`server-architecture.md`) | `core-levels` | 18 |
| **The simulated drives use the shared object dictionary** | The CoE module and the simulated CiA 402 drive were built apart, so together they still had two dictionaries, two sets of typed reads and writes, and two checks of a mapping | −89 / 0 | A mapping can no longer be changed after PRE-OP in the simulation, as on a device | `axis-coe` | 7 |
| **0.0.5's interface in a crate of its own** | PolyMX's own Rust 2 476 → 28 lines; the crate has 2 447. It can be reviewed by its tests and the call map, and deleted whole once 0.0.5's clients are gone | 0 / 0 | One crate more. Not in all-10 | `crate-of-0.0.5` | 23 |

**Requirement from the user (2026-12-30), on "A level is inverted or not":** custom conversions stay possible, "as for instance the light bars may need a
calibration curve and a mapping for 0->100%, 1000->35%". Neither the draft nor `core-levels` can do this for a number: a scale is a ratio without an
offset, and only a level takes a conversion the machine writes. In place of the idea, on the user's word a prototype
of one `Conversion<T>` for levels (`bool`) and numbers (`f64`): `Inverted`, `Scale`, `Points` (straight between points, only rising or only falling), or one the
machine writes. An axis takes only a `Scale`, because with a curve one speed would be another motor speed at each position. The user's numbers were
only an example: a light bar takes 0 to 10 V, so 0 to the highest count of the analog output, and is
fully bright at 0 V and at 35 % at 10 V. In the draft, as in 0.0.5, the lights' percentage is one of the voltage: 100 % is the dimmest. With the points it becomes the
brightness, and 0.0.5's layer has to keep giving its per-mille as a share of the voltage. The lights need no fallback: they are not `supervised` in 0.0.5's file, so its `fallback = 1000` is never used and the draft has none. The user (2026-12-30): full brightness when control is
lost "causes no issues", "no special value needed". It is built on the draft once "One kind of number" is merged.

### Before the review

Decided by the user on 2026-12-30: provisional names are settled during the review; the version number of `machine.proto` is not raised; the five missing driver tests, the
simulated lights that keep their homing and the two library replacements are taken (patches in the [evidence](split-architecture.evidence/)). Two tests counted on a light that moves at once
after its homing; they make a first move now. Not taken: running the axis and Beckhoff tests without the features
they use. `limit` and `limit_as` are one method now
([patch](split-architecture.evidence/one-limit-method.patch)). `Limits` stays: the standard ranges cannot be intersected in stable Rust, and there only for types with a total order,
which `f64` is not. Open: the section on tests.

### Maybe

Decided by the user on 2026-12-30:
- **Take:** one log task for dropped changes and missed deadlines; the stock server that runs any machine file, now and not later: "a good quick way to start with a machine and a good example of the generic
  nature of the design" (PolyMX keeps a program of its own while it serves 0.0.5's clients); `move_profile` as a sequence, before the review.
- **`move_profile` as a sequence is built on the present draft:** [patch](split-architecture.evidence/speed-changes-of-a-move-as-a-sequence.patch), 51 lines fewer. The prototype had lost the refusal of a move
  whose change was rejected; it is back. One difference: after a hold, an axis that passes several changes before its drive takes the resumed move goes on at the last one, where the draft could end in `failed`.
- **Drop:** the mailbox thread that polls; whole periods ("not only because of the multiple changes but also because the pump thread is not hard realtime"); a scale attached by name; the display group in the port.

| Idea | Lines | Why only maybe | Copy |
|---|---|---|---|
| Dropped changes and missed deadlines logged by one task, as counts that grew | −12 / −19 | Small. Built on the draft of 12:32, so it goes in without conflicts. Not in all-10. The log's other two tasks do different work and are better left apart | `one-log-of-counts` |
| Mailbox thread polls its two queues | −74 / −22 | Up to 2 ms extra wait, 500 wake-ups per second. Today's draft restores the ring in this thread, so it needs a new design | `core-mailbox` |
| `move_profile` as a sequence | −80 / 0 | Shorter and reads in order, but a rewrite of code already reviewed | `core-profile`, `core-sequence` |
| Stock server that runs any machine file | in the demos' −484 | PolyMX would need no Rust of its own once 0.0.5's clients are gone; every machine then carries every driver | `machine-5-servers-from-files` |
| The port publishes whole periods, no separate changes | −83 / −132 | Gives up several changes of one target in a period, which you asked to keep possible. Since today the log also relies on them, to tell a condition that lasts one period: now closer to a no. Not in all-10 | `front-periods` |
| Scale attached by name | −104 / −2 | A scale on a level becomes an error at the start instead of when compiling. Not in all-10 | `devices-5-scale` |
| Display group as a field of a target | −59 / −143 | Port carries a word only displays use. Not in all-10 | `machine-7-group-in-description` |

### What the ideas change in `machine.proto` and `ethercat-port`

The user takes these up with the split session before the merge (2026-12-30). The rule that a change to these two is put to the user before
it is built does not hold for the copies here, which the user asked for. Measured from the copies. Every idea not listed changes neither.

| Idea | `machine.proto` | `ethercat-port` | Size of the interface |
|---|---|---|---|
| **Refusals and states carry their own words** | The enums become strings: kinds, features, quantities, states, directions, reasons. `Command` answers with one `Outcome` (period, rejection) in place of `Outcomes`; `Refusal`, `NotGiven` and the two enums of refusals go. `ObjectReply` and `RegisterReply` become `DeviceReply` | Every refusal has its sentence; `Reason::word` and `Reason::function` are new; `ONE_OF_EACH` goes for two types | Much smaller, but a client's compiler no longer knows the words. **The largest change** |
| **One kind of number** | `Kind` loses `DECIMAL`; `Decimal` becomes `Number`, the whole `number` goes | `Value::Decimal` and the whole `Number(i32)` become `Number(Option<f64>)`; `Value::whole` and `counts` new, `decimal` gone; `TargetInfo::measured` new, as the kind no longer tells what a measurement is | Smaller, one field more |
| **Conditions and codes are numbers with names** | `SafetyBlock`, `BlockState` and their kind go; `FaultCode` becomes `Code` | `Value::SafetyBlock`, `BlockStatus`, `BlockState` go; `fault_codes` becomes `codes`, `fault` becomes `meaning_of` | Smaller |
| **A call has an answer, a follow has readings** | None | `Updates::wait_at_most` and `Waited` go | Smaller |
| **One record per target** | None | `TargetInfo::new`, for a target of the server itself | One function more; can be left out |
| **Machine file read directly** | None | `Quantity` and `Limits` can be read from a file (only with the feature `machine-file`) | No new names |
| Maybe: mailbox thread polls its two queues | None | `MailboxEnd` and `MailboxWake` go | Smaller |
| Maybe: the port publishes whole periods | None | `Event` and `Events` go; `Update` holds the state and the outcomes | Smaller, with the loss named above |
| Maybe: display group as a field of a target | None | `display_group` in the description, and a function beside it | Larger |

### Tried, not worth it

- 0.0.5's interface as a table: −37 of 1 922 lines, because it is mostly sessions, diagnostics and different message types. Its own crate (above) does more.
- A text notation for test scenarios: longer in total. Rules checked in every period of every test: found nothing extra.
- Deriving drivers from Beckhoff's ESI files: rows are 1 to 8 lines, a generator costs more.
- Loss of control shown as targets; one queue for the devices' and the clients' object requests; `Input` and `Output` as one type: no net gain in the core.

## Tests

Separate stack, **not in all-10**: 24 089 → 22 367 test lines on the base, 1 198 → 1 141 tests (`tests-less`; +83 lines in the test kit).

| Idea | Test lines | Verdict |
|---|---:|---|
| One `Rig`, which checks every period of every test for allocation | −554 | Do: also a stronger check |
| `cycle.rs` rewritten with rows per refusal | −704 | Do: finds the same 326 deliberate faults |
| One way to start a running machine | −258 | Do: gives one place for time limits |
| Drop tests of blocks that only the test contains | −206 | Do |

The generic tests are strong: 443 of 502 deliberate faults were found, half of those by 20 tests or more. So for the generic code, reading test names and the evidence is enough; for the drivers, gRPC and panel that evidence does not exist yet.

### Tests combined into described systems (2026-12-30)

Tools, on the user's question (2026-12-31): `rstest` for what is a table (one named test per row, a new dependency for tests only), `proptest` for sequences of events (in the draft already), both together where `rstest` names the
drive and `proptest` makes the events (tried in a small project). The user (2026-12-31): rebuild the axis with both, and try `proptest-state-machine` too. The copies are to be moved to the draft once the three kinds of values are merged.

For the whole draft: which tests become one described system with checked properties. Built in scratch copies on the draft of 18:50, nothing merged; the user decides per row.
Details, code and fault tables: [drives](split-architecture.evidence/tests-as-systems/props-axis.md), [cycle](split-architecture.evidence/tests-as-systems/props-cycle.md),
[clients](split-architecture.evidence/tests-as-systems/props-clients.md), [terminals and machine](split-architecture.evidence/tests-as-systems/props-devices.md).

| System | Tests before → after | Deliberate faults found, old → new | Verdict |
|---|---|---|---|
| The axis as one state machine: a table of 16 situations × commands, a model of 40 lines, on both drives | 66 → 3 rules, on each drive | 32 → 37 of 37 (one of them by a test that stays) | Do |
| Control of the machine and its loss, one random history checked every period | 26 → 1 | with the next row 39 → 43 of 43 | Do |
| A group of commands; the interlock and guard of the clamp; the queues of the port | 19 → 3 | see above | Do |
| An IO-Link port and its sensor; the EK1960's signals and stop latch | 39 → 3 | 31 → 31 of 33 | Do |
| What a client that follows targets is told, without threads or a clock | 14 → 1 | with the next row 32 → 38 of 40 | Do |
| What comes of a call's commands | 19 → 1 | see above | Don't: the model is as hard to read as the code; run the 19 without threads instead |
| Every value has its own name on the wire | 1 → 1 | 0 → 9 of 9 wrong translations | Do |

**The "Do" rows are accepted (user, 2026-12-31)** and moved to the present draft, with the three gaps of the drivers, as four patches: [homing, rates and models](split-architecture.evidence/homing-rates-and-models.patch), then
[control and queues](split-architecture.evidence/described-control-and-queues.patch), [IO-Link and safety controller](split-architecture.evidence/described-iolink-and-safety-controller.patch),
[followers and names on the wire](split-architecture.evidence/described-followers-and-wire-names.patch). With all four: 1159 tests pass where the draft had 1251; 71 of 72 deliberate faults found, and the last changes nothing.

Not built, worth doing: `fallback` as a state model (11 tests), the times of the cycle (10), what stops a start (about 25), the light lift as a table (6), supervision of every output (3), the limits of the sensor
profile (6), the four debugging calls (6). To delete: 4 tests in `machine.rs` that repeat generic rules, and 6 of functions that only the test has. Best left alone: exact layouts, recorded incidents, the collision
protection, 0.0.5's calls and sessions, setting up the ring again, wall-clock tests.

The gain is in scenarios to compare, not in text: about 950 lines fewer in all, words about the same.

**Wrong in the draft, found on the way:**
1. An `Enable` during a move makes the server forget where the move ends; the speed changes ahead are dropped (`ethercat-realtime/src/cycle/target.rs`, `took`). **High**, merged: [patch](split-architecture.evidence/enable-keeps-the-move.patch).
2. An ECOMODUL that brakes by itself leaves the end of the cut-off move, from which a move by a distance would start (`target.rs`, `drop_abandoned_end`). By reading. Medium, fixed in the draft (2026-12-31).
3. A homing the drive never started can read as homing for ever; a stop works (`ethercat-devices-axis/src/axis.rs`, near 552). Medium, fixed in the draft (2026-12-31).
4. No test holds that the error and invalid-data bits of an EL6224 port make its distance invalid (`ethercat-devices-beckhoff/src/el6224.rs`, near 376); the code is right. **Medium.**
5. A test helper without a time limit hangs the run at a fault (`ethercat-grpc/tests/calls.rs`, `shows`). **Medium.**
6. Settled: the draft no longer counts losses ("Conditions and codes as numbers with names"), so a block that asks for the start state while the ring is already silent is no second loss.
7. Low: a fault reset clears `power_lost` before the next enable (`axis.rs`, near 478); a follow of more than 1024 targets ends as "fell behind"; a small call can overtake a larger group that waits for room; two pairs of duplicate
   tests (`cycle.rs`, `function_blocks.rs`).

### The axis tests rebuilt in two versions (2026-12-31)

Both replace 66 tests, run every rule on both drives and let the simulated drives answer 0 to 7 periods late. Nothing is merged; the user chooses.

| | 1: `rstest` + `proptest` | 2: `rstest` + `proptest-state-machine` |
|---|---|---|
| Test file | [692 lines](split-architecture.evidence/tests-as-systems/every_drive-1-rstest-proptest.rs) | [834 lines](split-architecture.evidence/tests-as-systems/every_drive-2-state-machine.rs) |
| Extra packages for tests | 5 | 18 |
| Deliberate faults found (old tests: 32 of 37) | 37 of 38 | 37 of 38 |
| Changes by `cargo-mutants` in the drivers noticed, with the tests that stay | about 500 of 537 | about 500 of 537 |
| Repeats that passed under load | 32 of 32 | 32 of 32 |

**Chosen: version 1 (user, 2026-12-31)**, on the condition that a shared test assumes little about the drivers. [Patch on the present draft](split-architecture.evidence/one-table-and-sequences-for-every-drive.patch): the table, the rules, the machine, the travel and the speeds are the same for every drive. A new drive gets one file in `tests/drives` (its entry in a machine file, a homing, and how its simulated drive gets a fault, loses its power, fails a homing, ignores commands). Which commands it has comes from the features its driver lists. 37 of 38 faults found, three times each; the workspace passes. Merged on 2026-12-31.

The fault neither finds is in code that does nothing: [patch that removes it](split-architecture.evidence/end-of-a-move-forgotten-once.patch). Recommended: version 1. Version 2 has to predict every answer, so its model repeats the table.

**Found with the test of homing (2026-12-31), fixed in the patch: the iX7NH accepted a homing on a limit switch, or on a home switch in the travel, with no limit switch wired.** Startup takes that function off every input, so the axis would drive to the end of its travel. **High.** Both drives now make the same check (`Switches::check`, `cia402.rs`). 0.0.5's iX7NH homes on a stopper only.

**No test noticed these changes in the drivers** (about 10 more make no difference); the first three are closed by [this patch](split-architecture.evidence/homing-rates-and-models.patch), for every drive and every device model:
- Another device accepted as the drive (`Factory::is` in `ix7nh/mod.rs` and `ecomodul/mod.rs`). **Medium.**
- The ECOMODUL's homing acceleration written in the wrong steps, and the ramp of a stop (`drive.rs`, `settings` and `configure`). **Medium.**
- The ECOMODUL's homing check left out (`check_homing`, `missing_for`). **Medium.**
- A homing acceleration below the lowest step accepted (`drive.rs`, `setup`); Halt after the arrival, quick stop and mode guards (`axis.rs`, `sent` and `controlword`); guards while switching off and leaving homing (`axis.rs`, `next_stage` and `advance`). **Low.**

**Mutants on the simulated drives:** 526 of 662 noticed by the old tests. The other 136 are in behavior no test relies on: refusals of a wrong mapping, ramps, torque mode, loss of supply. It does not tell whether a simulated drive acts as the real one; only recordings do.

**Fixed in the draft (2027-01-01); by a late iX7NH, after a `Home` too:** a `Stop` or `Disable` given within the drive's delay after a `Move` or `Speed` reads as standing, so the axis tells it is at rest, or is switched off, while the drive begins to move.

## Two pull requests

The split you described works: `ethercat-grpc` holds only the new interface, and 0.0.5's layer does not depend on it. `pr-1` is the first one alone: the crates of the new interface, panel, demos and recorder are deleted, with the three test files or programs that need them.

| Code / test lines | base | all-10 |
|---|---:|---:|
| Core and 0.0.5's interface | 18 286 / 20 383 | 14 150 / 17 018 |
| New interface, panel, demos, recorder, Python | 6 284 / 3 706 | 3 452 / 2 244 |

## Found in the draft on the way

- **Test gap that protects hardware.** Nothing tests that the flipper cannot be lowered in the period after the sled got a move but still stands. The code is right (`ethercat-realtime/src/functions/utility.rs:185`), but without that line all nine existing tests of `base` still pass. The line and the gap are the same in the draft of 12:32, and the new test passes there. The test is ready in copy `protect`, `ethercat-devices-axis/tests/ix7nh.rs`. **Add before the machine.**
- **A stop nobody tests.** Taking out the stop on an open safety circuit (`ix7nh/mod.rs:962`) leaves all 1 229 tests of the draft of 12:32 passing. By reading, the axis then still stops one period later, because the drive is sent Shutdown. Decide whether the line is a second safeguard, and test it, or drop it. **Before the review.**
- Not tested either: `move_profile` in the decreasing direction after a resume (`utility.rs:410`, `:415`) and `drive_command` (`device.rs:272`). **Soon.**
- `cargo test -p ethercat-devices-axis` skips both integration files silently without `--features machine-file`. **Soon.**
- Tests that depend on timing: `a_read_that_takes_too_long_is_given_up_and_one_during_another_is_refused` failed 14 of 25 on a loaded PC. `when_one_part_is_rejected_what_started_is_stopped_and_the_rest_is_left_alone` failed 2 of 20 on the base, and always with the new axis code: it gives a second move in the few periods in which the drive has not taken the first. `all-10` has a version that uses a homing instead: 0 of 40 failed. **Low.**
- `a_position_that_moves_is_told_at_the_rate_asked_and_not_while_it_stands` waits forever when the PC stalls for 100 ms. **Low.**

## Checking the one axis state machine without a bench

The drives are on the machine, and the driver of the draft is verified there (30 December). So that driver is the
reference: the new one is right where it sends the same.

**Tried on simulated drives.** Both drivers got the same 16 (iX7NH) and 14 (ECOMODUL) sequences of commands and faults,
on the same simulated drive, and every output image was compared:

- As first built, the new driver differs in all 30: Halt at rest after a finished iX7NH move, homing mode at rest on the
  ECOMODUL, and a Quick Stop after a failed homing. Positions, speeds and accelerations were the same.
- With 13 more lines it sends the same images in the same order in 22 of the 30, at most one period earlier or later. In the
  other 8, one or two images of one period each differ. All 302 tests pass (copy `wire-match`, [patch](split-architecture.evidence/new-axis-sends-as-the-verified-one.patch)).

**Steps**

1. Take the port to the current draft, not the version in `all-10`: copy `port`,
   [patch](split-architecture.evidence/one-axis-state-machine.patch). It keeps the draft's own simulated drives and
   tests, sends the same as `wire-match` in the 30 sequences, and passes the draft's suite (1157 tests; 87 fewer than the draft,
   because the old state machines' own tests go with them). Three tests were changed: two ECOMODUL tests look one period later, and one of
   the light lift's uses a homing in place of a move. The driver code goes from about 2950 to 1780 lines. Remove or accept
   the last differences one by one.
2. Record on the machine, during a normal test with the verified driver: per period what each drive answered and what it
   was sent, and each command with its period. Feed the answers to the new driver and compare what it would send.
   Nothing of the new driver reaches the drives. The recording and its replay are built:
   [patch](split-architecture.evidence/recording-of-the-drives.patch), 1238 tests pass, not yet run on the machine.
   [`replayalign.py`](split-architecture.evidence/replayalign.py) shows what differs beside a shift in time. On a
   recording of simulated drives, with a hold, a resume and a lost supply, only the mode sent while the power is off differs.
   **Done on the recording of the second machine test (2026-12-30):** 180 175 periods, 15 homings
   and 31 moves of the sled, a hold and resume, stops, a lost heartbeat in a move, the power stage off and on, the lights.
   - The verified driver replays it exactly, so the recording and the replay are right.
   - ECOMODUL: every image is the same, in the same period.
   - iX7NH: the same images in the same order, most in the same period and 64 of 190 changes one period (10 ms) earlier. Beside that
     four homings after an `Enable` have the homing's acceleration one period before the start edge, with the axis at rest under Halt,
     and after four `Disable`s the mode goes to homing 30 ms earlier, with the power off.
   - The replay found one difference worth removing, now gone: Halt went out together with the change to homing mode.
   - The fault at the end of a homing (the iX7NH keeps Homing Attained high in the mode of moves, so it does not take the next
     move) was in both. The draft's repair is ported: back to homing mode until the bit is low, then again to the mode of moves.
     The draft's two tests for it pass. At the recording's stuck homing (period 137839) both send the same until the draft gives up;
     then the draft changes to the mode of moves and the port stays in homing mode, both under Halt. The recorded answers there
     belong to the old driver.
   - **The recording made with the repair in the draft** (`drives-1798642431001`, 49 974 periods, 143 homings and moves of the sled, 48 homing commands of the lights):
     the lights are the same in every period; the sled has the same images in the same order, 286 of 881 one period earlier. All commands get the same answer.
     The repair works on the machine: the bit stayed high 9 times and was cleared each time. The whole of the first recording (220 085 periods) gives nothing beside what is listed above.
   - The repair must not run for the ECOMODUL. It lowers the bit by itself, 40 to 80 ms after the mode change, and waiting for that
     refused the move that followed 30 ms after the homing. Only the replay showed it: the simulated ECOMODUL lowers
     the bit at once, so no test covers it.
   - Not in it: speed, torque, a drive's supply off and on, the safety circuit opened in a move without a stop before it (it is in it 0.2 s after a lost heartbeat, while the sled still moved).
   **Ready to merge (2026-12-30).** The user: the commands and faults that no recording holds "have never been tested, also not on the 0.0.5
   drivers, so this isn't a blocking issue for the combined driver". The port changes nothing in `ethercat-port`.
3. Only then let the new driver move the machine, as part of a machine test you do anyway: first slowly, with the old
   version ready to go back to.

**What it cannot show:** a recording was made with the verified driver's answers. Where the new driver sends something
else or at another moment, the drive's reaction is unknown. That is why step 1 comes first. What the recording does not
contain also stays unchecked: today's test had no hold, resume, speed or torque.

## Before merging

- **The copies are older than the draft.** They lack logging with `tracing`, the log of machine changes and calls, ending the process when it can send no frames, setting the ring up again while running, the changed 0.0.5 test, and the removal of the rotary axis, which overlaps with some savings here. Merging `all-10` whole gives 141 conflicts. So take the ideas one at a time.
- You want to test the present draft on the machine first. I have handed nothing over for merging.
- Drivers must now be `Clone`: the ported axis driver is, the table drivers are not yet.
- In the browser, moves and object reads were not tried.

**Suggested order:** records and the other core ideas; CoE module and process-data places; words, calls and panel; file and translation; the axis group; the simulated drive, then the one axis state machine with its rules, after the comparison with the verified driver; the test ideas last, since they touch every file.

## Decisions for you

1. One axis state machine for both drives, if it sends what the verified driver sends? I recommend yes.
2. May refusal texts of 0.0.5 change if the status codes stay the same? I recommend yes.
3. A panel page without tests for its own logic? I recommend yes.
4. May a simulated IO-Link sensor or terminal follow from the driver's table, with hand-written bytes as the check? I recommend yes, not for the EK1960 and the drives.
5. One number kind, states as numbers with names, and the simpler machine file format? I recommend all three, before other code depends on them.
6. Stop translating 0.0.5's configuration? I recommend yes.
7. Recorder: decided on 2026-12-30, the recording of the drives in a third pull request, the recording of the ring goes.
8. May the machine file state a group of axes? I recommend yes.
9. Give up conversions of a level that a machine writes itself? I recommend yes.
