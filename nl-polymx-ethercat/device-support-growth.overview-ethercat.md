# Device support in the split server: the options on the table

Status 2026-12-14: the options are laid out and scored, and the open device interface has been tried with every
device of the current machine on a simulated ring; nothing is chosen. Written for the discussion that picks a
direction. The full record (requirements with sources, all options, the scoring rules, the checks) is the research
log `device-support-growth.md`; IDs in brackets refer to it.

## The question

In the split proposal (`ethercat-server-split-architecture-proposal.md`) the realtime part runs one period loop for
every machine: exchange, decode, apply commands, rules, encode, publish. In the prototype the device side of that
loop is a set of closed enums (`Model`, `Capability`, `Driver`, `Binding`) with a match arm per device in the loop
itself. The proposal lists this as known limit 11. 0.0.5 has the same shape one level up: one driver trait over one
enum in `server/lib/src/subdevice.rs`, which grew a startup hook for one drive and shared sizes for the safety PLC.

What is wanted: support for a device model is added without editing the code every machine's period runs through,
that code changes less and less, and two people working on two devices don't meet in the same files. For the current
machine's devices and for future machines with capabilities nobody can name yet. No freeze date.

Scope: the server. The same collisions in the gRPC handlers, the protos, the client and the panel are a separate,
later decision.

## What a design is measured against

| | Requirement | Weight |
|---|---|---|
| D1 | A device model is added without editing the code every machine's period runs through; changes there get rarer | should |
| D2, D3 | The generic part holds no machine knowledge and can live in its own repo | must; every design below meets both |
| D4 | Protection rules react within one period and keep acting when the exchange fails | must |
| D5 | The whole stack runs without hardware, with the real driver code under simulation | must |
| D6 | A mistake in one device's code can't delay or stop the period for the others | could, only if cheap; tests and review are accepted |
| D7 | Client code for two devices of one kind is the same; a wrong command or value type is caught before run time | should; kinds are closed as decided 2026-11-11 |
| D8b | Every device of the current machine is supported | must |
| D9 | A fact about a device model is stated once on the driver side (the simulated device is a deliberate second statement) | should |
| D10 | Builds and runs on Windows too | could |
| D12 | Work on two devices at once doesn't meet in the same code | should, as heavy as D1 |
| D13 | The shared core is reviewable, has few reasons to change, gets its bugs worked out once, leaves little to re-test | should |
| D14b | A wiring change (signal to channel, a name) is a machine-file change, without a rebuild: wiring is changed on site. Which device sits where on the ring may be fixed at build time | must |

Not wanted: drivers loadable at run time. Not now: simulated devices driven by a simulation of the whole machine; a
machine's own repo adding a device without a release of the generic part (the generic repo may hold all device
drivers, in a crate of their own or one per manufacturer).

## The frontier

Twelve designs of the seam were scored. Seven are on the Pareto frontier: no other design is at least as good on
every requirement and better on one. They take five distinct positions, since two pairs score the same.

<!-- scores: generated from the log's Matrix -->
| Design | D1 | D4 | D5 | D6 | D7 | D8b | D9 | D10 | D12 | D13 | D14b |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Open device interface (O1) | ~ | ✓ | ✓ | ✗ | ✓ | ✓ | ~ | ✓ | ~ | ~ | ✓ |
| The same, not published yet (O3) | ~ | ✓ | ✓ | ✗ | ✓ | ✓ | ~ | ✓ | ~ | ~ | ✓ |
| Devices as data (F1) | ~ | ✓ | ~ | ~ | ✓ | ? | ✓ | ✓ | ~ | ✗ | ✓ |
| Kind engines with descriptors (H3) | ~ | ✓ | ~ | ~ | ✓ | ? | ✓ | ✓ | ~ | ✗ | ✓ |
| Bounded programs (H2) | ~ | ✓ | ~ | ✓ | ✓ | ? | ? | ? | ✓ | ✗ | ✓ |
| Sequencer beside the cycle thread (K5) | ~ | ✓ | ~ | ~ | ✓ | ? | ~ | ✓ | ~ | ✗ | ✓ |
| The ring as a Rust type (K6) | ~ | ✓ | ~ | ✗ | ✓ | ✓ | ? | ✓ | ~ | ~ | ✓ |
| *Off the frontier as scored:* the prototype's closed enums (O2) | ✗ | ✓ | ✓ | ✗ | ✓ | ~ | ~ | ✓ | ✗ | ✗ | ✓ |
| *Off the frontier as scored:* device-blind core (F3) | ~ | ~ | ~ | ✗ | ~ | ~ | ~ | ✓ | ~ | ~ | ~ |
<!-- /scores -->

✓ met, ~ partly, ✗ not met, ? unknown. D2 and D3 are ✓ in every row and left out. How to read the columns that
separate the designs:

- D1: ✓ shared code is edited only for a new startup operation, moment or master feature; ~ also per device class,
  or for a new kind of target or a loop rule a class brings; ✗ per model. Since the trial below no design has ✓:
  each device family of this machine brought a kind of target the port did not have.
- D5: ✓ where simulated devices plug in below the real driver code and that ran.
- D6: what the design prevents by construction. Tests fit every design and score nothing here.
- D8b: ✓ where the driver logic of every current device ran in the split form (on a simulated ring; nothing ran on
  hardware); ~ where part of the devices ran, or only skeletons; ? where nothing was tried.
- D13: against the open device interface's core, counting everything every machine's period runs through.

How firm it is:

- The ✓ on D5 and D8b rest on simulated devices. The iX7NH's follows CiA-402 and the rig notes of its driver; the
  EK1960's, the EL6224's and the ILR1040's were written without a manual. Three of the four ports were made by
  agents and checked by their tests and diffs, not line by line.
- The ring as a Rust type is on the frontier only through one unknown cell (D9), the sequencer design only through
  D6.
- Devices as data, kind engines, bounded programs, the sequencer design and the ring type of K6 were scored from
  their descriptions. Nothing ran for them.

### Open device interface (O1), and the same not published yet (O3)

A device crate supplies a factory (the models it supports, its own config table, the targets it declares) and a
device object. The loop calls the object at decode, apply and encode, and at the ring's startup moments (PRE-OP,
before SAFE-OP, OP) with access to SDOs and registers. The device reports its own image size. The loop names no
model and matches on no value or kind. Rules keep the `Rule` interface.

- Adding a device: a new crate, and one line in the list of factories a server binary links.
- In the core: the loop, the startup sequence, rules, command outcomes, forces, the machine loader.
- Shown, first as a draft with five skeleton devices (`device-support-growth.draft/`), then as a trial with the
  real drivers (`device-support-growth.spike/`, a changed copy of the prototype): the 0.0.5 driver logic of the
  terminals, the iX7NH, the ECOMODUL, the EK1960 and the EL6224 with the ILR1040 behind this interface, each with
  a simulated device below it, in one ring built from 0.0.5's machine files. Sled homing and moves, both lights,
  a sensor reading, an interlock, a safety stop that halts the sled in the same period, a signal rewired by
  editing the machine file, no allocation over 900 periods of the whole ring. What ran and what was checked: the
  log's section *The spike*.
- Not shown: anything on hardware. The EtherCrab bus compiles against the staged startup and never ran. The gRPC
  part is not in the trial.
- What the trial changed in the core. For the first drive: startup in stages on the bus (SDO write, register
  write, process image layout, SAFE-OP and OP as separate steps), and one loop rule nobody had listed: a device
  can declare a command it takes while the exchange fails, so that a Stop is in the first image after the failure.
  For the three families after it the realtime crate was not edited, but the agents porting them were not allowed
  to; where it did not fit they worked around it in the device. The misfits are listed in the log; the ones
  that ask for a core change: a device that learns its image layout at startup defeats the size check, the
  interface does not say whether a device steps its state machine at decode or at encode (the two drives differ),
  a condition has no parameter (per-axis and per-port codes are spelled out), startup can't raise a condition,
  rules have no handle for a measurement or a safety block, and there is no command to several targets at once
  (the light lift's both-or-neither move).
- A second version of the trial (`device-support-growth.redraft/`, the log's section *The redraft*) changes four
  things and ports every device again; simulated ring only, not scored. One binder serves devices and rules, and
  a device no longer sees a signal's name, kind or group, only the keys it defines itself. A device no longer
  declares its image sizes: it checks what the ring granted before SAFE-OP. Tests build their simulated ring
  themselves. A fault or refusal is a read-only digital target, and the loop sends an event when a level, a state
  or a code changes, on the events queue, dropped and counted when the queue is full. That closes four of the
  misfits above (the size check, per-axis and per-port codes, and two not listed here); the step at decode or
  encode, a condition from startup, rule handles for the new kinds and a command to several targets stand. New
  with it: a signal can't refer to another signal by a key, and what counts as a change is fixed per kind in the
  port.
- What the trial changed in the port: an axis vocabulary, its widening for the second drive, a measurement kind
  and a safety-block kind. One port edit per device family. Closed kinds hold only if that is accepted.
- What still grows in the core: startup moments and operations, and by the trial's evidence the interface's own
  method list.
- Evidence from 0.0.5, which has this shape one level up (one driver trait over one enum): adding the EK1960, the
  ECOMODUL and the EL6224 left the period file `ethercat.rs` untouched and edited `machine.rs`, `profile.rs`,
  `subdevice.rs` and `server/src/main.rs`. A factory with its own config table takes the loader and profile edits;
  the line in the binary and the gRPC side remain.
- O3 is the same interface without publishing it: the real drivers are ported onto it in the generic repo first, and
  it is published when a second repo needs it. Same scores. What separates the two is whether a machine repo must
  be able to bring a device of its own. That is not asked for now: the current leaning is that the generic repo
  holds all device drivers, in a crate of their own or one per manufacturer. That is O3, and it keeps the interface
  correctable after real drivers have shown what it lacks.
- Reversibility: O1 is close to one-way once machine repos depend on the interface. O3 is cheap until published.

### Devices as data (F1), and kind engines with descriptors (H3)

F1: one interpreter in the core, a description file per model. H3: one engine per kind in the core, a descriptor per
model, a quirks table for deviations. Same scores.

- Gain: a model is a file (D9), and a device that is only data can't allocate, block or panic (part of D6).
- Trade: behaviour that is not a mapping (drive phase machines, a layout read from the device, sensors behind ports)
  becomes code in the interpreter or engine, so the core is edited per such device class (D1, D13), and those are
  the devices whose branches met (D12). H3 rests on one axis engine fitting both drives, which is an open decision.
- Not run. Reversibility: one-way for the file format once device files exist outside the generic repo.

### Bounded programs (H2)

Device support is a program in a small verified language, run by a fixed interpreter in the core.

- Gain: the only design in which no device code can stall the period (D6 ✓), and no shared edit per device (D12).
- Trade: a language, a verifier and an interpreter are chosen or built and then are the core (D13). D6 is a "could,
  only if cheap". Not run; one-way once devices are written in the language.

### Sequencer beside the cycle thread (K5)

Decode and encode stay on the cycle thread; the device's sequencing runs on a thread beside it behind a wait-free
hand-over.

- Gain: a stalled or panicking sequencer costs its own device (part of D6). It is the design's only cell ahead.
- Trade: a second thread and a hand-over in the core (D13); a drive class that computes a setpoint every period needs
  that on the cycle thread anyway. Not run.

### The ring as a Rust type (K6)

The ring (which device type at which position) is a type in each machine's binary, composed at build time; signal
names and channels are read from the machine file. Device code is as under the open interface.

- Gain, none of it scored by a requirement: no registry, no dynamic call, a ring the compiler checks. Its device
  side is the trial's; its ring type is not drafted.
- Trade: a ring change is a rebuild (allowed by D14b), every machine has its own binary, and the gRPC part needs a
  wire form per kind that is not generic over the machine.
- Scores as the open interface on every known cell but D5, where its own form has not run. Whether a kind stays stated once (D9) when targets are wired by
  name from a file is not known. Not drafted.
- The same idea inside the open interface: a core generic over a device set that the binary declares.

## Scored and off the frontier

- **The prototype's closed enums as they are (O2).** A model is an enum variant with match arms in the realtime
  crate. It was on the frontier as the one structure whose simulated devices plug in; the trial gave the open
  interface that seam, and the open interface is now at least as good everywhere and better on D1, D12 and D13.
  Its best form, one trait and one enum line per model as 0.0.5 has with `enum_dispatch`, still edits shared code
  per model. A core version pin per machine and a conformance kit (add-ons below) fit any design.
- **Device-blind core of wired parts (F3).** The core exchanges images, calls parts in a fixed order in three phases
  and owns a table of named points; devices, rules and the client side are all parts. A second draft
  (`src/blind_core.rs`, `src/parts.rs`) ran the same five shapes and one rule; its core is about 60% of the first
  draft's. But a command, its refusal, a kind and a rule's override then exist only as conventions between parts, or
  as standard parts every machine runs, which are shared code again. The core is counted as all shared period
  code, so it is not smaller, and the open interface is at least as good everywhere and better on D4, D5, D7, D8b
  and D14b.
  Against using EtherCrab directly it adds the call order, image ownership, startup moments, the checked point
  table and a period without allocation.
- **Entries and plans in the core (K3)**: layouts read from the device and startup as data, with an entry table and a
  plan runner in the core. As a seam it has no cell ahead of the open interface and a larger core. As a library a
  device crate may use, it is an add-on.
- **A device tree in the core (K4)**: the trial handled the IO-Link master with its sensors and the two-axis drive
  without one.
- **No shared loop (F8)**: a loop per machine. Its bugs are worked out per machine.
- Replacing the stack (`ros2_control`) is the open decision in `library-replacement.md`, not a design of this seam.

## Add-ons

They combine with any design above and need no decision with it.

| Add-on | What it gives | Cost |
|---|---|---|
| One data-driven terminal driver (K10) | A simple terminal is a row: layout plus startup SDOs. In the first draft as an ordinary device | One generic device to write |
| A core version pin per machine (F14) | A running machine moves to a new core by choice. Follows from separate repos | Several core versions in the field |
| Conformance kit and recordings (K8) | A core change is cheap to check against every device | A recorder, and upkeep of the recordings |
| Allocation counter in the simulated run (A1) | A test fails when a period allocates; on every platform. The prototype has one | Catches allocation only |
| Realtime sanitizer in the simulated run (H16) | Also fails on a lock | Its Rust wrapper is Linux and macOS only |
| Time budget and quarantine per device (K16) | The core names the device that overran; a panicking device is taken out | Two clock reads per device per period; a taken-out device needs a defined safe output |
| Registration at link or build time (K9) | No list line that two device branches both edit | A linker mechanism (`linkme`) or a build script |
| Entries and plans as a library (K3) | Layouts read from the device; startup as data that can be logged and run again on a rejoin | A library to write |
| Generating device code from ESI or IODD files (F4) | The vendor file as the source of layouts | A generator, plus a correction file for vendor errors |
| The device interface in a crate of its own (A2) | A device crate no longer depends on the crate that can pull in EtherCrab | One more crate |
| Rule handles that come with a kind (A3) | A new kind of target needs no edit of the rule interface. Belongs with the open decision on kinds | Not drafted |
| Short-lived device branches (P1) | Fewer and smaller meetings in shared files, without a design change | Half-finished device work has to be able to live on the main line |

## Growth test: the whole Beckhoff catalogue

Would supporting every Beckhoff EtherCAT device grow the core? The core grows with the number of master features, not
with the number of devices: most of the catalogue is data, about a dozen device classes need code, and a short known
list of master features (distributed clocks and a DC-timed period, oversampling, SoE, AoE, EoE, FoE, a copy between
devices for FSoE, hot connect, several cycle times) is core or bus-library work under every design. Five of them are
missing in EtherCrab 0.7.1 as its docs read. The current server uses none. Tables per feature and per design:
`beckhoff-catalogue-coverage.md`. Its facts come from one fact-finding pass and are not cross-checked.

## Which preference picks which design

| If this weighs most | Then |
|---|---|
| The loop stops changing per device, and the server's contract stays guaranteed by the core | The open device interface: O3 as things stand, O1 once a machine repo must bring its own devices |
| The same, with the ring checked at build time and no registry | K6, or its form inside the open interface |
| A model is a file, not code | F1 or H3; K10 gives this for simple terminals under any design |
| A device's mistake can't stop the machine | H2, or K5 for part of it; A1, H16 and K16 give the tested part under any design |

## Not known

1. Whether the open device interface holds on the rig. The trial ran on a simulated ring only.
2. What it implies that the generic repo holds all device drivers. The answer so far is a leaning, not a decision.
3. Whether the ring as a Rust type keeps what it promises once wiring comes from the machine file. Not drafted.
4. How much of the collisions this seam removes. A count over the repo's merges found most of them in 0.0.5's gRPC
   handlers and `server/src/main.rs`. The split's single `Machine` service removes those for devices of an existing
   kind; a new kind still edits the port, the protocol and the client. Two branches in one driver file are solved by
   no design.
5. What a capability outside the closed kinds changes in the port, the protocol and the client. Open decision without
   a log; a new kind is a shared edit under every design.
6. Whether the two drives share one axis state machine. Open decision without a log; H3 depends on it.
7. Which master features a future machine needs.
8. Where what the 0.0.5 drivers offer goes in the split. The proposal's port has no place for: a time of
   acquisition per reading (the state carries a period number, and age computed from periods is the method
   `docs/knowledge/ilr-acquisition-timestamps.md` records as disproven), the EK1960's stop record, notification on
   change (the second version of the trial adds it for levels, states and codes), counters, raw and diagnostic values, fault texts, `supervised` and `fallback` on outputs. This is the
   same under every design of the seam and bears on the split proposal itself. List: the log, *The spike*, "Lost
   function".
