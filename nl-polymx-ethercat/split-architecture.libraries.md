# What libraries could simplify in the draft (2026-12-30)

Searched crates.io, lib.rs, docs.rs, GitHub, npm and PyPI for every part of the draft. Whole replacements of the server
(`ros2_control`, CODESYS, TwinCAT) were judged in [library-replacement.md](library-replacement.md) and not again.

**Verdict: libraries take out little, about 100 lines now and at most a few hundred.** The large parts are already libraries
(EtherCrab, tonic, serde, axum). What is left is the rules of drives, terminals and the machine, which no library knows.
Merging duplicates within the draft saves far more (−25 %, [simplifications](split-architecture.simplifications.md)).

## Take

Both are built in `~/.cache/split-draft-ideas/lib-small`, on the draft of 14:00. All 1 230 tests pass.

| Library | What it replaces | Code lines | Cost |
|---|---|---:|---|
| **`roxmltree`** (XML reader) | The panel's own scanner for tags and attributes in `schematic.rs` | −56 | One new dependency. A drawing that is not well-formed is refused; the browser refuses it too. The machine's drawing is well-formed. A stable 0.20 is used, 0.21 is out |
| **EtherCrab's `Command`** (already in use) | The macros per register size in `bus/ethercrab.rs`, twice | −42 | Any size is accepted instead of 1, 2, 4 and 8 bytes. Only compiled: no test covers the real bus. Try on any terminal, no drive needed |

## Take with an idea from the simplifications

Libraries already in use can do these. The line counts are part of the copies named there, not extra.

| Library | For | See |
|---|---|---|
| `serde` derives on the gRPC types | The panel's own JSON conversion | `front-panel`. Better than `pbjson` or `prost-reflect`, which write 64-bit numbers as text or add a second description of the interface |
| `ethercrab-wire` | One typed read and write of drive objects instead of five | `devices-1-coe` |
| `serde` (`flatten`, `NonZero`, `untagged`) | Hand-written reading of the machine file | `core-file` |
| `clap` | Arguments of the demos | gone with the demos on the normal server |

## Only if that part stays as it is

| Library | For | Lines, estimated | Why only then |
|---|---|---:|---|
| `serde_json` | The recorder's own text format | −300 | I advise to keep the recorder out of the review. Without its own format old recordings cannot be read |
| `similar` | The recorder's comparison | −25 | same |
| `procfs` | Reading thread priorities from `/proc` | −50 | Inheriting the priority removes all of it |
| `allocation-counter` | Counting allocations in tests, twice | −40 tests | Last release 2023. One shared test rig removes one of the two anyway |
| `strum`, more of its derives | Names and conversions of enums in the port | −50 | Small, no new dependency |

## Your choice: `preact` with `htm` for the panel's page

One bundled file of 13 kB, no build step, works offline. It would replace the page's own code for making and updating elements,
an estimated 300 to 400 of 1 783 lines of `panel.js`. It is a rewrite of a page that has no tests and that was just used on the
machine. I would leave it until the page has to change a lot.

## Looked at, not worth it

- **CiA 402:** `taktora-cia402`, `oxictl`, `canopen-rs`: state decoding only, about 60 lines. No homing, position mode or Halt, and
  the first resets a fault without a new edge.
- **Code from vendor files:** `ethercat-esi`, `taktora-ethercat-esi`, `ioddengine`: our drivers choose or read their layout at
  the start. No crate knows the IO-Link Smart Sensor Profile or TwinSAFE's status words.
- **Drive simulators:** KickCAT, SOES, ec-sim: no homing, position mode or faults.
- **State machine and bit field crates:** they add a notation, not less code.
- **Real-time:** `thread-priority` further, `spin_sleep`, `timerfd`, `hdrhistogram`, `rsruckig`, PLC block crates: they replace pieces of
  about 20 lines. The next EtherCrab brings nothing that removes code of ours.
- **Browser talks to the server directly** (`tonic-web`, `connectrpc`): `connectrpc` replaces the gRPC library of the whole server. In both
  cases host check, drawing and toggling still need the panel program.
- **Log limits** (`tracing-throttle`, `governor`): cannot say on the next line how many were held back.
- **`grpcui`** instead of the panel: shows a stream only after it ended.
- **Configuration checks** (`garde`, `validator`, `eserde`), **test crates** (`rstest`, `insta`, `turmoil`): our checks compare parts of the file with
  each other, and the tests step the cycle by hand.

## Found on the way

- `ethercat-machine-file/tests/common/mod.rs` is a second copy of the test kit's rig, about 150 lines. No library needed;
  part of the test idea "One `Rig`". **Low.**
- The drawing is checked twice against scripts, in `schematic.rs` and by `harmless` in `panel.js:1363`, with the same list of
  elements. The page's check could go; the browser's content policy also blocks scripts. **Low.**
