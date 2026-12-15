# Split design: choices made and open points

For the design discussion. 2026-12-15. First the choices already made, then the open points, each with short
pros and cons. Every block stands on its own and names its source, so blocks can be moved or dropped freely. The
sources hold the detail; "proposal" is `ethercat-server-split-architecture-proposal.md`, "log" is
`device-support-growth.md`, "generic split" is `generic-polymx-split.md`.

Nothing ran on the rig: every result below comes from a simulated ring.

## Diagrams

Today's server (0.0.5):

![](current-thread-structure.svg)

The proposal:

![](proposal-thread-structure.svg)

| Diagram | 0.0.5 | Proposal |
|---|---|---|
| Threads, shared state, data flow | `current-thread-structure.svg` | `proposal-thread-structure.svg` |
| One command, one period, one observation | `current-thread-sequence.svg` | `proposal-thread-sequence.svg` |
| Who touches which shared primitive | `current-thread-primitives.svg` | `proposal-thread-primitives.svg` |
| Lock order | `current-thread-lock-order.svg` | `proposal-thread-lock-order.svg` |

Sources: `current-thread-communication.puml`, `proposal-thread-communication.puml`. Not drawn yet: the driver
interface, and the proposed layer between the port and the gRPC part.

---

# Choices made

## Two parts in one server, joined by a narrow interface

A realtime part (one cycle thread with bus, drivers and guards) and a gRPC part, with the port between them.
Requested 2026-11-10; reasons given 2026-11-11: timing isolation, testing, other front ends, separation of
concerns. Source: proposal Q1.

- **+** a client can't delay the cycle
- **+** each part is tested alone
- **+** another front end attaches without touching the realtime part
- **−** a command's result arrives a period later
- **−** a handler can't ask a driver directly
- **−** machine logic that lives in handlers today needs a new home

## Guards run in the server, within one period

Also when the exchange fails; a machine supplies its own. 2026-11-03, verified 2026-11-09. Source: generic split
M2, M3; proposal R5.

- **+** reaction within a period, whatever the clients do
- **+** a guard has the last word over any command
- **−** guard code runs on the cycle thread: no blocking, no allocation
- **−** nothing computed past the port can be a guard's input in its period

## A generic part and a machine part

The generic part holds no PolyMX knowledge; each part can move to its own repo. 2026-11-03. Source: generic
split M1, M4.

- **+** other machines reuse the generic part
- **−** every machine-specific thing needs a defined place outside it
- **−** a boundary to guard, and versions between the parts

## The application is a separate process with a client package

2026-11-03. Source: generic split M5.

- **+** an application crash doesn't touch the server
- **−** the server can't see what the application does (the robot), hence client-held guards

## The vocabulary clients see is a closed set of kinds

2026-11-11. Source: `capability-set-options.md`; log D7.

- **+** client code is the same for two devices of a kind
- **+** a wrong command or type is caught before run time
- **−** a new capability edits port, protocol and client; the trial needed that for each device family
- **−** some things have no kind yet: a server-held number, a byte stream, a time per reading

## The whole stack runs without hardware, on the real driver code

2026-11-09 and 2026-11-11. Source: proposal R9.

- **+** drivers and the application are tested without the rig
- **−** a simulated device per model, to write and to keep true
- **−** passing on a simulated ring says nothing about the rig yet

## The server does nothing when a client goes quiet

2026-11-09. Source: proposal GA1. **Now in question**: see the first open point.

- **+** no sessions, heartbeats or false trips
- **−** a dead application leaves the outputs as commanded
- **−** a held guard stays latched when its holder never returns

## Several clients may command; only the guards limit them

2026-11-12. Source: proposal Q7.

- **+** the application and the debug panel work side by side
- **+** no arbitration code
- **−** nothing owns an output; identity is cooperative, not access control

## A client can hold a guard

A guard that acts from the moment a client applies it until that client releases it. 2026-11-12. Source: proposal
Q8, *Client-held guards*.

- **+** protects against what the server can't see
- **−** gone after a restart; latched for good if the holder disappears

## Wiring comes from the machine file, without a rebuild

Which signal sits on which channel, and its name. The ring's layout may be fixed when the server is built.
2026-12-14. Source: log D14b.

- **+** a wiring fix on site needs no build
- **−** names and channels are checked at start, not at build time

## Device code holds only what its hardware and the guards need

Names, groups and presentation are not visible to a driver. 2026-12-14. Source: log D17. How far it reaches is
an open point below.

- **+** a generic driver can't come to depend on one machine's names
- **−** a reference between two signals becomes a key on a signal

## Periodic values through a watch, edges through the event stream

Possibly with a guard's own events. 2026-12-15. Source: log, open question 14.

- **+** a moving position can't flood the event queue
- **−** a sampled value can miss an excursion of one period; that needs a guard's event

## Smaller choices

| Choice | When | Source |
|---|---|---|
| One period per machine; if it is too slow for a device, the period is adjusted | 2026-11-11 | proposal Q4 |
| One front end on the port at a time | 2026-11-11 | proposal Q5 |
| SDO access at runtime has a write path, for a device that comes back | 2026-11-11 | proposal Q6 |
| The gRPC part serves over any socket | 2026-11-10 | proposal Q2 |
| An IO-Link sensor is a named entry in the machine file | 2026-11-12 | proposal Q9 |
| Linux in deployment; Windows for testing is nice to have | 2026-11-11 | proposal Q3; log D10 |
| A mistake in device code is prevented only if that is cheap; tests and review are fine | 2026-12-14 | log D6 |
| A device fact is stated once; the simulated device is a deliberate second statement | 2026-12-14 | log D9 |
| A machine's repo bringing its own driver is not needed now (a gut feeling) | 2026-12-14 | log D16 |
| Simulation of the machine between the devices is parked; no design may rule it out | 2026-12-15 | log D18; `TODO.md` |

## What you asked the design to optimise

| Wish | Source |
|---|---|
| A device is added without editing the code every machine's period runs through; such edits get rarer | log D1 |
| Work on two devices at the same time doesn't meet in the same code; weighs as much as the first | log D12 |
| The shared core is small: reviewable, few reasons to change, little to re-test | log D13 |

---

# Open points

In the order I would take them. The first conflicts with a choice above; the next four have the most hanging on
them.

## Does the server act when nobody supervises it?

Stands: contested. GA1 says no; 0.0.5 does; a reversal has been pending since the review of 2026-11-11; you
supposed on 2026-12-15 that a stalled non-realtime part should trigger the fallback. Source: log, open question
15; `TODO.md`.

- **Nothing (GA1 as it is)**
  - **+** simplest; no false trips
  - **−** a dead application or a stalled gRPC part leaves outputs as commanded
- **Only for the server's own stall**: the cycle measures it, a guard reacts
  - **+** covers the server's own fault without client timing
  - **−** does not cover a dead application
  - **−** every layer above the port has to pass a stall down
- **Client leases with fallback, as 0.0.5**
  - **+** outputs go to their fallback when the application dies
  - **−** a false trip drops what the vacuum holds and needs a reset
  - **−** sessions, ownership and reclaim come back

## Is the server part of a stop path to the safety logic?

Stands: open, decided nowhere. 0.0.5 holds one output high that the safety logic watches. Source: log, open
question 15; `config/machine.toml` in 0.0.5.

- **No: the safety hardware acts on its own inputs only**
  - **+** one clear responsibility; no software trip of the cell
  - **−** a degraded server leaves the cell running until someone notices
- **Yes: one "server healthy" signal to the safety logic**
  - **+** the safety logic stops the cell on a server fault
  - **−** needs a definition of healthy, and trips falsely when that is wrong
  - **−** still no rated reaction time

## How is a guard expressed?

Stands: open. Proposed in the generic split: G1. The prototype has kinds in code with instances in the machine
file. Source: generic split, *How guards are expressed*; proposal, *Prototype*.

- **Code in the machine's crate (G1)**
  - **+** any logic, type-checked, tested as code
  - **−** a build and an image per machine
- **Kinds in code, instances and parameters in the machine file**
  - **+** thresholds and names editable on site
  - **−** new logic still needs a build
- **Declarative rules in the machine file**
  - **+** no build
  - **−** grows into a small language
- **A script loaded at start**
  - **+** logic outside the build
  - **−** an interpreter on the cycle thread; weaker typing

## What happens when a device can do something no kind covers?

Stands: open, the known gap of the closed-kinds choice ("Can't say yet", 2026-12-14). Source: log D7 and
*Related decisions*.

- **Add a kind each time**
  - **+** keeps typed clients
  - **−** port, protocol and client change per capability
- **Flat points with a schema** (an axis becomes a named group of scalars)
  - **+** no port edit per device family
  - **−** typing moves from the compiler to a schema; reopens the closed-kinds choice
- **One escape kind** for the rare case (a number, bytes)
  - **+** small
  - **−** an untyped corner that can grow

## Where does machine logic above the port live?

Combined axes, a light's curve, the lift offset. Stands: open; proposed as a layer. Source:
`composition-layer.md`; proposal, open question 15.

- **A layer between the port and the gRPC part**
  - **+** both parts stay as they are; a generic binary skips it
  - **−** a thread and a second port
  - **−** nothing in it is protective; guards see only what is below it
- **Machine-specific gRPC services, as 0.0.5**
  - **+** known
  - **−** machine names in the protocol; a second front end doesn't get them
  - **−** a combined axis with its own service is not an axis to a client, so its client code differs from the
    sled's
- **In the client library**
  - **+** no server change
  - **−** every client holds its own offset and curve
- **On the cycle thread**
  - **+** guards can use the values
  - **−** the device interface has no place for a device without a ring position
  - **−** machine logic then runs in every period on the cycle thread

## In which unit does a value exist, and where is it converted?

Stands: assumed, never asked. Source: `split-design-fundamental-questions.md`, question 17;
`composition-layer.md`, open question 2.

- **The driver converts to the kind's unit**
  - **+** guards and clients read the same numbers
  - **−** scale and sign per machine go into the device's configuration
- **Raw below the port, converted above it, as 0.0.5**
  - **+** drivers stay simple
  - **−** a guard's thresholds are in raw counts
  - **−** one conversion per front end, unless a layer below the front ends makes it
- **Linear scale and sign in the driver; curves and settings above the port** (Claude's recommendation in
  `composition-layer.md`)
  - **+** guards and clients read the same numbers for what a guard compares (positions, distances)
  - **−** two places convert, so it needs a rule for which conversion goes where

## Is a command one write, or a set taken together?

Stands: assumed as one write to one target. Source: log, add-on U3 and misfit 7; proposal, safety gap 1.

- **One write, one outcome**
  - **+** simple; one outcome per command
  - **−** "both or neither" can't be guaranteed: two writes can land in different periods
- **A set taken in one period or not at all**
  - **+** both-or-neither moves and interlocked pairs hold in the output image
  - **−** guards must admit the set as a whole; admission across several devices

## What does "applied" mean, and how does a long operation report its end?

Stands: the proposal's own pick, to confirm. Source: proposal, open question 3 and known limit 5.

- **Applied = carried by an exchange the devices acknowledged**
  - **+** the client knows it reached the device
  - **−** a period later than today; for a move it means started
- **Applied = accepted by the driver**
  - **+** immediate, as today
  - **−** says nothing about the bus
- **The end of a move**: read it from the state, or get it as an event
  - **+** an event can't be missed between two reads
  - **−** an event type and a queue to size

## What happens when the event queue overruns?

Stands: open; your proposal of 2026-12-15 is an overrun error with a queue that is large enough. Source: log,
open question 14.

- **Drop, count, and size the queue from the number of targets**
  - **+** simple; the worst case is computable
  - **−** a level that went on and off inside the gap is invisible
- **A change counter per target in the state**
  - **+** shows which targets changed, and how often
  - **−** more state per period
- **Latch what must be seen until a client acknowledges it**
  - **+** can't be missed
  - **−** an acknowledge command per such condition

Also open here: whether a client chooses which edges it watches.

## What 0.0.5 offers that the port has no place for

The time a reading was taken, the safety controller's stop record, counters, raw values, fault texts and
history. Stands: open, the same under every design. Source: log, *The spike*, "Lost function".

- **Carry it in the port**
  - **+** nothing is lost for clients
  - **−** more kinds and fields; the port grows
- **A recorder beside the cycle**
  - **+** the port stays small
  - **−** a second path to design and serve
- **Drop it**
  - **+** nothing to build
  - **−** the application and the panel use part of it today

## How is a device added?

Stands: open; the research laid out the options and chose nothing. Only the first was tried. Source:
`device-support-growth.overview-ethercat.md`; log, *The frontier and the records*.

- **One open device interface, a crate per device family**
  - **+** tried with every device of the machine, on a simulated ring
  - **+** a family is its own crate plus one line
  - **−** the interface itself still grows; nothing is prevented by construction
- **Devices as data files with an interpreter**
  - **+** a model is a file, no build
  - **−** the interpreter grows per device class; untried
- **An engine per kind, a descriptor per model**
  - **+** one engine per kind
  - **−** rests on both drives fitting one axis engine; untried
- **Device code as bounded programs**
  - **+** a device's mistake can't stall the period
  - **−** latency and tooling; untried
- **Decode on the cycle thread, sequencing beside it**
  - **+** a stalled sequence costs only its own device
  - **−** a second thread and a hand-over in the core; untried
- **The ring as a compiled type**
  - **+** composition mistakes are found at build time
  - **−** a build per ring; untried

## How far does "device code holds only its hardware" reach?

Stands: open since 2026-12-14. Source: log, open question 12 and *The redraft*.

- **Names, groups and presentation only** (built in the second version of the trial)
  - **+** done and running
  - **−** drivers still speak the port's kinds
- **Also the port's kinds**: a driver has its own typed state, mapped outside it
  - **+** a driver is independent of the port
  - **−** another design of the interface; a mapping per device

## Drivers for devices behind a terminal (serial, IO-Link)

Stands: your proposal of 2026-12-15, not judged; the middle option is Claude's narrower variant of it. Source:
log, add-on A5.

- **Everything in the realtime driver**
  - **+** guards can read every value
  - **−** a protocol across many periods on the cycle thread
- **Split by mechanism**: handshake and cyclic decode stay realtime; protocols and parameter access go past
  the port
  - **+** protocol code may block and allocate; no realtime edit per device
  - **−** a byte channel in the port; a second place for drivers
  - **−** such a value reaches no guard in its period
- **Everything behind the terminal past the port, the cyclic decode too** (your proposal as recorded)
  - **+** the terminal's driver names no sensor model
  - **−** no guard can read a sensor's value
  - **−** the port needs a kind for raw bytes per period

## Where do drivers live, and is the interface published?

Stands: a leaning (the generic repo holds all drivers). Source: log D16; O1 and O3 in the log.

- **All drivers in the generic repo; the interface stays internal**
  - **+** the interface can still change freely
  - **−** every new device is a release of the generic part
- **Published interface; a machine's repo may bring a driver**
  - **+** a machine isn't blocked on the generic part
  - **−** a published interface is expensive to change

## How is a simulated device checked against the real one?

Stands: open; recordings from the rig are proposed, none exist. Source: proposal, *Checking the simulation
against the rig*; log, *The spike*, D5.

- **From the manual only**
  - **+** no rig time
  - **−** a misreading of the manual passes every test
- **Recordings from the rig, replayed against the simulated device**
  - **+** catches what the manual doesn't say
  - **−** rig time per model; recordings to keep current
- **A run on the rig per driver before it counts**
  - **+** the only real proof
  - **−** slow; the rig is one machine

## What happens when part of the ring fails or comes back?

Stands: assumed. In the prototype an exchange fails or succeeds for the whole ring; a device that rejoins is not
designed. Source: proposal, *Failure handling* and known limit 2.

- **The whole ring is one unit**
  - **+** simple; one freshness for all
  - **−** one bad device makes every reading stale
- **Freshness per device, rejoin while running**
  - **+** the rest of the machine keeps working
  - **−** the rejoin sequence, and SDO writes while the cycle runs

## One process or two?

Stands: one process, an assumption of the proposal, not yours. Source: proposal A1, *Alternatives considered*.

- **One process**
  - **+** no second protocol; one thing to deploy
  - **−** a memory fault in the gRPC part takes the cycle with it
- **Two processes**
  - **+** crash isolation; the front end restarts alone
  - **−** a second protocol to define and version; a start order

## Which bus library?

Stands: open. EtherCrab is assumed. Source: `library-replacement.md`; `beckhoff-catalogue-coverage.md`.

- **EtherCrab**
  - **+** in use in 0.0.5 and the prototype; no kernel module
  - **−** by its documentation it lacks several mailbox protocols and hot connect (not verified)
- **`ros2_control` on the IgH master**
  - **+** the company's stack; simple terminals become configuration
  - **−** a rewrite and requalification; a kernel module per machine PC
  - **−** the application would talk ROS, not an imported client package

## Convert 0.0.5 step by step, or build beside it?

Stands: open. Source: proposal, *Steps*; generic split, *Migration*.

- **Convert in place**
  - **+** a working server after every step; rig-proven behaviour is carried along
  - **−** long; locks go one subsystem at a time
- **Build beside it, from the prototype**
  - **+** clean; port, guards and tests exist
  - **−** nothing of it ran on a ring; every driver's rig behaviour is proven again

## Smaller open points

In the proposal's *Open questions* and *Known limits*: the default socket, what the fingerprint covers, crate
names, held guards after a restart, an operator release for a held guard, a client's identity, which guard wins
when two force one output.
