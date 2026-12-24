# Proposal: where every part of a machine's configuration comes from

Worked out on 2026-12-24 on your request ("Work out how the configuration would get all of the missing
parts"). **Not decided, nothing built.** Revised the same day after the explanation session's check.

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
| Virtual signals | Code only (`Config::virtual_signal`) | The file, where a block from the file needs one |
| What only the machine's own code reads | Dropped by the translation | The file, in a table of the machine's own |
| What differs per computer: network interface, listen address, thread priority, core, debug access | Demos: command line. No `main` for PolyMX exists | The command line |
| What is the machine's and not the computer's: queue sizes, client limits | Hard-coded defaults (`RealtimeConfig`, `ClientLimits`) | The file, optional tables |
| A note on the hardware for a reader (the laser scanner on the sled's encoder output) | Nowhere | The file, a `note` key |
| 0.0.5's `supervised`, `fallback`, `on_supervision_loss` | Dropped; a function block for it exists in one test only (`polymx-machine/tests/machine.rs`) | Open, question 4 |
| A signal's `group` | Read by the loader, used by nothing | Open, question 5 |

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
note = "The laser scanner is wired to this drive's encoder output."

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
  unit. The file is loaded before the code attaches the conversion; whether the configuration takes them in
  that order has to be checked when this is built.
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

### Virtual signals

```toml
[virtual.Heartbeat]
initial = false
client_writable = true
```

A made-up example. Only where a block from the file needs a virtual signal that no block creates itself.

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

`main` in two calls, so that nothing calls its code back:

```rust
// Provisional names.
fn main() -> Result<(), Box<dyn Error>> {
    // The arguments and the file: devices, signals, limits, scales, blocks of the types given.
    let mut machine = ethercat_server::load(&families(), &function_block_types())?;

    // What only code can state: the machine's own function blocks.
    own_function_blocks(&mut machine.config, &machine.own);

    // The bus, the realtime part, the front end, the gRPC interface; until a signal stops it.
    machine.run(abstractions())
}
```

- **`load`** returns the loaded machine: the configuration, the realtime and client settings, the machine's
  own table, and the arguments. `ethercat_machine_file::Machine` holds part of this already.
- **`--check`** ends in `run`, after the configuration's own check and before the bus is opened. It reports a
  wrong name in the file and a wrong name in the machine's code alike, since the configuration keeps every
  problem until then.
- A machine that wants another order, a second transport or its own arguments writes the steps itself, as
  `server-architecture.md`, section 8, lists them; the two calls are those steps for the usual case.

## 5. Order of work, if accepted

1. Limits, unit and scale in the file; the translation writes them and the axis setup; `conversions` goes.
2. Function block types and virtual signals in the file; PolyMX's interlocks move there.
3. The machine's own table; the two optional tables.
4. `load` and `run`, and PolyMX's `main`.

Each is one step with its tests.

## 6. Questions

1. Limits and scale on the signal, as above, or in tables apart?
2. Function block types: a list the machine can add to, or a fixed set?
3. The command line for what differs per computer, and `load` and `run` for every machine's `main`?
4. Supervision. 0.0.5 marks outputs `supervised` with a `fallback` level, and the axes with
   `on_supervision_loss`: what they do when the client that commanded them goes quiet
   (`server-architecture.md`, section 6, shows it as a function block the machine writes). Should it be a
   function block type, with the outputs and their fallback levels in the file? Then it runs before every
   block in code, and section 6's rule that it is added last, "so it has the last word", no longer holds: a
   block in code could overrule a fallback. Or does it stay in each machine's code?
5. `group`. 0.0.5's debug panel shows the signals under their group ("Flipper", "Vision"). The port lost
   its group field on 2026-12-23, so no client can read it now. Drop the key, or give it to the front end to
   show?
6. `note`. You described a description of the machine generated into a file, so that a client's author knows
   the machine without connecting to it, hardware facts included. Is a free text per device and signal
   enough for that, or should some facts be keys of their own?
7. The lights' direction. Give `scale` a direction, so that the lights read in micrometres upwards in the
   realtime part and the lift's abstraction converts nothing? Or leave them in increments and let the
   abstraction convert, with its number in the machine's own table? Since an axis's conversion is a scale
   only now, a direction in the scale is the one way left to turn an axis round below the port.
