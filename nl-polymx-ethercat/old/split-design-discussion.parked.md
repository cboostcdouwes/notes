# Split design: blocks left out of the review sheet

Blocks of the first version of `split-design-discussion.md` (2026-12-15) that are not on the list for the review.
Text unchanged, so it still says "safety" where the sheet now says "machine protection". "Proposal", "log" and
"generic split" name the same files as in the sheet.

---

# Choices made

## The application is a separate process with a client package

2026-11-03. Source: generic split M5.

- **+** an application crash doesn't touch the server
- **−** the server can't see what the application does (the robot), hence client-held guards

## Several clients may command; only the guards limit them

2026-11-12. Source: proposal Q7.

- **+** the application and the debug panel work side by side
- **+** no arbitration code
- **−** nothing owns an output; identity is cooperative, not access control

## Device code holds only what its hardware and the guards need

Names, groups and presentation are not visible to a driver. 2026-12-14. Source: log D17. How far it reaches is
an open point below.

- **+** a generic driver can't come to depend on one machine's names
- **−** a reference between two signals becomes a key on a signal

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
