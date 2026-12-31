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

**Generic server, machine crate.** The generic server knows no machine. A machine with code of its own has a
small crate. That crate holds its `main`, its machine file, its abstractions, and the function blocks (Rust closures
that run in the cycle) that the generic server does not have. `main` builds the server from the generic crates
and starts it.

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
6. The machine's own abstractions (the light lift as one axis) are code of the machine's
   crate above the port, never in the cycle.

What it costs: the answer to a write to a device comes up to about two periods later than in 0.0.5, a handler can no
longer ask a driver anything directly, and the boundary between the generic server and a machine's crate must
be kept, with versions on both sides.

## 2. One cycle

![](server-cycle.svg)

Every period the cycle thread first looks whether it is still in control of the machine (below). Then it does six
steps, always in this order (*One cycle*):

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

The cycle runs whether or not any client is connected, and function blocks with it.

**When control is lost** (*When control is lost*). The server is in control while its exchanges with the ring are
whole, which means that every device took part. A cable that is out, a missing device and a server that stalls all
look the same: the last whole exchange is too long ago. The machine file can state the limit
(`control_lost_after_ms`). When it passes, the machine goes back to where it is after a start, with nobody having
commanded anything:

- every device's output goes to its start value, and every axis is stopped, and switched off once it stands;
- commands that wait for their exchange are refused, and so are new ones to a device, as `DevicesNotReached` with
  the cause. An axis still takes `Stop` and `Disable`;
- function blocks go on, and what they set on an output stands until the ring is set up again. They and
  clients can read the integer `bus.control_loss`: 0 while the server is in control, otherwise the code of the cause.

**The ring is set up again by itself** where a device lost its supply, since such a device comes back without its
address and settings. The server does what a start does, while the cycle goes on and clients stay connected. This
resets every device, also those that were never lost: outputs drop, drives lose their power stage, and every axis
has to be homed again. It runs only while control is lost and as many devices are back as at the start, and is tried
until it succeeds. After a cable was out or the server stalled,
the ring is whole without it. A device that does not answer
meanwhile has a condition, `<model>@<position>.not_answering`. **Not yet run on a real ring.**

When exchanges are whole again, each output and axis waits for its next command. An outage shorter than the limit
changes nothing. A function block can ask for the same state, and the server's end goes through it too. While the
ring is silent only the devices themselves can act: an output terminal switches off by itself, and what PolyMX's
drives do is not known.

## 3. A command, end to end

This is the path that 0.0.5's "handler calls driver" becomes. The layers a write passes on its way down,
and a reading on its way up:

![](server-driver.svg)

The example: a client closes a clamp (a boolean output) and moves the sled (an axis).

**In the front end.** The client names the target. The front end resolved that name to a target number once,
from the port's description. It builds a `Command { id, target, value }` and calls `submit`, which never
blocks. A full queue returns `Full`: the front end has more commands than one cycle takes. The
caller then waits for room, for at most a time the machine configures. After that the command is not given and the
client is told. No command goes ahead of another, a stop included.

**Several commands at once.** `submit_all` queues a group of commands all or none, and one cycle takes them in
order. The cycle stops at the first it rejects: the later ones are rejected too, and the earlier ones stay
applied. The client is told which command it was. A move given after its speed therefore never runs at the old
speed.

**Waiting.** The command sits in a bounded queue until the next cycle reaches step 3, up to one period. That
cycle takes every command queued at that moment. The exception is a front end that is too far behind on
events: while there is no room for an outcome of every queued command, the cycle takes none.

**In step 3, in this order** (**Draft**: the order is the draft's, `apply` in
`ethercat-realtime/src/cycle/mod.rs`; the settled document gives no order):

1. **General checks**, the same for every target. The ring must match the configuration
   (`DevicesNotReached`, cause `RingMismatch`). The target must exist (`UnknownTarget`), be writable (`ReadOnly`) and take this kind of
   value (`WrongValueKind`). After a failed exchange, or while control is lost, a device's target is refused
   (`DevicesNotReached`, whose cause `NotReached` lists), except an axis's `Stop` and `Disable`.
2. **The guards**, every `on_command` function in the order added. The first refusal ends the command, with
   the guard's name and reason.
3. **The core** (`Core::to_device` in `cycle/io.rs`). It applies these checks and the conversion:
   - an axis rejects a command it does not have (`NoSuchCommand`; section 7 says which those are);
   - the value must be within the target's limits;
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
the following cycles until the move is done. The axis's state and position show the progress.

**The outcome.** Every command the cycle takes gets exactly one outcome: `Applied`, or `Rejected` with a
reason. It arrives as an event, and the front end routes it to the client that sent the command.

- **`Applied`** means that the device on the ring received the value, or that the virtual signal holds it. It
  does not mean that a move is done: that shows in the axis's state.
- A rejection, and a write to a virtual signal, is answered in the cycle that took the command. A device's
  target is answered one period later, in the cycle whose exchange carried the value. While exchanges fail,
  that outcome waits; when control is lost the command is refused.
- A cycle function that sets the target again later does not change the outcome.

Of a machine's code only a guard rejects a command, and a function block that asks for the start state. A cycle function that overrules clients
on a target therefore comes with a guard on that target, so that clients are told (*Function blocks*, the
rules).

## 4. The port

The port is the only interface between the realtime part and the front end, and the one most worth
understanding exactly. It is defined in *The port*, with its types, and in the draft's `ethercat-port`
crate. It has five channels. How the threads use them, with the front end still drawn dashed, as not settled:

![](server-communication.svg)

| Channel | Direction | Mechanism |
|---|---|---|
| Description | up, once | Fixed after the start: every target with its name, kind, whether a client can write it, limits, unit, device, the meanings of its codes and an axis's features; the devices; the function blocks; the boot id; differences between the ring and the configuration |
| Commands | down | Bounded queue, one writer, one reader; submitting never blocks; a cycle takes everything queued |
| State | up, every period | Latest value: the reader gets one whole period and may skip periods |
| Events | up | Bounded queue: outcomes and changes, in order. An outcome always has a reserved slot; a dropped change is counted |
| Mailbox | both | Reads and writes of a device's objects or registers, served off the cycle by a separate thread |

The rules that make it safe:

- The cycle's end of every channel neither waits nor allocates. A stuck front end cannot delay the cycle.
- Only owned, plain data crosses. The sides share no lock, reference or callback.
- Loss is always visible. A full queue returns `Full`, a skipped period shows in the period number, and a
  dropped change is counted in `events_lost`. Outcomes are never dropped.
- Targets are numbers. Names are resolved once against the description.
- Values are a closed set (`Value`), and a target's kind fixes which it reports: a boolean, an
  integer (64 bits), a float or an axis. Whether a client can write the target stands beside the kind.
- Some integers are codes: an axis's fault, a safety block's state, the cause of a loss of control. The target's
  description lists what they mean (`codes`). A client goes by the meaning of a cause and not by its number, since
  the numbers of the function blocks follow their order in the machine file.
- The two full queues mean different things. A full command queue makes the front end wait a cycle. A full
  event queue is an error: the front end fell further behind than the machine allows. Dropped changes are counted
  and logged, and nothing more happens.

**What a command is.** One write of one value to one target, with one outcome. For an axis, that value is one of
the axis's commands. What holds for every drive is done in the realtime crate, so that no driver implements it
again: conversions, limits, an axis's features. A machine cannot add a kind of target
without changing the port.

**Changes.** A changed value is an event, except for a measurement: a float that no client writes, such as an
axis's position. It is read from the state, and only its coming and going is an event. One target can have several
changes in one period, in order.

**Parts.** A target can be a part of another: the description states it (`part_of`), and its name is
`<whole>.<part>`. An axis is the main case (section 7). Others are a sensor's further signals, such as
`Distance0.quality`, and a safety block's diagnosis, `<block>.diag`, and its copy latched at the last stop,
`<block>.at_stop`.

**The cycle's own targets.** Why the server is not in control, failed exchanges, overruns and the cycle's times are targets named `bus.<name>` on
every machine, read and followed like any other (`bus_target` in `ethercat-port/src/types.rs`). The times tell how
long the function blocks, the exchange and the whole cycle took, and how late the cycle woke. Missed deadlines are
also logged, at most once a second and never by the cycle thread.

**Growing the port.** A new value of an enum, such as a kind of target or a reason for a refusal, is a breaking
release of the port: when a machine's repository moves to it, the compiler names every `match` that lacks the value,
in drivers, front ends and the machine's own code. Running machines and gRPC clients notice nothing. Only `Event`
and its two values are `#[non_exhaustive]`, so an event can get a field without that.

## 5. The front end

The front end serves clients through one pump thread and a client handle. Each client gets the answers and values
it asked for and nothing else (*The front end*; the reasons and measurements are in `frontend.md`). The generic
part is the crate `ethercat-frontend`, the new gRPC interface `ethercat-grpc`.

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

**The gRPC interface** (*The gRPC interface*) is one service for every machine: describe, read, command, follow.
Targets go by name, and the description says what the machine has. A command's call returns at its outcome, and a
guard's refusal names its function block. There are no sessions and no login: the address the server listens on
decides who reaches it. Commanding needs a client version that is compatible with the server's.

**Two clients come with the server** (*Clients that come with the server*), the same for every machine:

- **The debug panel** (`ethercat-debug-panel`) is a program of its own that serves a web page built from the
  description. A machine can add display groups, and a drawing of itself. Whoever reaches the page can command the
  machine.
- **The Python client** (`python-client/`) takes targets by name, so nothing is generated per machine. A name the
  machine lacks fails when the program connects.

**Clients that go quiet.** The generic server does nothing when a client disconnects or stalls: outputs keep
their values. A machine that wants supervision adds a `fallback` function block with a heartbeat signal, which
covers a stalled front end too (*A client that goes quiet* shows how such a block is made). The heartbeat system
as a whole is parked until it is discussed with colleagues.

**Abstractions.** 0.0.5's gRPC handlers do machine logic, such as the light lift's two axes as one. In the split
design that is code of the machine's crate above the port. An abstraction implements `FrontTarget`, and clients
see it as a target like any other. The example is PolyMX's `LightLift` (`polymx-machine/src/light_lift.rs`), an
axis for clients:

- It states which of the machine's targets it is made of (`made_of`), here `Light1` and `Light2`. Clients get
  those described as its parts, and can still command each on its own.
- One command to an abstraction becomes several to the machine. It checks what it can from limits and readings
  before it sends anything, and states what to send when one part was rejected: the lift stops the light that
  started.
- Its readings are a period or more old, and it does nothing while it stalls. **Nothing in it may protect the
  machine**: that is a guard's or a cycle function's job.
- What it needs from the machine file is a table of its own, `[abstraction.<name>]`: for the lift, how much higher
  the second light goes than the first.
- A function block cannot use an abstraction.

**The switch from 0.0.5 takes two steps.** First the new back end behind 0.0.5's gRPC interface, so that today's
clients keep working: PolyMX's services are then a layer on the handle, served beside the new interface on the same
address. Then clients move to the new interface. The first step's layer is built and tested against the simulated
ring, but not on a real one; `first-step-call-map.proposal.md` has every call. What today's application notices in
the first step:

- No client owns an output, and nothing falls back when a client goes quiet. The layer still keeps sessions, so
  that a client is told of a server restart, a dead connection or a loss of control.
- A speed above the maximum is rejected. The production release file asks for one and has to be corrected first.
- `SledVacuum` and `SledRelease` switch each other off, which 0.0.5 does not do.
- Setting the lift's offset and reading the fault history are refused. The diagnostics stay.

## 6. Machine logic in the cycle: function blocks

A function block is a machine's code that runs in the cycle (*Function blocks*). It replaces 0.0.5's
`[[interlock]]` rules and any logic a client is too slow for. It can do everything a client can, on every
kind of target, axes included, and set what a client cannot.

A function block of a type that exists already is named in the machine file, with the signals it works on. The
generic server has the types in `functions/utility.rs`, and a machine can add its own. All of PolyMX's present
blocks are of such types. Any other block is code. There is no trait to implement: closures are added to the
configuration in `main`:

| Call | Runs | May |
|---|---|---|
| `on_cycle` | Every period, step 4 | Read and set any target |
| `on_command` (a guard) | For every client command, step 3 | Read and set; reject the command |
| `sequence` | An `async` function resumed once per period | As `on_cycle`, plus wait for periods or a condition |

The rules (*Function blocks*, the rules):

- **Order.** Commands first, each through the guards in the order added; then cycle functions and sequences
  in the order added. The last `set` in a period wins, so a function that must have the last word is added
  last. The configuration code reads in the order it runs.
- **A function's own `set` is not a command.** It passes no guard: the writer has to know the machine's rules.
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

**A second case: the sled and the flipper.** They can hit each other, and 0.0.5 has no rule against it. PolyMX's crate
has a function block type of its own for it, `collision_protection` (`polymx-machine/src/collision_protection.rs`),
which keeps an axis and an actuator that lowers into its path apart:

- A guard refuses to lower the actuator while the axis stands in a stated stretch, moves, or has no known
  position. With its power stage off, the position is known only on an axis that keeps its reference then.
- The guard refuses to move the axis unless an input confirms that the actuator is clear and the output that lowers
  it is off.
- A cycle function stops the axis when it moves without both, whoever started the move.

A client can lift all three with `<block>.bypass`, for a machine whose input cannot confirm. While it is on, the
axis shows the condition `protection_bypassed`. It stays on when clients go quiet. PolyMX's stretch is
provisional.

**The start does not check whether a block fits.** It reports a signal the machine lacks. But `move_profile` on an
axis that takes no moves fails only at its first move, on a rotary axis it goes wrong, and a `fallback` value
outside its output's limits leaves the output as it is, without a sign (*What a function block states before the
start*).

**Virtual signals** connect clients and function blocks (*Virtual signals*). A virtual signal is a value no
terminal backs. It is read-only for clients, or client-writable, in which case a client's write is a command
that passes the guards. A client switches a function block on through one, and two function blocks share
state through one. After a restart every virtual signal is back at its initial value. The server does not
track who wrote one.

**Conditions**, such as a device's fault, are read like a boolean input that is true while the condition lasts.
A driver reports them, and a function block can give a target one too.

**An axis's travel is not a guard.** It is a limit the machine states on the axis, with the drive's own limit as
the backstop. A guard is for a limit that depends
on something else, such as no travel past a position while the flipper is up.

## 7. Values and their meaning

**Conversions** (*Conversions*). A driver works in its device's values only. The machine attaches a pure
function to a signal, a `Conversion`. Function blocks and clients see the converted value under the signal's one
name, so a guard and a client never disagree. Three come with the realtime crate, and a machine may write its own:

- `Inverted`, for a boolean that is true when its wire is low.
- `Scale`, a fixed ratio, which can also turn the direction round. An axis takes only this one.
- `Points`, a calibration: pairs of the device's number and the value it stands for, straight between two points.

An axis behind a linkage is not a conversion but function blocks with virtual signals.

**A conversion makes a device's integer a float.** One that is only read is then a measurement, so its changes are
no events; a count in which every change matters gets no conversion. Without one the target takes integers only and
refuses every float, 40.0 too.
What is set is rounded to the device's nearest step: a light bar set to 83.75 % reads back as 83.7495. A client
therefore waits for its command's outcome and not for the same number. Torque is in percent of rated torque on
every axis.

**A light bar is set as its brightness**, by points: 100 % at 0 V and 35 %, its lowest, at 10 V. 0.0.5's per-mille
is a share of the voltage, so there a higher value is a dimmer light. A value below 35 is refused, but an old
per-mille value from 35 to 100 is taken as a brightness without a sign.

**Limits** (the limits in *The port*). There are two sources. The driver declares what its device fixes, and
the machine states what its mechanics fix, in the signal's unit. The cycle checks both in one place. A value
outside a limit is rejected, never lowered as 0.0.5 lowers a speed. An axis without stated travel has none,
which suits a rotary table. A virtual signal that holds an integer or a float can have limits too.

**An axis is the same on every drive** (*Axes*). Clients and function blocks do not know which drive is fitted,
so a drive is exchanged for another by editing the machine file.

- **An axis is a target with parts.** The target takes the commands and reads as the state, such as
  `Idle`, `Moving` or `Error`. The rest are parts that the cycle makes for every drive, such as
  `Sled.position` and `Sled.referenced` (*Axes* has the table). A client follows the state at every change and the
  position at a rate of its own. A driver still reports one whole reading, and a function block still reads the
  whole axis in one call.
- **One command set.** Every axis can be enabled, disabled, homed, stopped, and reset after a fault. The other
  commands belong to a feature (`AxisFeature`), such as positioning, following a speed, or hold and resume. A driver
  states only what its drive does itself: the sled takes a hold, the lights and the light lift do not. The machine
  can narrow the features with `features` in the machine file. A command of a feature an axis lacks is rejected with
  the same reason on every drive.
- **What an axis was told is kept in one place for every drive** (`ethercat-devices-axis/src/commanded.rs`), so both
  drives refuse a command for the same reason.
- **A followed speed or torque is held to no travel**; only a move is. A machine whose axis has ends has to leave
  following out of `features` itself, as PolyMX does for its three axes.
- **A move carries no speed of its own.** Speed and acceleration are two parts a client writes
  (`Sled.move_speed`, `Sled.move_acceleration`). They start at the machine's highest. A client
  that wants another speed writes the setting and gives the move in one group. A setting written during a move
  is for the next one.
- **A move given during a move replaces it**, at the settings of that moment. One given before the drive took the
  move before it is rejected as busy.
- **The machine states what depends on its mechanics**, once and in the axis's unit: travel, highest speed and
  acceleration, homing, position window. They are keys of the axis's signal in the machine file and reach the
  driver in the drive's units. An axis's amounts are floats, read and commanded; homing speeds and the position
  window are integers.
- **Homing methods have names** that are the same on every drive, and each driver knows its drive's number for
  them.
- **The power stage waits for `Enable`**: after the start, a `Disable`, a fault or a loss of power.
- **A `Disable` during a move** does what the machine states (`disable_while_moving`): stop first, which is the
  default, refuse, or switch off at once. PolyMX's lights state refuse, as in 0.0.5. An axis that was told to stop
  and does not slow down can be switched off all the same.
- **A command can fail after it was `Applied`.** When a drive does not take it in time, the axis gives it up and
  raises a condition that says so. After a homing, a move
  or a followed setpoint the axis reads `Error` until it is homed; after an `Enable` it stays off until the next
  one.
- **While the safety circuit keeps the torque off**, an `Enable` or a move is refused. The iX7NH's power stage then
  stays off until an `Enable` given after the circuit closed (measured on the machine, issue 114 of 0.0.5).
- **A move by a distance** is a feature of its own, only for a drive that makes such a move itself. Neither built
  driver states it, so a client of PolyMX's axes works out the position and gives a move to it.
- **A rotary axis** starts its position over after every turn, and only a drive that can do that has one. A move
  to a position may name the way round; without one it goes the shorter way.
- **Refusals and conditions** have the same names on every drive, except for what one drive alone has.

**Open**: where the two built drives still behave differently (unsettled, *Axes*).

## 8. Drivers and the bus

Who writes a driver reads [drivers-and-bus-overview.md](drivers-and-bus-overview.md) next. What everyone needs:

- **Only its driver knows what a device's bytes mean.** One thread at a time has a driver, so it needs no
  locks. Adding one changes no code of the generic server.
- **What the machine states must meet what the drive can do.** Where the drive cannot, the start reports it.
- **The bus is one interface with two implementations**: the real ring through EtherCrab, and a simulated ring.
- **An exchange counts as failed unless every device took part.** After a cable was out the ring exchanges again by
  itself; after a device lost its supply the server sets the ring up again (section 2).

**A device's objects and registers, for clients**: read and written only on a server started with a debug flag, so
not in production. A write to the registers of a device's EEPROM interface is always refused, because it could
change the device for good.

## 9. A machine's crate and its `main`

A machine whose file says all there is to say needs no crate: `ethercat-stock-server` runs the file, with every
driver and the function block types every machine has. The rest of this section is about a machine with code of its
own.

*The parts* lists the crates. `main` shows how the machine is built, step by step; nothing calls back into it
(*A machine's server: `main`*):

1. Read the arguments, which are the same for every machine: what differs per computer, such as the network
   interface.
2. Load the machine file and make a configuration from it, given the device families the file may name.
3. Add the machine's own function blocks, in code. PolyMX has none yet.
4. Add the function blocks the file names, of the types `main` allows: those every machine has and the machine's own,
   such as PolyMX's `collision_protection`. They come last, so that a `fallback` block has the last word.
5. Make the machine's abstractions.
6. Call `run`, the same for every machine. It opens the real or the simulated ring, starts the realtime part and
   the front end, and serves gRPC, a machine's extra services included. When the process is asked to end, it takes
   the machine to its start state and stops all of it.

Steps 1 to 5 do not touch the bus, so without hardware a machine file can be checked (`--check`) and the
description clients get can be written as a document (`--describe`, a cargo feature).

**The machine file** stays, so rewiring needs no rebuild. It states everything about the machine that is data;
code states what is behaviour (*The machine file* has the format):

| Table | States |
|---|---|
| `[[device]]` | One device of the ring: position, model, and what its driver needs to know |
| `[signal.<name>]` | One signal: its device and wiring, and its mechanics: unit, conversion, limits, an axis's setup |
| `[function.<name>]` | One function block of a type `main` allows, with the signals it works on |
| `[abstraction.<name>]` | What one of the machine's abstractions needs to know; only the machine's code reads it. A server without abstractions refuses a file that has one |
| `[realtime]`, `[clients]` | Queue sizes, when control is lost, and client limits, where the defaults do not suit |

The realtime part depends on no file format and only sees the configuration, so a test can build one in code. The
file's keys for a device are the field names of its driver's configuration type. An unknown key is refused.

**A ring that does not match.** When a declared device is missing or is another model, the ring stays in PRE-OP
and drives no output. The port still opens, its description lists the mismatches, and every command is
rejected. A device nothing declares has the same effect, unless the machine allowed it; it then stays in PRE-OP
while the rest runs. `main` decides whether to exit or keep serving so that a client can show the mismatches.
**Draft**: a `main` that uses `run` has no such choice: the server reports the mismatches and exits.

## 10. Testing without hardware

*Testing without hardware*: the whole stack runs on the real driver code, with a simulated device per model
below each driver and a simulated ring as the bus. A test builds a configuration, steps the cycle one period
at a time, sets simulated inputs, and checks readings, outcomes and the bytes the drivers wrote. The generic
server and a machine's function blocks are each tested on their own. 0.0.5's `Simulated` driver goes away. On
hardware, the real bus has run on a bench with a coupler and one output terminal, and no drive.

Every simulated device is behind the cargo feature `simulated-ring`. A server built with it can run
without hardware (`--sim`), on a ring made from its machine file; one built without it contains no simulation.

## 11. From 0.0.5

0.0.5 serves one machine. The diagram shows where PolyMX's own knowledge sits in it. In the split
design the server's part of that knowledge moves to the machine's crate and its file. `redesign-fixes.md`, *What in 0.0.5 is not generic*, has the
answer per item and what is still open.

![](server-today-polymx.svg)

*Where each piece of 0.0.5 goes* maps every part of 0.0.5 to its place in the split server. The changes most
likely to surprise someone who knows 0.0.5:

- A handler no longer gets a driver's answer at once. It gets an outcome event up to about two
  periods later.
- `[[interlock]]` becomes a function block, named in the machine file, that can span several terminals.
- Sessions and leases go from the server; the first step's layer keeps sessions for today's clients only. No output
  falls back when a client goes quiet, unless the machine has a `fallback` block.
- After a loss of control every output is back at its start value and every axis is off, until commanded again.
- `active_low` and `uu_per_mm` leave the drivers and become conversions.
- A light bar is set as its brightness in percent, not as a per-mille of the voltage: higher is now brighter.
- A speed above the maximum is rejected, not lowered. A move names no speed: the axis's settings hold it.
- `Sled.MoveProfile` leaves the driver and becomes a function block.
- Device profile files become code in the driver.
- One gRPC service per device, with PolyMX's signal names in the protocol, becomes named targets of a fixed set
  of kinds.

## 12. What is open

The settled document's TODO headings, and what the unsettled file marks open, in the order a reader meets
them above:

| Area | Where |
|---|---|
| Axes: what is open, what is decided and not built, where the drives differ | unsettled, *Axes* |
| Logging of conditions such as a drive fault; the interface version | unsettled, *Front end and clients* |
| Whether an axis can keep its reference through a new set-up of the ring; recovery on a real ring | unsettled, *The realtime part* |
| What is left to verify on hardware | unsettled, *Not verified* in each section |
| What waits until after the final review, the heartbeat system included | unsettled, *Parked questions* |
| A stop path from machine protection to the hardware; the stop record; diagnostics; converting 0.0.5 step by step | *TODO* in the settled document |

## Upkeep

Kept current by the explanation session (`explainability-brief.md`) whenever a design decision changes
something above. The sources stay the authority: where this guide and a source disagree, the source is
right and this guide is out of date.

Last checked against `server-architecture.md`, `server-architecture.unsettled.md` and `split-architecture.draft/`
on 2026-12-31, after the call-in about PolyMX's own light lift and `collision_protection`. The draft's code was not read for it.
