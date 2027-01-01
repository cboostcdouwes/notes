# The split EtherCAT server

The design of the next EtherCAT server, for readers who know the 0.0.5 server.

This document holds only what is settled. A heading that starts with **TODO** stands for a part that is not
settled yet; the working notes on those parts are in `server-architecture.unsettled.md`.

The design runs in tests on a simulated ring. It has not run on the machine.

Every name in the code is provisional until the final review of the design, except the names a code block
lists as settled. The blocks that define an interface carry a comment saying so; the examples use those names.

## 1. In one page

**Today.** In 0.0.5 the gRPC handlers call driver methods directly, while the cycle thread calls `update()` on
the same drivers. Every driver therefore locks its own state, the sessions are a second locked store, and a
task coordinates sessions, faults and health between them.

![](server-today.svg)

**The split.** Still one server process, now cut into parts that share nothing but one narrow interface.

![](server-runtime.svg)

- **The realtime part** runs one cycle thread. That thread owns the bus, every driver and the machine's
  realtime logic, and takes no lock.
- **The front end** serves the clients and never touches a driver. There is one per server. Clients reach it
  through a transport; gRPC over a socket is the one transport for now, and another, such as ROS 2 nodes, can be
  added beside it.
- **The port** is the only thing between the two: commands go down, the machine's state and events come up.
- **A generic server and a machine's server crate.** The generic server knows no machine. A machine adds one
  small crate with its `main`, its realtime logic and its machine file.

| | 0.0.5 | The split server |
|---|---|---|
| A slow or stuck client call | Can hold a driver lock the cycle thread waits for | Cannot reach the cycle thread |
| Machine logic that must react within a cycle | `[[interlock]]` in the machine file | Function blocks: plain code that runs in the cycle |
| A test without hardware | Runs the `Simulated` driver in place of the real drivers | Runs the real drivers against simulated devices |
| Another machine | Changes the server | Writes its own server crate on the generic server |
| Another protocol than gRPC | A second set of handlers on the drivers' locks | Another transport in the same front end |

What it costs:

- The answer to a write comes later: up to about one cycle for a rejection or a virtual signal, and up to about
  two for a device, whose answer waits for the exchange that carries the value. See *One cycle*.
- A handler can no longer ask a driver something directly. What a client can know is what the cycle publishes.
- There is a boundary between the generic server and the machine's crate to keep, with versions on both sides.

## 2. Why

- **Realtime logic has no place in 0.0.5.** A rule that reads inputs and forces outputs in the same cycle would
  be one more party to the drivers' locking. A client cannot do it either: measured against the 10 ms cycle,
  a client's replies come 12 to 20 ms apart, with a worst scheduling gap of 560 ms (`decisions.md`,
  2026-11-03).
- **A handler that holds a driver lock delays the cycle thread.**
- **A test does not run the real drivers.** The `Simulated` driver stands in for them.
- **PolyMX knowledge is spread through the server**, so another machine cannot reuse it.

The reasons for cutting the server in a realtime and a non-realtime part: timing isolation, testing, other
protocols, and separation of concerns.

### What belongs where

Three places hold a machine's behaviour. Two questions decide the place: how fast the behaviour has to be, and
whether it only commands and waits or also computes for long.

| Place | What belongs there | Timing | A plotter on a linkage |
|---|---|---|---|
| Clients | The system's general behaviour. Their commands describe broad movements or behaviours | Latency can be large | Send nodes of a Bézier path, in batches |
| Front end | Abstractions of the machine, such as two axes as one; and, as a module that is not built yet, behaviour that is fast but not realtime and computes | Fast enough to keep the realtime part supplied; a late step costs time, not correctness | Takes the nodes, makes linear moves of them, and submits those to the port quickly enough (with the module that is not built yet) |
| Realtime part | Hard realtime behaviour: without it the machine fails to function or takes a wrong action | Every cycle | Carries out the linear moves: interpolates, and works out the linkage's joint positions |

A step that only commands an output and waits for a signal gains from every period saved, and is written as a
function block although it is not hard realtime: measured on a simulated machine, a hand-over of four such
steps took 7 periods as a function block and 10 from above the port. Behaviour that computes for long or allocates, as
the plotter's making of moves does, cannot be a function block; it gets a place in the front end later, as an
optional module (*The front end*).

## 3. Terms

| Term | Meaning |
|---|---|
| Cycle, period | A cycle is one pass of the realtime loop. The period is its duration. |
| Signal | A named input or output of the machine, as in 0.0.5's machine file. |
| Target | What a command or a read names: a signal, an axis, a sensor. |
| Function block | Code that runs in the cycle. It can do anything a client can, and more. A machine writes its own, or names in its machine file a block of a type that exists already, such as an interlock. |
| Guard | A function block that can reject commands. Mostly for machine protection. |
| Virtual signal | A signal that no terminal backs. It exists only in the server, and holds a value like any sensor or output does. |
| Conversion | A pure function the machine attaches to a device's signal. Function blocks and clients see the converted value; the driver keeps the device's own. |
| Port | The interface between the realtime part and the front end. |
| Front end | The part above the port: it serves the clients, and holds the machine's abstractions and, later, its behaviour that is fast but not realtime. One per server. |
| Abstraction | Code of the machine above the port that turns one command into several: two axes as one. It does nothing by itself, where a behaviour does. |
| Display group | The group a display, such as the debug panel, shows a target in. It means nothing to the machine. |
| Transport | The part of the front end that carries clients' requests and answers over one protocol or medium: gRPC over a socket; later perhaps ROS 2 nodes. |
| Machine protection | What the server does to protect the machine and the process. Personnel safety is the wiring and the EK1960's program; no part of this design claims it. |

## 4. One cycle

![](server-cycle.svg)

Before step 1 the cycle looks whether it is still in control (*When control is lost*). While the ring is set up
again the cycle has no bus, and each exchange counts as failed. Then:

1. Exchange with the ring.
2. Decode the inputs into the drivers. A failed exchange leaves the affected readings not known. Then each
   driver gets the answer to its SDO transfer, where one came.
3. Commands: each goes through the guards, then to its target.
4. Cycle functions and sequences, in the order added, also when the exchange failed.
5. Encode the outputs for the next exchange.
6. Publish the state and the cycle's events to the port.

A function block sees an input one exchange after it changed, and what it sets leaves with the next exchange.

A conversion is no step of its own: it runs wherever a converted signal is read or written in steps 3, 4 and 6.

**Between a client and a driver.** What a write passes on its way down to a device's driver, and a reading on
its way up, as the draft has it:

![](server-driver.svg)

**A write and its answer.** In 0.0.5 the handler stores the written value in the driver and answers at once;
the cycle sends the value with its next exchange, up to 10 ms later. Here the answer waits for the cycle:

![](server-write.svg)

- The command waits in the port until the next cycle starts: up to one period.
- That cycle reads it in step 3. A rejection is published in step 6 of the same cycle, and so is a write to
  a virtual signal.
- A value for a device leaves with the exchange of the next cycle. When the devices acknowledged that
  exchange, that cycle publishes the outcome: applied. While exchanges fail the outcome waits, until control
  is lost: then the command is refused.
- The front end answers its client from the outcome.

**Applied** means that the device on the ring received the value, or that the virtual signal holds it.

The cycle answers, and not the front end, for two reasons:

- Whether a command is applied is decided in the cycle. A guard decides on the machine's state in that cycle,
  and the limits or the device can reject it too.
- A front end never touches a driver. That is what keeps a client from delaying the cycle.

## 5. The port

The port is the one interface between the realtime part and a front end. It has one owner on each side: the
cycle thread, and the front end that `main` handed it to. Fanning the state out to many clients, and routing an
outcome to the client that sent the command, are that front end's work.

How the threads communicate. The front end's parts are in *The front end*.

![](server-communication.svg)

A driver's SDO while the cycle runs: the driver asks without waiting, the mailbox thread carries the transfer
out, and the driver gets the answer in a later cycle. Nothing on that path blocks or allocates on the cycle
thread.

![](server-driver-sdo.svg)

What crosses:

| Part of the port | Direction | Content |
|---|---|---|
| Description | out, fixed after the start | The machine's name, the period, a boot id that is new on every start, a fingerprint of the interface, every target with its name, kind, limits, unit, the features of an axis, the device it belongs to and whether it is wired or virtual, every device found on the ring, the function blocks by name, and every difference between the ring and the configuration |
| Commands | in | A command: an id the sender chose, a target by number, a value |
| State | out, every cycle | One complete cycle: its number, its time, the bus's state, one reading per target |
| Events | out | A command's outcome with its cycle; a change of a target's value with its cycle |
| Mailbox | in and out | A transfer with one device, outside the cycle: an object of its dictionary or registers of its EtherCAT controller, read or written; one reply per accepted request |

```rust
// Provisional names.
/// The front end's end of the port. Exactly one exists; it is not `Clone`.
pub struct Port {
    pub description: Arc<Description>,
    pub commands: Commands,
    pub updates: Updates,
    pub mailbox: Mailbox,
}

pub struct Description {
    pub machine: String,
    pub boot_id: u64,                   // new on every start
    pub fingerprint: u64,               // hash of target names, kinds and units
    pub period: Duration,
    pub targets: Vec<TargetInfo>,
    pub devices: Vec<Identity>,         // name, vendor, product, revision; by ring position
    pub functions: Vec<FunctionInfo>,   // the function blocks, in the order added
    pub ring_mismatches: Vec<String>,   // not empty: the bus stays in PRE-OP, every command is rejected
}

pub struct TargetInfo {
    pub name: String,
    pub kind: TargetKind,
    pub writable: bool,                 // whether a client writes it
    pub origin: Origin,                 // Wired or Virtual
    pub device: Option<u16>,            // ring position; None for a virtual signal
    pub features: Vec<AxisFeature>,     // of an axis: what it can be used for
    pub limits: Vec<(Quantity, Limits)>,   // per quantity; a quantity that is not listed has no limit
    pub unit: Option<String>,           // of the target's values, where its kind does not fix one
    pub codes: Vec<(u32, String)>,      // what its integer means, where it is a code: a drive's faults, a safety block's states
    pub part_of: Option<TargetId>,      // the target it belongs to: an axis for its parts and conditions, a sensor for its
                                        // further signals, an abstraction for what it is made of
}

impl TargetInfo {
    pub fn is_measurement(&self) -> bool;   // a float no client writes: only its coming and going is an event
}

pub enum TargetKind {
    Boolean,
    Integer,                            // a device's count, a code, a counter
    Float,                              // a measurement, or a setting with decimals
    Axis,
}

pub enum Value {
    Boolean(bool),
    Integer(i64),
    Float(Option<f64>),                 // None: the sensor exchanges but has no measurement; never for a written one
    Axis(AxisState),                    // an axis's state; its other readings are parts of the axis
    AxisCommand(AxisCommand),           // what an axis is told to do; never a reading
}

pub struct Command {
    pub id: CommandId,                  // chosen by the sender, echoed in the outcome
    pub target: TargetId,               // index into Description::targets
    pub value: Value,
}

pub struct State {
    pub period: u64,                    // counts cycles since the start
    pub at: Instant,
    pub readings: Box<[Reading]>,       // one per target, in Description::targets order
}

pub struct Reading {
    pub value: Value,
    pub fresh_at: Option<u64>,          // cycle of the last valid exchange that carried it; None: never
}

pub enum Event {
    Outcome { id: CommandId, outcome: Outcome, period: u64 },
    Changed { target: TargetId, value: Value, period: u64 },
}

pub enum Outcome {
    Applied,
    Rejected(Reason),
}

pub enum Reason {                                          // each displays as a sentence for a person
    EarlierOfGroupRejected,                                // an earlier command of the same group was rejected
    Refused { function: FunctionId, why: &'static str },   // by a guard
    DevicesNotReached(NotReached),                         // no command reaches the devices now
    UnknownTarget,
    ReadOnly,
    WrongValueKind,                                        // also a float for an integer, 40.0 included
    OutOfRange,
    NoSuchCommand,                                         // the axis does not have this command
    Axis(AxisRefusal),                                     // the axis has it and refuses it now
    Device(&'static str),                                  // a reason of this device alone
}

pub enum NotReached {                                      // also the cause of a loss of control
    RingMismatch,
    NoExchangeYet,
    NoFrame,                                               // no frame came back from the ring
    DevicesMissing,                                        // frames came back, not every device took part
    ServerLate,
    ServerEnds,
    AskedFor(FunctionId),                                  // a function block asked for the start state
}
```

What the ring and the cycle are doing is also a set of targets of the cycle's own, which every machine has
and which are named `bus.<...>`; `bus_target` in `ethercat-port/src/types.rs` lists them. They are an integer
that tells why the server is not in control, a level for a failed exchange, the counts of failed exchanges and of missed deadlines, and the cycle's times
in microseconds. A client and a function block read and follow them like any target.

- Each time is there twice: as the last period's, and as the longest within the last second. A client that
  samples sees only some of the last-period values; the longest shows a slow period for a second and then
  lets go.
- The times are what the functions took, what the cycle worked in a whole period, how long after its
  planned time a period started, and what the exchange with the ring took.
- The time of a whole period's work is that of the period before the one read: a period ends after its
  state is published.
- The cycle asks a clock wherever it takes one of these times. A test replaces the clock (*Testing without
  hardware*).

A code is an integer whose meanings are in the target's description (`codes`): the fault code of an axis, the
state of a safety block, the cause of a loss of control. The start makes the lists, so a cause can name the
machine's own function blocks. A client goes by the meaning and not by the number of a cause, since the numbers of
the function blocks follow their order in the machine file. A code without a meaning in the list reaches a client as its number.
A safety block's diagnosis word is a target of its own, `<block>.diag`.

A command an axis does not have is rejected before it reaches the driver, with `NoSuchCommand`: the same on
every drive. Which commands an axis has is in *Axes*. A driver may come to take a command later, with a
workaround of its own where its drive has no function for it.

A new value of an enum, such as a kind of target or a reason for a refusal, is a breaking release of the port: when a machine's
repository moves to it, the compiler names every `match` that lacks the value, in the drivers, the front ends and the
machine's own code. A machine that runs notices nothing, nor does a client, which has `machine.proto` and not the port. Only
`Event` and its two values are `#[non_exhaustive]`: an event can get a field later, such as the time of an edge, and a front
end names the fields it reads. One target can have several `Changed` events in one period, in the order they happened; today's cycle
sends at most one.

The channels:

```rust
// Provisional names.
impl Commands {
    /// Never blocks. `Full`: the command was not queued and will not take effect.
    pub fn submit(&mut self, command: Command) -> Result<(), Full>;

    /// Queues every one of the commands or none of them, as one group. One cycle reads them all,
    /// in this order. Each has an outcome of its own. When one is rejected, every later one of the
    /// group is rejected too, as `EarlierOfGroupRejected`, and does not reach its target; the ones
    /// before it stay applied.
    pub fn submit_all(&mut self, commands: &[Command]) -> Result<(), Full>;
}

impl Updates {
    /// Blocks until a newer cycle is published. `None` once the cycle has ended.
    /// Always called from the same thread.
    pub fn wait(&mut self) -> Option<Update<'_>>;
}

pub struct Update<'a> {
    pub state: &'a State,       // the latest cycle; earlier ones may have been skipped
    pub events: Events<'a>,     // an iterator: every event the cycle had reported when the update was taken, in order
    pub events_lost: u64,       // changes dropped since the previous call; outcomes never are
}

impl Mailbox {
    /// Queues a read or a write of an object without blocking. One reply per accepted request.
    pub fn sdo_read(&self, device: u16, index: u16, sub: u8)
        -> Result<Receiver<SdoReply>, MailboxError>;
    pub fn sdo_write(&self, device: u16, index: u16, sub: u8, data: Vec<u8>)
        -> Result<Receiver<SdoReply>, MailboxError>;

    /// Queues any transfer, of objects or of registers, without blocking, and hands the reply to
    /// `answered` on the mailbox thread: for a requester that waits without a thread of its own.
    /// A write that would reach the registers of the EEPROM interface is refused and not queued.
    pub fn transfer(&self, device: u16, transfer: Transfer, answered: Answered)
        -> Result<(), MailboxError>;
}
```

What the smallest front end does with it:

```rust
// Provisional names.
let lamp = port.description.target("Lamp").ok_or("no target Lamp")?;
let close = port.description.target("Close").ok_or("no target Close")?;

port.commands.submit(Command { id: 1, target: close, value: Value::Boolean(true) })?;

while let Some(update) = port.updates.wait() {
    let lamp = update.state.readings[usize::from(lamp)].value;
    println!("period {}: Lamp = {lamp:?}", update.state.period);
    for event in update.events {
        println!("  {event:?}");   // the outcome of command 1 arrives here, once
    }
}
```

Limits are one type for every kind of value:

```rust
// Provisional names.
/// What of a target's value a limit bounds.
pub enum Quantity {
    Value,          // the value itself, where a target has one number
    Position,       // of an axis, in the target's unit
    Speed,          // of an axis, in that unit per second
    Acceleration,   // of an axis, in that unit per second squared
    Torque,         // of an axis, in percent of rated torque
}

/// The bounds of one quantity, both included. A side that is `None` is not bounded.
pub struct Limits {
    pub min: Option<f64>,
    pub max: Option<f64>,
}
```

| Kind of target | Limited quantities | Meaning |
|---|---|---|
| Boolean | None | |
| Integer or float, read (an analog input's counts, a measurement) | Its value | What the device can measure |
| Integer or float, written (an analog output's counts, a brightness in percent) | Its value | What may be commanded |
| Axis | Position, speed, acceleration and torque, each on its own | What may be commanded |

- Limits have two sources. A driver declares what its device fixes, in the device's values: such as
  an analog terminal's range. The machine states what its mechanics fix, on the signal
  and in the unit the signal is shown in: an axis's travel, its highest speed and its highest acceleration.
  No driver's table holds those.

  ```rust
  // Provisional name.
  config.limit(sled, Quantity::Position, Limits::between(0.0, 1_200_000.0));
  config.limit(sled, Quantity::Speed, Limits { min: None, max: Some(400_000.0) });
  ```

- A value that is not a finite number is rejected in the cycle, whether a client or a function block sends it.
- The description shows, per quantity, what both sources hold. Limits that leave no value are a problem of the
  configuration, reported before the bus is touched.
- A driver is told the limits of its targets before the start, in the device's values. A drive's own travel
  limit, its backstop, is written from them.
- An axis whose travel the machine does not state has none, a rotary table for instance: no position limits,
  no move rejected for its position, and no backstop in its drive.
- A virtual signal gets its limits where it is created.
- The cycle checks them, in one place: a command, or a function block's `set`, outside the limits of its target
  is rejected as out of range before it reaches the device. A driver does not repeat the check.
- A value outside a limit is rejected, never lowered to it. 0.0.5 lowers a move's speed and acceleration to the
  axis's maxima; here such a move is rejected.
- A quantity without limits is not checked: an axis that turns without end has none on its position.
- On a sensor the limits describe its measuring range. Nothing rejects a reading.
- A client learns the limits from the description, through its front end.

What each channel does when the other side is slow or gone:

| Channel | Mechanism | When the other side is slow or gone |
|---|---|---|
| Commands | Bounded queue, one writer, one reader. A cycle reads every command that is queued when its command step starts, so the queue's size is the most commands one cycle handles, and commands submitted together are read together | A full queue: the front end has more than one cycle reads. Submitting returns "full" to the front end, which still has the command and submits it for the next cycle |
| State | Latest value; the cycle never waits, the reader always gets one whole cycle | The reader skips cycles; it never sees half of one |
| Events | Bounded queue, its size calculated: what a period can bring, times the periods the machine allows the front end to leave unprocessed; a slot is reserved for the outcome of every command read | A full queue is an error: the front end fell further behind than the machine allows. An outcome always has its slot. A change that finds only reserved slots is dropped and counted. While there is no room for an outcome of every queued command, no command is taken |
| Mailbox | Bounded requests, served one at a time off the cycle | The request is refused as "full"; the cycle is unaffected. While the ring is set up again, and between two tries of it, a request gets an error |

For the port as a whole:

- Every operation on the cycle's end neither waits nor allocates.
- Every command the cycle reads gets exactly one outcome. Nothing is retried on its own.
- Loss is always visible: a full queue, a skipped cycle and a dropped change each have a signal.
- An update is the port at one moment. It yields the events the cycle had reported when the update was
  taken; one reported later comes with the next update, also while these are still being read. A reader
  that looks at something else between taking an update and reading its events, such as who has asked to
  be told, has therefore seen everything that came before any of those events.
- Only owned, plain data crosses. The two sides share no lock, reference or callback.
- Targets are numbers. The front end resolves a name once against the description.
- No command goes ahead of another, a stop included. The server is not a safety system: what must stop a
  machine does not depend on a command arriving.
- A change event is sent for a target whose value changed. Of a measurement, only that its value comes or goes is an event; a
  client reads the value from the state. A measurement is a float that no client writes, such as a position. Every change of
  any other target is an event, an analog input's counts included.
- A target can be a part of another, which the description states (`part_of`) and its name shows: a part is
  named `<whole>.<part>`. An axis's conditions are parts of the axis. A machine names a sensor once; the
  sensor's first signal carries that name, and its further signals and its condition are parts of it, such
  as `Distance0.quality` and `Distance0.out_of_operation`. A safety block's copy from the moment of the last
  stop is a part of the block, `<block>.at_stop`, on a safety controller that has a stop trigger; so is that of
  the controller's own inputs. A function
  block can give a target a condition, which is then a part of that target too. A target that an abstraction
  of the front end is made of is described as a part of the abstraction and keeps its own name.

## The front end

Decided on 2026-12-23 (`frontend.md` has the options, the measurements and the reasons). The generic part is
built in the trial (`ethercat-frontend`), and so is the gRPC part (`ethercat-grpc`). The communication diagram
in *The port* shows its threads.

```rust
// Provisional names.
let answer = clients.send(&[(flipper_down, Value::Boolean(true))]).await?.answer().await;
let mut every_change = clients.follow(&[flipper_at_down], Duration::ZERO);      // its reading now, and every change
let mut now_and_then = clients.follow(&[sled], Duration::from_millis(50));      // its reading, no more often than that
while let Some(told) = every_change.next().await { /* the target, its reading and the period */ }
```

- **One pump thread** is the port's one reader. It gives each call the outcome of its commands, and each follow
  the readings of its targets. Following starts with the
  present reading; after that a reading comes whenever it differs from the last one sent, but no more often
  than the client asked. With no time between readings every change comes, a position in every cycle it moves;
  with a time, the latest value comes when the time is over. A follow whose readings are not read ends.
  When the port reports that it dropped changes, the pump counts them for the server's log.
  The followers need nothing for it: at every update each is told what differs from what it was told last.
- **`Clients`** is the way to the machine for everything above the port: a transport, a machine's own services and a
  test each hold one. A call has an answer and a follow has readings; no two of them share a queue.
- **A command is submitted by its caller**, behind a lock that only threads above the port take, held for the
  submit alone. Several commands sent together are a group: one cycle carries them out together, in the order sent, and stops at the first it rejects, so that no later one of the group reaches its target; the ones before it stay applied. A group has one outcome, which says which command of the call a rejection is for. Commands that are to be taken whatever becomes of the others are given one by one. When the port's queue is full
  the caller waits, woken by the pump at each published state, up to a time the machine configures; then the
  command is not queued and the client is told. Commands sent one after the other's return keep their order;
  between callers that wait at the same moment the order is not kept. No kind of command goes ahead of another. A client that
  leaves cancels no command it gave.
- **Abstractions live above the port:** several axes as one, for instance. An abstraction turns one command into
  the machine's commands, checks what it can from limits and readings before anything is sent, and sends what it
  states when one part was rejected: PolyMX's light lift stops the light that accepted.
  Abstractions are not realtime code: they can become complex, and nothing in them needs the cycle. A function
  block cannot use one.
- **An abstraction is a target of the front end's own** (`FrontTarget` in `ethercat-frontend/src/targets.rs`).
  It follows the machine's targets in the description clients get, and a client describes, commands and
  follows it like any other. It states which of the machine's targets it is made of: those are described as
  its parts, keep their names, and stay targets a client reads and commands on their own. A target is a part
  of one target only; an abstraction made of a target the machine lacks, or of one that is a part already,
  stops the front end's start. An abstraction is code of the machine's crate, given to `run`; its numbers can stand
  in the machine file, in a table `[abstraction.<name>]` whose keys that code defines.
- **PolyMX's light lift** is the two lights as one axis, an abstraction in PolyMX's crate
  (`polymx-machine/src/light_lift.rs`). It reads as the state of the axis that is furthest from standing ready, its
  position is the first light's, and its two move settings write those of both. The axes start together and are not
  kept together on the way. How much higher the second light stands is in the machine file, in
  `[abstraction.LightLift]`; in 0.0.5 it is in `light-lift.toml` and a client can set it.
- **Display groups.** A target can have a group that a display shows it in. The front end keeps the groups
  and a transport passes them on; nothing below the transports reads them. A target's own group counts
  first, then that of the nearest target it is a part of, then its device's. A target's own group is a
  signal's `group` in the machine file, the function block's name for a block's signals, the group an
  abstraction states, and one group of the front end's for the cycle's own targets. A device's `group` in
  the machine file is for its signals and for the targets the device has of its own.
- **Nothing above the port may protect the machine.** The stop after a rejection comes a moment later and is a
  command like any other: it can end a newer move another client gave the same axis. A fault of one light
  during a move of both, unlike a rejection, stops nothing. What has to hold is a function block's to keep.
- **Behaviours in the front end** are an optional module of their own, for behaviour that computes for long. A
  machine that uses none pays nothing. Not built now. An abstraction turns one command into several; a
  behaviour acts by itself. Both are above the port.
- **One transport: gRPC.** A round trip between two containers on one PC was measured at about 0.1 ms, so a
  second, faster transport is not needed. Another transport, such as ROS 2 nodes, stays possible later as
  another user of the handle.

**The switch from 0.0.5 in two steps.** First the new back end with 0.0.5's gRPC interface: PolyMX's services
as a layer of PolyMX's own on the handle, so that today's clients keep working. The split design has no
ownership of outputs, and the generic server does nothing when a client goes quiet, so what that layer keeps
of 0.0.5's sessions is its own. Where each of 0.0.5's calls goes is worked out in
`first-step-call-map.proposal.md` and is not settled. Then the new gRPC interface (*The gRPC interface*), to
which clients move.

Why a client gets only what it asked for: anything else is wasted work and can add latency. Why not one thread
per layer with a port on both sides: with the port as it is, each such layer costs a period.

## The gRPC interface

Accepted on 2026-12-24 for the trial, to be reviewed with the final design. It is the crate `ethercat-grpc`.
Its proto file, `ethercat-grpc/proto/machine.proto`, is the source for every call and message, and
`INTERFACE_VERSION` beside it for the version. This section says what a reader of 0.0.5 does not expect.

- **One service for every machine.** 0.0.5 has a service per device. Here a client names a target by its
  name, and what a machine has is in its description, which the client asks for.
- **It carries what `Clients` offers**: describe, read, command and follow.
- **A group of commands** is one call. One cycle carries it out, in the order sent, and it stops at its first
  rejection. The answer has the cycle that gave it, and the first rejection if there was one. Without a cycle
  nothing of the call was sent to the machine. A command to a name the machine does not have fails the call, and nothing of
  it is given.
- **A rejection says why three ways**: as a value a program compares, as a sentence for a person, and with the
  place in the call of the command it is for. The sentences are the port's, so every client, 0.0.5's included, shows
  the same one. One by a guard names its function block, by the name the description lists.
- **A follow misses no change** where the client asks for no time between two readings, also not one of a
  single cycle. With a time, what happens in between is not told.
- **Who may command.** The client's version of the interface travels as call metadata. The calls that change
  something need a version that is compatible with the server's; every other call is open to every client.
- **No sessions and no login.** Who reaches the interface is decided by the address the server listens on
  (*A machine's server: `main`*).
- **Debug access to a device** is four calls that work only on a server started for it: an object of a
  device's dictionary read or written, and registers of its EtherCAT controller read or written. A register
  write lasts until the device restarts or the ring is set up again, and can take a running machine down. A
  write that would reach the registers of the controller's EEPROM interface is refused, in the port's
  mailbox and so for every requester: it could change for good what the device is to the ring.
- **A machine's `main` binds the address and calls `serve`**, which also serves gRPC reflection and ends the
  follows when the server ends. A machine's extra gRPC services are served on the same address: its `main`
  gives `run` a function that makes them from the front end's `Clients`.

## Clients that come with the server

Two clients of the gRPC interface are part of the generic code. Neither is needed to run a machine, and
neither names one.

**The debug panel** (`ethercat-debug-panel`; its README is the source for what it shows and how a drawing is
made) is a program of its own that serves a web page. A machine's `main` needs nothing for it. Everything on
the page comes from the machine's description, and it is started at any time against a running server, on
the same computer or another.

- A machine can give it two things. Its display groups, which come with the description. And a drawing of
  the machine: an SVG file whose elements name the targets they show, which the panel is started with. The
  drawing belongs to the machine and is kept with it. PolyMX's is `polymx-machine/polymx-schematic.svg`,
  and a test of PolyMX holds that it names only targets the machine describes.
- It commands like any client and has no login: whoever reaches its page commands the machine.
- A person can stand in for a client the machine expects: any written level can be set to toggle at an
  interval, a heartbeat for one. The page commands nothing else by itself. The panel's program does the toggling,
  and ends it when the page is closed or has not said for some seconds that it is there.
- The program knows none of the interface's messages: it passes every call of `machine.proto` on as JSON, so a new
  call needs no change of it.
- Its view of a device's objects needs the server's debug access.

**The Python client** (`python-client/`, beside the crates; its README is the source) is one package for
every machine. Its messages and its stub are generated from the proto file when the package is built, and
nothing is generated per machine: a target is its name. A program states the names it uses when it connects,
and one the machine does not have fails there. A rejection is an error that keeps what the server said: which
command, which function block, why. It keeps no signal toggling for a program. 0.0.5's client, with a method
per call and its sessions, stays with 0.0.5's interface in the first step of the switch.

## 6. A client that goes quiet: an example

An example of what function blocks can do, not a settled design: how clients are supervised in the end is open.
What follows works with what exists and may be replaced.

Since 2026-12-24 the generic server has this as a function block type, `fallback`, that a machine file names
with `set`, the outputs and their fallback values, `hold`, the outputs that keep what they have, and `stop`,
the axes that are stopped (`functions/utility.rs`); the code below shows how such a
block is made from what function blocks have.

The generic server does nothing when a client goes quiet: outputs and virtual signals keep their values.
Whether anything is supervised, and what its fallback is, is the machine's choice, and a machine that wants it
adds it as a function block. It needs nothing that *Function blocks* and *Virtual signals* do not have.

A client toggles a heartbeat signal. Once the signal kept one level for a number of cycles, the listed outputs
are set to their fallback in every cycle and a command to one of them is rejected, until the heartbeat toggles
again:

```rust
// Provisional names, as in the sections on function blocks and virtual signals.
fn supervision(config: &mut Config, fallbacks: &[(&str, bool)]) {
    let heartbeat = config.virtual_signal("Heartbeat", false).client_writable();
    let alive = config.virtual_signal("ClientAlive", true).read_only();
    let outputs: Vec<_> = fallbacks
        .iter()
        .map(|(name, level)| (config.output(name), *level))
        .collect();

    // The guard: a client is told why its command has no effect.
    let supervised: Vec<_> = outputs.iter().map(|(output, _)| output.id()).collect();
    config.on_command("Supervision", move |io, command| {
        match !io.read(alive) && supervised.contains(&command.target) {
            true => Err(Refusal("no heartbeat from a client")),
            false => Ok(()),
        }
    });

    let (mut last, mut quiet) = (false, 0_u32);
    config.on_cycle("Supervision", move |io| {
        let beat = io.read(heartbeat);
        quiet = if beat == last { quiet.saturating_add(1) } else { 0 };
        last = beat;
        io.set(alive, quiet < QUIET);
        if quiet >= QUIET {
            for (output, level) in &outputs {
                io.set(*output, *level);
            }
        }
    });
}

supervision(&mut config, &[("FlipperVacuum", false)]);
```

- It is added last, so it has the last word over every other function block.
- While the heartbeat is missing, a command to a supervised output is rejected by the guard, with the name of
  this function block. `ClientAlive` shows every client whether that is the case.
- A front end that stalls is covered as well: no heartbeat arrives then either.
- 0.0.5's `supervised` and `fallback` keys become the arguments of this function block.

## TODO: section about a stop path from machine protection to the hardware

## When control is lost

The server is in control while its exchanges with the ring are whole. A cable that is out, a device that is gone
and a server that is late all show as the same thing: the last whole exchange is too long ago. The limit is
`control_lost_after_ms` in the machine file's `[realtime]` table; its default is in
`ethercat-realtime/src/start/config.rs`. It has to be shorter than the time after which an output terminal lets
go of its outputs by itself, or an output would drop and come back within the limit without a command. It has to
be long enough that one lost frame does not pass it. The start refuses any other.

**A loss of control puts the machine back where it is after a start: nobody has commanded anything yet.** In the
period in which the limit is passed the cycle does three things, before the exchange, so that the first frame
after a stall carries them already:

- every output of a device goes to the value it starts with;
- every axis is stopped, and switched off once it stands;
- every command that waits for its exchange is refused.

That is done once. Nothing old is left to return, so nothing has to be released: when an exchange is whole again,
each output and each axis waits for its next command. A disturbance shorter than the limit changes nothing.

Until then a command to a device is refused with `DevicesNotReached` and the cause, except an axis's `Stop` and
`Disable`. Virtual signals accept commands as always. Function blocks go on, in every period and at their place in it, and what
they set on an output stands, until a set-up of the ring (below). They read the number `bus.control_loss`: 0 while the server controls the machine, else the code of the cause. It is not 0 before the first whole exchange either,
so that a start and a return look the same. What a machine wants beyond the rule is a function block's: cooling
water that opens, a sequence that begins anew, a signal to another controller.

**A function block can ask for the same state** (`Io::ask_for_start_state`), in every period in which it wants it.
A command is then refused with that block's name. A block must not ask because `bus.control_loss` is not 0: its asking
keeps it so.

**The server's end** is the third way into it: the cycle goes to the start state, runs on until every axis stands
and is off and an exchange has carried the outputs, or a stated time has passed, and then stops.

**Who is told.** A client by that number and by the reason of each refused command; a person by a log line when
control is lost, one when its cause changes and one when it is back, with the cause and the devices that do not answer
(`ethercat-server/src/control_losses.rs`).

**Who is missing.** While exchanges come back incomplete the server asks every declared device by its address, off
the cycle. One that does not answer has the condition `<model>@<position>.not_answering`. On a silent ring none is
raised. After a set-up that failed the addresses are those of the last try, and the devices named can be the wrong
ones.

**The ring is set up again by itself where that is what is missing.** A terminal or a drive that lost its supply comes
back without its address and its settings, so the ring does not become whole by itself. The server then does what a
start does, in the same process, while the cycle goes on and clients stay connected.

- **It resets every device on the ring.** Outputs drop and drives lose their power stage for as long as it takes,
  also on devices that were never lost. So it runs only while control is lost, frames come back, and two looks in a
  row found as many devices as at the start (`ethercat-realtime/src/cycle/ring_restore.rs`). An axis whose
  drive answers has braked and is switched off before. After a cable that was out or a stall the ring is whole by itself, and none runs.
- **Every driver begins anew.** A set-up works with a copy of the devices as the configuration left them, so nothing
  from before is kept: no held move, no pending transfer and no reference, also not one stated with
  `keeps_reference`.
- **Every target of a device is back at its start value**, shown and on the device alike. What a function block
  set once during the outage is gone; one that sets in every period sets it again. Virtual signals and the settings
  of an axis's moves keep what was written.
- **One that fails is tried again**, without a limit, and leaves the server out of control and serving. A device of
  another model in the place of one is never driven: the log says what is there and what was expected.
- **Where the process cannot send frames any more, it ends**, and its supervisor starts it again. EtherCrab's loop ends
  for good on a frame that comes back after its wait (`ethercat-realtime/src/bus/ethercrab.rs`): the PC has to stand
  still for that long while a frame is on its way, which is rare. After the restart clients connect anew and every axis needs a
  home, as when 0.0.5 restarts.
- **An axis that moves and whose drive does not answer** is braked once its drive answers again, and then switched
  off.

**While the ring is silent only the devices act.** A simple output terminal switches off. What the drives of the
PolyMX machine do is not known.

## TODO: section about the stop record

## TODO: section about diagnostics

## 7. The parts

![](server-crates.svg)

The crate names are provisional.

| Part | What it is | Knows | Does not know |
|---|---|---|---|
| Machine's server crate | `main`, the machine's function blocks, its machine file | Its device families, its function blocks, which front end it uses | How a file is parsed, how the cycle runs |
| Machine-file utility | Turns a machine file into a configuration | The file's format | What any machine is; the cycle |
| Realtime part | The configuration, the start, the cycle thread, the mailbox thread | Devices at ring positions, named signals, function blocks, the bus as an interface | Files, clients, protocols, any device model |
| Device family | A crate per vendor or device class: the drivers and their simulated devices | Its hardware | Signal names, the machine, the file |
| Bus | The ring behind one interface, with a real and a simulated implementation | Frames and device states | What a device means |
| Port | The one interface between the realtime part and a front end | Targets, values, commands | Clients |
| Front end | One per server; serves clients over one or more transports | Clients and the protocols | The bus, the drivers, the cycle's internals |

What a machine's server crate takes from the generic server:

| Crate | Used for |
|---|---|
| `ethercat-machine-file` (provisional name) | Turning its machine file into a configuration |
| Device family crates | The families its machine file may name; in tests, their simulated devices |
| `ethercat-realtime` (provisional name) | Adding function blocks to the configuration, opening the bus, starting the cycle |
| A front end crate | Serving clients from the port |
| `ethercat-server` (provisional name) | Its arguments and `run`, which starts and stops the ring, the realtime part, the front end and the gRPC interface |
| `ethercat-testkit` (provisional name; tests only) | Running its configuration and function blocks on a simulated ring |

What it writes itself: `main`, the list of its device families, its function blocks, its abstractions, its
machine file, and the tests of those. PolyMX's also serves 0.0.5's gRPC interface, a crate of its own
(`polymx-interface-0-0-5`, provisional name) that goes when 0.0.5's clients use the new one.

A machine whose file says all there is to say of it writes only that file: `ethercat-stock-server` (provisional name)
runs it, with every device model there is a driver for and the function block types every machine has.

Two things a build can leave out are cargo features: `simulated-ring`, the simulated devices and the server's
`--sim` (*Testing without hardware*), and `describe`, the server's `--describe` (*A machine's server: `main`*).

## 8. A machine's server: `main`

The machine's `main` shows how the machine is built, step by step, and starts it. Nothing calls `main`'s
code back.

1. Reads its arguments: what differs per computer.
2. Loads the machine file and makes the configuration from it, giving the device families the file may name:
   the devices and signals, with their limits, scales and setups. The bus is not touched.
3. Adds the machine's own function blocks, in code.
4. Adds the function blocks the file names, giving the types the file may use. Last, so that a block from the
   file that must have the last word, the fallback for clients that go quiet, has it.
5. Makes the abstractions the machine has in code, where it has any.
6. Calls `run`, which is the same for every machine: it opens the real or the simulated bus, starts the
   realtime part and the front end, serves the gRPC interface, and when the process is asked to end takes the
   machine to its start state and stops all of it.

PolyMX's `main`, as it is in the trial (`polymx-machine/src/main.rs`):

```rust
// Provisional names: everything the generic server provides here.
fn main() -> Result<(), Box<dyn Error>> {
    // What differs per computer.
    let arguments = Arguments::parse();

    // The machine file: the devices and signals, with their limits, scales and setups.
    let file = Machine::load(&arguments.machine)?;
    let families = families();
    let mut config = file.config(&families);

    // The machine's own function blocks are written here, with `config.on_cycle`,
    // `config.on_command` and `config.sequence`. PolyMX has none yet: its file names all it has.

    // The function blocks the file names: of the types every machine has, and the protection of the
    // sled and the flipper against each other. Last, so that the fallback has the last word over
    // every block above.
    add_function_blocks(&file, &mut config);

    // The targets the machine makes of its own for clients: the two lights as one axis.
    let second_light_higher_by = second_light_higher_by(&file)?;
    let abstractions = light_lift(&mut config, second_light_higher_by);

    // The ring, the realtime part, the front end and the gRPC interface with 0.0.5's services
    // beside it, until the process is asked to end. Where the arguments ask for simulated
    // devices in place of the ring, they are the ones the device families offer for the file.
    let simulated = SimulatedRing::of_the_file(&families);
    let services_of_0_0_5 = |clients: &Clients| services_of_0_0_5(clients, &file, second_light_higher_by);
    Ok(run(config, &file, &arguments, abstractions, services_of_0_0_5, simulated)?)
}
```

The arguments, parsed with `clap`, the same for every machine (`ethercat-server/src/arguments.rs`): the
machine file's path; `--interface <name>` or `--sim`; `--address`; `--priority` and `--core` for the cycle
thread; `--debug-objects` for access to the devices' objects and registers; `--record-in <directory>`, which records
what goes over the ring and what clients read in one compressed file there (`ethercat-recorder`; its README has the format, and how the
file is played back in the debug panel); `--check`, which reports
everything the start would report before it touches the bus, and exits; and `--describe`, which writes the
machine's description and exits.

- A machine file is checked without a bus: steps 2 to 5 need none, and `--check` stops there.
- Which keys a file may hold is printed from the code (`machine-file-reference`; the stock server's README).
- A test does the same with a simulated ring and no front end, or runs the whole of it with `--sim`.
- A wrong signal name is reported at the start, with every other problem of the configuration, and not at
  the call that asks for its handle.
- `--describe` writes the description clients get, as a Markdown document on standard output, without a
  bus: the targets by display group with kind, unit, limits and features, then the function blocks with
  their signals. The front end's abstractions are in it. What only the ring tells is not, and neither is
  what a function block does or how the machine is built: that goes in a file people write, PolyMX's
  `polymx-machine/hardware.md`. A server built without the feature `describe` has no such argument.
- `--sim` runs on one simulated device per device the file declares, as the device families offer them. A
  server built without the feature `simulated-ring` holds no simulated device and refuses `--sim`.
- The address decides who reaches the interface, which has no login. Its default reaches the computer
  itself only; which address a machine listens on in production is its release's to set.
- `run` writes the log to standard error, through the `tracing` crate: from `info` up, or what the environment
  variable `RUST_LOG` asks for, per crate, per module or per device (`ethercat-server/src/written_log.rs`). What
  EtherCrab logs is in it. A line about a device stands in a span with the device's position and model: `warn,[device{position=11}]=info`
  shows one drive's start-up beside every warning, and `info,[device{model=EK1960-0000}]=debug` the changes of the
  safety controller's inputs, which only `debug` has. Lines about the running machine
  are written beside the cycle, which itself logs nothing:
  - what the server starts with, what it finds on the ring, when every declared device is in OP, which signal
    asked it to end and when the cycle has ended;
  - when control is lost, and when it is back with how long it was lost (*When control is lost*);
  - when the cycle missed deadlines or the front end was too late for changes, at most one line of each a second, with
    their count, and for the deadlines the cycle's times;
  - when a condition is raised or clears, an axis or a safety function block changes its state, an output of a device
    is switched, or a function block states something else than before, such as `Supervision.alive`. A drive fault comes
    with its code and what that means;
  - for every call that sends commands, through whichever interface: who sent it, what it asks for and what came of
    it. The front end writes it; the interface opens the `tracing` span that says who. A rejected call is a warning.
    What a client sends over and over, a heartbeat or a speed to follow, is only shown with
    `info,ethercat_frontend=debug`. A call of the new interface that is refused before it reaches the front end, for
    an unknown target for instance, gets its line from the gRPC crate;
  - when a client says hello, starts to follow readings, and stops, with why the readings ended;
  - for every write to a device's objects or registers, with the bytes; reads are at `debug`;
  - for every refused call to a service the machine has beside the interface, 0.0.5's for PolyMX, or to one the
    server does not have. A command refused by the machine there has two lines: its own, and that of the call. All
    lines of such a call name the client and the call.

  A change of an input is at `debug`, and one of a number is not logged. What repeats without end is held back and counted
  (`ethercat-frontend/src/log_allowance.rs`), so that it does not fill the log.
- When the process is asked to end, the gRPC interface first takes no new call and ends its follows while
  the cycle still runs, so a command that was queued gets its answer; then the cycle takes the
  machine to its start state and stops (*When control is lost*). `run`'s
  comment has the whole order (`ethercat-server/src/running.rs`).

### A ring that does not match the configuration

The start compares the ring with the devices the configuration declares.

- **A declared position holds another device, or none.** The ring stays in PRE-OP: no process data, no output
  driven. The start still returns the port. The description lists every mismatch, and every command is
  rejected.
- **The ring holds a device nothing declares.** The same, unless `main` allowed it with
  `allow_undeclared_devices`. Such a device then stays in PRE-OP and the declared ones run.
- **What follows is the machine's choice.** Its `main` reads the mismatches from the description and exits, or
  keeps serving so that a client can show them. Whether undeclared devices are allowed is likewise passed by
  `main`, from a command line flag or a machine file option as the machine wants.

## 9. Function blocks

A function block is behaviour of the machine that has to run in the cycle, protective or not. It is code: the
machine's own in its server crate, or of a type the generic server has, which the machine file then names with
the signals it works on (*The machine file*). It takes the place of 0.0.5's interlocks and of logic that a
client is too slow for.

A function block can do anything: whatever a client's command can do, on every kind of target, axes included,
and it can set what a client cannot.

A function block that can reject commands is a **guard**. Guards are mostly for machine protection.

There are three ways to add one, and no trait to implement:

| Call | Runs | May |
|---|---|---|
| `on_cycle` | Every cycle after the clients' commands, also when the exchange failed | Read and set any target |
| `on_command` (a guard) | For every command of a client, before it reaches its target | Read and set any target; reject the command |
| `sequence` | An `async` function, resumed once per cycle | The same as `on_cycle`, and wait for cycles or for a condition |

```rust
// Settled names: on_cycle, on_command, sequence, read, set, wait_cycles, until. The rest is provisional.
impl Config {
    pub fn on_cycle(&mut self, name: &str, function: impl FnMut(&Io) + Send + 'static);

    pub fn on_command(
        &mut self,
        name: &str,
        function: impl FnMut(&Io, &Command) -> Result<(), Refusal> + Send + 'static,
    );

    pub fn sequence<F, S>(&mut self, name: &str, start: F)
    where
        F: FnOnce(SequenceIo) -> S + Send + 'static,
        S: Future<Output = ()> + 'static;

    // Handles by name, for the functions.
    pub fn input(&mut self, name: &str) -> Input;
    pub fn output(&mut self, name: &str) -> Output;
    pub fn integer_input(&mut self, name: &str) -> Input<i64>;     // a count without a conversion, a code
    pub fn integer_output(&mut self, name: &str) -> Output<i64>;   // an analog output without a conversion
    pub fn float_input(&mut self, name: &str) -> Input<f64>;       // a measurement, a count with a conversion
    pub fn float_output(&mut self, name: &str) -> Output<f64>;     // an output with a conversion, a move setting
    pub fn axis(&mut self, name: &str) -> Axis;
    pub fn target(&mut self, name: &str) -> TargetId;   // to compare with a command's target
}

impl Io {
    pub fn read<H: Read>(&self, handle: H) -> H::Reading;
    pub fn set<H: Set>(&self, handle: H, value: H::Value) -> H::Done;
}

/// The `Io` of a sequence: every call of `Io`, and the waits.
impl SequenceIo {
    pub async fn wait_cycles(&self, count: u32);
    pub async fn until(&self, condition: impl Fn(&Io) -> bool);
}
```

| Target | `io.read` gives | `io.set` takes |
|---|---|---|
| Boolean, read | `Option<bool>` | |
| Boolean, written | `bool` | `bool` |
| Integer, read | `Option<i64>` | |
| Integer, written | `i64` | `i64` |
| Float, read | `Option<f64>` | |
| Float, written | `f64` | `f64` |
| Axis | `Option<AxisReading>`: the whole axis in one read | `AxisCommand` |
| Virtual signal | its value | a value of its kind |

**Every cycle:** the green lamp is on while a pallet is at input A.

```rust
let (pallet, green) = (config.input("PalletAtA"), config.output("Green"));
config.on_cycle("GreenFollowsPallet", move |io| {
    io.set(green, io.read(pallet) == Some(true));
});
```

**Every command, a guard:** the clamp is not opened while the machine is in service.

```rust
let service = config.virtual_signal("Service", false).client_writable();
let open = config.output("Open");
config.on_command("NoOpeningInService", move |io, command| {
    if open.commanded_by(command).is_some() && io.read(service) {
        return Err(Refusal("the machine is in service"));
    }
    Ok(())
});
```

**A sequence:** an ejector on a sorter. A client sets `Eject` when the next item is to be rejected. The server
waits until that item has passed the sensor, opens the air valve some cycles later, closes it again and clears
the request. Its guard rejects a second request while one is pending.

```rust
fn ejector(config: &mut Config) {
    let sensor = config.number_input("Distance0");
    let valve = config.output("AirValve");
    let request = config.virtual_signal("Eject", false).client_writable();

    config.on_command("Ejector", move |io, command| {
        let requests = command.target == request.id() && command.value == Value::Boolean(true);
        match requests && io.read(request) {
            true => Err(Refusal("an eject is pending")),
            false => Ok(()),
        }
    });

    config.sequence("Ejector", async move |io: SequenceIo| {
        loop {
            // An item in front of the sensor, then gone. A distance that is not known is neither.
            io.until(|io| io.read(sensor).is_some_and(|item| item < NEAR)).await;
            io.until(|io| io.read(sensor).is_some_and(|item| item >= NEAR)).await;
            if !io.read(request) {
                continue;
            }
            io.wait_cycles(DELAY).await;
            io.set(valve, true);
            io.wait_cycles(BLAST).await;
            io.set(valve, false);
            io.set(request, false);
        }
    });
}
```

**0.0.5's interlocks** become a function that adds such a guard:

```rust
// Provisional name.
ethercat_realtime::functions::mutually_exclusive(&mut config, "ClampValves", &["Close", "Open"]);
```

The rules:

- **Order.** Within a cycle the clients' commands are handled first, each through the `on_command` functions
  in the order they were added. Then the cycle functions and sequences run in the order they were added. The
  last `set` in a cycle wins, so a function that must have the last word is added last. The configuration code
  reads in the order it runs.
- **Rejection.** A guard that rejects a command ends that command. The client gets the guard's name and its
  reason as the command's outcome. Of a machine's code only a function block that
  asks for the start state rejects one besides. The cycle itself and
  the device can: see `Reason` in *The port*.
- **A cycle function does not change a command's outcome.** What it sets after the command stands, and the
  command is still answered as applied. A function block that overrules clients on a target therefore adds a
  guard for that target, so that the client is told.
- **A function's own `set` is not a command.** It passes no guard. Code that runs in the cycle is trusted.
- **A read of a wired input gives nothing while the input is not known**, for instance after a failed exchange.
  Each function decides what that means for it. An output and a virtual signal are always known.
- **State** is kept in the variables a closure captures. Two functions share state through a virtual signal.
- **Realtime rules.** A function runs on the cycle thread: it must not block, must not allocate, and does a
  bounded amount of work per cycle. Nothing enforces this but review and tests.

Function blocks are written with great care and kept few. Most work belongs above the port: in the front end
or in clients (*What belongs where*). The named exception is a sequence of steps that only command and wait,
such as a hand-over: it is a function block for the periods it saves.

**An axis's travel limit is not a guard.** The machine states the travel on the axis, and the drive's own limit
is the backstop: the driver gets the stated travel before the start and writes it to the drive. A guard is
written only for a limit that depends on something else, such as no travel past a position while the flipper
is up.

The same limits are in the axis's entry of the port's description (see *The port*), so the cycle rejects a
move beyond them with a clear reason and a front end can tell its clients. An axis without a limit, a rotary
table for instance, has none there.

### What a function block states before the start

A block that names a signal the machine lacks is reported with every other problem of the configuration,
before the bus is touched. A block can state more for that check (`ethercat-realtime/src/start/config.rs`
and `cycle/virtual_signal.rs`):

- that a virtual number is held to an axis's limits of one quantity (`config.limit(signal, Quantity::Value, axis.limits_of(Quantity::Speed))`);
- a condition of one of the machine's targets (`condition_of`): a read-only level named `<target>.<code>`
  and described as a part of that target, so that whoever shows the target's conditions shows this one.

Whether a block fits its axis or its outputs is not checked. A `move_profile` on an axis that takes no moves
fails at its first move, and one on a rotary axis goes wrong. A `fallback` value outside its output's limits
leaves the output as it is, without a sign.

A guard's reason that names a signal of the machine is put together then (`Refusal::naming`), never in the
cycle. A guard that holds an axis to positions asks the axis's reading where a move would end (`AxisReading::move_end`), so that its rule
holds for a move to a position and for a move by a distance alike.

### Machine protection between an axis and an actuator

`collision_protection` is a function block type of PolyMX's own (`polymx-machine/src/collision_protection.rs`), for
its sled, which passes under its flipper. A machine adds types of its own to those the file may name in the same way. 0.0.5 has nothing for it: its interlocks are
between the outputs of one terminal.

```toml
[function.SledFlipperProtection]
type = "collision_protection"
axis = "Sled"
lowers = "FlipperDown"                       # the output that lowers the actuator
confirms_clear = "FlipperAtUp"               # the input that is on while the actuator is out of the axis's path
partly_under = { from = 500, to = 1200 }     # where the axis is partly under it, in the axis's unit
```

- A client's command that lowers the actuator is refused while the axis stands in that stretch, while it
  moves, and while its position is not known.
- A client's command that makes the axis move, a home included, is refused unless the input confirms that
  the actuator is clear and the output that lowers it is off.
- An axis that moves without that confirmation, or while that output is on, is stopped in every cycle, whoever made it move. The block
  is added after every block that gives the axis a move, so that its stop is the last word.
- A position counts as known while the axis stands and has its reference, also with its power stage off
  where the axis keeps its reference then. The axis's part `referenced` tells it (*Axes*).
- The block makes a level a client writes, `<block>.bypass`, which lifts all three: for a machine on which
  the input cannot confirm, such as a simulated one. While it is on, the axis has the condition
  `<axis>.protection_bypassed`. Every refusal names the bypass, and the refused move also the input or the
  output that stands in its way.
- The bypass is a signal like any other: any client can switch it on, and it stays on when clients go quiet.
- The stretch in the example is not PolyMX's, which is not settled.

## 10. Virtual signals

A virtual signal is a signal that no terminal backs. It is how a client and a function block talk to each
other, and how two function blocks do. It is a boolean, an integer or a float. Its kind follows from its
initial value.

```rust
// Settled names: virtual_signal, client_writable. The rest is provisional.
impl Config {
    pub fn virtual_signal<T: SignalValue>(&mut self, name: &str, initial: T)
        -> NewVirtual<'_, T>;                     // T: bool, i64 or f64
}

impl<T: SignalValue> NewVirtual<'_, T> {
    pub fn read_only(self) -> Output<T>;          // functions set it; a client's write is rejected
    pub fn client_writable(self) -> Output<T>;    // a client's write is a command
}

let service = config.virtual_signal("Service", false).client_writable();
let near = config.virtual_signal("NearThreshold", 50.0).client_writable();
let ejected = config.virtual_signal("Ejected", 0).read_only();
```

- A function reads and sets every virtual signal.
- A client reads and watches every virtual signal. It can write one only when it was made client-writable; that
  write is a command like any other and passes the guards.
- A client sees of each that it is virtual and whether it can write it.
- After a restart of the server every virtual signal is back at its initial value. A set-up of the ring while the
  server runs changes none.

A guard that a client switches on and off, here to keep every client from moving the flipper, is a
client-writable virtual signal plus a guard that reads it:

```rust
fn flipper_hold(config: &mut Config) {
    let moves = [config.target("FlipperUp"), config.target("FlipperDown")];
    let hold = config.virtual_signal("FlipperHold", false).client_writable();
    config.on_command("FlipperHold", move |io, command| {
        match io.read(hold) && moves.contains(&command.target) {
            true => Err(Refusal("the flipper is held")),
            false => Ok(()),
        }
    });
}
```

The server does not track who set such a signal. Any client may write it, the panel included; that one client
writes a given signal is arranged between the clients.

## 11. Conversions

A driver works in its device's values only: the level on the wire, the drive's own units. What a value means is
a fact of the machine, of its wiring and its mechanics, so the machine states it: as a conversion attached to
the signal, before the start. In the machine file, on the signal:

```toml
[signal.RobotGripperPressed]
device = 2
channel = 5
active_low = true                              # the level's conversion: Inverted

[signal.Sled]
device = 11
scale = { unit = "mm", device = 40330 }        # 40330 of the drive's units per mm
limits.position = { min = 5, max = 1206 }      # where it may be sent, in the signal's unit

[signal.Light1]
device = 10
axis = 1
# 8000 per 1000 um; negative: the drive counts down where the light goes up
scale = { unit = "um", device = -8000, units = 1000 }

[signal.VisionLightTop]
device = 6
channel = 0
# the brightness at 0 V and at 10 V, straight between them
scale = { unit = "%", points = [[0, 100], [32767, 35]] }
```

The same in code, for a machine that builds its configuration there (`config.convert(sled, Scale::ratio(..))` for
an axis or a device's number, `config.limit(..)`). A conversion or a limit stated in both places stops the start.

Three conversions come with the realtime crate, and a machine may write its own:

| Conversion | Of | What it does |
|---|---|---|
| `Inverted` | a level | True when the wire is low |
| `Scale` | a number, a measurement, each amount of an axis | So many of the device's units per so many units. A negative count of the device turns the direction round |
| `Points` | a number, a measurement | A calibration: pairs of the device's number and the value it stands for, straight between two points; beyond the first and the last the nearest two go on. The values only rise or only fall |

An axis takes a `Scale` only: with points, one speed would be another speed of the motor at every position. A
signal without a conversion is read and written as its device has it. An axis always has one, because its
torque is in percent on every axis; where its machine attaches none, its positions and speeds are the drive's.

What a machine writes for a conversion of its own, of a level (`bool`) or a number (`f64`, also where the device's is an integer):

```rust
// Provisional names.
pub trait Conversion<T>: Send + 'static {
    /// The device's value, to what function blocks and clients see.
    fn from_device(&self, device: T) -> T;
    /// What a function block or a client sets, to the device's value.
    fn to_device(&self, value: T) -> T;
    /// The unit of what function blocks and clients see.
    fn unit(&self) -> Option<&str> { None }
}
```

Rounding to a device's integer and the conversion of the limits are the server's, for every conversion of
a number. For that a number's conversion only rises or only falls; one that makes no number of a limit stops the start.

- **One value above the driver.** Function blocks and clients read and set a converted signal converted, under
  its one name. Nothing above the driver sees the device's value, so a guard and a client cannot disagree about
  a signal.
- **A conversion is a pure function.** It runs on the cycle thread, at every read of the signal and every write
  to it, and keeps no state. The realtime rules of a function block hold for it.
- **An axis's scale applies to each quantity on its own:** to the position, the speed and the end of the last
  move that are read, to a move's position or distance, to a speed to follow and to the two settings of a
  move. Every other command, a stop or a home for instance, reaches the drive as sent. A rotary axis has its
  mode beside the scale.
- **A torque is in percent of rated torque on every axis**, whatever the axis's scale: read, commanded
  and limited with decimals. A driver reports and takes it in steps of 0.1 %.
- **A device's integer without a conversion takes integers only.** A float is refused as `WrongValueKind`, `40.0` as well as
  40.5, and never rounded; in a function block it does not compile. Every integer of 64 bits with a sign
  reaches the device and comes back exactly.
- **A conversion makes a device's integer a float.** One that is only read becomes a measurement, so a client
  gets no event for its changes. A count in which every change matters gets no conversion: a function block converts
  it into a virtual signal.
- **A handle has the kind that a function block sees.** The start checks it, once every conversion is attached, so the order
  of the handle and the conversion in the code does not matter.
- **What is set is rounded to the nearest device unit**, so it reads back within half a unit of what was set:
  a light bar set to 83.75 % reads back as 83.7495. A client waits for its command's outcome, not for the
  same number.
- **A scale with a negative `device` turns** positions, the speed that is read, a speed to follow and the torque. It does not
  turn what has no direction: the two move settings, the homing speeds, the position window. A homing method's
  sides stay the drive's own.
- **Limits go both ways.** What the machine states for the axis is in the conversion's unit and reaches the
  driver in the drive's values. What the driver declares is in the drive's values and reaches the description
  in the conversion's unit. A move is checked against the described limits before it is converted and against
  the drive's after. See the limits in *The port*.
- **A converted output starts at what its wire's start level means.** An output that is true when its wire is
  low reads true at the start.
- **Not a conversion:** an axis whose position is not proportional to its drive's, such as one behind a
  linkage, and anything that needs more than one command or more than one signal. That is function blocks,
  with virtual signals for what clients read and write.

## 12. The machine file

The machine file stays, and with it rewiring without a rebuild: which signal sits on which channel, and the
signal's name, come from the file.

A machine lists its ring's devices in the machine file or builds them in code. Both work; the machines will
probably use the file.

What changes is who reads it. A utility of the generic server turns the file into a configuration, and the
realtime part only ever sees that configuration:

```rust
// Provisional names.
/// The families a machine file may name. A machine lists its own.
impl Families {
    pub fn new() -> Families;
    pub fn family<F>(self, factory: F) -> Families;
}

impl Machine {
    pub fn load(path: &Path) -> Result<Machine, LoadError>;
    /// The devices and signals, with their limits, scales and setups.
    pub fn config(&self, families: &Families) -> Config;
    /// Adds the function blocks the file names, where `main` calls this.
    pub fn function_blocks(&self, config: &mut Config, types: &FunctionBlockTypes);
}
```

- The realtime part depends on no file format.
- The configuration is built by code. The utility is one caller; `main` goes on to add to what it returns, and a
  test can build a configuration without any file.
- A device family has plain typed configuration types. Reading them from a machine file is a derive on those
  types, behind a feature of the device crate, so the file's keys for a device are that type's field names:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Ek1960Config {
    /// Standard signals this server reads from the safety logic.
    pub inputs: usize,
    /// Standard signals this server writes to the safety logic.
    pub outputs: usize,
}
```

- A function block of a type that exists already is named in the file, with the signals it works on: `[function.<name>]` with `type` and the type's keys. The types come from a list `main` builds, as the device families do; the generic server's own are those of `FunctionBlockTypes::every_machines` (`ethercat-machine-file/src/lib.rs`). A block the machine writes itself is code.
- Optional tables state what is the machine's and not the computer's: `[realtime]` for the queue sizes and for when control is lost, `[clients]` for the client limits. `group` on a signal or on a device is a display group (*The front end*).
- What an abstraction of the machine's own code needs to know is a table `[abstraction.<name>]` (*The front end*). A server without abstractions refuses a file that has one.

### The machine file's format

Accepted on 2026-12-28 (`machine-configuration.proposal.md` has how it came to be). The file states everything
about the machine that is data; the machine's code states what is behaviour; the command line states what is
about the computer. The loader (`ethercat-machine-file/src/lib.rs`) and the types it reads into are the source
for every key; this section says what kinds of table there are and who defines their keys.

| Table | States | Its keys are defined by |
|---|---|---|
| Top level | The machine's name, the cycle's period, whether devices nothing declares are allowed | The loader |
| `[[device]]` | One device of the ring: its position, its model, and what that model needs to know | Position, model and display group: the loader. The rest: the model's driver, as the fields of its configuration type |
| `[signal.<name>]` | One signal: its device, how it is wired to it, and what the machine's mechanics make of it | The device and the display group: the loader. The wiring: the device's driver. The mechanics: the generic server, the same for every device |
| `[function.<name>]` | One function block of a type that exists already, with the signals it works on | `type`: the loader. The rest: the function block type |
| `[abstraction.<name>]` | What an abstraction of the machine's code needs to know, such as how much higher PolyMX's second light stands | The abstraction, in the machine's crate |
| `[realtime]`, `[clients]` | The queue sizes, when control is lost, and the client limits, where the machine wants others than the defaults | The generic server |

**A signal's mechanics** are the keys every device's signals share:

- `active_low` on a level.
- `scale = { unit = .., device = .., units = .. }` on a number, a measurement or an axis: so many of the
  device's units per so many of `unit`. A negative `device` counts the other way. `points` in place of the two
  is a calibration, for a number (*Conversions*).
- `limits.<quantity> = { min = .., max = .. }`, in the signal's unit.
- On an axis its setup, by the fields of `AxisSetup` (`ethercat-realtime/src/start/config.rs`): the mode,
  whether it keeps its reference, the features it offers, how it finds its reference, its position window,
  and what a disable during a move does (*Axes*).
- `group`: the display group (*The front end*).

**Rules.**

- An unknown key is refused, at every level, naming the table.
- What is stated in the file and also in code stops the start.
- A function block of the file runs where `main` adds the file's blocks, in file order.
- What differs per computer is not in the file: the network interface or the simulated ring, the listen
  address, the cycle thread's priority and core, and debug access (*A machine's server: `main`*).
- No notes: the file ships to the customer. What a reader has to know about the hardware, and about what
  the function blocks do, goes in a documentation file that people write, beside the description that
  `--describe` generates (*A machine's server: `main`*).

## 13. The device interface

A driver is the code for one device model. In 0.0.5 the handlers and the cycle both call a driver, so each
driver locks its own state. Here one thread at a time has it: the thread that sets the ring up, then the cycle
thread. The cycle knows nothing about what it drives: it names no model.

A device family is a crate with a factory for its models:

```rust
// Provisional names.
pub trait Factory: Send + Sync + 'static {
    type Config;   // what a device of these models is configured with: its table in the machine file
    type Wiring;   // what wires one signal to such a device: a channel, a port, an axis

    fn models(&self) -> Vec<&'static str>;

    /// Whether what the ring reports at the device's position is this model. By default: whether
    /// it reports the model's name.
    fn is(&self, model: &str, found: &Identity) -> bool;

    /// Once, before the bus is touched: checks the configuration and declares the device's targets,
    /// one per signal wired to it, and its conditions.
    fn bind(
        &self,
        model: &str,
        config: Self::Config,
        binder: &mut Binder<Self::Wiring>,
    ) -> Result<Box<dyn Device>, String>;
}
```

- `Binder` gives the driver the signals wired to its device and lets it declare the targets.
- `Local` is the device's own number for one of its targets: the order it declared them in.

The device it binds is what the cycle calls:

```rust
pub trait Device: Clone + Send + 'static {      // a set-up of the ring starts from a copy
    /// Once per target that is no axis, before the bus is touched: what the machine states about
    /// the target, in the device's values.
    fn configure(&mut self, target: Local, setup: &TargetSetup) -> Result<(), String>;

    /// The same for an axis. The answer is what the drive can do itself.
    fn configure_axis(&mut self, axis: Local, setup: &AxisTargetSetup) -> Result<Capabilities, String>;

    /// At three moments of every set-up of the ring, at the start or later: in PRE-OP, with the
    /// process image laid out, and in OP. May block. `bus` reads and writes the device's own objects.
    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String>;

    /// Every cycle after a good exchange: input bytes to readings and conditions, which it sets
    /// through `io`. `io` also asks for an SDO transfer.
    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo);

    /// The answer to an SDO transfer the device asked for in an earlier cycle.
    fn sdo_done(&mut self, index: u16, sub: u8, answer: Result<&[u8], SdoError>, io: &mut DeviceIo);

    /// A command, or a function block's set, for one of its targets: accepted, or refused with a reason.
    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason>;

    /// Whether this command is accepted although the last exchange failed, or control is lost.
    fn accepts_without_exchange(&self, target: Local, value: &Value) -> bool;

    /// Every cycle: its state to output bytes for the next exchange.
    fn encode(&mut self, outputs: &mut [u8]);
}

/// What the machine states about one target that is no axis, in the device's values.
pub struct TargetSetup<'a> {
    pub limits: &'a [(Quantity, Limits)],
    pub inverted: bool,                    // a level: the signal is the inverse of the wire
}
```

A driver of an axis also uses what is in `ethercat-realtime/src/axis_driver.rs`. A driver without one needs none
of it:

```rust
/// What the machine states about an axis, in the drive's values.
pub struct AxisTargetSetup<'a> {
    pub limits: &'a [(Quantity, Limits)],
    pub turn: Option<NonZeroU32>,          // a rotary axis, not built: one turn
    pub keeps_reference: bool,             // its reference holds while its power stage is off
    pub homing: Option<Homing<u32>>,       // how it finds its reference
    pub position_window: Option<u32>,      // how close to its target counts as there; the ECOMODUL refuses it
}

/// What a driver can do itself of what the machine states about an axis.
pub struct Capabilities {
    pub wraps: bool,                               // a rotary axis, not built: the drive starts its position over after every turn
    pub keeps_reference: bool,
    pub features: &'static [AxisFeature],          // what an axis can be used for
}
```

Every method but `decode` has a default, so an input terminal writes `decode` and nothing else.

- **One thread.** A driver is one object on the cycle thread. `decode`, `sdo_done`, `apply` and `encode` must
  not allocate or block. `startup` may, since it runs before the cycle or on the mailbox thread.
- **A driver begins anew with every set-up of the ring** (*When control is lost*). The device as the
  configuration left it is copied for it, so a driver has nothing to reset. What it writes to the log in `startup`
  goes through `bus.log`, which writes a line once however often the set-up is tried.
  Every write to a device during a set-up is logged at `debug` without the driver's doing.
- **Its device's values only.** A driver reads and writes the level on the wire and the drive's own units.
  What a value means is the machine's, as a conversion. See *Conversions*.
- **Names are not the driver's.** A device declares one target per signal wired to it, and the conditions it
  can report, such as a fault. A condition is a target that is read like a digital input and is true while it
  lasts. What a target is called comes from the machine. Only a part's own name is the driver's: what a
  signal brings with it beyond its own target is named `<signal>.<part>` and described as a part of it.
- **A device refuses the start itself.** A configuration it cannot take is refused before the bus is
  touched. A process image it cannot work with is refused during start-up.
- **What the machine states meets what the drive can do.** The machine states a kept
  reference or what it uses the axis for; the driver answers its capabilities. Where they do not meet, the start
  reports it. A command an axis lacks is rejected with the same reason on every drive.
- **SDO while the cycle runs.** A driver asks without waiting and gets the answer in a later cycle; the
  mailbox thread carries the transfer out. One transfer per device at a time. See the picture in *The port*.
- **What that SDO path does not do**, accepted as it is: devices that ask again as soon as they are answered
  keep a front end's requests waiting; a device that does not answer delays the other transfers by the bus's
  mailbox timeout; a mailbox thread that has ended leaves an asking device waiting without anyone being told,
  until the ring has to be looked at: the server then ends.
- **A simple device is a table.** A terminal is a row: its channels with their place in the process data, and its
  condition bits (`ethercat-devices-beckhoff/src/terminal.rs`). An IO-Link sensor is a table of port settings and
  signals. The driver's handling and the simulated device's behavior are each written once for all of them, apart
  from each other: they share only the layout. So that a mistake in a layout is noticed, tests compare both with bytes
  written by hand from the devices' documentation.
- **An IO-Link sensor is read in the realtime part too**, by the driver of its master. A sensor
  states its signals; a measurement is a number or none. A machine wires one signal to the
  sensor's port and so names the sensor: the sensor's first signal is that target, and each further one, such
  as a sensor's own grade of its reading, is a part of it under the sensor's name for it. A machine cannot
  leave one of a sensor's signals out or give it another name.
- **A sensor of the IO-Link Smart Sensor Profile tells which way it is out of range.** It has two conditions
  per measuring channel, below and above its range, from the profile's substitute values; the measurement
  then reads as none. One sensor's table states what its maker states about it, gives the measurement in the
  sensor's unit or a power of ten of it, and adds what the profile does not have: the ILR1040 measures in meters, its table gives
  millimeters and adds the sensor's `quality`.
- **A simulated device per model**, written from the device's manual and not from its driver, refuses what
  the real device refuses. See *Testing without hardware*.
- **Adding a driver changes no code of the generic server.**

## 14. Axes

In 0.0.5 the sled and the light lift each have a service of their own, shaped by their drive. Here an axis is
one kind of target with the same commands and the same reading on every drive. A client or a function block
does not know which drive moves an axis, and a drive is exchanged for another by editing the machine file.

```rust
// Provisional names.
pub enum AxisCommand {
    Enable,                                // the power stage is off from the start, until this
    Disable,
    Home,
    MoveTo { position: f64, direction: Option<Direction> },   // at the axis's set speed and acceleration
    MoveBy { distance: f64 },
    Speed { speed: f64 },                  // followed until the next one, or a stop
    Torque { torque: f64 },                // in percent of rated torque, likewise
    Stop,
    Hold,                                  // brake, and keep the move for a resume
    Resume,
    ResetFault,
}

pub enum AxisState { Disabled, NotHomed, Idle, Homing, Moving, Error }
```

**An axis is a target with parts.** The target itself accepts the commands and reads as the state. Everything
else it reports is a read-only part, named `<axis>.<part>` and tied to it in the description (`axis_part` in
`ethercat-port/src/types.rs` has the names):

| Part | Kind | Holds |
|---|---|---|
| `position` | Float | Where the axis is, in its unit |
| `speed` | Float | How fast it goes, in its unit per second |
| `torque` | Float | In percent of rated torque, with the decimals the drive reports; none where the drive does not report it |
| `move_end` | Float | Where its last move ends; none once it was stopped, also by its drive itself, homed, switched off or in a fault |
| `held` | Level | A hold was asked for |
| `fault_code` | Integer | The drive's fault code, or 0; its description says what the codes mean |
| `safe_torque_off` | Level | The safety circuit keeps the torque off; never fresh where the drive does not tell |
| `referenced` | Level | The axis has its reference; it tells so also while the axis is switched off or in a fault, where the state does not |
| `move_speed`, `move_acceleration` | Float, written | The two settings of its moves |

- A client reads or follows what it needs: the state at every change, the position at a rate of its own.
- A moving axis sends no event per cycle: a measurement is read from the state.
- The cycle makes the parts, so every drive has them. A driver still reports one whole reading, and a
  function block still reads the whole axis in one call (`io.read(axis)`).

What holds for an axis because of how the machine is built, its machine states once: its scale, its limits
and its setup, in the machine file or in code. In code:

```rust
// Provisional names.
config.convert(sled, Scale::new(uu_per_mm, "mm"));
config.limit(sled, Quantity::Position, travel);
config.limit(sled, Quantity::Speed, highest_speed);
config.limit(sled, Quantity::Acceleration, highest_acceleration);
config.configure(sled, AxisSetup::default()
    .mode(AxisMode::Linear)                // or Rotary { turn }, not built
    .keeps_reference(false)                // its reference holds while its power stage is off
    .features([Positioning])               // what it offers; not called: all its driver has
    .disable_while_moving(DisableWhileMoving::StopFirst)   // what a disable during a move does
    .homing(Homing::new(method, switch_speed).zero_speed(zero_speed))
    .position_window(0.25));               // how close to its target counts as there
```

A machine calls only the setters it needs. Another crate cannot build an `AxisSetup` in any other way than from
its defaults, so a setting added later breaks no machine. A `Homing` is built the same way, from the two values every homing has. The same setup can be in the machine
file, in the table of the axis's signal, and code can change what was read before it makes the configuration:

```toml
[signal.Sled]
device = 3
features = ["positioning"]              # what it offers of what its driver has; left out: all
disable_while_moving = "stop_first"     # or "refuse", "at_once"; left out: "stop_first"
position_window = 0.25

[signal.Sled.homing]
method = { stop = { at = "negative", at_index_pulse = true } }
switch_speed = 12.5
zero_speed = 0.125
```

```rust
let mut machine = Machine::load(path)?;
if let Some(sled) = machine.signals.iter_mut().find(|signal| signal.name == "Sled") {
    sled.setup = Some(sled.setup.take().unwrap_or_default().keeps_reference(true));
}
let mut config = machine.config(&families);   // configures every axis that has a setup
```

An axis that has a setup in the file is not configured in code as well: the start refuses an axis configured twice.

- **One unit per axis.** Positions are in the conversion's unit, speeds in that per second, accelerations in
  that per second squared, all with decimals, read and commanded. The conversion rounds to the drive's units,
  so a driver gets integers (`DriveCommand`). Homing speeds and the position window are integers.
- **Without a conversion an axis is in its drive's own units.** A machine that wants a device's values as
  they are attaches none. The same holds for every other signal. An axis's torque alone is in percent of
  rated torque on every axis (*Conversions*).
- **The power stage waits for `Enable`.** It is off from the start, and after a `Disable`, a fault or a loss
  of power. While it is off the axis reads `Disabled`, or `Error` while the drive is in a fault, and takes
  nothing that would move it.
- **Limits are the machine's.** It states the travel, the highest speed and the highest acceleration. A move
  outside them is rejected.
- **A move carries no speed of its own.** The speed and the acceleration of an axis's moves are two settings,
  parts of the axis that a client or a function block writes: `<axis>.move_speed` and
  `<axis>.move_acceleration`. The cycle keeps them, so every drive has them. They start at the machine's
  highest and are held to the axis's limits. A client that wants a move at its own speed writes them and sends
  the move in one group of commands, which one cycle carries out together. A setting written during a move is for
  the next move.
- **A move sent during a move replaces it**, at the settings of that moment, to the same end or another. One
  sent before the drive acts on the move before it is rejected as busy. Every axis driver passes one test of
  this rule, with arbitrary moves at arbitrary moments. An axis whose
  travel is not stated has none, and the start refuses a travel whose upper limit is not above its lower. No driver brings a highest speed of its own.
- **A move by a distance** (`MoveBy`) starts from where the axis's last move ends, or from where the axis
  stands where it has no such end. Only an axis that states `RelativePositioning` accepts it: one whose drive
  makes such a move itself. Neither driver of the draft states it, so both PolyMX drives and the light lift
  reject one, and a client reads `move_end` or `position` and sends a `MoveTo`. Nothing works out a position
  for a drive that cannot. For a driver that states it, the cycle scales the distance, holds the move's end
  to the axis's positions, gives it the axis's two settings and keeps where it ends.
- **A rotary axis is stated in the interface and not built.** It starts its position over after every turn, and a
  move to a position names the way round or goes the shorter way. The start of a machine that states one panics
  before it touches the bus, at the `todo!()` in `ethercat-realtime/src/start/mod.rs`; what has to be settled to
  build it is listed there.
- **The reference** is the position the axis counts from. It is found by homing; without it an axis
  whose power stage is on reads `NotHomed`. A kept reference still holds after the power stage was off, unless
  the axis had not stopped when the power or the torque went: then it homes again, whatever the drive.
  Whether an axis has its reference is also a part of it, `<axis>.referenced`, which tells it of an axis
  that is switched off or in a fault too.
- **Homing is stated by the machine** in the axis's unit and reaches the driver in the drive's units, as the
  position window does. The method has a name that is the same on every drive (`HomingMethod`), and each
  driver knows its drive's number for it: `Here`, `IndexPulse`, `LimitSwitch`, `Stop`, `HomeSwitchToEnd`,
  `HomeSwitchInTravel`. Their fields are explained in `ethercat-realtime/src/axis_driver.rs`. The start refuses a method the drive lacks. A method only one
  drive has is stated by that drive's number. When a mechanical stop counts as found is a key of the axis's
  signal that its drive's driver defines, as are the switches an axis is wired to on the lights' drive;
  the drive's table refuses them.
- **Every axis can be enabled, disabled, homed, stopped, and reset after a fault.** The other commands belong to a
  feature, which a drive may lack: `Positioning` (`MoveTo`), `RelativePositioning` (`MoveBy`), `Speed`,
  `Torque` and `Hold` (`Hold` and `Resume`). An axis offers the features its driver has, or of those the ones its
  machine states (`features`). The start refuses a stated feature the driver lacks and a list that names none. A
  command of a feature an axis does not offer is rejected by the cycle before the driver sees it, the same way on
  every drive.
- **A driver states only what its drive does itself.** The lights' drive has no halt that keeps its power stage on, so
  the lights and the light lift have no hold; the sled does.
- **A hold brakes the axis and keeps its move; a resume goes on to the same target.** A homing and a followed speed
  or torque cannot be held: a hold is refused there, as where nothing is under way.
- **An axis behaves the same on every CiA 402 drive** (`ethercat-devices-axis/src/axis.rs`): which commands it accepts
  now, the steps of the handshake with the drive, its reference, a held move, the power stage and the deadlines. What a
  model does its own way is a table of values there (`Model`): how it brakes, its modes, units and highest values, and
  the numbers of its homing methods. A model's own module holds that table, the objects written at the start, and its
  part of the machine file.
- **A followed speed or torque is held to no travel.** Only a move is checked against the axis's position
  limits. A machine whose axis has ends therefore leaves following out of the axis's features: PolyMX's
  three axes offer moves only, as in 0.0.5.
- **A `Disable` during a move is the machine's to state**, per axis (`disable_while_moving`): it is refused
  as busy, or the axis is stopped first and its power stage is switched off once it stands, or once it has
  not become slower for 1 s, or the power
  stage goes off at once. Left out, the axis is stopped first. The cycle carries it out, so no driver
  implements it. While such a stop runs the axis accepts a `Stop` and a `Disable`, which change nothing, and
  rejects every other command as busy. An axis without a brake that is switched off in motion runs on and
  loses its reference: PolyMX's lights state `refuse`, which is what 0.0.5 does for them. An
  axis that was told to stop and has not become slower for 1 s accepts a `Disable` also there.
- **A move that changes its speed on the way is a function block, not a command.** `move_profile`
  (`functions/utility.rs`) reads the axis every cycle and, when its position passes a point, gives the move
  again to the same end at another speed. The points and speeds are signals a client writes
  (`<name>.at_1`, `.speed_1`, `.at_2`, `.speed_2`, `.count`), held to the axis's limits, and they belong to the
  next move only. A change the axis cannot follow stops it and raises `<name>.failed` until a homing has succeeded.
  0.0.5 had this as a command inside the sled's driver; PolyMX adds the block for its sled. It works on no rotary
  axis, which nothing checks.
- **Two kinds of `Error`.** A fault of the drive ends with `ResetFault`. A command the axis gave up ends with
  `Home`; `ResetFault` is refused there, as the drive has no fault.
- **A command the drive ignores is given up after a time**, with the condition `drive_ignored_command`. Its outcome
  was already applied: the drive received it and did not act on it. A client sees it in the axis's state and in
  this condition. The drive
  gets 1 s to answer a step of a homing, a move or a followed setpoint; the axis then stops and reads `Error`
  until it is homed. It gets 10 s to switch its power stage on, because a drive that was just powered, or that
  searches its commutation, takes seconds. After that the stage stays off until the next `Enable`, so it does not
  come on unexpectedly, for instance once a safety circuit is closed again. How long a homing or a move takes
  has no deadline once the drive has started it. A homing it did not start shows as Target Reached that stays high. A stop the axis does not slow down for is given up on in the same way after 1 s: the axis
  goes on reading `Moving`, with the condition, until it stands.
- **While exchanges fail or control is lost, an axis accepts only `Stop` and `Disable`**, from a client and from a function block, and
  the same one again is refused while the first waits. Nothing reaches the drive then. The first
  exchange that works carries the stop or the disable, and not the interrupted move. An outage past the limit
  stops every axis and switches it off (*When control is lost*).
- **A fault takes the reference**, also one the machine states as kept. So does a set-up of the ring.
- **A fault reset sent while the drive still reacts to the fault** waits until the drive is in the fault state, for at
  most 1 s; then it counts as not taken.
- **A kept reference is the machine's to state**, and a driver that cannot keep one stops the start: a drive
  that loses its position by itself is not overruled. Both drivers of the trial can keep one. PolyMX's lights
  state it; its sled does not and is homed again after every time its power stage was off, as in 0.0.5.
- **A driver writes the machine's limits to its drive as a backstop**, behind the cycle's own check. The
  stated travel goes to the drive's software position limits, which the driver also switches on where the
  drive has a switch for them. Where no travel is stated the driver switches off the limits the drive has
  stored: they are another machine's. A drive that has a torque limit declares it, the machine may narrow
  it (`limits.torque`), and the driver writes the narrowed one. Which objects those are is each driver's
  (`ethercat-devices-axis/src/ix7nh/mod.rs`, `ecomodul/mod.rs`), from its drive's manual. The ECOMODUL's
  driver declares and writes no torque limit.
- **The bits that command motion reach a CiA 402 drive only while it shows Operation Enabled and its
  safe-torque-off input is not known to be open.** Those are the controlword's bits for a start, for a
  setpoint that replaces at once, and for a halt. One function decides it for every drive (`controlword` in
  `ethercat-devices-axis/src/axis.rs`); for a drive that does not report that input only the first half of the rule
  holds. While the input is open and the drive is not in a fault, a drive that is on is sent
  Shutdown, so that the power stage is off when the safety circuit closes. The stage then stays off
  until an `Enable`, and an `Enable` or a motion command sent while the circuit is open is refused with the
  safe-torque-off reason. Both rest on a measurement on one iX7NH, which the manual does not state: with the
  input open, a halt holds the drive in its power state, and a drive that is still enabled when the input
  closes falls to Switched On at its next homing start. The record is 0.0.5's
  `docs/knowledge/drive-sto-and-homing.md`; the simulated drive's header says what it models from it and what
  it assumes beyond it.
- **A fault reset is held until the drive has left its fault.** It is sent from the period the drive shows
  its fault state, since a drive may look at the bit only now and then: the lights' drive cleared its fault
  on 2 of 14 resets of one period, and on every reset held for 200 ms. A drive that stays in its fault for
  as long as a step of a command may take has ignored the reset: the bit is cleared and the axis's
  condition `drive_ignored_command` is raised until the next reset or `Enable`. A second reset sent while one
  is under way is refused as busy. The sled's drive
  needs the bit for one period of 10 ms only, by a measurement on the machine with one alarm, and takes no harm
  from a longer one.
- **One set of reasons and conditions.** Why an axis refuses a command now, and what it reports as
  going on, such as a fault or lost power, have the same names on every drive. A drive adds a name of its own
  only for what it alone has.
- **A function block commands an axis** as a client does, held to the same limits, and seen by no guard.

Where the two drives of the PolyMX machine still differ through this interface is not settled.

## 15. The bus

The realtime part reaches the ring through one interface with two implementations: the real ring through
EtherCrab, and a simulated ring. Nothing outside the real implementation names an EtherCrab type.

```rust
// Provisional names.
pub trait Bus: Send + 'static {
    type Mailbox: BusMailbox + 'static;

    /// What is on the ring, in ring order. Leaves the ring in PRE-OP. Only the devices at the
    /// `declared` positions take part in anything after it.
    fn discover(&mut self, declared: &[u16]) -> Result<Vec<Identity>, BusError>;

    /// Lays out the process image from the mappings the devices declare now. Still PRE-OP.
    fn map_process_data(&mut self) -> Result<(), BusError>;
    fn go_safe_op(&mut self) -> Result<(), BusError>;
    fn go_op(&mut self) -> Result<(), BusError>;

    /// Process data bytes (inputs, outputs) of the device at `position`.
    fn image_sizes(&self, position: u16) -> (usize, usize);

    /// Bytes of process data one exchange carries at most, for every declared device together.
    /// The start refuses a ring that needs more.
    fn pdi_len(&self) -> usize;

    /// Devices the bus carries at most. The start refuses a longer ring.
    fn max_devices(&self) -> usize;

    /// One process data exchange with the whole ring. Must not allocate.
    fn exchange(&mut self) -> Result<(), ExchangeError>;
    fn read_inputs(&mut self, position: u16, into: &mut [u8]);     // of the last exchange
    fn write_outputs(&mut self, position: u16, from: &[u8]);       // for the next exchange

    /// Access to the devices for the mailbox thread, usable while the cycle runs.
    fn mailbox(&self) -> Self::Mailbox;

    /// The same access during a set-up, between two of its steps. It borrows the bus, because
    /// nobody may hold it while the ring takes a step.
    fn devices(&mut self) -> impl BusMailbox { self.mailbox() }
}

/// Access to a device outside the cycle. Blocking.
pub trait BusMailbox: Send {
    /// How many devices are on the ring now, also those without an address. Changes nothing there.
    fn count_devices(&mut self) -> Result<usize, MailboxError>;

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError>;
    fn sdo_write(&mut self, position: u16, index: u16, sub: u8, data: &[u8])
        -> Result<(), MailboxError>;

    /// Registers of the device's EtherCAT controller. A bus without such access answers with why.
    fn register_read(&mut self, position: u16, address: u16, bytes: usize)
        -> Result<Vec<u8>, MailboxError>;
    fn register_write(&mut self, position: u16, address: u16, data: &[u8])
        -> Result<(), MailboxError>;
}
```

- A set-up of the ring is a fixed order: discover (every device is reset, the ring is in PRE-OP and the mailbox
  usable), lay out the process image from what the devices then declare, SAFE-OP, OP. The start makes the first
  one. The mailbox thread makes any later one, with the bus handed over by the cycle until it succeeds.
- One exchange per cycle moves the whole ring's process data. An exchange that not every device acknowledged is
  an error. It must not allocate.
- Access to a device's objects and registers may block. A set-up of the ring uses it between its steps; while the
  cycle runs the mailbox thread does, and never the cycle thread: for a device's own driver, and for a client on a server
  started for debugging (*The gRPC interface*).

The two implementations, as `main` or a test opens them:

```rust
// Provisional names.
let bus = EthercrabBus::open(interface, priority)?;
// A machine whose ring can hold more devices than the default states how many.
let bus = EthercrabBus::<64>::with_max_devices(interface, priority)?;

// `sim` stays with the test: it reaches the simulated devices while the cycle runs.
let (bus, sim) = SimBus::with_ring(simulated_devices, config.period());
```

The real implementation has run on a bench with a coupler and one output terminal, and no drive
(`polymx-demos/RESULTS.md`). What those runs found wrong is in `server-architecture.unsettled.md`.

**Distributed clocks are postponed.** The bus runs without them and the cycle thread keeps its own time.
Adding them later changes only the bus and the cycle thread's wait: the bus sets up SYNC0 during the start and
tells the cycle thread when the next cycle starts, by the reference clock. That stays cheap as long as `Bus`
has only its two implementations and no code depends on the cycle thread keeping its own time.

**An exchange is whole only when every device took part.** Each device raises the frame's working counter
as it handles its part of the process data, and the value a whole exchange gives follows from which devices
have inputs and which have outputs (`expected_working_counter` in `ethercat-realtime/src/bus/mod.rs`, worked
out once when the process image is laid out). An exchange that comes back with another value, or in which a
device answers from another state than operational, is a failed exchange: it is counted, the cycle's own
target for it is raised, and commands are rejected as while the ring does not exchange. A device that lost
its supply and returns takes part again after a set-up of the ring (*When control is lost*).

**The thread that sends and receives.** On a real ring one thread of its own sends the frames and takes them
back, with EtherCrab's loop for a raw socket (`ethercat-realtime/src/bus/ethercrab.rs`). That loop waits on a
helper thread of the library it is built on. When the machine asks for a realtime priority, both are started from a
thread that has it, and so inherit it, and the start has the helper thread tell its own priority
(`async_io_thread_runs_at` in the same file); a helper at the default priority stalls the
exchange for milliseconds on a busy computer, so the start refuses to run that way. A frame that does not
come back fails that exchange and no later one: after a cable was out the ring exchanges again by itself,
and an
output then has its last commanded level, or its start value where the outage passed the limit (*When control is
lost*).

## 16. Where each piece of 0.0.5 goes

| In 0.0.5 | In the split server |
|---|---|
| A handler calls a driver method and gets its answer at once | The front end puts a command in the port; the cycle thread handles it and sends its outcome back |
| Drivers lock their state: spin mutexes, atomics, watch channels | The cycle thread owns all driver state; the locks go |
| Handlers read driver state through watch channels | The cycle thread publishes the machine's whole state every cycle; a read is answered from the latest one |
| The cycle in `ethercat.rs` and the coordinating task | The cycle thread with its fixed steps; no coordinating task |
| `[[interlock]]` in the machine file | Function blocks. One of a type that exists already, such as the mutually exclusive interlock, is named in the machine file; any other rule is code in the machine's server crate |
| Drivers written against EtherCrab's types | Drivers reach the ring through the bus interface: EtherCrab, or a simulated ring |
| The `Simulated` driver and `machine-simulated.toml` | A simulated device per model below the real driver, so the real driver is what runs in a test |
| One gRPC service per device: `Io`, `Sled`, `LightLift`, ... | Named targets of a fixed set of kinds. The kinds are in the protocol; the names come from the machine |
| `active_low` applied in a driver; the sled's driver working in mm with `uu_per_mm` | A driver works in its device's values only. The machine attaches a conversion to the signal |
| A profile file per device model, embedded in the binary (`server/lib/profiles/`) | Code in the model's driver, what its fault codes mean included: a model's facts change with a build only, so no file is read for them |
| The server reads the machine file | A utility reads it and gives the realtime part a configuration. Signal names and wiring stay in the file |
| `server/lib` and `server/src` | Generic crates, and one server crate per machine |
| Sessions, leases, heartbeats, outputs with a fallback, the health output | Not in the generic server. A machine that wants supervision adds it as a function block |
| The `Diagnostics` handlers that hold the EtherCrab main device | A client reads and writes a device's objects and its controller's registers only on a server started with a debug flag; without it, as in production, none. A request goes through the port and is served by the mailbox thread off the cycle (*The gRPC interface*). 0.0.5's diagnostics as a service: TODO |
| Machine logic in the handlers: the light lift as one axis with its offset, the analog lights in per-mille | The lift is an abstraction above the port, with its offset in the machine file (*The front end*). A light bar is set as a brightness in percent, by points on its signal (*Conversions*); 0.0.5's own interface keeps the per-mille, a share of the voltage |
| The gRPC services and the Python client | First kept as they are, on the new back end; then the new gRPC interface and its Python client (*The front end*, *The gRPC interface*, *Clients that come with the server*) |
| The light lift's handler refuses a `Disable` while a light moves | What a disable during a move does is a key of the axis's signal, carried out by the cycle (*Axes*) |
| The debug panel written for PolyMX's services (`client/debug_panel.py`) | The debug panel, a program of its own that works on any machine from its description (*Clients that come with the server*) |

## 17. Testing without hardware

The whole stack runs without hardware, on the real driver code. Per device model there is a simulated device
below the driver, and the bus is an interface with the real ring and a simulated ring behind it.

The simulated devices and the simulated bus are behind the feature `simulated-ring` of each crate that has
them, each device in a file of its own. A server built without the feature holds none of them and refuses
`--sim`. With it, `--sim` gets its ring from the machine file: a device family says how each of its models
is simulated.

The generic server and a machine's function blocks are each tested alone. A test steps the cycle itself:

```rust
// Provisional names.
let mut rig = Rig::new(config, ring![
    SimTerminal::new("EK1100"),
    SimTerminal::new("EL1008"),
    SimTerminal::new("EL2008"),
]);
let lamp_bit = |rig: &Rig| rig.sim.outputs(LAMPS)[0] & (1 << GREEN) != 0;

rig.sim.with_device::<SimTerminal, _>(INPUTS, |terminal| terminal.set_input(PALLET, true));
rig.step();
assert_eq!(rig.reading("Green").value, Value::Boolean(true));
assert!(!lamp_bit(&rig), "set in this cycle, exchanged in the next");
rig.step();
assert!(lamp_bit(&rig));
```

A command and its outcome, in a test:

```rust
// Provisional names.
assert_eq!(rig.command("FlipperHold", Value::Boolean(true)), Some(Outcome::Applied));
let function = rig.function("FlipperHold");
assert!(matches!(
    rig.command("FlipperUp", Value::Boolean(true)),
    Some(Outcome::Rejected(Reason::Refused { function: by, .. })) if by == function
));
```

Time passes for a simulated device that hears nothing, in a failed exchange and in a stall: a simulated terminal
lets go of its outputs after the time a real one does, and a simulated drive goes on with its move. The second is an
assumption, the worse of the possible cases.

A test can take a device's supply away and give it back, alone or with every device behind it, put another device in
its place, and make a set-up of the ring fail at a step (`SimHandle` in `ethercat-realtime/src/bus/sim.rs`).

What else the tests rest on:

- **Time.** The cycle asks a clock wherever it takes one of its own times. A test that steps the cycle gives
  it a clock that stands still until told (`Cycle::time_by`), so a test of the cycle's times does not depend
  on how busy the computer is.
- **The Python client's tests** start PolyMX's server on its simulated ring themselves. What the debug panel's
  page decides is tested without a browser (`node --test crates/ethercat-debug-panel/tests/`); what it draws has no
  automated test.

## TODO: section about converting 0.0.5, step by step

## 18. Q&A

Each answer is short and names the section that holds the rule.

### The split

**Is it still one process?** Yes. The parts are threads of one server process that share nothing but the port.
See *In one page*.

**Can a slow or stuck client delay the cycle?** No. Nothing the cycle thread does on the port waits for the
other side. See the table of channels in *The port*.

**Why does the answer to a write come later than in 0.0.5?** The cycle that carries out the command gives it, because
only there is it known whether a guard rejects it. In 0.0.5 the handler answers at once. See *One cycle*.

**Can a reader get half of a cycle's state?** No. A reader gets one whole cycle or skips cycles. See *The port*.

**Can a client read or write an SDO or a register of a device while the cycle runs?** Only on a server
started with the debug flag; in production clients have neither. With the flag a front end queues the request
on the port and the mailbox thread serves it, off the cycle thread. A write to the registers of a device's
EEPROM interface is refused on every server. See *The gRPC interface*, *The bus* and *The port*.

**Does this design cover personnel safety?** No. That stays with the wiring and the EK1960's program. See
*Terms*, machine protection.

### The machine's server crate

**Can a machine be built in code, without a machine file?** Yes. The configuration is built by code, and the
machine-file utility is one caller of it. See *The machine file*.

**Why does the realtime part not read the machine file itself?** So that it depends on no file format. See
*The machine file*.

**Does rewiring still work without a rebuild?** Yes. Which signal sits on which channel, and its name, stay in
the file. See *The machine file*.

### Function blocks, guards and signals

**What is the difference between a function block and a guard?** A guard is a function block that can reject
commands. See *Terms*.

**What belongs in a function block, and what in a client?** In a function block only what has to react within
a cycle. Everything else belongs in a client. See *Function blocks*.

**What keeps a function block from blocking the cycle?** Nothing but review and tests. See the realtime rules
in *Function blocks*.

**Can a function block overrule a client's command?** Yes: the last `set` in a cycle wins. It adds a guard for
that target so that the client is told. See the rules in *Function blocks*.

**How does a client talk to a function block?** Through a virtual signal that the client may write. See
*Virtual signals*.

**Does the server know which client set a signal?** No. See *Virtual signals*.

**Why does a function block not see the level on the wire?** So that a guard and a client cannot disagree
about a signal. The machine attaches a conversion and both see the converted value. See *Conversions*.

**Who keeps an axis inside its travel?** The cycle rejects a move beyond the limits in the description, and
the drive's own limit is the backstop. A guard is only for a limit that depends on something else. See
*Function blocks* and the limits in *The port*.

**Is a speed above the maximum lowered, as in 0.0.5?** No, the move is rejected. See the limits in *The port*.

**What keeps the sled and the flipper from hitting each other?** A function block of a type the generic
server has, which a client can bypass. See *Function blocks*.

**Does a `Disable` during a move let the axis run on?** Only where its machine states so. Left out, the axis
is stopped first. See *Axes*.

### Clients

**What happens when a client disconnects or goes quiet?** In the generic server, nothing: outputs keep their
values. A machine that wants supervision adds it as a function block. See *A client that goes quiet*.

**Where did sessions, leases and the heartbeat go?** Out of the generic server, for the same reason. See
*A client that goes quiet*.

**Who may connect and command?** Whoever reaches the address the server listens on: the interface has no
login. See *The gRPC interface*.

**Is there still a debug panel?** Yes, as a program of its own that works on any machine. See *Clients that
come with the server*.

### Testing and hardware

**Does a test run the real drivers?** Yes, against a simulated device per model. See *Testing without
hardware*.

**Does the simulated ring answer SDO requests?** Yes. It is behind the same interface as the real ring. See
*The bus*.

**Does the server use distributed clocks?** Not yet; they are postponed. See *The bus*.

**Can a machine leave an axis's speed or acceleration out of the process data to keep it short?** Not yet. A
drive's driver has one mapping, with both in it. A short mapping waits until a machine runs into a limit: what
one Ethernet frame carries, or how many objects a drive lets one PDO hold.

**Has the design run on the machine?** No. It runs in tests on a simulated ring. See the note at the top and
*The bus*.
