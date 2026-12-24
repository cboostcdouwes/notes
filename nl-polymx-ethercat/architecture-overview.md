# The split EtherCAT server in half an hour

For readers who know the 0.0.5 server. It starts with the whole design on one page, then follows a command
from a client to the wire and back, then takes each part in turn.

This is a guide, not the reference. Interfaces, names and values live in their sources, and the text names the
source rather than repeating them:

- `server-architecture.md`: what is settled. Sections are named in italics, e.g. *The port*.
- `server-architecture.unsettled.md`: what is still being designed. Its sections are cited as "unsettled, *Name*".
- `split-architecture.draft/`: the draft code that runs in tests on a simulated ring.

Marks used here:

| Mark | Meaning |
|---|---|
| (none) | Settled in `server-architecture.md`. What is built counts as settled until the user's final review. |
| **Draft** | What the draft code does where the settled document says nothing, or says something else |
| **Leaning** | The user's stated preference, not decided |
| **Open** | Not decided. Where it is discussed is named. |

Names in code are provisional unless the settled document lists them as settled.

## 1. The whole design on one page

![](server-runtime.svg)

**The problem it solves.** In 0.0.5 the gRPC handlers call driver methods while the cycle thread calls
`update()` on the same drivers. Every driver locks its state, and a slow handler can delay the cycle. Logic
that must react within a cycle has no place to run: a client is too slow for it, and adding it to the cycle
makes one more party to the locks.

**The cut.** One server process, cut into parts that share one interface:

- **The realtime part** is one thread, the cycle thread. It owns the bus, every driver and the machine's
  realtime logic, so nothing in it takes a lock.
- **The front end** serves the clients over gRPC, and is where the machine's abstractions live, such as the light
  lift's two axes as one. It never touches a driver.
- **The port** sits between them. Commands go down, and state and events come up. Nothing the cycle does
  on the port waits for the front end.

**Generic server, machine crate.** The generic server knows no machine. A machine has a small crate of its
own. That crate holds its `main`, its function blocks (Rust closures that run in the cycle) and its machine
file. `main` builds the server from the generic crates and starts it.

**How fast a behaviour has to be decides where it goes** (*What belongs where*). The example is a plotter on a
linkage:

| Place | What belongs there | The plotter |
|---|---|---|
| Clients | General behaviour, described in broad movements. Latency can be large | Send batches of nodes of a Bézier path |
| Front end | Fast, but not realtime: a late step costs time, not correctness | Makes linear moves of the nodes and submits them quickly enough |
| Realtime part | Without it the machine fails to function or takes a wrong action | Carries out the moves every cycle: interpolates, and works out the linkage's joint positions |

Two refinements (user, 2026-12-23). A sequence that only commands an output and waits for a signal is a function
block too, although it is not hard realtime: a hand-over of four such steps took 7 periods as a function block and 10 from
above the port. Behaviour that computes, such as the plotter's making of moves, gets a place in the front end
later, as an optional module.

**Six statements that carry the rest:**

1. Everything that touches hardware happens on the cycle thread, in a fixed order, once per period.
2. A client's command is a message. The cycle takes it at the start of a period, decides it, and answers
   with an outcome that names the period.
3. Machine logic that must react within a cycle, or that waits for signals step by step, is a function block:
   plain code that runs in the cycle.
4. A driver speaks its device's values only. What a value means (inverted, in micrometres) is a
   conversion the machine attaches, applied by the cycle.
5. Tests run the real drivers against simulated devices, through the same bus interface as the real ring.
6. The machine's own abstractions (the light lift as one axis, the lights' curve) are code of the machine's
   crate above the port, never in the cycle.

What it costs: the answer to a write to a device comes up to about two periods later than in 0.0.5, a handler can no
longer ask a driver anything directly, and the boundary between the generic server and a machine's crate must
be kept, with versions on both sides.

## 2. One cycle

![](server-cycle.svg)

Every period the cycle thread does six steps, always in this order (*One cycle*):

1. **Exchange.** One process-data exchange with the whole ring.
2. **Decode.** Each driver reads its device's input bytes and updates its readings. If the exchange failed,
   no device is decoded. Readings that come from the ring then count as not known, and keep the period they
   were last fresh in. Then each driver gets the answer to its SDO transfer, where one came.
3. **Commands.** Each queued command passes the checks and the guards, then goes to its target (section 3).
4. **Cycle functions and sequences**, in the order the machine added them. They also run when the exchange
   failed.
5. **Encode.** Each driver writes its device's output bytes for the next exchange.
6. **Publish.** The whole state of this period, and its events, go to the port.

Two timing facts follow from the order:

- A function block sees an input one exchange after it changed. What it sets leaves with the next exchange.
- What a cycle function sets in step 4 overrides what a command set in step 3 in the same period. The last
  set wins.

**Draft**: the realtime crate's modules are laid out by when their code runs. `cycle` runs every period,
`start` runs once before the first period, and `runtime` holds the threads. The bus and the driver interface
each have a module of their own.

The cycle runs whether or not any client is connected. Function blocks, sequences and supervision keep
running when no command arrives and when the front end stalls.

## 3. A command, end to end

This is the path that 0.0.5's "handler calls driver" becomes. The layers a write passes on its way down,
and a reading on its way up:

![](server-driver.svg)

The example: a client closes a clamp (a digital output) and moves the sled (an axis).

**In the front end.** The client names the target. The front end resolved that name to a target number once,
from the port's description. It builds a `Command { id, target, value }` and calls `submit`, which never
blocks. A full queue returns `Full`: the front end has more commands than one cycle takes. The
caller then waits for room, for at most a time the machine configures. After that the command is not given and the
client is told. No command goes ahead of another, a stop included.

**Several commands at once.** `submit_all` queues a group of commands all or none, and one cycle takes them
all, in order. Each still has its own outcome: one can be rejected while the others are applied. **Open**, and
it matters for a move given with its speed: when the speed is rejected, the move still runs, at the old speed.

**Waiting.** The command sits in a bounded queue until the next cycle reaches step 3, up to one period. That
cycle takes every command queued at that moment. The exception is a front end that is too far behind on
events: while there is no room for an outcome of every queued command, the cycle takes none.

**In step 3, in this order** (**Draft**: the order is the draft's, `apply` in
`ethercat-realtime/src/cycle/mod.rs`; the settled document gives no order):

1. **General checks**, the same for every target. The ring must match the configuration
   (`RingMismatch`). The target must exist (`UnknownTarget`), be writable (`ReadOnly`) and take this kind of
   value (`WrongValueKind`). While the ring is not exchanging, the driver is asked whether it can take the
   value anyway, and if not the command is rejected with `NotExchanging`.
2. **The guards**, every `on_command` function in the order added. The first refusal ends the command, with
   the guard's name and reason.
3. **The core** (`Core::to_device` in `cycle/io.rs`). It applies three checks, then the conversion:
   - an axis rejects a command it does not have (`NoSuchCommand`; section 7 says which those are);
   - the value must be within the target's limits;
   - a move by a distance is turned into a move to a position;
   - the conversion turns the value into the device's value, which is checked against the driver's limits.
4. **Dispatch.** A binding table maps every target to its owner and its local number on that owner. The
   owner is either a device slot or the cycle itself:
   - **A device's target** (the clamp, the sled): the core calls `apply(local, value)` on that device's
     driver. The driver stores what it must send: an output bit, or the axis's next setpoints and state
     machine. It can still reject with its own reason.
   - **A virtual signal**, or an axis's speed or acceleration setting (section 7): the value is stored in the
     readings at once.

**Back out.** Step 5 encodes the driver's stored values into the device's output bytes, and the next
exchange carries them. For the sled, the driver's state machine produces control word and setpoints over
the following cycles until the move is done. The axis reading shows progress every period.

**The outcome.** Every command the cycle takes gets exactly one outcome: `Applied`, or `Rejected` with a
reason. It arrives as an event, and the front end routes it to the client that sent the command.

- **`Applied`** means that the device on the ring received the value, or that the virtual signal holds it. It
  does not mean that a move is done: that shows in the axis's reading.
- A rejection, and a write to a virtual signal, is answered in the cycle that took the command. A device's
  target is answered one period later, in the cycle whose exchange carried the value. While exchanges fail,
  that outcome waits.
- A cycle function that sets the target again later does not change the outcome.

A guard is the only part of a machine's code that rejects a command. A cycle function that overrules clients
on a target therefore comes with a guard on that target, so that clients are told (*Function blocks*, the
rules).

## 4. The port

The port is the only interface between the realtime part and the front end, and the one most worth
understanding exactly. It is defined in *The port*, with its types, and in the draft's `ethercat-port`
crate. It has five channels. How the threads use them, with the front end still drawn dashed, as not settled:

![](server-communication.svg)

| Channel | Direction | Mechanism |
|---|---|---|
| Description | up, once | Fixed after the start: every target with its name, kind, limits, unit, device and an axis's features; the devices; the function blocks; the boot id; differences between the ring and the configuration |
| Commands | down | Bounded queue, one writer, one reader; submitting never blocks; a cycle takes everything queued |
| State | up, every period | Latest value: the reader gets one whole period and may skip periods |
| Events | up | Bounded queue: outcomes and changes, in order. An outcome always has a reserved slot; a dropped change is counted |
| Mailbox | both | SDO requests, served off the cycle by a separate thread |

The rules that make it safe:

- The cycle's end of every channel neither waits nor allocates. A stuck front end cannot delay the cycle.
- Only owned, plain data crosses. The sides share no lock, reference or callback.
- Loss is always visible. A full queue returns `Full`, a skipped period shows in the period number, and a
  dropped change is counted in `events_lost`. Outcomes are never dropped.
- Targets are numbers. Names are resolved once against the description.
- Values are a closed set (`Value`). A target's kind fixes which values it takes and which it reports.
- Each queue has its own size. The command queue holds the most commands one cycle handles. The event queue
  holds what a period can bring, times the periods the machine allows the front end to leave unprocessed.
- The two full queues mean different things. A full command queue makes the front end wait a cycle. A full
  event queue is an error: the front end fell further behind than the machine allows. **Open**: what that
  error triggers beyond a dropped change being counted (unsettled, *The port*).

**What a command is** (decided 2026-12-21; the user's words are in `device-support-growth.rounds.md`). A command is one write of one value to one target,
with one outcome. For an axis, that value is one of the axis's commands. `Value` stays a closed set, so a
machine cannot add a new kind of target without changing the port. No typed interface per kind is added on
top of `Value`. What holds for every drive stays in the realtime crate on purpose, so that no driver
implements those rules for itself: conversions, limits, an axis's features, a move by a distance. Adding a drive
changes no code in the core.

**Changes.** A changed value is an event, except for positions and measurements, which are read from the state.
An analog signal is a plain number, so every change of an analog input's counts is an event. One target can have
several changes in one period, in order.

**Parts.** A target can be a part of another: the description states it (`part_of`), and its name is
`<whole>.<part>`. An axis's conditions are parts of the axis. A machine names a sensor once; the sensor's further
signals and its condition are its parts, such as `Distance0.quality`. A safety block's copy latched at the last
stop is `<block>.at_stop`.

**Growing the port.** Most enums a front end reads are `#[non_exhaustive]`, and so is each of `Event`'s values: a
new value or field does not stop a front end from compiling. `AxisCommand` is not, so the compiler names every
driver that lacks a new command.

## 5. The front end

The front end serves clients through one pump thread and a client handle. Each client gets the answers and values
it asked for and nothing else. Decided on 2026-12-23 (*The front end*; the reasons and measurements are in
`frontend.md`). The draft has the generic part in `ethercat-frontend` and the new gRPC interface in
`ethercat-grpc`. The switch from 0.0.5 is not built.

- **A server has one front end**, because the port has one owner per side. `main` gives it the port, and it serves
  until shutdown. It never touches a driver: all it knows of the machine is the description, the state and the
  events.
- **The pump** is one thread, the port's only reader. It gives each client the outcomes of its own commands and
  the readings of the targets it follows. Following starts with the present reading; after that one comes
  whenever it differs from the last one sent, but no more often than the client asked. Without such a least
  time, a position comes in every cycle it moves.
- **A client handle** is one client's connection to the pump. The gRPC part holds one per connection; the
  machine's own services and a test each hold one.
- **A command is submitted by its caller**, not by the pump, behind a lock that the cycle thread never takes. A
  client's own commands keep their order; between clients that wait for room it is not kept.
- **A client that stops reading is disconnected.** A client that leaves cancels no command it gave: a script may
  give one command and exit.
- **gRPC is the one transport.** A round trip on one PC measured about 0.1 ms, so a faster one is not needed.
  Something else later, such as ROS 2 nodes, is another user of the handle.
- **The front end needs no change for a new machine**: the protocol has the kinds of target, and the names come
  from the machine. A client asks for `Sled` and gets an axis.

**The switch from 0.0.5 takes two steps.** First the new back end behind 0.0.5's gRPC interface, so that today's
clients keep working: PolyMX's services are then code on the handle. Then the new gRPC interface, to which clients
move. In the first step 0.0.5's session calls are answered without effect: nobody owns an output, and every client
may command. The fallback that 0.0.5's sessions gave is gone in this step: no function block is added for it.

**Draft**: the new gRPC interface (`grpc-interface.draft/`; accepted by the user, with a thorough review to
come) is one service of plain calls for every machine: describe, command, read, follow. Targets go by name. A
command's call returns at its outcome. The client's version travels as call metadata, and commanding needs a
compatible one. A machine's `main` binds an address and calls `ethercat_grpc::serve`.

**Clients that go quiet** are not the front end's concern. The generic server does nothing when a client
disconnects: outputs keep their values. A machine that wants supervision adds it as a function block: a
heartbeat virtual signal, a guard and a cycle function (*A client that goes quiet* shows the whole block). A
stalled front end is covered by the same block, since the heartbeat stops then too.

**Abstractions.** 0.0.5's gRPC handlers do machine logic: the light lift's two axes as one, the lift offset, the
lights' curve. In the split design that is code of the machine's crate above the port, as is sending the `Enable`
that the drivers now wait for (*Axes*).

- One command to an abstraction becomes several to the machine. It checks what it can from limits and readings
  before it sends anything, and stops what started when another part was rejected.
- Its readings are a period or more old, and it does nothing while it stalls. **Nothing in it may protect the
  machine**: that is a guard's or a cycle function's job.
- A function block cannot use an abstraction.

**Open** for the front end (unsettled, *Front end and clients*):

- How it is stopped, and what `main` does when it ends.
- Where each of 0.0.5's gRPC calls goes in the first step. Its fault and stop histories have no counterpart below
  the port.
- The Python client, and how abstractions are described to clients.
- How it gets what it needs of the machine file (proposed, not decided: `machine-configuration.proposal.md`).
  **Leaning**: `main` reads the file and hands each part a
  typed configuration of its own.

## 6. Machine logic in the cycle: function blocks

A function block is a machine's code that runs in the cycle (*Function blocks*). It replaces 0.0.5's
`[[interlock]]` rules and any logic a client is too slow for. It can do everything a client can, on every
kind of target, axes included, and set what a client cannot.

There is no trait to implement. A machine adds closures to the configuration in `main`:

| Call | Runs | May |
|---|---|---|
| `on_cycle` | Every period, step 4 | Read and set any target |
| `on_command` (a guard) | For every client command, step 3 | Read and set; reject the command |
| `sequence` | An `async` function resumed once per period | As `on_cycle`, plus wait for periods or a condition |

The rules (*Function blocks*, the rules):

- **Order.** Commands first, each through the guards in the order added; then cycle functions and sequences
  in the order added. The last `set` in a period wins, so a function that must have the last word is added
  last. The configuration code reads in the order it runs.
- **A function's own `set` is not a command.** It passes no guard: code in the cycle is trusted.
- **An input that is not known reads as nothing**, after a failed exchange for instance. Each function
  decides what that means. Outputs and virtual signals are always known.
- **Realtime rules.** No blocking, no allocating, bounded work per period. Only review and tests enforce
  them.

**A real case: the sled's return stroke.** PolyMX's sled returns fast, passes the laser scanner slowly, and goes
on fast, without stopping. A client that polls the position changes the speed too late. In 0.0.5 this is a
command of its own, `Sled.MoveProfile`; the drive has no queue for it, so the driver keeps the list of changes and
watches the position every cycle.

Here the driver needs one general rule: a move given during a move replaces it. The function block `move_profile`
(`functions/utility.rs`) reads the axis every cycle and, when the position passes a point, sets the speed and gives
the same move again. The client writes the points, the speeds and their count to virtual signals and gives the
move, all in one group. The block reacts as early as the driver did, no driver carries the list, and a machine
without such a move does not add the block. A change the axis cannot follow stops it, and the block refuses
moves until it is homed.

**Virtual signals** connect clients and function blocks (*Virtual signals*). A virtual signal is a value no
terminal backs. It is read-only for clients, or client-writable, in which case a client's write is a command
that passes the guards. A client switches a function block on through one, and two function blocks share
state through one. After a restart every virtual signal is back at its initial value. The server does not
track who wrote one.

**Conditions**, such as a device's fault, are read like a digital input that is true while the condition lasts.

**What a function block is not for:** an axis's travel. The machine states travel as a limit on the axis, the
cycle rejects a move beyond it, and the drive's own limit is the backstop. A guard is for a limit that depends
on something else, such as no travel past a position while the flipper is up.

## 7. Values and their meaning

**Conversions** (*Conversions*). A driver works in its device's values only. The machine attaches a pure
function to a signal, such as `Inverted` or `Linear`. An axis's conversion becomes a scale only (decided
2026-12-24, not built; *Conversions* still shows a linkage). Function blocks and clients see the
converted value under the signal's one name, so a guard and a client never disagree. The cycle applies the
conversion at every read and write. For an axis it converts moves and followed speeds; a stop or a home reaches the drive as
given.

**Limits** (the limits in *The port*). There are two sources. The driver declares what its device fixes, and
the machine states what its mechanics fix, in the signal's unit. The cycle checks both in one place. A value
outside a limit is rejected, never lowered as 0.0.5 lowers a speed. An axis without stated travel has none,
which suits a rotary table. A virtual signal that holds a number can have limits too.

**An axis is the same on every drive** (*Axes*). Clients and function blocks do not know which drive is fitted,
so a drive is exchanged for another by editing the machine file.

- **One command set.** Every axis can be enabled, disabled, homed, stopped, and reset after a fault, and can hold
  and resume a move. The other commands belong to a feature (`AxisFeature`), such as positioning or following a speed. An axis has its
  driver's features, or of those the ones its machine states. A command of a feature it lacks is rejected with
  the same reason on every drive, and the start refuses a drive that lacks a feature the machine states.
- **A move carries no speed of its own.** Speed and acceleration are two settings, parts of the axis
  (`Sled.move_speed`, `Sled.move_acceleration`) that the cycle keeps. They start at the machine's highest. A client
  that wants another speed writes the setting and gives the move in one group. A setting written during a move
  is for the next one.
- **A move given during a move replaces it**, at the settings of that moment. One given before the drive took the
  move before it is rejected as busy.
- **The machine states what depends on its mechanics**, once and in the axis's unit: travel, highest speed and
  acceleration, homing, position window. All but the limits can also be in the machine file, in the table of the
  axis's signal. They reach the driver in the drive's units. Values are whole
  numbers, so the unit is also the resolution.
- **Homing methods have names** that are the same on every drive, and each driver knows its drive's number for
  them.
- **The power stage waits for `Enable`**: after the start, a `Disable`, a fault or a loss of power.
- **A command can fail after it was `Applied`.** When a drive does not take it in time, the axis gives it up and
  raises a condition that says so. After a homing, a move
  or a followed setpoint the axis reads `Error` until it is homed; after an `Enable` it stays off until the next
  one.
- **While exchanges fail** an axis takes only `Stop` and `Disable`.
- **A move by a distance** is worked out by the cycle and reaches the driver as a move to a position.
- **A rotary axis** starts its position over after every turn, and only a drive that can do that has one. A move
  to a position may name the way round; without one it goes the shorter way.
- **Refusals and conditions** have the same names on every drive, except for what one drive alone has.

**Open**: where the two built drives still behave differently (unsettled, *Axes*).

## 8. Drivers and the bus

*The device interface* settles how a driver is written and added. The cycle knows no
device model: what a device's bytes mean is known only to its driver.

- A **device family** is a crate with a factory for its models, the drivers and their simulated devices (the
  draft's `ethercat-devices-*` crates). It knows its hardware and nothing of signal names or the machine.
- The **factory** checks a device's configuration before the bus is touched. It declares one target per
  signal wired to the device, and returns the driver.
- A **driver** implements the `Device` trait. Only the cycle thread calls it, so it holds its state without
  locks:

  | When | What the driver does |
  |---|---|
  | Before the bus is touched | Gets what the machine states about each target, and answers what the device can do itself |
  | During the ring's start | Sets its device up over SDO. It may block here, and only here |
  | Every cycle | Decodes input bytes to readings, applies commands, encodes output bytes |

- **What the machine states must meet what the drive can do.** A rotary axis, a reference kept without power,
  the features in use: where the drive cannot do it, the start reports it.
- **SDO while the cycle runs.** A driver asks without waiting, the mailbox thread carries the transfer out,
  and the answer comes in step 2 of a later period. That path is the orange one in the port diagram.
- **Adding a driver changes no code of the generic server.**
- **Draft**: the cycle holds one **slot** per device: the driver, its ring position, its input and output byte buffers,
  and the targets it owns. Decode, apply and encode all go through the slot, all on the cycle thread.

**The bus** (*The bus*) is one interface with two implementations: the real ring through EtherCrab, and a
simulated ring. Nothing outside the real implementation names an EtherCrab type.

- The start is a fixed order: discover the ring (PRE-OP), let the devices configure themselves over SDO, lay
  out the process image from what they declare, then SAFE-OP and OP. During the start, SDO access may block.
- The bus states how many devices and how many bytes of process data it carries, and the start refuses a
  ring that needs more. **Draft**: the number of devices is the machine's to choose when it opens the bus.
- Each period has one exchange for the whole ring. An exchange that not every device acknowledged is an
  error, and it must not allocate.
- While the cycle runs, SDO goes through a separate mailbox handle, used by the mailbox thread and never by
  the cycle thread.
- Distributed clocks are postponed. Adding them changes only the bus and the cycle's wait.

**SDO for clients**: only on a server started with a debug flag. In production clients have none (decided
2026-12-21; in the draft an option of the gRPC service).

## 9. A machine's crate and its `main`

*The parts* lists the crates. A machine's crate takes these from the generic server: the machine-file utility,
the device families, the realtime part, a front end, and the test kit. It writes its own `main`, its function
blocks, its machine file and their tests.

`main` builds everything as local values; nothing calls back into it (*A machine's server: `main`*):

1. Read the arguments.
2. The machine-file utility turns the file into a configuration, given the device families the file may
   name. The bus is not touched, so a machine file can be checked without hardware.
3. Attach conversions and limits, and add function blocks, in code.
4. Open a bus: the real ring, or a simulated one.
5. Start the realtime part. This returns the port and a handle on the cycle thread, also when the ring does
   not match the configuration (below).
6. Hand the port to the front end, which serves until shutdown.
7. Stop the cycle thread.

**The machine file** stays, so rewiring needs no rebuild: which signal is on which channel, and its name, are
in the file. What changes is who reads it. The realtime part depends on no file format and only sees a
configuration built by code. Each device family's configuration is a plain Rust type, and the file's keys for
a device are that type's field names (*The machine file*). Function blocks, limits and supervision are
the machine crate's own, not the file's.

A machine lists its ring's devices in the file or builds them in code. **Open**: the file's format (*TODO* in
the settled document).

**A ring that does not match.** When a declared device is missing or is another model, the ring stays in PRE-OP
and drives no output. The port still opens, its description lists the mismatches, and every command is
rejected. A device nothing declares has the same effect, unless `main` allowed it; it then stays in PRE-OP
while the rest runs. `main` decides whether to exit or keep serving so that a client can show the mismatches.

## 10. Testing without hardware

*Testing without hardware*: the whole stack runs on the real driver code, with a simulated device per model
below each driver and a simulated ring as the bus. A test builds a configuration, steps the cycle one period
at a time, sets simulated inputs, and checks readings, outcomes and the bytes the drivers wrote. The generic
server and a machine's function blocks are each tested on their own. 0.0.5's `Simulated` driver goes away. On hardware, the draft's real bus has run on a bench with only a coupler.

## 11. From 0.0.5

*Where each piece of 0.0.5 goes* maps every part of 0.0.5 to its place in the split server. The changes most
likely to surprise someone who knows 0.0.5:

- A handler no longer gets a driver's answer at once. It gets an outcome event up to about two
  periods later.
- `[[interlock]]` becomes a guard in code. Sessions, leases, heartbeats and fallbacks leave the generic
  server and become a function block a machine may add. Until a machine adds it, no output falls back when a
  client goes quiet.
- `active_low` and `uu_per_mm` leave the drivers and become conversions.
- A speed above the maximum is rejected, not lowered. A move names no speed: the axis's settings hold it.
- `Sled.MoveProfile` leaves the driver and becomes a function block.
- Device profile files become code in the driver.
- One gRPC service per device becomes named targets of a fixed set of kinds.

## 12. What is open

The settled document's TODO headings, and what the unsettled file marks open, in the order a reader meets
them above:

| Area | Where |
|---|---|
| Whether a rejected command stops the others of its group | unsettled, *The machine file* |
| What a full event queue triggers | unsettled, *The port* |
| Where 0.0.5's gRPC calls go; how a front end stops; what it gets from the machine file | unsettled, *Front end and clients* |
| The Python client | unsettled, *Front end and clients*; *TODO* in the settled document |
| What else the machine file holds: limits, conversions, predefined function blocks | unsettled, *The machine file*; `machine-configuration.proposal.md` |
| A stop path from machine protection to the hardware | unsettled, *Failures* |
| Failures and who notices them | unsettled, *Failures* |
| Whether the description carries a drive's fault code table | unsettled, *The device interface* |
| The machine file's format | *TODO* in the settled document |
| An axis's reading split into targets of their own, being tried in a copy | unsettled, *The machine file* |
| Axis behaviour: where drives differ, what is open, what has no place yet | unsettled, *Axes* |
| Converting 0.0.5 step by step | *TODO* in the settled document |

## Upkeep

Kept current by the explanation session (`explainability-brief.md`) whenever a design decision changes
something above. The sources stay the authority: where this guide and a source disagree, the source is
right and this guide is out of date.

Last checked against `server-architecture.md`, `server-architecture.unsettled.md` and `split-architecture.draft/`
on 2026-12-24, after the call-in that the move profile is in the draft.
