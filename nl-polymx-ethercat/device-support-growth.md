# Device support growth: what has to change when a machine needs a device the server doesn't know

## Problem

Confirmed by the user: 2026-12-14

Support for a device model is added to the server without editing the code that every machine's period runs
through. A machine that already runs is then not put at risk, and costs nothing, when another device is added. Changes
to that shared code get rarer as device support grows; no moment is declared at which it is frozen. Work on
different devices can go on at the same time. This holds for the current machine's devices and, as far as it can be
known now, for future machines whose devices have capabilities nobody can name yet.

Scope (user, round 1): the server. The PolyMX branches also met in gRPC handlers, protos, the client and the panel;
asked whether to widen the problem to those, the user answered "Keep it to the server". That side stays a separate,
later decision (*Related decisions*).

What the research delivers (user, round 1): "the pareto frontier of options instead of a single decision; this will
be discussed later and I need a good overview of the options available."

## Situation

What exists now:

- **Today's server (`nl-polymx-ethercat`, 0.0.5)** has one driver module per device model under
  `server/lib/src/drivers/`. Nine were added between 2026-04-21 and 2026-11-18 (`git log --diff-filter=A`): digital
  input, EL2008, ILR1040, iX7NH, EL4002, EL6224, simulated, ECOMODUL, EK1960. All live in the one repo.
- **The split proposal** (`ethercat-server-split-architecture-proposal.md`, status: proposed) puts drivers in the
  `ethercat-realtime` crate. Its known limit 11: "Closed driver set. Drivers are variants of one enum, so a machine
  can't bring a driver from its own repo (M4)". State: noted.
- **The prototype** (`~/Cboost/nl-cboost-ethercat-lib`, 2026-11-18, not a git repo, built by Claude, simplifications
  not yet reviewed by the user: `TODO.md`):
  - Device models are a closed enum `Model` with five terminals (`crates/ethercat-realtime/src/model.rs:8`); what a
    model offers is a closed enum `Capability` (`model.rs:17`); driver state is a closed enum `Driver`
    (`driver.rs:9`).
  - Code that names a model, capability, driver variant, target kind or value variant sits in `model.rs`,
    `driver.rs`, `cycle.rs`, `machine.rs`, `sim.rs`, `rules.rs` (realtime), `types.rs` (port), `service.rs` and
    `ledger.rs` (gRPC), and the proto (grep, 2026-12-14). A new model of an existing kind touches `model.rs` and
    the simulated terminal; a device with a new shape touches all of them.
  - It has no axis drive, no IO-Link, no EK1960, no startup SDO configuration by a driver and no rejoin
    (`README.md`, *Not in the prototype*). So the driver interface it has was never tried on the devices that are
    hardest for it.
  - Protection rules already come from outside the realtime crate: a machine crate implements `Rule` and registers
    it by kind (`rules.rs:12`, `RuleKinds::with`); `examples/demo-machine` does so.
  - Code called from the cycle runs on the cycle thread. A panic there ends the process (`runtime.rs:86`).
- **What clients can address is a closed list of kinds** in the port and the protocol (`TargetKind`, `Value`,
  `types.rs:46`), chosen by the user on 2026-11-11 (proposal open question 5; `capability-set-options.md`,
  option 2). With it, a machine could bring a driver "only for existing kinds" (`capability-set-options.md`,
  comparison table).

What is wrong with it (user, 2026-12-14): a change to shared code for a new device is a risk to other machines,
has a cost per change (which cost was not said), and is a code change in the cycle thread. "It would be nice to
have an ethernet core that is 'done' at some point, for stability." No incident was named; the proposal's limit 11
names M4 (the parts move to separate repos later).

Time horizons (user, 2026-12-14): it is for the current machine, and for future machines with unknown
capabilities. No date. There is no fixed point at which the core is declared done ("No fixed point").

Who writes device support (user, 2026-12-14): "Probably only me (or the people that own ethercat), but work on
different devices may be in parallel (as has happened in polymx)."

What the user values beyond the stated need: stability of the shared core (user, 2026-12-14).

What it is part of: the split architecture proposal and the generic/PolyMX split (`generic-polymx-split.md`, M1,
M4). Whether anything waits on it: **assumed** nothing; the prototype's review and the choice of the generic repo
are open in `TODO.md`.

What happens if nothing is done: **assumed**: every new device model is a change in the generic crate, and a
machine repo that needs one waits for a generic release.

## Related decisions

- Parent: `ethercat-server-split-architecture-proposal.md` (proposed). This log covers its known limit 11.
- `capability-set-options.md`: kinds axis decided closed, 2026-11-11. Not reopened here: the leading option is the
  same in both cases of D7's gap.
- `generic-polymx-split.md`: M1 to M5 decided 2026-11-03 (also in `decisions.md`).
- `library-replacement.md`: the `ros2_control` decision is open there ("separate decision; spike first"); option F19
  belongs to it.
- **Open child, no log yet: kinds for a capability no existing kind covers.** What changes in the port, the protocol
  and the client when a device has a capability outside the closed kinds (D7's known gap). Twenty generated options
  wait for it, marked *other decision* in *Options* (K7, H5, F5, J2, J4, J7, K2, K13 and others). The loop of
  this log's leading options moves values without reading them, so the seam can be built first. It is not
  independent for D12: a new kind is an edit in the port crate, the rule interface, the protocol and the client, and
  the draft needed four new value variants for the current machine alone.
- **Open child, no log yet: shared axis logic.** Whether the two drives share one axis state machine (K14, F18).
  Independent of the seam.

## Requirements

Carried over from the notes with the status they have there, plus what the request adds. Only rows that can change
the choice.

| # | Requirement | Reason (what breaks without it) | Source | Priority | Verified |
|---|---|---|---|---|---|
| D1 | Support for a device model is added without editing the code every machine's period runs through; changes to that code get rarer as device support grows | A change there is a risk to other machines, has a cost per change, and is a change in the cycle thread; a core that is "done" gives stability (user). The cost meant: "Re-testing on the rig, Review of risky code, Upgrades to machines would have to be checked more carefully for failures caused by the shared core" (user, round 1). A version pin keeps a change away from a machine until it upgrades; these costs come at the upgrade | user, 2026-12-14, reworded from "a solid core that will not have to be changed beyond a certain point" | should ("it would be nice") | yes (2026-12-14) |
| D2 | The generic part is reusable for other machines and holds no PolyMX knowledge | Other machines are to reuse it | `generic-polymx-split.md` M1; `decisions.md` 2026-11-03 | must | yes (2026-11-03) |
| D3 | The parts (generic, a machine's own) can live in separate repos without restructuring | They will become separate repos | `generic-polymx-split.md` M4; `decisions.md` 2026-11-03 | must | yes (2026-11-03) |
| D4 | Protection rules react within one period and keep acting when the exchange fails | The guards need cycle-time reaction | proposal R5 / M2 | must | yes (2026-11-09) |
| D5 | The stack runs in full without hardware, and the real driver code is what runs under simulation | The driver code is to be tested without the rig | proposal R9 | must | yes (2026-11-11) |
| D6 | A mistake in one device's code (an allocation, a blocking call, a long loop, a panic) can't delay or stop the period for the rest of the machine | Such a mistake on the cycle thread affects every device | user, 2026-12-14: "Prevented would be nice if there is a cheap way, but tests and reviews are absolutely fine" | could, and only at low cost | yes (2026-12-14) |
| D7 | Client code for two devices of the same kind is the same, and a wrong command or value type is caught before run time | The 2026-12-03 tests: with per-driver names a model-written client failed at run time on the second axis | `capability-set-options.md` (kinds closed, user, 2026-11-11) | should (as decided: closed kinds) | no. Whether a capability no kind covers may change the port, protocol and client: "Can't say yet" (user, 2026-12-14). Known gap: options are compared for both cases |
| D8b | Every device of the current machine is supported: two kinds of axis drive (one with several axes per device), a safety PLC whose layout is read from the device at startup, an IO-Link master with sensors behind its ports, terminals with startup SDO configuration | PolyMX is the first machine on the generic part (D2) | user, 2026-12-14; replaces D8. Asked which of "branches per device" or "a line in a list" counts as a special case, the user answered "Neither is a must": avoiding special cases is D1, not a must | must | yes (2026-12-14) |
| D9 | A fact about a device model is stated in one place on the driver side. The simulated device is a deliberate second statement, written from the manual, that checks the first | A second copy drifts; a simulated device derived from the driver would share its misreadings | user's standing instruction; user, round 1: "Once, sim is separate" | should | yes (2026-12-14) |
| D10 | The server, device code and its tests also build and run on Windows | Testing without the Linux target | proposal Q3 (user, 2026-11-11); user, round 1: "Nice to have" | could | yes (2026-12-14) |
| D12 | Work on two different devices at the same time doesn't meet in the same code | In PolyMX devices were worked on in parallel and "it caused real trouble": branches met in the same code (user). Where: "Shared Rust device code, gRPC handlers and protos, Python client and panel" (user, round 1); not in config and machine files | user, 2026-12-14 | should, weighs as much as D1 | yes (2026-12-14) |
| D13 | The shared core is small enough to be reviewable, has few reasons to change, lets its bugs be worked out once, and leaves little to re-test | The user's words (2026-12-14): "A combination: reviewable, few reasons to change, the bugs can be worked out of the core once, and there is little to re-test." | user, 2026-12-14 ("try to keep the shared core extremely small"; meaning given in round 1) | should | yes (2026-12-14) |
| D14 | A change to one machine's ring or wiring (a device added, a signal renamed) is a change to the machine file only, without a rebuild of the server | Not stated | user, round 1: "Machine file only" | must | yes (2026-12-14) |
| D15 | The simulated devices can be driven by a simulation of the whole machine (a digital twin) | "it would be nice for the simulated drivers to be able to talk to a digital twin of sorts, some kind of simulation program of the full machine" | user, round 1: "This may be separate from this decision" | won't for now; comes back with a decision on machine simulation. The design should not block it: whatever sets a simulated device's inputs from a test must be reachable from another program | yes (2026-12-14) |
| D11 | Runtime-loadable drivers | No machine needs them | `generic-polymx-split.md` W1 (assumption) | won't | no |

## Options

Rows O1 and O2 are the researcher's; F, H, J and K rows come from the four discovery reports in
`device-support-growth.discovery/` (round 1), one row per generated option. A merged row names the row it joins and
why. Rows marked *other decision* are not judged here; see *Related decisions*.

| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| O1 | **The user's proposal (2026-12-14) in its best form:** a core that stops changing, with extension points for drivers and guards. Worked out: an open device interface. A device crate supplies a factory (models it supports, its own config table, the targets it declares) and a device object the period calls at decode, apply and encode, plus `startup` at the ring's state-machine moments. The period loop and the startup name no model and never match on a value or a target's kind. Guards keep the existing `Rule` interface, whose typed handles are per kind (`rules.rs:94-126`, `:195-232`), so a new kind still adds to the rule interface. Each server binary lists the factories it links. Draft: `device-support-growth.draft/` | D1, D2, D3, D7 as decided, D10. D8 and D4 only as far as the draft goes: five skeleton devices ran through one seam; no real driver, no rules | Every device repeats the check that a value is of a kind it takes (D9 ~). One line per device in a binary's list (D12 ~). The core still holds rules, outcomes, forces and the machine loader (D13 ~). A device needing a new startup moment or a new way to report is a core change, and a new value variant is an edit in the port crate (the same kind of rare growth as H2's helper calls and K3's plan steps). D6 rests on tests and review. Simulated devices need the same kind of seam (today `sim.rs` builds them from `Model`). A device that rejoins needs startup writes while the cycle runs, which this interface does not have yet | frontier, level with O3 |
| O2 | **Do nothing:** drivers stay variants of one enum in the realtime crate, as in the prototype (hand-written match arms per device). Its best form, one trait with the enum as the only line per device as 0.0.5 has with `enum_dispatch`, is O3 | D2, D4, D5, D7, D10; no work | Every device is a variant and match arms in shared code (D1, D8, D12, D13) | dominated by K8 (D1, D6): the same structure with a pin and a conformance kit |
| O3 | **Staged (from the bias check, round 1):** O1's device interface, kept private to the realtime crate for now. The real drivers are ported onto it as a closed set: one trait, and one line per device in one enum or list. The interface is published for other repos when a second machine or repo needs it | As O1 on D1, D2, D4, D7, D8, D10. D3 as M4 words it (the generic and the machine parts can move apart; a device driver holds device knowledge, not machine knowledge). The interface can still change, compiler-checked, after real drivers have shown what it lacks | As O1, and: a machine repo can't bring a device of its own until the interface is published | frontier, level with O1; ahead of it only on reversibility, which no requirement covers |
| O4 | **Core generic over the device set (from the bias check, round 1):** `Cycle<D: Device>` with the set declared by the binary, static calls, no registry. Merged into O1: the same interface and the same cells; static or dynamic calls is a detail no requirement separates | as O1 | as O1 | as O1 | merged into O1 |
| F1 | Devices as data: one interpreter in the core, a description file per model | D9 and D12 (a file per model), D13 for the loop itself | Behaviour that is not a mapping (drive phase machines, a layout read from the device, sensors behind ports) becomes a built-in behaviour of the interpreter: a case in shared code per such device (D8, D1) | frontier with unknowns (D8b ?) |
| F2 | Self-registering driver unit behind a fixed cycle interface. Merged into O1: the same interface; its link-time registry is K9 | as O1 | as O1 | as O1 | merged into O1 |
| F3 | Device-blind core: image exchange plus port-mapped modules | D1 and D12 (the core knows no device and no kind), D13 for the loop itself, D4 (rules are modules) | Drafted in round 2 (`src/blind_core.rs`, `src/parts.rs`). A command, its refusal, a kind and a rule's override exist only as conventions between parts (D7 ~). The per-machine list of parts and of client-writable points was code in the draft; in a machine file it needs a registry and a wiring section (D14 ~). What the proposal defines as the server's contract (named targets, command outcomes, rules that have the last word) is outside the core, in parts every machine would still run | frontier: trades D7, D14 and D4 (each ~) for D13. Drafted in round 2 |
| F4 | Drivers and clients generated from the device descriptions | D9 (vendor file as the source), D12 | A generator to write and keep; vendor files have errors, so an annotation file carries corrections; a layout known only at run time and the drives' behaviour are written by hand in the device crate. `library-replacement.md:127` found the ESI crate unmaintained | cheap: it stays inside device crates | add-on: a way to write a device crate under any seam, not a seam; no decision needed now |
| F5 | Capabilities as versioned feature definitions, kinds stay closed per feature | | | | other decision: kinds for a capability no kind covers (open child) |
| F6 | Device code off the cycle thread, on a deadline-watched copy of the image. Merged into K5: device code off the cycle thread with a deadline | as K5 | as K5 | as K5 | merged into K5 |
| F7 | Device tree with connectors: a gateway device is a bus for its children. Merged into K4: the same tree, from the field's practice | as K4 | as K4 | as K4 | merged into K4 |
| F8 | No shared loop: each machine owns its period, the generic part is a toolkit | D1 and D13 by removing their subject: no loop is shared. D12 | Every machine carries and tests its own period: the order of the steps, rule evaluation when the exchange fails, command outcomes. Unless the toolkit provides the loop as a part, which is then the shared code again in a smaller form (the F report's own cost line). Not drafted (D8 ?) | not applicable (D14, must) |
| F9 | One driver per profile, a parameter file per model (CiA 402, MDP module profile numbers, IO-Link smart sensor profiles): https://icube-robotics.github.io/etherc | | | | other decision: shared axis logic (open child); such a driver is an ordinary device under any seam |
| F10 | Fixed layout catalogue: remap every device at startup to one of a few standard process-data layouts per kind, as PROFIdrive standard telegrams do: https://www.p | | | | other decision: shared axis logic (open child); rests on whether the devices allow remapping, not known |
| F11 | Small set of primitive typed interfaces (integer, float, digital, octet, axis) that drivers implement and kinds compose, as EPICS asyn does: https://epics.anl.g | | | | other decision: kinds for a capability no kind covers (open child) |
| F12 | Self-description first: read every layout from the device at startup (SDO Info, 0x1C12/0x1C13, MDP module list, IO-Link device ID), description files only for s. Merged into K3: reading layouts from the device is K3's entry table | as K3 | as K3 | as K3 | merged into K3 |
| F13 | Typed kinds plus a symbol server: any signal readable and writable by name with uploaded type information, for capabilities no kind covers, as ADS symbol upload | | | | other decision: kinds for a capability no kind covers (open child) |
| F14 | Pinned core: the shared loop stays, each machine's build pins a core version, and an upgrade is a per-machine decision with a compatibility range check at start | D1's reason "a machine that already runs is not put at risk": a machine repo depends on a version of the generic repo and moves on by choice. Follows from D3 under every option, O2 included | Several core versions in the field; an upgrade still has a cost, which the user has not named | cheap | add-on to any seam: a baseline, not a rival |
| F15 | Device logic as sandboxed bytecode with an execution budget per period (WebAssembly with fuel, or an expression language as ecmc's in-cycle PLC objects *(unveri. Merged into H2: the same, as bytecode | as H2 | as H2 | as H2 | merged into H2 |
| F16 | Driver conformance kit: every driver ships a slave emulator built from the same description and must pass a fixed test suite against the unmodified core, replac. Merged into K8: the conformance kit | as K8 | as K8 | as K8 | merged into K8 |
| F17 | Protection rules as a configured block network over named signals instead of code in drivers or core: https://www.plcnext-community.net/robohelp/infocenter/te/P | | | | out of scope: how rules are written is not this decision; rules keep their interface |
| F18 | Vendor-neutral axis reference: drivers only fill and read one axis struct each period; all axis behaviour is one shared function-block set, as PLCopen AXIS_REF:. Merged into K14: one axis struct and one shared block set | as K14 | as K14 | as K14 | merged into K14 |
| F19 | Adopt an existing runtime as the core (ros2_control, LinuxCNC HAL, a soft PLC) and make the server a client of its symbol or interface layer: https://control.ro | A maintained device layer; config-driven terminals | `library-replacement.md:99-100` and `:274`: none of the candidates replaces the server's control contract; `ros2_control` means a rewrite, an IgH kernel-module master and a change to M5, and is "a separate decision; spike first". D5 with real driver code under simulation is not shown for any of them (?) | | other decision: the open `ros2_control` decision in `library-replacement.md` |
| F20 | Push the behaviour into the devices: choose and parameterise devices (drive-internal profile modes, safety logic in the safety PLC, sensor profiles) so the serv. Merged into K21: behaviour pushed into the devices | as K21 | as K21 | as K21 | merged into K21 |
| F21 | Per-device startup scripts in a hardware library: a model is a script of configuration commands selected by name in the machine config, as ecmccfg does: https:/. Merged into K3: startup scripts per model are K3's plans | as K3 | as K3 | as K3 | merged into K3 |
| H1 | Fixed fast path with a rule table; device logic off the cycle thread. Merged into K5: device logic off the cycle thread; the cycle keeps a rule table | as K5 | as K5 | as K5 | merged into K5 |
| H2 | Device support as a verified, bounded program run by a fixed interpreter | D6 by construction, D5, D12 | A language, a verifier and an interpreter become the core (D13). The helper-call set grows with devices, as O1's moments do. Startup logic needs host code anyway (D8 ?). Device authors lose Rust's types and debugger in the period. D6 is wanted only at low cost | frontier with unknowns (D8b, D9, D10 ?): trades D13 for D6 |
| H3 | Descriptor-interpreting class engines: per-model data, no per-model code. One engine per kind reads a descriptor per model; a model that deviates gets an entry in a quirks table; a descriptor can be built at run time from what the device reports | D9, D12 (a descriptor per model); D7 (one engine per kind gives one client behaviour); the layout-read device and the sensors behind ports fit as descriptors | Whether one axis engine covers both drives is not known (D8 ?): `library-replacement.md:134` says the drivers "encode hardware-specific behavior that no library knows". A quirk entry per drive is a case for that device in code all devices of the kind share. The engine question is the open child *shared axis logic* | frontier with unknowns (D8b ?); its engine part belongs to the child decision |
| H4 | Bus, driver and class objects with nested buses, multi-function cells and link-time registration. Merged into K4: its nested buses are K4; its registration is K9; the rest is O1 | as K4 | as K4 | as K4 | merged into K4 |
| H5 | Named, versioned extension interfaces with a promotion path | | | | other decision: kinds for a capability no kind covers (open child) |
| H6 | Time- and space-partitioned drivers with a health monitor. Merged into K5: the same with a partition per device | as K5 | as K5 | as K5 | merged into K5 |
| H7 | Entity-component tables with scheduled systems. Merged into F3: tables and scheduled systems are modules over shared data | as F3 | as F3 | as F3 | merged into F3 |
| H8 | Make core changes harmless instead of rare: pinned core per machine, conformance kit, replay equivalence. Merged into K8: the same three parts | as K8 | as K8 | as K8 | merged into K8 |
| H9 | Single-source model records with generators: one record per device model, from which image accessors, startup sequences, simulator model and client stubs are ge. Merged into F4: the same generator, from one record per model | as F4 | as F4 | as F4 | merged into F4 |
| H10 | Sans-I/O drivers: a driver is a pure state machine from input bytes and a time value to output bytes and events; the core owns all I/O and the clock (<https://s. Merged into O1: device code gets bytes and returns bytes; it holds no bus | as O1 | as O1 | as O1 | merged into O1 |
| H11 | Out-of-tree plugin interface with an in-tree shim: drivers get their own repository and release cadence behind a wire interface; existing in-tree ones are redir. Merged into O1: drivers in their own repository behind the interface, in one process instead of over a wire; its in-tree shim is the staging of O3 | as O1 | as O1 | as O1 | merged into O1 |
| H12 | Feature-bit negotiation between core and driver: each side offers a feature set, unknown bits are ignored, so core and drivers of different ages work together ( | | | | other decision: kinds for a capability no kind covers (open child) |
| H13 | Enumerable typed controls for what no kind covers: a device lists controls with ID, type, range and step; standard IDs for common ones, a private ID range per d | | | | other decision: kinds for a capability no kind covers (open child) |
| H14 | Catalog-driven core: kinds, commands and value types are rows that drivers insert into a catalog the core reads; the core has no hard-coded list (PostgreSQL <ht | | | | other decision: kinds for a capability no kind covers (open child) |
| H15 | Byte-level waist: the shared core knows only process-image bytes, offsets and the period tick; names, kinds and the client protocol all sit above it (hourglass . Merged into F3: a core that knows only bytes, offsets and the tick | as F3 | as F3 | as F3 | merged into F3 |
| H16 | Real-time contract checked by a tool at test time: driver entry points marked non-blocking, a sanitizer fails the simulated run on allocation or lock (RealtimeS | The cheap part of D6 by test, in line with "tests and reviews are absolutely fine": the simulated run fails when device code allocates or locks | The Rust wrapper is Linux and macOS only (H report), against D10 for the test runs | cheap | add-on to any seam: open, later round |
| H17 | Sanctioned bypass lane: a "complex driver" slot with direct access below the standard layers for devices the standard kinds can't express, kept apart from them  | | | | other decision: kinds for a capability no kind covers (open child) |
| H18 | Typed solution to the expression problem: kinds as interfaces and models as implementations arranged so both can be added in new files with static checking (Wad | | | | other decision: kinds for a capability no kind covers (open child) |
| H19 | Drop-in directory registration: one directory per device model, discovered by the build, no shared list or manifest line to edit (news-fragment pattern <https:/. Merged into K9: the same gain by a build script instead of the linker; named in K9's row | as K9 | as K9 | as K9 | merged into K9 |
| H20 | Sandboxed general-purpose driver code with run-time metering: drivers compiled to WebAssembly, the host cuts a call off when its fuel or deadline runs out (<htt. Merged into H2: the same, with run-time metering | as H2 | as H2 | as H2 | merged into H2 |
| H21 | Normalising hardware in front of the device: a gateway or adapter makes every device present an already-supported profile, so the server needs no new support (c. Merged into K21: hardware in front of the device | as K21 | as K21 | as K21 | merged into K21 |
| H22 | Qualified parts list: only devices that fit an existing kind and descriptor are bought; a new model is a procurement decision, not a code change (*own knowledge. Merged into K21: the same purchasing rule | as K21 | as K21 | as K21 | merged into K21 |
| J1 | Adaptor pair: the period reads only a fixed code. Merged into O1: its adaptor and loader are the device object and its factory | as O1 | as O1 | as O1 | merged into O1 |
| J2 | Numerus clausus: closed kinds only where third parties rely on them | | | | other decision: kinds for a capability no kind covers (open child) |
| J3 | Essential requirements and presumed conformity: admission by declaration, not approval. Merged into K8: the conformance kit with a declaration per device | as K8 | as K8 | as K8 | merged into K8 |
| J4 | Provisional kinds with a sunset | | | | other decision: kinds for a capability no kind covers (open child) |
| J5 | Reflex arc and subsidiary pacemakers: protection and rhythm in the periphery. Merged into K5: the same with a unit per device that also holds its guards | as K5 | as K5 | as K5 | merged into K5 |
| J6 | Order of service and cue sheets: the core calls, each department knows what the call means. Merged into O1: its fixed sequence of calls is the interface's method list | as O1 | as O1 | as O1 | merged into O1 |
| J7 | Facets instead of kinds | | | | other decision: kinds for a capability no kind covers (open child) |
| J8 | The specimen is the source: an exploratory core, device support as selection. Merged into F1: discovery plus selection data; code only where data can't say it | as F1 | as F1 | as F1 | merged into F1 |
| J9 | Shared digits, owned digits (Harmonized System: six digits international, further digits national): a kind is a shared prefix every client can use; each machine | | | | other decision: kinds for a capability no kind covers (open child) |
| J10 | Tier One and Tier Two typing (emergency resource typing: category, kind, type as minimum capability): shared kinds carry capability levels; a machine may define | | | | other decision: kinds for a capability no kind covers (open child) |
| J11 | Transposed parts (transposing instruments: same written note, same fingering across a family): each device package converts unit, scale and sign to the kind's n. Merged into O1: the device converts to the kind's unit and sign | as O1 | as O1 | as O1 | merged into O1 |
| J12 | Model local rules (golf): the generic part publishes pre-written optional extensions, each with a stated purpose; a machine adopts by reference and may not rewr | | | | other decision: kinds for a capability no kind covers (open child) |
| J13 | Articles and annexes with tacit acceptance (maritime conventions): shared code split into rarely amended articles (the period) and technical annexes (tables, ki. Merged into K8: a lighter change procedure for part of the shared code | as K8 | as K8 | as K8 | merged into K8 |
| J14 | Support and infill, shearing layers (Habraken; Brand): packages laid out by rate of change, dependencies only from fast to slow, repos cut along the layers.. Merged into O1: its layers by rate of change are O1's crates: core, kinds, devices, machine | as O1 | as O1 | as O1 | merged into O1 |
| J15 | Privileging and proctoring (hospitals): a new device package first runs proctored on a machine (reads, outputs withheld or limited) before it gets full privileg. Merged into K8: a trial run before full use, a step of checking | as K8 | as K8 | as K8 | merged into K8 |
| J16 | Precedence by date of arrival (Vienna 1815): order of devices within the period fixed by one neutral rule such as bus position, so no device needs a named place. Merged into O1: order of devices by ring position is how O1's loop runs | as O1 | as O1 | as O1 | merged into O1 |
| J17 | Commander's intent (mission command): the core sends target states; each device decides its own sequence to reach them.. Merged into O1: the device owns its sequence; the core passes the commanded value | as O1 | as O1 | as O1 | merged into O1 |
| J18 | Corner castings (ISO container): the core touches four standard points of a device (identity, bytes in, bytes out, health) and never opens the box; the manifest. Merged into O1: its four touch points are identity, bytes in, bytes out and conditions of the interface | as O1 | as O1 | as O1 | merged into O1 |
| J19 | Card text beats rulebook (card-game golden rule): core behaviour is a default that a device package may override for itself, for one named situation only.. Merged into O1: a default a device may override is a default method body | as O1 | as O1 | as O1 | merged into O1 |
| J20 | Closed-class and open-class words (linguistics): a small closed grammar of verbs (enable, stop, read, write, subscribe); device vocabulary is open and enters wi | | | | other decision: kinds for a capability no kind covers (open child) |
| J21 | Bow-tie waist (metabolism): many device forms in, many client forms out, a few shared "currencies" between; only the waist is shared, and it is the known fragil. Merged into F3: the same waist, named from biology | as F3 | as F3 | as F3 | merged into F3 |
| J22 | Box rule or one-design, per kind (yacht classes): decide per kind whether devices must behave identically or only fit stated limits. | | | | other decision: kinds for a capability no kind covers (open child) |
| J23 | Certified to the rule then in force (metre-class yachts): a device package is pinned to the core version it was certified against, and the core keeps old rule v. Merged into F14: the pin, with old core versions kept alive | as F14 | as F14 | as F14 | merged into F14 |
| K1 | Open device trait, registered by model the way rule kinds are. Merged into O1: the same interface, from the project side | as O1 | as O1 | as O1 | merged into O1 |
| K2 | Flat table of named typed points; kinds are point schemas outside the core | | | | other decision: kinds for a capability no kind covers (open child) |
| K3 | Entries and plans: device code binds object entries and declares startup as data | D9 (layouts come from the device, no byte offsets in device code); startup as data can be logged, served as diagnostics and run again when a device rejoins | About 300 lines of entry-table code and a plan interpreter move into the core (D13). The plan's step list grows with devices, as O1's moments do. Not verified that every device on the current ring answers the assignment objects (D8 ?) | frontier: trades D13 for D9. Also usable as a library beside O1 without a decision |
| K4 | Devices behind devices: a ring position can carry slots with drivers of their own | D8 for devices behind devices and several axes per device, with the master's code naming no sensor model | A second level in the core's machine file, ring check, description and simulation (D13). The draft met the same two shapes without it: the IO-Link master keeps its own sensor registry and a drive declares several targets | dominated by O1 (D13) |
| K5 | Codec on the cycle thread, sequencer beside it | D6 by structure: a stalled or panicking sequencer costs its own device. D1, D12 | A second thread and a wait-free hand-over per device, miss accounting, and "Applied" needing the sequencer's acknowledgement, all in the core (D13). Tests need the sequencer steppable inline. D6 is wanted only at low cost | frontier with unknowns (D8b ?): trades D13 and D10 for D6 |
| K6 | The machine is a Rust type: the ring is composed at build time | D1, D9, D12 (no registry, no list, no dynamic call); typed commands per device. D7 as decided, when devices implement shared kind traits for the wire form | A change to a machine's ring is a rebuild. The gRPC part is not generic over the machine, so each device's command and state types need a wire form (shared kind traits). The generic binary keeps only built-in terminals. Not drafted (D8 ?) | not applicable (D14, must) |
| K7 | A kind is a vertical slice with its own lane through port, protocol and client | | | | other decision: kinds for a capability no kind covers (open child) |
| K8 | Make a core change safe instead of rare: conformance kit, recordings, pinned core | D1's reason (risk and cost of a core change for other machines): each machine builds against the core version it was checked with; a conformance kit and recordings make a core change cheap to check. D6 by test | D1 as worded is not met (changes don't get rarer) and D12 not at all. Several core versions are in the field; recordings need a recorder and upkeep | frontier: the structure of today, proven with every device (D8b, D5), with a pin and a conformance kit |
| K9 | Link-time self-registration: each driver file submits itself to a distributed slice, so no shared list exists (`linkme`; the LinuxCNC driver's `ADD_TYPES`). | As O1, and D12 in full: no list that two device branches both edit. Variants: a linker-collected slice (`linkme`), or a build script that scans a drivers directory (H19) | A dependency with a linker mechanism (reported linker breakages; a crate linked only for its registration can be dropped), or a build script. The order of devices in the list is undefined. A machine's binary still names its device crates as dependencies | cheap | add-on to O1: open, question 3 |
| K10 | One data-driven terminal driver: simple terminals become profile rows with a bit and word layout (`N/library-replacement.md:132-136`; the generic slave types fo | Simple terminals become rows; a new terminal model is data. In the draft as `devices/terminal.rs`, an ordinary device under O1 | One generic device to write; rows of one table are a small shared list (one file per profile avoids it) | cheap | add-on to O1: taken into the draft |
| K11 | Drivers and rules as one "part" trait: the core is exchange plus ordered parts over images and a shared table of values.. Merged into F3: drivers and rules as one part over images and a value table | as F3 | as F3 | as F3 | merged into F3 |
| K12 | Capability lookup by type (`device.get::<dyn Axis>()`) in place of one `as_<kind>` method per kind on the enum (`subdevice.rs:186-211`).. Merged into O1: only relevant to 0.0.5's `as_<kind>` methods, which the interface removes | as O1 | as O1 | as O1 | merged into O1 |
| K13 | Schemas composed from closed primitives: a target is a record of bool, integer, float and enum fields with typed commands; the port carries generic records and  | | | | other decision: kinds for a capability no kind covers (open child) |
| K14 | One CiA 402 axis core with a quirk table per drive, shared by the iX7NH and the ECOMODUL. | One axis state machine for both drives | `library-replacement.md:134`: the iX7NH and EL6224 drivers "encode hardware-specific behavior that no library knows". It is about what device crates share with each other, not about the seam |  | other decision: shared axis logic (open child) |
| K15 | Generate profiles and entry tables from vendor files (ESI, IODD) at build time (`N/layered-refactor.md:181-188`).. Merged into F4: the same generator | as F4 | as F4 | as F4 | merged into F4 |
| K16 | Time budget and quarantine per device: the core times each device's step, catches a panic, skips that device and drives its fallback. | The cheap part of D6: the core times each device's calls and names the device that overran; a panic in a device is caught and that device is taken out | Two clock reads per device per period. A long loop is detected, not cut off. After a caught panic the device's state can't be trusted, so it needs a defined safe output and stays out until restart | cheap | add-on to O1: open, later round |
| K17 | Sandboxed drivers with metered execution (WebAssembly with fuel). Unlikely: latency and tooling.. Merged into H2: the same, as WebAssembly | as H2 | as H2 | as H2 | merged into H2 |
| K18 | A process per device group, joined to the cycle by shared-memory images (the proposal's "two processes" alternative, moved down a level). Unlikely.. Merged into K5: the same with a process per device group | as K5 | as K5 | as K5 | merged into K5 |
| K19 | Take an existing realtime device layer (LinuxCNC's, or ros2_control with its EtherCAT driver) and keep only port, gRPC and client. Unlikely: D5 and a kernel-mod. Merged into F19: the same | as F19 | as F19 | as F19 | merged into F19 |
| K20 | Vendored core: each machine copies the core's source at a version, so nothing is shared at run time. Unlikely: drift against D2.. Merged into F14: the pin by copying the source | as F14 | as F14 | as F14 | merged into F14 |
| K21 | A purchasing rule: only devices that fit an existing kind or standard profile are bought, so new shapes don't arrive. | No new shape, no core change | The current machine's devices are already bought and need support (D8). The user expects future machines with capabilities nobody can name (2026-12-14) | cheap | not applicable as a replacement (D8, must); a purchasing preference is the user's to add |
| K22 | A rate per device: a device declares the period it needs (the ECOMODUL, known limit 1) instead of the core's one period changing for it. | | | | out of scope: the machine keeps one period (proposal Q4, user, 2026-11-11) |
| K23 | Diagnostics owned by the driver: SDO read list, code texts and capability names are data the driver publishes, which empties `ethercat.rs:380-480`, `diagnostic_. Merged into O1: diagnostics as data the device publishes is one more default method | as O1 | as O1 | as O1 | merged into O1 |
| K24 | A table of optional phase functions per device (init, read, write, reinit) instead of a trait, so a new moment is a new optional column.. Merged into O1: optional phase functions are the interface's default method bodies | as O1 | as O1 | as O1 | merged into O1 |

## Matrix

One row per design of the seam; add-ons (K9, K10, K16, H16, F14, F4) combine with any row and are not rows. D11 and
D15 are won'ts and have no column. Scoring rules, the same for every row:
- D4 is ✓ where the prototype's rule step stays as it is (its tests cover it), ~ where rules move elsewhere.
- D5 is ✓ only where simulated devices already plug in; an open design needs a seam for them that is not designed (~).
- D8b is ✓ only where every current device runs today, ~ where skeleton devices ran in a draft, ? otherwise.
- D12 is scored for the server only (the problem's scope).
- D13 is scored against O1's core: ✓ smaller with fewer reasons to change, ~ about the same, ✗ adds mechanism to it
  or changes with every device.

| Option | D1 | D2 | D3 | D4 | D5 | D6 | D7 | D8b | D9 | D10 | D12 | D13 | D14 | ✗ or ~ |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| *priority, verified* | should, yes | must, yes | must, yes | must, yes | must, yes | could, yes | should, no | must, yes | should, yes | could, yes | should, yes | should, yes | must, yes | |
| O1 | ✓ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ~ | ~ | ✓ | ~ | ~ | ✓ | ✗ D6; ~ D5, D8b (skeleton devices), D9 (value check and target bookkeeping per device), D12 (one line per device in a binary's list), D13 (baseline) |
| O3 | ✓ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ~ | ~ | ✓ | ~ | ~ | ✓ | as O1 |
| O2 | ✗ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ | ✓ | ~ | ✓ | ✗ | ✗ | ✓ | ✗ D1, D6, D12, D13 (the core changes with every device); ~ D9 (a model's facts in several match arms) |
| K8 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ✓ | ✗ | ✗ | ✓ | ✗ D12, D13; ~ D1 (its reason at the upgrade, not its wording), D6 (by test), D9 |
| K4 | ✓ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ~ | ~ | ✓ | ~ | ✗ | ✓ | as O1, with D13 ✗ |
| K3 | ✓ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ? | ✓ | ✓ | ~ | ✗ | ✓ | ✗ D6, D13; ~ D5, D12; ? D8b (not verified that every device answers the assignment reads) |
| F1 | ~ | ✓ | ✓ | ✓ | ~ | ~ | ✓ | ? | ✓ | ✓ | ✓ | ~ | ✓ | ~ D1 (the interpreter is edited for each device that is not a mapping), D5, D6, D13; ? D8b |
| H3 | ~ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ? | ✓ | ✓ | ✓ | ~ | ✓ | ✗ D6; ~ D1 (an engine is edited when a model deviates beyond a quirk), D5, D13; ? D8b (one axis engine for both drives) |
| H2 | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ✓ | ? | ? | ? | ✓ | ✗ | ✓ | ✗ D13; ~ D5, D6 (met, not at low cost); ? D8b, D9, D10 |
| K5 | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ✓ | ? | ~ | ~ | ~ | ✗ | ✓ | ✗ D13; ~ D5, D6 (met, not at low cost), D9, D10, D12; ? D8b |
| F3 | ✓ | ✓ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ✓ | ~ | ✓ | ~ | ✗ D6; ~ D4 (one rule ran in a draft; a failed exchange and "the rule has the last word" rest on the order of parts), D5, D7 (kinds are naming conventions), D8b (skeleton devices), D9 (point names repeated in the wiring), D12, D14 (the part list and wiring were code in the draft) |
| F8 | ✓ | ✓ | ✓ | ~ | ~ | ✗ | ✓ | ? | ~ | ✓ | ✓ | ~ | ✗ | ✗ D6, D14 (a machine's period is written or generated per machine); ~ D4, D5, D9, D13 (nothing is worked out once) |
| K6 | ✓ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ? | ✓ | ✓ | ✓ | ~ | ✗ | ✗ D6, D14 (a ring change is a rebuild); ~ D5, D13; ? D8b |

## Evaluation

### The draft and what its use showed

`device-support-growth.draft/` is a throwaway Rust crate (standard library only): `src/core_seam.rs` stands for the
shared part, each file in `src/devices/` for one device crate, `tests/run.rs` for a machine on a fake ring. The
device skeletons are shaped after what the 0.0.5 drivers need (the K report's table "What the prototype has no place
for yet"), not after their full behaviour. Run on 2026-12-14: `cargo test -- --test-threads=1`, four tests pass.

What the run showed:

- **All five shapes of D8 went through one interface** with no case for any of them in the shared file: a terminal
  with a startup SDO; a drive with a mapping it may refuse (the image is then shorter), a register write before
  SAFE-OP, a phase machine across periods, a command with arguments and a condition; a drive with two axes and a
  startup read that can stop the start; a safety PLC whose layout is read from the device and checked against the
  machine file; an IO-Link master with sensors behind ports, a write after OP, and a sensor that goes stale under a
  healthy master.
- **A thousand periods allocated nothing** (counting allocator; only on one test thread, because the counter is
  global).
- **The shared file names no device model and has no match on a value or a kind** (grep).
- **A factory has to be a value, not only a type.** The IO-Link master's factory carries its sensor models, which
  the master's crate defines. `RuleKinds::with::<R>()` registers a type; devices need `with(value)`.
- **The startup moments are the one list in the seam that can grow.** The draft has three (in PRE-OP, before
  SAFE-OP, in OP); 0.0.5 grew the middle one for one drive. A device that needs a fourth is a core change; devices
  that don't use it are unaffected (default body).
- **Every device repeats the check that a value is of a kind it takes** (the prototype's `check_value` did it once,
  `cycle.rs:437`). This is where D9 is ~.

What the draft does not cover: protection rules and forces, command outcomes, a failed exchange, a device that
rejoins, how a model's simulated device is found (D5), TOML config (a string map stands in), and any real device.
Its `Ring` is not the prototype's `Bus`: the draft runs all three moments device by device, while `bus.rs` takes the
whole ring to OP in one call and its mailbox only reads. The skeleton devices are 60 to 117 lines; the real drivers
are 1,375 to 2,363 (checks, round 1). The prototype's `cycle.rs` also matches on kind and value for admission,
range, initial values and held guards (`:316`, `:439-502`, `:619`); where those go is not drafted. So the draft
shows that the five shapes can be expressed, not that the real drivers fit.

Why the user might reject it in use: the core is not "extremely small" once rules, outcomes and the machine loader
are counted (D13); a device author writes target bookkeeping by hand; the interface is fixed before a real drive has
been ported onto it.

### The second draft: a core of bytes and call order (round 2)

Asked for by the user in round 1 ("Make a draft of the bytes and call order either way, although I don't know how
it would differ from using ethercat directly"). In the same crate: `src/blind_core.rs` is the core (158 lines against
266 for `src/core_seam.rs`), `src/parts.rs` holds the same five device shapes as parts, one protection rule as a
part and the client side as a part; `tests/blind.rs` runs them on the same fake ring. Run on 2026-12-14:
`cargo test -- --test-threads=1`, three tests pass next to the first draft's four.

What the run showed:

- **The five shapes run as parts of a core that knows no target, kind, command or rule**, and a thousand periods
  allocate nothing.
- **A rule as a part acts in the period its input arrives** (a safety block leaves its running state; the axis is
  inhibited in that step). It can do so only because the axis part has an inhibit point for it. A rule can't
  override an output that the device part did not open up; in the prototype a rule can force any output through
  the core.
- **A command is not a thing in this core.** A move with arguments is three point writes and a counter that starts
  it. A refusal has no way back: the two-axis part needed one more point (`refused`) per axis. "Applied" and
  "Rejected, naming the rule" would be a convention on points, per kind.
- **A kind is a naming convention.** Both drives use the same helper (`AxisPoints`) and so offer the same points;
  nothing in the core checks that a third drive does.
- **Wiring is stated per machine.** The machine lists its parts in order and the fourteen points clients may write.
  Every used point must be provided by exactly one part, so an inhibit point no rule provides had to be listed as a
  client point. A missing provider stops the start and names the point (third test).
- **The part list was code.** For D14 it needs factories found by name, as O1 has, and a wiring section in the
  machine file.

How it differs from using EtherCAT (ethercrab) directly: by little. Over a bare exchange loop it adds the fixed call
order within a period, ownership of each part's image, the startup moments, a table of named points whose wiring is
checked at startup, and a period that does not allocate. It does not give named targets with kinds, commands with
outcomes, rules with the last word, or conditions. Those are what the split proposal defines as the server's
contract; here they are conventions between parts, or standard parts that every machine runs, which makes them
shared code again under D1 and D13.

Against D13 as the user worded it (reviewable, few reasons to change, bugs worked out once, little to re-test): the
blind core itself meets all four better than O1's. The contract code outside it meets "worked out once" only if it
ships as standard parts, and then the pair of core and standard parts is about O1's core in two layers.

### The frontier and the records (round 2)

`frontier.py` on the matrix, 2026-12-14: 13 designs, 9 on the frontier, 2 dominated, 2 not applicable.

| Design | Verdict | What it trades |
|---|---|---|
| O1, O3 | frontier, level with each other | The middle: no device knowledge in the loop, the contract stays in the core. ~ on D5, D8b, D9, D12, D13 |
| K8 | frontier | Today's structure with a pin and a conformance kit: the only design proven with every device (D8b ✓, D5 ✓); ✗ on D12 and D13 |
| F3 | frontier | The smallest core (D13 ✓) for conventions instead of a contract (D7, D4, D14 ~) |
| K3 | frontier | Layouts and startup as data in the core (D9 ✓) for a larger core (D13 ✗) |
| F1 | frontier, with D8b unknown | A file per model (D9, D12 ✓) for an interpreter that is edited per non-mapping device (D1 ~) |
| H3 | frontier, with D8b unknown | A descriptor per model and one engine per kind (D9, D12 ✓); rests on one axis engine fitting both drives |
| H2 | frontier, with D8b, D9, D10 unknown | Isolation by construction (D6 ~) for a language and verifier in the core (D13 ✗) |
| K5 | frontier, with D8b unknown | Isolation by structure (D6 ~) for a second thread and hand-over in the core (D13 ✗, D10 ~) |
| O2 | dominated by K8 (D1, D6) | The same structure without the pin and the kit |
| K4 | dominated by O1 (D13) | The same interface with a device tree added to the core |
| K6 | not applicable (D14, must) | |
| F8 | not applicable (D14, must) | |

The frontier follows from the cells alone. Four of the nine are on it partly because cells are unknown (F1, H3,
H2, K5): nothing ran for them. What no requirement covers, and so is not in the cells: the work each design takes,
and reversibility (O3 against O1).

**K6 the machine is a Rust type: not applicable (D14, must, verified 2026-12-14).**
- Requirement as worded: "A change to one machine's ring or wiring (a device added, a signal renamed) is a change
  to the machine file only, without a rebuild of the server".
- Scenario: a terminal is added to the ring. The machine's ring type changes, so its binary is rebuilt.
- Against the other requirements: none accepts a rebuild.
- Best variant: the type generated from the machine file by the build; still a rebuild. A set of device types
  declared by the binary with the ring read from the machine file is O4, merged into O1.
- Against O1: K6 is better on D9 and D12.

**F8 no shared loop: not applicable (D14, must, verified 2026-12-14).**
- Scenario: a device is added to one machine. That machine's package, which writes or generates its period, is
  edited and rebuilt.
- Best variant: the toolkit provides the loop as a part configured from the machine file. That is F3.

**O2 do nothing: dominated by K8 (D1, D6).** K8 is O2's structure plus a version pin (which follows from D3) and a
conformance kit. No cell is worse; D1 is ~ against ✗ because the pin keeps a change away from a machine until it
upgrades, D6 ~ against ✗ because the kit tests for it. O2 is no longer ruled out by a must: D8 was replaced by D8b
after the user's answer.

**K4 device tree in the core: dominated by O1 (D13).** The first draft's IO-Link master and two-axis drive fit O1
without a tree in the core, so K4 adds mechanism to the core for no cell.

**Not designs of the seam, so not rows:** K21 (a purchasing preference; the user expects capabilities nobody can
name), F19 (the open `ros2_control` decision in `library-replacement.md`), F4 (a way to write a device crate),
and the add-ons K9, K10, K16, H16, F14.

### Growth scenario: the whole Beckhoff catalogue (round 2)

The user's question (round 1 remarks): "if I were to ask to implement all beckhoff ethercat devices, would that be
possible without growing the core significantly?" The finding, with the table of master features and the table per
frontier design, is in `beckhoff-catalogue-coverage.md`; its facts are in
`device-support-growth.discovery/r2-beckhoff-catalogue.md`. Nothing was run for it.

- The core grows with the number of master features, not with the number of devices. The features are a short list
  known in advance, and every design carries them: no cell changes and the frontier stands.
- What differs per design is where data-only devices and class code land, which D1 and D13 already score: K8 edits
  shared enums per model and per class, F1 and H3 edit the core per class, O1, O3, F3 and K5 edit nothing in the
  core for either.
- It adds two facts to the designs' records. F3: a copy between two devices' images and the DC time are core
  features even in a device-blind core, since a part sees one device's image. K5: a drive class that computes a
  setpoint every period needs that in the codec, not in the sequencer beside the cycle.
- The port grows by device class (sample arrays, timestamps, byte streams, gateway images): that is the kinds child
  and D7's gap, not the seam.
- Five of the features are missing in EtherCrab 0.7.1 as its docs read: that weighs on the open library decision in
  `library-replacement.md`.

### Independent checks (round 1)

Two fresh subagents, each given only its extract of this log and pointers to the code. What they found and what was
changed:

- **Rejection check.** (1) O1's lead over F3 rested on D8, checked for O1 only, and on costs no requirement covers:
  F3 and K6 are now level with it, and the costs are named as tie-breaks. (2) O1's D8 ✓ and D4 ✓ overstated a draft
  of skeletons without rules: both are ~ now. (3) "Guards keep the `Rule` interface" contradicted "the core never
  matches on a kind": the claim is narrowed to the loop and the startup. (4) D1 was scored ~ for H2 and K3 for the
  same rare growth O1 has: made equal. (5) K5's D4 reason did not hold (a stop with a handshake spans periods in
  every option): removed. (6) K6's D7 ? is resolved by its own variant: ✓. (7) F4 is not a seam: add-on. (8) D13
  carries four verdicts while unverified: said so in the record. (9) H3 and F9 fail differently from F1: H3 has its
  own row and record; F9 moved to the child. (10) F19 and K21 had unsupported cells: out of the matrix. (11) K8 kept
  D8 ✓ with the same enum as O2: ✗.
- **Bias check.** (1) D8's clause may be the researcher's, not the user's: source spelled out, question 1. (2) D1's
  reason is met by a version pin under every option; what remains is the cost of an upgrade, not named: F14 is its
  own row, question 4. (3) D3 was read wider than M4: O2's D3 is ✓. (4) D12's evidence points above the driver
  seam: of 90 commits that touch `drivers/`, the files most often changed with them are `server/src/main.rs`,
  `subdevice.rs`, `ethercat.rs`, `sled_impl.rs`, `io_impl.rs`, `client.py`, `sled.proto` (the check's count, not
  re-run): question 3. (5) D13 names a size, not a need: question 2. (6) Missing options: staged (O3, added and
  now ahead on reversibility), O2 in its best form (is O3), a core generic over the device set (O4, merged into
  O1). (7) Merges that hid different cells: F8, F9, F10, F14 with K20 and J23, H16, H11 are placed anew. (8) The
  kinds child is not independent for D12: the draft needed four new value variants for the current machine. Noted
  in *Related decisions*. (9) Rejoin and simulated devices were missing from O1's costs: added.
- Not adopted: the bias check's doubt about D7's evidence (two failures in one cell) is noted and left; D7 is not
  reopened in this log.

### Harms a few steps ahead, for O1 and O3

The other frontier designs follow under *Harms of the other frontier designs*.

- **The interface is wrong for a device nobody has yet.** A future device needs something at a moment, or reports
  something in a way, the interface lacks. Adding a method with a default body leaves existing devices untouched,
  but it is a core change of the kind D1 wants rare. 0.0.5's history has three such causes: a new moment, a new
  size, a new way out. O1 removes sizes from the core (they come from the device); moments and ways out remain.
- **Lock-in.** Once machine repos depend on the interface (D3), a breaking change needs a release of every device
  crate. Before the split it is a change in one repo.
- **Hidden coupling through the port.** The core doesn't read values, but devices and clients do. A new value
  variant is a change in the port crate, which every device crate depends on. It compiles everywhere, yet it is a
  shared edit that D12 counts.
- **A device that misbehaves on the cycle thread** stops every device (D6 ✗). Tests and review are accepted by the
  user; K16 would name the device and H16 would catch it in the simulated run.
- **A device rejoins.** It needs its startup writes again while the cycle runs, and the device object is owned by
  the cycle thread. The interface has no call for that yet (proposal limit 2); it is a known core change to come.
- **Duplication by copying.** Device authors copy target bookkeeping and value checks from the nearest device.
  Helpers offered by the port crate would hold them once.

### Harms of the other frontier designs

- **K8.** The pin keeps a core change away from a machine until it upgrades; the upgrade then carries every change
  since the pin at once, which is the cost the user named for D1 ("Upgrades to machines would have to be checked
  more carefully"). Two devices in parallel still meet in the shared enums (D12 ✗). The kit's recordings age when a
  device's firmware changes.
- **F3.** Named targets, command outcomes, the rules' last word and conditions are conventions among parts. A part
  that skips one compiles and runs; the fault shows at a client. The point table's values are one integer type, so
  a structured value is several points that can be half-updated by a part that writes them in two phases.
- **K3.** Each new startup need is a new plan step in the core, so the core changes by device class after all, and
  the reason D13 ✗ stands grows with the catalogue.
- **F1 and H3.** The first device that doesn't fit the format gets an escape hatch into code, and from then on
  there are two ways to write a device. H3 depends on one axis engine fitting both drives (child decision).
- **H2.** A language, a verifier and an interpreter have to be chosen or built, and then they are the core: every
  device author learns the language, its bugs are core bugs, and the verifier rejects some correct programs
  (generator H's report, H2).
- **K5.** What the sequencer decides reaches the image one hand-over later, and the hand-over is new core code. A
  drive class that computes a setpoint every period needs that computation in the codec, so where the line between
  codec and sequencer runs is decided again per class (`beckhoff-catalogue-coverage.md`).

### Reversibility

| Design | Rating | Why |
|---|---|---|
| O1 | costly, one-way once machine repos depend on the interface | every device crate is written against it |
| O3 | cheap until published, then as O1 | the same interface, private to one crate |
| K8 | cheap | today's structure; the pin and the kit are additions |
| F3 | costly | every device and rule is rewritten as a part; the conventions spread into every part |
| K3 | costly | devices are split over core data and code outside |
| F1, H3 | one-way for the file format once machine repos ship device files | a stored format |
| H2 | one-way | a language others write programs in |
| K5 | costly | the threading model changes under every device |
| K4, O2, K6, F8 | not rated: off the frontier | |

The one-way designs (O1 once published, F1, H3, H2) get a stress test on a real device before any is chosen: open
question 1. This round's drafts are skeleton devices on a fake ring.

## Open questions

Answered in round 1: D8's clause (not a must: D8b), D13's meaning, where the PolyMX branches met, D1's cost, the
rebuild (D14), D10, D9, the scope (the server), what the research delivers (a frontier overview).

1. Stress test that would move D8b from ~ and ? to ✓ for the frontier designs that are code: port one real driver
   and the prototype's cycle with rules and outcomes onto the interface, in a scratch copy of the prototype. A costly
   spike: needs the user's go-ahead.
2. D7 is unverified in this log, and its known gap stands: whether a capability no existing kind covers may change
   the port, the protocol and the client library ("Can't say yet", user, 2026-12-14).
3. The add-ons are not decided: registration without a shared list (K9), timing per device (K16), a realtime
   sanitizer in the simulated run (H16).
4. Whether one axis engine fits both drives (child decision); H3 rests on it.
5. Which master features a future machine will need (`beckhoff-catalogue-coverage.md`): each is one core change,
   and five are missing in the bus library.
6. F1, H3, H2 and K5 are on the frontier with unknown cells: nothing ran for them. A draft of each would settle
   D8b; not made, since each is a costly draft.

## Sources

| Claim | Source (URL or `file:line`) | Date | Reliability |
|---|---|---|---|
| The prototype's cycle matches on closed enums for drivers, bindings and values | `~/Cboost/nl-cboost-ethercat-lib/crates/ethercat-realtime/src/cycle.rs:70-88`, `:437-464`; `driver.rs:9`; `model.rs:8`, `:17` | 2026-12-14 | read by the researcher and by generator K |
| 0.0.5's shared driver trait grew a startup moment for one device, and shared sizes grew for another | `server/lib/src/subdevice.rs:149-157` (`pre_op_pdi_init`); commits `7b2c864`, `3af1fcb`, `4087c13` | 2026-12-14 | `git log` checked by the researcher after generator K reported it |
| What the hard devices need that the prototype has no place for | generator K's table, with `file:line` per need (`device-support-growth.discovery/r1-project.md`) | 2026-12-14 | read from code by one agent; the draft's device skeletons rest on it; the lines were not re-read by the researcher |
| In the field, a device is one unit behind a fixed interface with its own registration, and simple devices are configuration | LinuxCNC EtherCAT driver, https://linuxcnc-ethercat.github.io/linuxcnc-ethercat/adding-drivers.html and `configuration-reference.html`; ROS 2 EtherCAT driver, https://icube-robotics.github.io/ethercat_driver_ros2/user_guide/config_generic_slave.html | 2026-12-14 | two independent projects; found by generators F and K separately; pages not re-read by the researcher |
| Init commands are tied to state-machine transitions in the field's configuration files (ENI) | https://www.acontis.com/en/understanding-ethercat-eni-files.html | 2026-12-14 | one vendor source, via generator F; unverified |
| `linkme` collects registrations across crates on Linux and Windows without code before `main`; breakages are reported | https://docs.rs/crate/linkme/0.3.5 ; https://internals.rust-lang.org/t/global-registration-a-kind-of-pre-rfc/20813 | 2026-12-14 | via generators H and K; unverified by the researcher |
| No existing framework replaces the server's control contract; simple terminals should be data-driven | `library-replacement.md:99-100`, `:134`, `:274` | 2026-11-03 | earlier analysis in the notes, not re-checked |
| A device-blind core runs the same five shapes and a rule as parts; a point nobody provides stops the start | `device-support-growth.draft/src/blind_core.rs`, `parts.rs`, `tests/blind.rs`, `cargo test -- --test-threads=1` | 2026-12-14 | run by the researcher; skeleton parts on a fake ring |
| Most of the Beckhoff catalogue is described by data (PDO set, CoE startup values); about a dozen device classes need code; a short list of master features can't come from device code | `device-support-growth.discovery/r2-beckhoff-catalogue.md` (vendor tables, ETG.1500 as reproduced by one stack vendor, LinuxCNC-EtherCAT's device list) | 2026-12-14 | one fact-finding agent through a summarising fetch tool; counts approximate; the split into data and code is cross-checked only by LinuxCNC-EtherCAT's layout; unverified by the researcher |
| EtherCrab 0.7.1 has DC, oversampling and groups, and lacks SoE, AoE, EoE, FoE transfer and hot connect | the same report, section 5 (docs.rs, changelog, issue list) | 2026-12-14 | one agent; from docs, not from source or a test; unverified |
| The 0.0.5 server uses no distributed clocks and no AoE | search of `server/` for the EtherCrab DC calls and for AoE/ADS, 2026-12-14 | 2026-12-14 | run by the researcher |
| Five device shapes fit one interface; a thousand periods allocate nothing | `device-support-growth.draft/`, `cargo test -- --test-threads=1` | 2026-12-14 | run by the researcher; skeleton devices on a fake ring, no real device |

## Round checklist

Round 2 (2026-12-14).

Checklist:
- [ ] Log (first round): its path in the report; new or resumed, and what was outdated
- [ ] Problem (first round): confirmed by the user (the line in *Problem*)
- [ ] Scope: split, widened or unchanged
- [ ] Requirements: new or changed ones, each a need (no mechanism) with reason, source, priority and verified
- [ ] Replaced requirements: new IDs, old rows moved; options re-checked from the old matrix column
- [ ] Written requirements: evidence found for each (commit, decision log)
- [ ] Deciding unverified requirements: asked this round, or assumptions after "can't answer"
- [ ] Options: added, by the categories of Phase 3
- [ ] Searches: recorded in the round's entry; or "no web search", said in the report
- [ ] Deciding claims: cross-checked against a second source, or marked unverified
- [ ] Matrix: updated
- [ ] Rejection records: one per trailing or not applicable option (scenario, best variant, leader's cells compared)
- [ ] Harms: scenarios for the leading option
- [ ] Reversibility: every option rated; one-way means extra stress-testing, said in the report
- [ ] Draft and stress test: of the leading option; the draft's path in the report
- [ ] Bias check: findings in the log and the report; or "not independent"
- [ ] Rejection check: findings in the log and the report; verdicts corrected
- [ ] Ranking change: recorded
- [ ] Report: what changed, recommendation, runner-up, must rejections, the checks' findings
- [ ] Questions: deciding unverified ones first, ordered by ranking impact, through the question tool, remarks last
- [ ] Pushback: if the user picked a worse option, asked what makes it better

## Rounds

- Round 2 (2026-12-14): matrix re-scored with D8b, D13 (verified), D9, D10, D14 (new, must) and even scoring
  rules; F3 drafted. `frontier.py`: O1 and O3 (level), K8, F3, K3, F1, H3, H2, K5 on the frontier; O2 dominated by
  K8, K4 by O1; K6 and F8 not applicable (D14).

- After round 1's first answers (2026-12-14): D8 replaced by D8b (the no-special-case clause is not a must), so O2, F1
  and K8 are no longer not applicable; D13 verified with its meaning; D12 reaches the gRPC handlers, protos, client
  and panel, so the problem is being widened and re-confirmed; the user wants the Pareto frontier of options as an
  overview for a later discussion, not a single decision, and a draft of F3 either way.

- Round 1 (2026-12-14): 90 options from four generators, two of the researcher's, two from the bias check. After the
  checks: O3 (O1's device interface, private until a second repo needs it), O1, F3 and K6 are level on the
  requirements; O3 is ahead on reversibility, a tie-break. O2, F1 and K8 alone are not applicable on D8 as the
  researcher reads its clause, which is put to the user.
