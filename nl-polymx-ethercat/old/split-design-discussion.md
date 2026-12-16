# Split design: points for the review

For the design discussion. 2026-12-15. The sections go from the overall shape down to the parts, with each open
question inside the section it belongs to. Every block has a status, short pros and cons, and its source, and
stands on its own, so blocks can be moved or dropped.

Status words: **Made** (a choice of yours, with its date), **Open**, **Proposed** or **Tried** (exists as a
proposal or as trial code, not chosen), **Parked**.

Terms:

- **Machine protection**: what the server does on its own for the machine and the process: guards and fallbacks.
  It claims no rated function that protects people; those are the wiring (e-stop, STO, the EK1960's program) and
  are named as such here. Source: N1 in `generic-api-proposals.md`.
- **Guard**: machine logic that runs every period in the realtime part. The proposal calls it a protection rule,
  the code a rule.
- **Condition**: a named level that a guard, a device or the cycle states every period. Clients read it, and get
  an event when it changes.
- **Port**: the interface between the realtime part and what is above it.

Sources: "proposal" is `ethercat-server-split-architecture-proposal.md`, "generic split" is
`generic-polymx-split.md`, "log" is `device-support-growth.md`, "layer note" is `composition-layer.md`, "trial"
is the code in `device-support-growth.redraft/`, "prototype" is `~/Cboost/nl-cboost-ethercat-lib`.

Nothing ran on the rig: every result below comes from a simulated ring.

Blocks of the first version that are not on the list for this review: `split-design-discussion.parked.md`.

---

# 1. The shape

## A generic part and a machine part

**Made** 2026-11-03. The reason the proposal was started. The generic part holds no PolyMX knowledge and is
reused by other machines; each part can move to its own repo. Source: generic split M1, M4.

- **+** other machines reuse the generic part
- **−** every machine-specific thing needs a defined place outside it (guards: section 4; machine logic:
  section 6)
- **−** a boundary to keep, and versions between the parts

## A realtime and a non-realtime part, joined by a narrow interface

**Made** 2026-11-10; reasons given 2026-11-11: timing isolation, testing, other front ends, separation of
concerns. The realtime part is one cycle thread with the bus, the drivers and the guards. The port carries
commands down and state and events up. Source: proposal Q1, *The port*.

Today's server (0.0.5):

![](current-thread-structure.svg)

The proposal:

![](proposal-thread-structure.svg)

- **+** a client can't delay the cycle
- **+** each part is tested alone
- **−** a command's result arrives a period later
- **−** a handler can't ask a driver directly
- **−** machine logic that lives in handlers today needs a new home (section 6)

## Front ends can be swapped

**Made** 2026-11-11 (a reason for the split), with 2026-11-10 (the gRPC part serves over any socket). The port
is the only contract, so a front end attaches without touching the realtime part. Source: proposal Q1, Q2, Q5,
*gRPC part*.

| Front end | State |
|---|---|
| gRPC over TCP, a Unix socket or an in-memory pipe | built in the prototype |
| A ROS 2 bridge | the proposal's example; not designed |
| A plain socket protocol, others | not looked at |

- **+** a new front end leaves the realtime part untouched
- **+** tests run without a network socket
- **−** one front end at a time: the port has one owner (Q5)
- **−** what a front end holds itself is built again per front end: command ids, client identity, who holds a
  held guard, per-client streams
- **−** machine logic placed in one front end is missing in the next (section 6)

Your question of 2026-12-15 (in the chat on the composition layer): "would the current gRPC interface fit onto
it, so that clients can use the new server architecture without much change?" Claude's reading there, not judged:

- the calls fit: reads, writes, streams, bus status and diagnostics are a translation in the front end
- what doesn't carry over is behind the calls: sessions with leases and ownership, the fault history with its
  texts, the stop record, the time a distance reading was taken (sections 2 and 6)
- such a front end holds PolyMX names, so it belongs to the machine part; a machine crate has no way yet to add
  services to the gRPC part
- the risk: a front end that answers `Heartbeat` while nothing is supervised; so it waits on the supervision
  question in section 2
- alternative recommended there: keep the Python client's API stable, not the wire protocol; that API includes
  gRPC's error type and status codes, which clients branch on
- reported by the release-integration chat (its search of the repositories of release v0.1.0-rc3): every client
  goes through the Python package, and the package is pinned in four places at different commits. A wire change
  moves all four: a reason to serve old and new services side by side for a while, or to convert in place

---

# 2. Machine protection

## Guards and conditions: the design and what it entails

**Made** 2026-11-03: guards are a generic mechanism and a machine supplies its own. The form below is the
prototype's and the trial's, **not chosen**. Source: generic split M3, *Guards*; proposal *Realtime part*; log,
*The redraft*.

A guard can:

- refuse a command before it reaches a driver
- force an output or stop an axis, after the commands of the period, so it has the last word
- state a condition

A guard reads: inputs, commanded outputs, axis state, and conditions of devices and other guards.

What it entails:

- guard code runs on the cycle thread: no blocking, no allocation; a panic ends the process
- a guard can't read a distance or a block of the EK1960 yet (trial)
- a forced output keeps the forced value after the guard lets go (prototype)
- two guards forcing one output: the first in the machine file wins (prototype's pick)
- whether a tripped guard latches, and what resets it, is the guard's own logic
- a guard binds only what is below the port; nothing computed above it is a guard's input in its period
- which guards PolyMX needs is not listed yet (generic split, open question 1)

## Guards run in the realtime part, within one period

**Made** 2026-11-03, verified 2026-11-09. Also when the exchange with the ring fails. Source: generic split M2;
proposal R5.

One period: exchange, decode, commands (each first put to the guards), guards, encode, publish. SDO requests
take another path: a mailbox thread serves them one at a time, outside the cycle; a device's start-up SDOs run
before the first period. Source: proposal *Realtime part*, *Mailbox channel*.

![](proposal-cycle.svg)

One command, one period, one observation and one SDO read, thread by thread: `proposal-thread-sequence.svg`.
Source of the diagram above: `proposal-cycle.dot`.

- **+** reaction within a period, whatever the clients do
- **+** a guard has the last word over any command
- **−** no SDO inside a period: neither a guard nor a driver can use one there
- **−** SDO writes while the cycle runs (a device that comes back) are not built; the rejoin is not designed

## Protection by guards, so that a dropped client doesn't matter

**Made** 2026-11-09 (the server does nothing when a client goes quiet), **now open**: 0.0.5 does act, a reversal
has been pending since the review of 2026-11-11, and on 2026-12-15 you supposed that a stalled non-realtime part
should trigger the fallback. Source: proposal GA1, *Alternatives considered*; log, open question 15; `TODO.md`.

The question: supervision, guards, or both?

- **Guards only** (GA1 as it is)
  - **+** no sessions, heartbeats or false trips
  - **−** a dead application leaves the outputs as commanded
  - **−** a held guard stays latched when its holder never returns
- **Guards, plus a watch on the server's own non-realtime part**: the cycle measures how long the port was not
  drained, a guard reacts
  - **+** covers the server's own fault without client timing
  - **−** does not cover a dead application
  - **−** every layer above the port has to pass a stall down
- **A heartbeat as a guard**: a client writes a target, a guard acts when the writes stop
  - **+** stays out of the port and the front end; a machine that doesn't want it leaves it out
  - **−** false trips as with leases
- **Client leases with fallback, as 0.0.5**
  - **+** outputs go to their fallback when the application dies
  - **−** a false trip drops what the vacuum holds and needs a reset
  - **−** sessions, ownership and reclaim come back

## A stop path from machine protection to the hardware

**Open**, decided nowhere. 0.0.5 holds one output high that the EK1960's program watches
(`SafetyEthercatSafe` in its `config/machine.toml`). Source: log, open question 15.

- **None: the hardware acts on its own inputs only**
  - **+** one clear responsibility; no software trip of the cell
  - **−** a degraded server leaves the cell running until someone notices
- **One "server healthy" output to the EK1960's program**
  - **+** the hardware stops the cell on a server fault
  - **−** needs a definition of healthy, and trips falsely when that is wrong
  - **−** still no rated reaction time

Not known here: whether that stop includes the robot arm (the EK1960's project was not read).

## Client-held guards

**Made** 2026-11-12. A guard that does nothing until a client applies it, and then acts until that client
releases it. Applying succeeds only when the guard's own condition is met. Example: the flipper stays down while
the robot approaches; the server can't see the robot. Source: proposal Q8, *Client-held guards*.

- **+** protects against what the server can't see
- **+** applies to every client, the holder included
- **−** gone after a restart
- **−** latched for good if the holder disappears; no operator release yet
- **−** the holder's identity is cooperative, not access control

## Event queue overrun

**Open.** Made 2026-12-15: periodic values go through `Watch`, edges through the event stream. Your proposal of
the same day: an overrun is an error, with a queue large enough that it means something went wrong. The worst
case per period can be computed from the number of targets. Source: log, open question 14 and 15.

What does an overrun do?

- **Count it; clients read the state again** (trial)
  - **+** simple
  - **−** a level that went on and off inside the gap is invisible
- **Report it to clients as an error** (your proposal)
  - **+** a broken consumer is visible
  - **−** reports, doesn't act
- **Trigger the machine protection fallback** (your supposition)
  - **+** a stalled non-realtime part can't leave the machine unwatched
  - **−** meets GA1 (the block above on dropped clients)
  - **−** an overrun is a late sign; the time since the port was last drained is the direct one
  - **−** the drain may then never wait on a client, or one slow client stops the machine

Also open: whether any client needs every change, and whether a client chooses which edges it watches.

---

# 3. What clients see

## The vocabulary: three options

**Made** 2026-11-11: option 2. A call names a target and does something that depends on its kind; each of the
two can be fixed in the protocol or not. Source: `capability-set-options.md`; log D7.

- **Option 1: names and kinds in the protocol** (most of 0.0.5)
  - **+** a wrong name is caught before run time
  - **−** a wiring change is a protocol and client release
  - **−** PolyMX names in the protocol: the generic part can't be reused
- **Option 2: kinds in the protocol, names from the machine file** (chosen)
  - **+** a wiring change is the machine file only
  - **+** client code is the same for two targets of a kind
  - **+** a wrong command or type is caught before run time
  - **−** a device with a new shape changes port, protocol, client and panel; the trial needed that for each
    device family
  - **−** device-specific extras are lost, or become optional fields on a kind
- **Option 3: neither in the protocol; each driver declares what its targets offer**
  - **+** a new shape is a driver only
  - **−** a wrong command or type is caught at run time
  - **−** the same client code works on two devices only if their drivers use the same names

Known gap, **open** ("Can't say yet", 2026-12-14): what happens when a device can do something no kind covers.
No kind yet for: a server-held number, a byte stream, a time per reading. Middle forms: one escape kind for the
rare case; a client generated from the machine file.

## One write, or a group of writes

**Open.** Assumed so far: one write to one target. Source: log, add-on U3 and misfit 7; layer note.

- **One write, one outcome**
  - **+** simple
  - **−** "both or neither" can't be guaranteed: two writes can land in different periods, and a guard can
    refuse one of them
- **A group taken in one period or not at all**
  - **+** both-or-neither moves and interlocked pairs hold in the output image
  - **−** guards must admit the group as a whole, across several devices
- **Both**
  - **+** the plain case stays plain
  - **−** two command forms through the guards

## "Applied" and its meaning

**Open**; the proposal's own pick, to confirm. Source: proposal, open question 3 and known limit 5.

- **Applied = carried by an exchange the devices acknowledged** (the pick)
  - **+** the client knows it reached the device
  - **−** a period later than today; for a move it means started
- **Applied = accepted by the driver**
  - **+** immediate, as today
  - **−** says nothing about the bus
- **The end of a long operation** (a move, a homing): read it from the state, or get it as an event
  - **+** an event can't be missed between two reads
  - **−** an event type, and a queue to size (section 2, *Event queue overrun*)

---

# 4. Putting a machine together

## How devices and guards are specified, and how a guard is expressed

**Open.** What exists: in the generic split's proposal a machine binary is the generic server plus a list of
guards in its `main`; in the trial one list in the machine's crate holds the device families and the guard
kinds, and the machine file names the instances of both. Your first idea of guards (2026-12-14): lambdas defined
in the machine implementation. Source: generic split, *How guards are expressed*; proposal *Prototype*; log,
*The redraft*.

- **Kinds in code, instances in the machine file** (prototype, trial): a machine-specific `main` or crate lists
  device families and guard kinds; the file gives names, wiring and parameters
  - **+** any guard logic, type-checked, tested as code
  - **+** thresholds and names editable on site
  - **−** a build and an image per machine; new guard logic needs a build
- **All in code**: guards written in the machine's crate with their names and thresholds
  - **+** shortest to write
  - **−** a guard's signal names are compiled in: a rewiring that touches one needs a build
- **All in configuration**: one generic binary, declarative guards in the machine file
  - **+** no build per machine
  - **−** grows into a small language as guards get state
- **A script loaded at start**
  - **+** logic outside the build
  - **−** an interpreter on the cycle thread; weaker typing

## A client waiting on a specified condition

**Open**; a new point, the options are Claude's reading of it. Nearest existing piece: a guard states a
condition, and its change is an event (trial).

- **The condition is a guard's**: specified like any guard; the client waits for its event
  - **+** evaluated every period: an excursion of one period isn't missed
  - **+** one way to specify guards and waits
  - **−** a new wait is a machine-file entry and a restart, or a build for a new kind
- **The client names the condition in its request**
  - **+** no restart, no build
  - **−** an expression format in the protocol
  - **−** evaluated above the port it is a period late and can miss a short excursion; evaluated on the cycle
    thread it is client-supplied work in the period
- **The client compares the `Watch` stream itself** (possible today)
  - **+** nothing to build
  - **−** at the client's latency; misses what is shorter than its sampling

## The configuration structure: rewiring without a rebuild

**Made** 2026-12-14: which signal sits on which channel, and its name, come from the machine file. The ring's
layout may be fixed when the server is built. Source: log D14b; layer note (files edited on the machine).

![](proposal-config-start.svg)

Source of the diagram: `proposal-config-start.dot`.

How it is applied at start (trial; `build` in its `cycle.rs`, and proposal *Realtime part*):

1. The machine file is read: devices by model and ring position, each with its signals; guards by kind.
2. Each device entry is bound by its model's factory: one target per signal, with kind, range and unit.
3. Each guard entry is bound by its kind: names resolve to typed handles; it declares its own conditions.
4. Every binding error is reported together. No bus is touched up to here.
5. The ring is discovered and compared with the file. On a mismatch the bus stays in PRE-OP, the port opens,
   and every command is rejected.
6. Each device is called at PRE-OP (mapping, parameters by SDO), before SAFE-OP (the granted image sizes) and
   at OP.
7. The description of targets and guards is fixed for the process; the first period runs.

- **+** a wiring fix on site needs no build
- **+** a mistake in the file is found before the bus is touched
- **−** names and channels are checked at start, not at build time
- **−** a model in the file without its driver in the binary is a start error

Not designed: the file's format. The trial generates its machine file from 0.0.5's three files.

---

# 5. Devices

## The driver extension point and its interface

**Tried**, not chosen: the research laid out the options and this is the one that was built, with every device
of the machine on a simulated ring. Source: log, *The spike* and *The redraft*; trial `device.rs`, `bind.rs`.

![](proposal-driver-interface.svg)

Source of the diagram: `proposal-driver-interface.dot`.

- A device family is a crate; the machine's crate lists the families.
- A factory says which models it serves and binds a device from its machine-file entry.
- At binding a device sees its signals' own keys, and declares a target per signal. Names and groups stay
  outside the driver (your requirement of 2026-12-14, log D17).
- A device is called at start-up (SDO and registers, at three moments), and per period to decode, to apply a
  command and to encode.

- **+** every device of the machine was ported; a family is its own crate plus one line
- **+** three families were ported without an edit of the shared code (their porters were told not to edit it)
- **−** the interface still grew during the trial, and nothing is prevented by construction: a blocking driver
  is found by tests and review
- **−** each device family beyond the terminals needed a new kind in the port (section 3)
- **−** drivers speak the port's kinds; whether that also belongs outside them is open (log, open question 12)

Not tried: devices as data files, an engine per kind, bounded programs, sequencing beside the cycle, the ring
as a compiled type (`device-support-growth.overview-ethercat.md`).

## The realtime core is as small as possible

**Made** 2026-12-14: reviewable, few reasons to change, its bugs worked out once, little to re-test. The core is
all shared period code. Source: log D13, with D1 and D12.

In the trial: the period loop, the binder, the command path, change detection, the calls to guards and devices,
the `Bus` trait, and the port. Outside it: device families, a machine's guards, simulated devices, the front end.

- **+** a device is added without touching what every machine's period runs through
- **+** work on two devices doesn't meet in the same code
- **−** what the core doesn't do needs a place of its own (section 6)
- **−** it still changes per bus feature and per new kind (section 7)
- **−** smaller in concepts is not smaller in lines (log, *The redraft*, D13)

## The simulated devices

**Made** 2026-11-09 and 2026-11-11: the whole stack runs without hardware, on the real driver code. Source:
proposal R9, *SimBus and simulated devices*; log D9.

- `SimBus` implements the same `Bus` trait as the real bus; one simulated device per model.
- A simulated device is written from the manual, not from the driver, and refuses what the real device refuses.
- It has no clock: time is the number of exchanges times the period.

- **+** drivers, guards and the application are tested without the rig
- **+** tests are repeatable and don't sleep
- **−** a simulated device per model, to write and to keep true
- **−** one misreading shared by driver and simulated device passes every test; recordings from the rig are
  proposed, none exist

## Simulated devices and a simulation of the machine

**Parked** 2026-12-15; no design may rule it out. Source: proposal, open question 14; log D15, D18.

![](proposal-simulation.svg)

Source of the diagram: `proposal-simulation.dot`.

The Gazebo world of the spike, at its start pose: the arm (yellow) on its pedestal, a plate (red mark) on the
input pallet, the sled's carriage (blue) on its rail, the flipper's paddle (grey, upright) and the light lift's
bar (white). Primitives, not the machine's real shapes.

![](proposal-simulation-gazebo-world.png)

Rendered 2026-12-15 from the spike's generated world (`worlds/polymx_cell.sdf` in
`~/Cboost/PolyMX-QC/nl-polymx-gazebo-spike`) with a camera added in a copy; the spike itself is unchanged.

- Three levels, each needing the one before: a plant step inside the simulated exchange (outputs to inputs),
  physics, one world shared with the robot arm (Gazebo).
- Proposed: a plant trait with typed field-side signals per simulated device; a bridge in its own crate;
  lockstep, each exchange advancing the world by one period.
- A Gazebo spike of 2026-12-14 runs the cell without the server: feasible, not settled.
- In the trial a simulated device has no field-side interface yet; nothing prevents adding one.

---

# 6. A composition layer above the port

## The possible composition layer

**Proposed** (Claude, from your question of 2026-12-14), no design run. A thread in the server process that
takes the realtime part's port and hands a second port to the front end. For combined axes, a light's curve,
the lift offset. Source: layer note; proposal, open question 15.

![](proposal-composition-layer.svg)

Source of the diagram: `proposal-composition-layer.dot`.

Where does machine logic above the port live?

- **A layer between the port and the front end**
  - **+** both parts stay as they are; a generic binary skips it; every front end gets it
  - **−** a thread and a second port
  - **−** nothing in it is protective; guards see only what is below it
- **Machine-specific services in the front end, as 0.0.5**
  - **+** known
  - **−** machine names in the protocol; a second front end doesn't get them
  - **−** a combined axis with its own service is not an axis to a client
- **In the client library**
  - **+** no server change
  - **−** every client holds its own offset and curve
- **On the cycle thread**
  - **+** guards can use the values
  - **−** the device interface has no place for a device without a ring position
  - **−** machine logic then runs in every period on the cycle thread

## Where units are converted

**Open**; assumed so far, never asked. Source: `split-design-fundamental-questions.md`, question 17; layer note,
open question 2.

- **The driver converts to the kind's unit**
  - **+** guards and clients read the same numbers
  - **−** scale and sign per machine go into the device's configuration
- **Raw below the port, converted above it, as 0.0.5**
  - **+** drivers stay simple
  - **−** a guard's thresholds are in raw counts
  - **−** one conversion per front end, unless a layer below the front ends makes it
- **Linear scale and sign in the driver; curves and settings in the layer** (Claude's recommendation in the
  layer note)
  - **+** guards and clients read the same numbers for what a guard compares
  - **−** two places convert, so it needs a rule for which conversion goes where

## The 0.0.5 stop record and counters: in the layer?

**Open.** 0.0.5 latches a record when the EK1960's run bit falls (block table, inputs word, sequence number,
time), and keeps counters (the sensors' quality tallies, the drives' fault counts). The port carries the latest
state and change events, so neither has a place. The options are Claude's, not judged. Source: log, *The spike*,
"Lost function".

- **In the layer, built from change events**
  - **+** the port and the realtime part stay as they are
  - **−** exact only while no event is lost; after an overrun the record or count has a gap
  - **−** a counter of every reading (the sensors' quality tally) can't be counted from events: an unchanged
    reading sends none. Counts of edges (the drives' faults) can
  - **−** an event carries a period number, not a time; the layer has a time only for the periods whose state
    it saw, and it skips periods
- **In the driver, published as targets** (the trial does this for the block table)
  - **+** latched in the period of the edge; a guard can read it
  - **−** more kinds or fields in the port; history kept in a driver
- **A recorder beside the cycle**
  - **+** sees every period; the port stays small
  - **−** another channel to design and serve
- **Drop it**
  - **+** nothing to build
  - **−** the application and the panel use part of it today

## Raw values as a client option

**Open.** Two different things are called raw. The options are Claude's, not judged. Source: layer note, open
question 3; log, "Lost function".

- **The unconverted value of a target** (counts under a curve, one light's axis under the lift). The port
  carries it; the question is whether the layer still shows it:
  - **Shown read-only next to the layer's target**
    - **+** the panel and diagnostics see it; a guard's target names stay resolvable
    - **−** two names for one thing
  - **Shown and writable**
    - **+** the panel keeps writing the uncurved value, as today
    - **−** a client can go around the layer's logic (the guards still hold)
    - **−** the layer must then compute its target from the real readings, never from what it last commanded
  - **Chosen per client at connect**
    - **+** the application sees only the composed machine
    - **−** the layer knows no client: the front end filters per client, and checks compatibility per view
  - **Hidden**
    - **+** one vocabulary
    - **−** a guard names targets no client can resolve
- **A device-internal value** (statusword, a mapped entry of the EK1960, the last fault code). The port doesn't
  carry it, so the layer can't pass it through: it needs a kind (section 3) or an SDO read.

## IO-Link or serial drivers in the layer

**Proposed** by you 2026-12-15, not judged; the middle option is Claude's narrower variant. Source: log, add-on
A5; layer note.

- **Everything in the realtime driver**
  - **+** guards can read every value
  - **−** a protocol across many periods on the cycle thread
- **Split by mechanism**: handshake and cyclic decode stay realtime; protocols and parameter access go into the
  layer
  - **+** protocol code may block and allocate; no realtime edit per device
  - **−** a byte channel in the port; a second place for drivers
  - **−** a value decoded there reaches no guard in its period
- **Everything behind the terminal in the layer, the cyclic decode too** (your proposal as recorded)
  - **+** the terminal's driver names no sensor model
  - **−** no guard can read a sensor's value
  - **−** the port needs a kind for raw bytes per period

---

# 7. Growth

## How much does more, and more exotic, hardware need?

**Open.** Nothing was run for this; it is a reading of the vendor's catalogue against the prototype. Source:
`beckhoff-catalogue-coverage.md`; log, *Growth scenario*.

Where the work lands:

| Hardware | What it needs | Core changes |
|---|---|---|
| Plain digital and analog I/O, couplers (the larger part of a catalogue) | data per model | none |
| A device class (encoders, drive terminals, serial terminals, IO-Link masters, gateways) | a device crate per class | none; the port gets a kind when the class has a new shape |
| What only the master can do (distributed clocks, a copy between two devices' images, hot connect, several cycle times) | a change in the core or the bus, once per feature | one per feature |

- **+** the core grows with bus features, a short list known in advance, not with the number of devices
- **−** the port grows per device class: the vocabulary's known gap (section 3)
- **−** by its documentation the bus library lacks several mailbox protocols and hot connect (not verified)
- **−** every model needs a simulated device, and hardware to prove it on
- **−** plain terminals at catalogue scale are untried

What to prepare now?

- **Nothing ahead: each feature when a machine needs it**
  - **+** no work without a user
  - **−** each one is a core change at the moment a machine waits for it
- **Settle the vocabulary's gap and the bus library first**
  - **+** those two decide whole device families
  - **−** decided without a machine that needs them
- **Generate plain terminals from the vendor's device files**
  - **+** the bulk of a catalogue without hand work
  - **−** untried; whether those files hold enough is not verified
