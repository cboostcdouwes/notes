# Spike: an axis as a group of plain targets (ECOMODUL only)

Throwaway copy of `function-blocks.draft`. The other documents in this folder (`README.md`, `BRIEF.md`, `REPORT.md`) are the draft's and still describe one axis target. "Ran" below means I ran it, "read" means I only read the code.

## Outcome

It works for the ECOMODUL, and every kept test passes with 13 test lines changed besides the helper. It costs about 300 lines net in the server and does **not** reduce the kinds of target: the typed command still needs its own kind. `Value` loses one variant. `AxisReading` leaves the port's values, but survives as a type, because the driver, the conversions, the cycle and the function blocks all still need the axis as a whole.

## 1. What changed

An axis is one target that takes `AxisCommand` (named after the signal, `Light1`) plus the targets `Light1.state`, `.position`, `.speed`, `.last_move_end`, `.held` and `.fault_code`. `.torque` and `.safe_torque_off` exist only where the driver says it reports them; the ECOMODUL reports neither. So one target becomes seven. `Description::groups` holds the name, the kind (`GroupKind::Axis`) and the members as `(Role, TargetId)`.

Lines added and removed, against the draft with the unconverted parts already deleted:

| File | Added | Removed |
|---|---|---|
| `ethercat-port/src/types.rs` (40 of the added are a new test) | 219 | 28 |
| `ethercat-port/tests/channels.rs` | 1 | 0 |
| `ethercat-realtime/src/start/bind.rs` | 82 | 11 |
| `ethercat-realtime/src/cycle/io.rs` (5 and 5 in its unit tests) | 66 | 47 |
| `ethercat-realtime/src/start/mod.rs` | 49 | 19 |
| `ethercat-realtime/src/device.rs` | 23 | 1 |
| `ethercat-realtime/src/start/config.rs` | 16 | 4 |
| `ethercat-realtime/src/cycle/convert.rs` | 11 | 15 |
| `ethercat-realtime/src/cycle/virtual_signal.rs` | 1 | 1 |
| `ethercat-devices-axis/src/interface.rs` | 6 | 5 |
| `ethercat-devices-axis/src/ecomodul/mod.rs` | 2 | 2 |
| `ethercat-devices-axis/src/ecomodul/faults.rs` | 1 | 1 |
| `ethercat-devices-axis/tests/ecomodul.rs` | 4 | 7 |
| `ethercat-devices-beckhoff/tests/` (2 files) | 2 | 2 |
| `ethercat-testkit/src/lib.rs` (the helper) | 10 | 1 |
| `ethercat-testkit/tests/axis_setup.rs` | 2 | 3 |
| `ethercat-testkit/tests/axis_group.rs` (new tests) | 192 | 0 |
| **Total** | **687** | **147** |

| Crate | Added | Removed |
|---|---|---|
| `ethercat-port` | 220 | 28 |
| `ethercat-realtime` | 248 | 98 |
| `ethercat-testkit` | 204 | 4 |
| `ethercat-devices-axis` | 13 | 15 |
| `ethercat-devices-beckhoff` | 2 | 2 |
| `ethercat-machine-file`, `ethercat-devices-iolink` | 0 | 0 |

Server code without any tests or test helper: 431 added, 129 removed.

Deleted, not counted above: the `ix7nh` module and its test, `ethercat-frontend`, `polymx-machine`, `polymx-demos`, `ethercat-bus-recorder`, with their lines in the two `Cargo.toml` files and `lib.rs`. `ethercat-devices-iolink` stays: the EL6224 needs it.

## 2. Tests (ran)

| | Passed | Failed | Ignored |
|---|---|---|---|
| Before, unconverted parts deleted | 433 | 0 | 1 |
| After | 440 | 0 | 1 |

The 7 extra are new: 6 in `axis_group.rs`, 1 in `types.rs`. All 59 tests of `tests/ecomodul.rs` pass, including its no-allocation test with moving axes, and so does `ethercat-machine-file/tests/no_alloc.rs`.

**The command in the brief skips the ECOMODUL tests.** With `--no-default-features` alone, `tests/ecomodul.rs` and the two `el6224_*` test files need a feature nothing turns on any more once `polymx-machine` is gone, and cargo leaves them out silently (337 tests pass that way). The numbers above are with

    --features ethercat-devices-axis/machine-file,ethercat-devices-beckhoff/machine-file,ethercat-devices-beckhoff/iolink

Test lines changed besides the helper: 13 removed and 13 added.

- `ecomodul.rs`: 3, an import and two lines of `a_fault_code_either_axis_reports_is_explained_in_that_axis_description`, the only test whose body changed.
- `io.rs` unit tests: 5, the construction of an `AxisReading`.
- `axis_setup.rs`: 3 became 2, how its driver declares an axis.
- `el6224_*.rs`: 2, `unit` is now a `Cow`.
- `channels.rs`: 1 added, the new field.
- `convert.rs` unit tests: none, because the conversions still take an `AxisReading`.

The helper is `Rig::axis` in the testkit; `axis()` in `ecomodul.rs` calls it (4 lines became 1). No rule had to be weakened.

One build warning, `HALT is never used`, comes from deleting the iX7NH.

## 3. What became simpler

- **What counts as a change** needs no axis rule: `Value::changed` (`ethercat-port/src/types.rs:338`) lost its axis arm. State, held and fault code are events because they are numbers and levels. Position and speed are not, because they are measurements.
- **Meanings are one mechanism**: `TargetInfo::meanings` (`types.rs:147`) explains the state and the fault code alike, in place of `fault_codes`.
- **The end of the last move is an ordinary target** the cycle writes, in place of a hidden field merged into every reading.
- **Function blocks get single members through the handles that exist**: `config.input("Table.held")` works without new code (ran, in a test). `measurement` and `number_input` resolve names the same way (read).
- **Commanded against actual is visible**: the axis target reads as the last command it took, as it was given.
- **The driver barely notices**: two lines in `ecomodul/mod.rs`. `cia402.rs`, `limits.rs`, `power.rs`, `speed_changes.rs` and `given_up.rs` are unchanged.

## 4. What became harder

- **The axis has to be put together again.** A move by a distance needs position and end of the last move, a rotary move needs the position, `drop_abandoned_ends` needs the state. The cycle gathers the members first (`device_axis`, `cycle/io.rs:181`), for each command and each converted read.
- **Two functions must agree**: `AxisReading::member` (`types.rs:508`) splits a reading, `AxisReading::gathered` (`types.rs:524`) puts it together. They sit side by side with a round-trip test. A client that wants the whole axis writes the second one again in its own language.
- **Readings are still converted as a whole** (`shown`, `cycle/io.rs:159`): a conversion may make the speed depend on the position, so a member is shown by gathering the axis, converting all of it and picking one field. This repeats for every member in every period. It allocates nothing; I did not measure the time.
- **Converting one member had to be forbidden** (`start/config.rs:304`). Otherwise `Light1.held` could be inverted for a client while the axis handle shows it the other way round.
- **The command target needs a reading.** Every target has one, and a command target has nothing to report. I chose the last command taken, starting as `Disable`. It produces no change events.
- **Units need composed text.** A plain speed target must say `mm/s` by itself, so `unit` went from `&'static str` to `Cow<'static, str>`. The units of the members are filled in at the start, so `Config::targets()` does not show them before that.
- **One change of an axis is now several events.** A fault gives a state event and a fault code event in the same period. The published state is still one consistent period. `last_move_end` now also reports when it appears or disappears, which was no event before.
- **More data.** `Value` stays 40 bytes and `Reading` 56 (ran), because `AxisCommand` sets the size. So an ECOMODUL axis goes from 56 to 392 bytes in every published state, and the event queue grows by 5 reporting targets per axis.

### "Not known" and "none"

| Member | How |
|---|---|
| End of the last move, torque | `Value::Measurement(None)`, which exists already |
| Fault code | `0`: no fault, or no code from the drive. `None` did not tell those two apart either |
| Safe torque off | The reading is not fresh in this period, as with any input |
| A thing the drive never reports | No member with that role |

I used `Measurement` for the amounts, not `Number`. `Number` reports every change, so a moving axis would give an event per period for its position and its speed.

Alternatives I saw:

- `Value::Number(Option<i32>)`: touches every use of a number, and a client could then command "none".
- A reserved number such as `i32::MIN`: a client that does not know it shows it as a position.
- A second level per member, "has a value": one more target each, and two that must agree.
- `Value::Digital(Option<bool>)`: touches every digital signal, for one member.
- `fresh_at: None` for "none": the port defines it as "never read".

One behaviour differs: after a failed exchange `safe_torque_off` gathers as unknown, where the old reading kept its last level beside a stale `fresh_at`.

## 5. Kinds before and after

| | Before | After |
|---|---|---|
| `TargetKind` | 9 | 9 |
| `Value` | 7 | 6, `Axis` is gone |
| New types in the port | | `Group`, `GroupKind` (1), `Role` (9) |

`TargetKind::Axis` stays, now for commands only. It would go only if the commands became plain targets too, which the brief excludes.

## 6. Not done

- **iX7NH** (read). Two problems wait there:
  - It declares the condition `<axis>.safe_torque_off`, the name the member of that role would get. The start refuses two targets with one name.
  - It numbers its conditions with constants from 1 (`ix7nh/mod.rs:338-349`), which the members now take.
- **Front end** (read). `ethercat-frontend/tests/abstraction.rs` makes two lights look like one axis with one `TargetInfo` and one reading. With groups such a composite has to offer a whole group.
- **PolyMX machine, demos, bus recorder, gRPC draft**: not converted. The gRPC draft has an `AxisReading` message.
- **Conditions** (`Light1.drive_fault`) still belong to their axis by name only. They could be group members.
- **Torque and safe torque off** ran only with a scripted driver in `axis_group.rs`, not with a real drive's driver.
- Nothing ran on hardware.
