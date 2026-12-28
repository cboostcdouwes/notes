# Proposal: where every part of a machine's configuration comes from

Worked out on 2026-12-24 on your request ("Work out how the configuration would get all of the missing
parts"). Revised the same day after the explanation session's check. **Accepted on 2026-12-28** ("This proposal is accepted, add it to
the draft") and built in the trial on 2026-12-24; `server-architecture.md`, section 12, now has the machine
file's format. Your answers are in section 6 and 7. The code differs from this text in names and in a few choices made while building,
which `server-architecture.unsettled.md`, section 1, lists.

**In one sentence:** the machine file states everything about the machine that is data, the machine's code
everything that is behaviour, and the command line everything about the computer it runs on.

The inventory behind it was read from the trial (`split-architecture.draft/crates/`) and from 0.0.5's
`config/`; the places are named per row.

Terms used here that `server-architecture.md` does not define:

- **Setup** of an axis: what holds for it because of how the machine is built (`AxisSetup`): its mode (linear
  or rotary), whether its reference survives the power stage going off (**kept reference**), what it is used
  for, how it finds its reference, and how close to a target counts as there (**position window**).
- **Scale**: how many of the drive's units make one unit of the signal. With a unit it is the conversion the
  code calls `Linear`.
- **The translation**: `polymx-machine`'s `translate`, which writes the trial's machine file from 0.0.5's
  three files.
- **Function block type**: a function block that is written once and used with different signals, such as
  `mutually_exclusive`. A block of a type is one use of it.

## 1. What is missing today

| Part | Where it is today | Proposed place |
|---|---|---|
| An axis's setup | The file accepts it already (`ethercat-realtime/src/start/config.rs`, `AxisSetup`). PolyMX states it in code (`polymx-machine/src/lib.rs`, `conversions`), because the translation does not write it | The file. Only the translation changes |
| Limits of a signal's quantities | Code only (`Config::limit`) | The file, on the signal |
| An axis's unit and scale | Code only (`Config::convert` with `Linear`) | The file, on the signal |
| Blocks of a function block type (PolyMX: three `mutually_exclusive`) | Code only (`polymx-machine/src/lib.rs`, `function_blocks`) | The file, one table per block |
| What only the machine's own code reads | Dropped by the translation | The file, in a table of the machine's own |
| What differs per computer: network interface, listen address, thread priority, core, debug access | Demos: command line. No `main` for PolyMX exists | The command line |
| What is the machine's and not the computer's: queue sizes, client limits | Hard-coded defaults (`RealtimeConfig`, `ClientLimits`) | The file, optional tables |
| A note on the hardware for a reader (the laser scanner on the sled's encoder output) | Nowhere | Not the configuration (decided 2026-12-24): a documentation file, in the directory where the generated interface specification lands |
| 0.0.5's `supervised`, `fallback`, `on_supervision_loss` | Dropped; a function block for it exists in one test only (`polymx-machine/tests/machine.rs`) | The file, as a function block of the type `fallback` (section 7) |
| A signal's `group` | Read by the loader, used by nothing | The file; the front end passes it on as the display group |

After this, a machine's code holds: its device families, the function blocks and sequences it writes itself,
its abstractions, and its `main`. A conversion of an axis that a scale cannot express is no longer among
them: you gave the linkage case up on 2026-12-24, so an axis's conversion is a scale only. `polymx-machine`'s `conversions` and the `Translated` struct go away. The
translation stays as a one-time tool that writes PolyMX's first file.

## 2. What it changes in the settled document

These sentences of `server-architecture.md` would no longer hold:

- Section 3, the term *Function block* ("code of the machine"), section 9 ("nothing of it is in the machine
  file") and section 12 ("Function blocks are not in the file"): a block of a function block type can be in
  the file. A block is still code; the file only says which type, under what name, on which signals.
- Section 16, the row on `[[interlock]]` ("written in code"): PolyMX's three interlocks would be in the file
  again, as blocks of the type `mutually_exclusive`.
- Section 13 ("The conversion and the limits are stated in code") and section 8, step 3: for a scale and for
  limits, the file. Step 3 keeps what only code can state.
- Section 8, the `main` example: replaced by the two calls of section 4 below. "Nothing calls `main`'s code
  back" stays true.

It also answers an open point of the unsettled document (section 6, "how the front end gets what it needs of
the machine file"): `main` gets the loaded machine and hands each part what is its own, as you said on
2026-12-17.

## 3. The file, part by part

### Limits, unit and scale: on the signal, beside the setup

PolyMX's sled as it would be written, with today's values:

```toml
[signal.Sled]
device = 11

unit = "um"
scale = { device = 40330, units = 1000 }     # 40330 of the drive's units per 1000 um

limits.position = { min = 0, max = 1207000 }
limits.speed.max = 1000000
limits.acceleration.max = 6000000

position_window = 247
homing = { method = { stop = { at = "negative", at_index_pulse = false } }, switch_speed = 12397, zero_speed = 123 }
```

- **`unit` with `scale` is the conversion `Linear`, written in the file**, as `active_low` is the conversion
  `Inverted` today. They are for axes, the one kind of target the trial converts besides a level. `unit`
  without `scale` is refused.
- **In the signal's unit.** Limits, the position window and the homing speeds are in `unit`, as the code's
  calls take them today. Without a conversion they are in the device's values.
- **`limits.value`** is the key for a number a client writes, such as an analog output's counts.
- **Stated once.** A limit, a conversion or a setup that is in the file and also in code stops the start, as a
  setup stated twice does today.
- **A conversion in code with limits in the file:** allowed, and the limits are then in that conversion's
  unit. The file is loaded before the code attaches the conversion; the start settles the limits after both,
  which a test holds.
- **One change below the file:** a unit is a fixed text in the code today (`&'static str`). A unit read from a
  file needs the description to own its text.

**The lights do not fit yet** (question 7). They run in the drive's increments, where up is negative;
clients think in micrometres, where up is positive. A scale is two positive numbers and cannot turn a
direction round. Today PolyMX leaves the lights in increments.

Weighed: a table of conversions apart from the signals (`[conversion.Sled]`). It keeps a signal's table
short, and splits one signal's facts over two places; the setup keys already sit on the signal (your choice
of 2026-12-23).

### Blocks of a function block type

PolyMX's first interlock and its sled's move with speed changes (built as a function block on 2026-12-24),
and a made-up guard to show a third type:

```toml
[function.Interlock1]
type = "mutually_exclusive"
members = ["FlipperUp", "FlipperDown"]

[function.SledProfile]
type = "move_profile"
axis = "Sled"

[function.MaintenanceHold]
type = "held_guard"
require = { SafetyDoorClosed = true }
refuse = ["Sled", "Light1", "Light2"]
```

- **A table per block, named as the block.**
- **What the two types do** (`ethercat-realtime/src/functions/utility.rs`): `mutually_exclusive` refuses
  switching a member on while another member is on. `held_guard` makes a virtual signal under the block's own
  name that a client writes: while it is true, every command to a `refuse` target is refused. Switching it on
  is refused unless every `require` level holds at that moment; it is not checked again afterwards.
- **Types come from a list the machine's `main` builds**, as device families do: the generic crate gives the
  types it has, and a machine adds types of its own. Each type is a name, the keys it takes, and the function
  that adds a block of it to the configuration.
- **Order.** Blocks from the file are added when the file is loaded, in file order, so they run before every
  block the machine adds in code. Where two blocks set the same output in a cycle, the later one wins: a
  block in code can overrule one from the file, never the other way round.
- **The key is `type`**, not `kind`: `kind` is already a key of a signal's table and the word for a target's
  kind. 0.0.5's `[[interlock]]` used `kind`.

Weighed: a fixed set of types inside the file's crate. Less code; a machine could then not offer a type of
its own to its file, and every new type would change that crate.

### Not in the file

- **Virtual signals of their own** (you, 2026-12-24: "I don't see any use for creating a signal that is not used
  by any function"). A function block type makes the virtual signals it needs, as `held_guard` and
  `move_profile` do.
- **Notes** (you, 2026-12-24: "it should just be a documentation file, where the generated interface
  specification lands in the same directory. Having it in the configuration means it ships to the customer").

### The machine's own table

```toml
[polymx.light_lift]
um_per_revolution = 1000
```

One top-level table named as the file's `machine` key. The loader does not read it and hands it to the
machine's code, which reads it into types of its own. Everything else at the top level stays refused when
unknown. PolyMX needs this table only if question 7 leaves the lights in increments: the lift's abstraction
then converts, and needs the number above. The lift's offset is not an example: it is no longer needed
(`server-architecture.md`, section 16).

### What is the machine's and not the computer's

```toml
[realtime]
max_commands_per_period = 16
max_unprocessed_periods = 16
mailbox_requests = 8

[clients]
unread = 1024
queue_wait_ms = 1000
```

Both tables optional; a key left out keeps the code's default, which stays the one source of that value.

## 4. The command line, and a machine's `main`

What differs between the rig, the bench and a test computer:

| Argument | Meaning |
|---|---|
| the machine file | Its path |
| `--interface <name>` or `--sim` | The real ring, or the simulated one |
| `--address <ip:port>` | What the gRPC interface listens on |
| `--priority <n>`, `--core <n>` | The cycle thread's; with a priority, memory is locked, as the demos do |
| `--debug-objects` | SDO read and write for clients |
| `--check` | Everything the start reports before it touches the bus, then exit; 0.0.5 has `--check-config` |

Weighed: these in the file too. One place less, and a file that differs per computer, which a machine file
kept in the machine's repository should not.

`main` shows how the machine is built, step by step (you, 2026-12-24: "the load could be expanded a little in
the main to show the configuration loading steps, to make it clear how the machine is built. The function
blocks should probably be defined in the main as well, as it is one of the main pieces of machine
configuration, so it should be visible as the first thing when looking at the machine code"). Arguments are
parsed with `clap`. Nothing calls `main`'s code back:

```rust
// Provisional names.
fn main() -> Result<(), Box<dyn Error>> {
    // What differs per computer.
    let args = Args::parse();

    // The machine file: devices and signals, with their limits, scales and setups.
    let file = MachineFile::read(&args.machine)?;
    let mut config = file.devices_and_signals(&families())?;

    // The machine's own function blocks, written here.
    config.on_cycle("Ejector", ejector(&mut config));

    // The function blocks the file names, of these types. Last, so that the fallback has the
    // last word over every block above.
    file.function_blocks(&mut config, &function_block_types())?;

    // The bus, the realtime part, the front end and the gRPC interface, until a signal stops it.
    run(config, &file, &args, abstractions(&file))
}
```

- **The order of the blocks is `main`'s**, and visible there. Blocks from the file are added where `main` calls
  for them; after the machine's own, they have the last word.
- **`run`** is what is the same for every machine: open the real or the simulated bus, start the realtime part
  with the file's queue sizes, start the front end with the file's client limits and display groups, serve
  the gRPC interface on the address given, stop everything on a signal.
- **`--check`** ends in `run`, after the configuration's own check and before the bus is opened. It reports a
  wrong name in the file and a wrong name in the machine's code alike, since the configuration keeps every
  problem until then.

## 5. Order of work, if accepted

1. Limits, unit and scale in the file; the translation writes them and the axis setup; `conversions` goes.
   **Built on 2026-12-24**, with the scale as one conversion for every numeric target.
2. Function block types in the file; PolyMX's interlocks and its move profile move there.
3. The machine's own table; the two optional tables.
4. `load` and `run`, and PolyMX's `main`.

Each is one step with its tests.

## 6. Your answers (2026-12-24)

1. Limits, unit and scale: **on the signal**.
2. Function block types: **a list that can be added to**.
3. What differs per computer: **the command line, with `clap`**; `main` shows the loading steps and the
   machine's function blocks, as in section 4.
4. Supervision: **a fallback function block**, "it will have to be worked out in a little more detail":
   section 7.
5. `group`: **to the front end, as a display group**. The front end's description of a target gets it, and the
   gRPC interface passes it on; the port stays without it.
6. `note`: **not in the configuration**; a documentation file beside the generated interface specification.
7. The lights' direction: **a direction in the scale**, written as a negative `device` (you, 2026-12-24: "Couldn't it just use a negative number?"; "switch").

Also decided: no virtual signals of their own in the file.

A calibration of an axis's position, for a spindle or a worm wheel, was an example in the discussion and is not
built for the split (you, 2026-12-24). Where it would fit: a correction table for the position beside the
scale, as data and not as code.

Built on 2026-12-24 on your wish that "conversion on axes [...] use the exact same code as the other targets":
the scale is one conversion that every numeric target takes (a number, a measurement, an axis's parts), with
the same rounding and limit rules everywhere. Two pieces stay the axis's: applying that scale to the position,
distance or speed inside a command, and a rotary axis's wrap.

## What is still open (2026-12-28)

- **To discuss when the design is presented** (you): one heartbeat per fallback block, or a lease per client.
- **Choices made while building, not reviewed by you**: a number is rounded and a measurement is not, so an
  axis's position, speed and move end read as decimals; a negative scale does not turn a homing method's
  sides; a fallback's `axes` takes only `"stop"`; a heartbeat toggle revives at once.
- **Changed on 2026-12-28**: `move_profile` has no values in the file any more (you: "These are currently
  communicated over gRPC, so it should probably not be fixed in the ethercat server"). Its changes start at 0,
  and a change whose speed is still 0 fits no move.
- **Not built**: the documentation file that replaces the `note` key, and the generated interface specification
  it sits beside; a scale on a virtual signal; the machine's own table (nothing needs it).
- **Checked on 2026-12-28**: a scale attached in code, after the load, to a signal whose limits are in the
  file. The limits are then in that scale's unit, in the description and for a command
  (`ethercat-machine-file/tests/mechanics.rs`, on a number; an axis's limits are settled in the same step of
  the start, not tested apart).
- **PolyMX's file** is still written by `polymx-translate` from 0.0.5's three files; no file kept by hand
  exists. `light-lift.offset_um` is not carried over.
- **Still in PolyMX's code**: the device families, the signal names its code uses, the period, the fallback's
  quiet time, and the simulated ring. The sled's encoder output count is a key of the drive's table in the
  file already (`encoder_output_pulses`); PolyMX's code holds the number only for `polymx-translate`, because
  0.0.5 keeps it in its drive profile and not in its three files.
- **Names** in this text are the proposal's; the code's differ (`Machine::load`, `Machine::config`) and are
  provisional there too.
- **Not written**: the architecture document's section on the machine file's format (a TODO heading there).
- **Not verified**: anything on a drive or the real bus; `--interface` is only compiled.

## 7. The fallback function block, worked out

What 0.0.5 has, to carry over (`config/machine.toml`): twelve outputs marked `supervised`, each with a
`fallback` of a level, counts, or `"hold"`; and for the axes `on_supervision_loss`, one of `continue`, `stop`
and `return_home`, the last refused at load. 0.0.5 ties an output to the session that commanded it.

As a function block type:

```toml
[function.Supervision]
type = "fallback"
quiet_ms = 200
outputs = { FlipperRelease = false, VisionLightTop = 1000, FlipperVacuum = "hold" }
axes = { Sled = "stop", Light1 = "stop", Light2 = "stop" }
```

- **The heartbeat.** The block makes a level a client writes, `<name>.heartbeat`, and a level every client
  reads, `<name>.alive`. A client toggles the heartbeat. When it kept one level for `quiet_ms`, the block
  calls its clients quiet. `quiet_ms` becomes a number of periods at the start, at least two.
- **While quiet**, in every cycle: each listed output is set to its fallback; `"hold"` leaves it as it is.
  A client's command to a listed output or axis is rejected with the block's name. A front end that stalls is
  covered, since no heartbeat arrives then either.
- **Axes.** At the moment the clients go quiet, each listed axis is given a stop, once. An axis that is not
  listed finishes its move, which is 0.0.5's `continue`. `return_home` is not offered: it starts motion at the
  moment nobody watches.
- **Coming back.** When the heartbeat toggles again, commands are taken again. Outputs stay at their fallback
  until a client commands them; nothing is restored.
- **The last word.** `main` adds the file's blocks after its own (section 4), and the file lists the fallback
  block last. A function block's set passes no guard (decided 2026-12-24), so only the order protects a
  fallback from a block that sets the same output.
- **One heartbeat per block, not per client.** The block does not know who commanded an output. A machine
  with two clients that are responsible for different things has two blocks, each with its heartbeat and its
  own outputs. A debug panel then does not keep the QC application's outputs alive by being connected.

Your answers (2026-12-24): one heartbeat per block "is fine for now, it will be discussed when the design is
presented"; outputs stay at their fallback until commanded; `quiet_ms` in the file is "good for now"; "the
fallback waits for the new interface", so the first step of the switch does not drive it.
