# Spike: an axis split completely into targets

A copy of the whole trial (`split-architecture.draft`, after the speed settings were adopted, 670 tests) with
every crate converted. Built on 2026-12-24. The other documents in this folder (`README.md`, `BRIEF.md`,
`REPORT.md`) are the trial's and still describe one reading per axis. "Ran" below means it was run in this
copy; nothing was run on a drive.

## Outcome

It works, in every crate, and the workspace is green: 675 tests pass, none fail, 1 ignored (ran). The real-bus
`cargo check --workspace --all-targets` is clean and `protoc` accepts the proto (ran).

Of the tests that existed, 3 were removed, all three of a machine's own conversion for an axis, which you
gave up. No other existing test lost a rule. 8 tests are new.

My verdict: good enough to carry into the trial as it is. What is provisional is in section 8.

## 1. What an axis is now

For an axis named `Sled`:

| Target | Kind | Reads as | Unit in the description |
|---|---|---|---|
| `Sled` | axis | its state; takes the commands | the axis's unit, for the positions it is commanded |
| `Sled.position` | measurement | where it is | the axis's unit; its range is the travel |
| `Sled.speed` | measurement | how fast it goes, with its sign | the axis's unit per second |
| `Sled.torque` | measurement | the drive's torque; none where the drive does not report it | 0.1 % of rated torque |
| `Sled.move_end` | measurement | where the last move ends; none where there is no such end | the axis's unit |
| `Sled.held` | level | a hold was asked for | |
| `Sled.fault_code` | number | the drive's fault code, 0 for none; its description has the table of codes | |
| `Sled.safe_torque_off` | level | the torque is kept off; never fresh while the drive does not tell | |
| `Sled.move_speed`, `Sled.move_acceleration` | number, written | the two settings, as before | per second, per second squared |
| the conditions | level | as before | |

- **The cycle makes the read parts, no driver does.** A driver reports one whole reading
  (`DeviceIo::set_axis`), as before. The cycle keeps it and writes the parts from it: once after the inputs
  are decoded, and once before the state is published. There is no function that puts parts back together.
- **A function block is unchanged.** `io.read(axis)` still gives the whole reading in the axis's unit. A
  function can also read one part through an ordinary handle (`config.measurement("Sled.position")`).
- **The whole reading is a type of the realtime crate now** (`ethercat_realtime::AxisReading`). Nothing above
  the port needs it.
- **Names** are in the port (`axis_part`), so a client, the gRPC crate and the tests take them from one
  place.

## 2. One thing I changed against the brief: safe torque off

The brief said to keep `safe_torque_off` as the condition the iX7NH has. A condition is always known, so it
reads false where the drive does not tell. That loses "unknown", which the reading has today (`None` means
unknown, never closed) and which 0.0.5's `Sled.GetState` reports.

So it is a part the cycle makes from the reading, on every axis: a level that is never fresh while the drive
does not tell. The iX7NH's own condition of that name is gone (one condition and one line of the driver). On
the ECOMODUL, which never tells, the part exists and is never fresh. The name `Sled.safe_torque_off` did not
change.

## 3. Conversion: a scale only

- **Removed:** the public trait `AxisConversion`, and with it a conversion a machine writes itself for an
  axis. `Config::convert` takes `Linear` for an axis and nothing else. A level still takes `Inverted` or a
  conversion of the machine's own.
- **What is left for axes** (`cycle/convert.rs`, 701 lines with its tests, was 700):
  - `Linear`: the factor, with the rounding rules for positions, rates and limits. Unchanged in what it does.
  - `Rotary`: the factor and the position within one turn. Unchanged.
  - `AxisScale`: which of the two an axis has. New, about 55 lines; it replaces the trait.
  - Three places where the cycle applies it: the whole reading once per read or split, a move's position or
    distance, and the two settings when a move is given.
- **Gone with the linkage:** a speed or a rate no longer gets the axis's reading to convert with.
- A unit is still a fixed text inside `Linear`. The description owns its unit texts now (section 6), so a unit
  read from a file only needs `Linear` changed.

## 4. Numbers

**Tests (ran):**

| Test file | Before | After | What |
|---|---|---|---|
| `ethercat-devices-axis/tests/ix7nh.rs` | 131 | 134 | 3 removed (a machine's own conversion), 6 new |
| `ethercat-devices-axis/tests/ecomodul.rs` | 56 | 57 | 1 new |
| `ethercat-frontend/tests/abstraction.rs` | 6 | 7 | 1 new |
| `ethercat-grpc/tests/calls.rs` | 24 | 24 | 1 changed |
| `polymx-machine/tests/machine.rs` | 20 | 20 | 1 changed |
| Workspace | 670 | 675 | |

The abstraction tests and the gRPC call tests run on real threads: 30 repeat runs each, no failure (ran).

**Lines against the trial:**

| Where | Added | Removed |
|---|---|---|
| Port | 44 | 62 |
| Realtime | 344 | 165 |
| Axis drivers | 19 | 24 |
| gRPC proto and conversions | 8 | 31 |
| Server code in all | 415 | 282 |
| Testkit (the helper that reads a whole axis) | 37 | 8 |
| Tests | 247 | 134 |

Of the added test lines about 130 are the new tests and about 70 the lift's height in the abstraction test.
The existing driver tests read an axis through one helper (`Rig::axis`), so of the 187 driver tests that
existed, the lines that changed are the helper, the imports and about 8 lines in four tests.

**Size of what is published (measured with `size_of`):**

| | Before | After |
|---|---|---|
| One value | 40 bytes | 16 bytes |
| One reading | 56 bytes | 32 bytes |
| One event | 56 bytes | 40 bytes |
| One command | 56 bytes | 32 bytes |
| The sled's share of a state (itself, its parts and conditions) | 9 targets, 504 bytes | 15 targets, 480 bytes |
| One light's share | 7 targets, 392 bytes | 14 targets, 448 bytes |
| PolyMX's whole state | 122 targets, 6832 bytes | 142 targets, 4544 bytes |

Every reading got smaller, because the whole axis reading was the largest value. PolyMX's state is a third
smaller with 20 more targets.

**Events for one change of an axis (ran, as tests):**

| Change | Before | After |
|---|---|---|
| A move starts | 1 (the axis) | 2: the state, and `move_end`; plus one per setting the client changed with it |
| A fault | 2 (the axis, the condition `drive_fault`) | 3: the state, `fault_code`, `drive_fault` |
| The axis moves | none | none: a position and a speed are measurements |

## 5. What became simpler

- **No rule of its own for what counts as a change of an axis.** Each part follows the rule of its kind.
- **A value is a third of its size**, and so are a reading, a command and an event.
- **A client follows one quantity at its own rate.** Tested: a follower of `Light1.position` at five periods
  gets the position on its way and where it stands; a follower of `Light1` gets only the states.
- **Each quantity has its unit in the description.** The settings' units are real now ("mm/s", "mm/s²"),
  which the speed-settings build could not do.
- **The table of fault codes sits on the part that reports the code.**
- **The gRPC interface lost a message.** An axis's value is its state.
- **An abstraction can offer parts too.** The lift in the front end's test has `Lift.position`, which reads
  the first light's position and is described as a part of the lift.

## 6. What became harder, or had to be defined

- **A part that is not known.**
  - A measured part holds none until an exchange carried the axis's reading.
  - The torque holds none where the drive does not report it.
  - `safe_torque_off` is never fresh while the drive does not tell.
  - `fault_code` is 0 for none. A drive that faults without a code reads 0 with `drive_fault` raised.
- **After a failed exchange** the state and every part keep their values and are as stale as each other
  (tested).
- **The torque's unit.** It is the drive's number, in 0.1 % of rated torque, the same number a torque
  command takes. Showing percent would make the reading and the command differ by a factor of ten.
- **Positions are decimal measurements.** They hold whole numbers; a client gets `120.0`.
- **Limits.** The axis keeps the limits of what it is commanded (position, speed, acceleration, torque).
  Of the read parts only `position` has a range, the travel. The settings keep their own.
- **Units as owned text.** `TargetInfo::unit` is a `String` now, because "per second" has to be made from
  the axis's unit at the start. Three test lines and the binder's `unit` call changed for it.
- **A part read by a function block in the same period as a command.** The parts are written after the
  decode and before the publish. A function that reads `Sled.move_end` as a part, after another function
  gave a move in the same period, still sees the old end. Reading the axis itself shows the new one at once.
- **What a client reads for 0.0.5's calls,** each as one `Read` of names, answered from one period:
  - `Sled.GetState`: `Sled`, `Sled.position`, `Sled.speed`, `Sled.torque`, `Sled.held`,
    `Sled.safe_torque_off`. "Unknown" is a reading that was never fresh.
  - `LightLift.GetState`: `Light1`, `Light2`, `Light1.position` (none until the drive reported, as 0.0.5 has
    it), `Light1.fault_code`, `Light2.fault_code`.
  - `GetStateChange`: a follow of the same names; the states at every change, the position at a rate.

## 7. What does not work, or is not done

- **Not verified on a drive:** everything. Simulated drives only.
- **Not built:** the layer that serves 0.0.5's calls from these names; a unit read from a machine file.
- **The copy's own documents** (`README.md`, `REPORT.md`) are not updated, nor is anything outside this
  folder: `server-architecture.md`, `grpc-interface.draft/README.md`.
- **A fault code above 2^31** would read negative; the drives' codes are 16 bits.

## 8. Provisional

- Names: the parts' names in `axis_part`, `DeviceIo::set_axis`, `AxisScale`, `Rig::axis`, the torque's unit
  text.
- `fault_code` as a number with 0 for none, where a measurement-like "none" would need a new kind.
- `safe_torque_off` as a part on every axis, also where the drive never tells (section 2).

## 9. Carrying it into the trial

24 files differ from the trial; none is added or deleted (`diff -rq`, without `target/`):

    crates/ethercat-port/src/types.rs
    crates/ethercat-realtime/src/lib.rs
    crates/ethercat-realtime/src/device.rs
    crates/ethercat-realtime/src/cycle/convert.rs
    crates/ethercat-realtime/src/cycle/io.rs
    crates/ethercat-realtime/src/cycle/mod.rs
    crates/ethercat-realtime/src/functions/utility.rs
    crates/ethercat-realtime/src/start/bind.rs
    crates/ethercat-realtime/src/start/config.rs
    crates/ethercat-realtime/src/start/mod.rs
    crates/ethercat-devices-axis/src/interface.rs
    crates/ethercat-devices-axis/src/ix7nh/mod.rs
    crates/ethercat-devices-axis/src/ecomodul/mod.rs
    crates/ethercat-devices-axis/tests/ix7nh.rs
    crates/ethercat-devices-axis/tests/ecomodul.rs
    crates/ethercat-devices-beckhoff/tests/el6224_ilr1040.rs
    crates/ethercat-devices-beckhoff/tests/el6224_profile.rs
    crates/ethercat-frontend/tests/abstraction.rs
    crates/ethercat-grpc/proto/machine.proto
    crates/ethercat-grpc/src/convert.rs
    crates/ethercat-grpc/tests/calls.rs
    crates/ethercat-testkit/src/lib.rs
    crates/ethercat-testkit/tests/axis_setup.rs
    crates/polymx-machine/tests/machine.rs

`polymx-demos` needed no change. Before copying, compare each of these files in the trial with its state when
this copy was made: the trial was not built or edited by this spike, but another session works in it.

## 10. Seen in the trial, not changed

- `ethercat-port/src/types.rs`, the doc of `axis_condition` (about line 578): one line runs far past the
  line length. Cosmetic.
- `ethercat-realtime/src/cycle/io.rs`, the doc of `to_device` (about line 172): the same. Cosmetic.
- `ethercat-port/src/types.rs`, `TargetKind::writable` (about line 181): a `matches!` arm broken over two
  lines after a kind was removed. Cosmetic.
