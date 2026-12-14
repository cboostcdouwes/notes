# Would supporting the whole Beckhoff EtherCAT catalogue grow the core?

Finding of 2026-12-14, part of the design research in `device-support-growth.md` (round 2). Question from the user:
"if I were to ask to implement all beckhoff ethercat devices, would that be possible without growing the core
significantly?"

Facts and their URLs: `device-support-growth.discovery/r2-beckhoff-catalogue.md` (one fact-finding agent, pages read
through a summarising fetch tool; its "unverified" marks stand, and the researcher re-read none of the pages). What
follows is the researcher's reading of that report against the prototype (`~/Cboost/nl-cboost-ethercat-lib`) and the
two drafts (`device-support-growth.draft/`). Nothing was run for it.

## Answer

The core does not grow with the number of devices. It grows with the number of **master features**, and that list is
short and known in advance (ETG.1500's master classes). So: yes for most of the catalogue, no for the whole of it.

The work falls in three layers:

1. **Data only**: couplers, system terminals, plain digital and analog I/O. A PDO set plus CoE startup values, both
   in the vendor's ESI file. This is the larger part of the order numbers (report section 1; by the function split of
   its tables roughly two thirds to three quarters, the researcher's estimate, overlaps not removed). No core change
   in any design that has rows or descriptors for such devices.
2. **Class code**, per family and not per model: encoders, drive terminals, timestamp and oversampling terminals,
   serial terminals, IO-Link masters, fieldbus gateways, AX drives. About a dozen classes. LinuxCNC-EtherCAT's split
   shows the same shape (report section 6: family drivers, shared class files, one generic driver).
3. **Master features** that no per-device code can supply. This is where the core and the bus layer grow, in every
   design.

## The master features, and where each lands

"Bus" is the `Bus` trait and its EtherCrab adapter (`crates/ethercat-realtime/src/bus.rs`, `ethercrab_bus.rs`).
"Startup" is the set of calls a device may make before OP (the drafts' `Startup` trait). "Loop" is the period itself.
"Port" is the vocabulary clients see (`crates/ethercat-port/src/types.rs`). The EtherCrab column is version 0.7.1 as
the report read it.

| Feature | Needed by | Lands in | EtherCrab |
|---|---|---|---|
| Large SDO objects (segmented transfer, complete access) | analog terminals with large objects, gateways | Bus, Startup | reads yes; writes limited to expedited transfers per its docs |
| Distributed clocks: SYNC0/SYNC1 per device | encoders in DC modes, servo terminals, AX drives, timestamp and oversampling terminals | Startup (a per-device setting) | yes |
| A DC-synchronised period | the same devices | Loop: the period is timed from the reference clock | yes |
| DC time visible to device code | timestamp terminals | Loop to device: one more input to `decode` and `encode` | yes |
| Oversampling: image sized by a factor | oversampling terminals | Startup; Port: a value that is an array of samples per period | yes |
| SoE mailbox | AX5000 | Bus, Startup | no (a pull request is open) |
| AoE mailbox | parameter access behind IO-Link masters | Bus, the mailbox thread | no |
| EoE with a virtual switch | switch-port terminals | Bus, and a network interface beside the cycle | no |
| FoE and the BOOT state | firmware update of any device | Bus, a service outside the cycle | no transfer |
| Copy between two devices' images every period | TwinSAFE logic with safe I/O or safe drives on other devices | Loop: a copy table from the machine file | no API; the image bytes are reachable |
| Hot connect | optional stations with an ID switch | Bus, startup and the loop: the ring is no longer fixed at start | no |
| Several cycle times | large rings | Loop: more than one image and period | yes (groups) |
| Byte streams and downstream networks | serial terminals, gateways | Port: kinds that don't exist | n/a |

What this means:

- **Five to seven loop or startup changes** cover everything above the bus library: DC timing, DC time to devices,
  the copy table, hot connect, several cycle times, and the startup calls for DC, oversampling and IDNs. Each is made
  once. None is per device.
- **Five features EtherCrab lacks** (SoE, AoE, EoE, FoE transfer, hot connect) are work in or below the bus adapter,
  not in the core. They weigh on the open library decision in `library-replacement.md`, not on the device seam.
- **Safety does not enter the core.** The safety content of an FSoE frame is computed and checked in the safety
  devices; the master copies bytes. The safety project still comes from the vendor's editor.
- **The port is the part that grows by device class**, not the loop: sample arrays, timestamps, byte streams and
  gateway images have no kind today. That is the open child decision "kinds for a capability no existing kind covers"
  and D7's known gap.
- **The current machine uses none of the rows above.** Checked 2026-12-14 with a search of the 0.0.5 server's Rust
  code (`server/`): no distributed-clock call, no AoE; its EL6224 is used through process data and CoE only. The copy
  table is the nearest: the safety PLC has its logic and safe I/O in one device, so nothing is copied today.

## Per design on the frontier

Where layers 1 and 2 land; layer 3 is the same for all. Which of these designs are on the frontier is in the log; the
rows here are the designs that were scored when the scenario was written.

| Design | Data-only devices | Class code | Core edits as the catalogue is added |
|---|---|---|---|
| O1 / O3 open device interface | rows in one data-driven terminal unit (add-on K10) | a device crate per class | the master features only |
| F3 device-blind core | the same, as a part | a part per class | the master features; the copy table and DC time are core even here, since a part sees one device's image |
| O2 the prototype's closed enums (with or without the pin and the kit) | a `Model` variant and match arms per model, unless K10 is added | arms in the shared enums | per model and per class, plus the master features |
| K3 entries and plans in the core | rows; the core's data grows, not its code | outside | the master features; a new kind of startup operation is a plan step here where it is a `Startup` call under O1 |
| F1 devices as data | a file per model: the best fit | the interpreter grows per class | per class, plus the master features |
| H3 kind engines with descriptors | a descriptor per model | an engine per class | per class if engines live in the core, plus the master features |
| H2 bounded programs | a program per model | programs | the master features; a new kind of operation is a helper call here where it is a `Startup` call under O1 |
| K5 codec on the cycle thread, sequencer beside it | as O1 | as O1 | the master features; a drive class that computes a setpoint every period needs that in the codec, so the line between codec and sequencer is drawn per class (the researcher's reading, not from the report) |

No cell of the research's matrix changes: every design carries layer 3, and the differences in layers 1 and 2 are the
ones D1 and D13 already score.

## Not verified

- The catalogue counts are tallies of vendor tables with overlaps; there is no ESI entry count.
- Which devices refuse OP without DC, whether EL6601/EL6614 need EoE, AoE for gateways, TwinSAFE SC: unverified in
  the report.
- EtherCrab's limits come from its docs and changelog, not from its source or a test.
- Whether the ESI's data is enough to generate layer 1 rows (add-on F4) was not tried.
