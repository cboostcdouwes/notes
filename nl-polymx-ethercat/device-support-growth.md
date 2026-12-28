# Device support growth: what has to change when a machine needs a device the server doesn't know

> 2026-12-16: notes this log names were moved to `old/` (proposals, review sheets, diagrams, spikes, earlier
> trials, the discovery reports). The log's paths are as they were written; a path that no longer resolves is
> under `old/`.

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
  and the client when a device has a capability outside the closed kinds (D7's known gap). The generated options that
  wait for it are marked *other decision* in *Options* (K7, H5, F5, J2, J4, J7, K2, K13 and others). The loop of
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
| D13 | The shared core is small enough to be reviewable, has few reasons to change, lets its bugs be worked out once, and leaves little to re-test | The user's words (2026-12-14): "A combination: reviewable, few reasons to change, the bugs can be worked out of the core once, and there is little to re-test." | user, 2026-12-14 ("try to keep the shared core extremely small"; meaning given in round 1) The core counts "All shared period code" (user, round 2) | should | yes (2026-12-14) |
| D14b | A wiring change (which signal sits on which channel, a signal's name) is a change to the machine file only, without a rebuild of the server. Which device sits at which ring position may be fixed when the server is built | "The wiring could be changed on site (possibly to fix a defect or something similar), the ring positions could be left static if that helps" (user, round 2) | user, round 2; replaces D14 (old row in the rounds file) | must | yes (2026-12-14) |
| D17 | Device code holds only what operating its hardware and serving the protection rules needs. What a target is called, how it is grouped and how it is presented otherwise is not visible to device code | "That smells like improper separation of concerns" (user, on a driver seeing signal names). What breaks, in the researcher's reading: a generic driver that can see a machine's names can come to depend on them (D2) | user, 2026-12-14, on the walkthrough of the spike: "All abstraction that is unnecessary for the proper operation of the hardware with the guards should go into the binder." The binder is a mechanism and is in *Options* as A4 | not stated | no. Open how far it reaches: names and groups only, or also the port's kinds and value types inside device code (open question 12). Not scored in the matrix yet |
| D18 | No design of the seam rules out a later model of the machine between the simulated devices: a plant step inside the simulated exchange, physics, a shared world with the robot | The user parked simulation beyond the devices as a future extension point | reported by the session "Simulated bus digital twin feasibility" as the user's decision of 2026-12-15, and recorded so in `TODO.md` (the entry "Parked 2026-12-15"); the user's own words are not known in this log. State: the split proposal's open question 14 | a constraint ("must not rule it out") | no: not heard from the user here. Not scored. Not checked per design; in the spike and the redraft a simulated device has no field-side interface a plant step could read or write (`sim.rs`, `SimDevice`), and nothing there prevents adding one |
| D16 | A machine's own repo adds support for a device without a release of the generic part | Not needed as far as the user sees now | user, round 2: "I'm unsure of the implications of the choice. My gut feeling is that it's fine for the generic repo to hold all device drivers, possibly in a separate crate or a crate per manufacturer." | won't for now | no (a gut feeling; implications explained after the answer) |
| D15 | The simulated devices can be driven by a simulation of the whole machine (a digital twin) | "it would be nice for the simulated drivers to be able to talk to a digital twin of sorts, some kind of simulation program of the full machine" | user, round 1: "This may be separate from this decision" | won't for now; comes back with a decision on machine simulation. The design should not block it: whatever sets a simulated device's inputs from a test must be reachable from another program | yes (2026-12-14) |
| D11 | Runtime-loadable drivers | No machine needs them | `generic-polymx-split.md` W1 (assumption) | won't | no |
| D19 | A machine's own repo adds a new kind of target without a change to the shared port | Not needed | user, 2026-12-21: "A machine does not have to add a target", in answer to "Must a machine's own repository be able to add a new kind of target without a change to the shared port?" | won't | yes (2026-12-21) |

## Options

Rows O1 and O2 are the researcher's; F, H, J and K rows come from the four discovery reports in
`device-support-growth.discovery/` (round 1), one row per generated option. A merged row names the row it joins and
why. Rows marked *other decision* are not judged here; see *Related decisions*.

| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| O1 | **The user's proposal (2026-12-14) in its best form:** a core that stops changing, with extension points for drivers and guards. Worked out: an open device interface. A device crate supplies a factory (models it supports, its own config table, the targets it declares) and a device object the period calls at decode, apply and encode, plus `startup` at the ring's state-machine moments. The period loop and the startup name no model and never match on a value or a target's kind. Guards keep the existing `Rule` interface, whose typed handles are per kind (`rules.rs:94-126`, `:195-232`), so a new kind still adds to the rule interface. Each server binary lists the factories it links. Draft: `device-support-growth.draft/` | D1, D2, D3, D7 as decided, D10. D8 and D4 only as far as the draft goes: five skeleton devices ran through one seam; no real driver, no rules | Every device repeats the check that a value is of a kind it takes (D9 ~). One line per device in a binary's list (D12 ~). The core still holds rules, outcomes, forces and the machine loader (D13 ~). A device needing a new startup moment or a new way to report is a core change, and a new value variant is an edit in the port crate (the same kind of rare growth as H2's helper calls and K3's plan steps). D6 rests on tests and review. Simulated devices need the same kind of seam (today `sim.rs` builds them from `Model`). A device that rejoins needs startup writes while the cycle runs, which this interface does not have yet | frontier, level with O3 in the cells; its publication serves D16, a won't for now |
| O2 | **Do nothing:** drivers stay variants of one enum in the realtime crate, as in the prototype (hand-written match arms per device). Its best form, one trait with the enum as the only line per device as 0.0.5 has with `enum_dispatch`, is O3 | D2, D4, D5, D7, D10; no work | Every device is a variant and match arms in shared code (D1, D12, D13) | dominated by O1 since the spike (D1, D12, D13; D8b by the rule); it was on the frontier through D5 alone |
| O3 | **Staged (from the bias check, round 1):** O1's device interface, kept private to the realtime crate for now. The real drivers are ported onto it as a closed set: one trait, and one line per device in the server binary's list, as in O1. The interface is published for other repos when a second machine or repo needs it. The user's leaning (round 2): the generic repo holds all device drivers, in a separate crate or a crate per manufacturer; that is this row with device crates inside the generic repo | As O1 on D1, D2, D4, D7, D8, D10. D3 as M4 words it (the generic and the machine parts can move apart; a device driver holds device knowledge, not machine knowledge). The interface can still change, compiler-checked, after real drivers have shown what it lacks | As O1, and: a machine repo can't bring a device of its own until the interface is published | frontier, level with O1 in the cells; fits the user's leaning (D16 a won't for now) and keeps the interface correctable, which no requirement scores |
| O4 | **Core generic over the device set (from the bias check, round 1):** `Cycle<D: Device>` with the set declared by the binary, static calls, no registry. Merged into O1: the same interface and the same cells; static or dynamic calls is a detail no requirement separates | as O1 | as O1 | as O1 | merged into O1 |
| F1 | Devices as data: one interpreter in the core, a description file per model | D9 and D12 (a file per model), D13 for the loop itself | Behaviour that is not a mapping (drive phase machines, a layout read from the device, sensors behind ports) becomes a built-in behaviour of the interpreter: a case in shared code per such device (D8, D1) | frontier with unknowns (D8b ?); same cells as H3 |
| F2 | Self-registering driver unit behind a fixed cycle interface. Merged into O1: the same interface; its link-time registry is K9 | as O1 | as O1 | as O1 | merged into O1 |
| F3 | Device-blind core: image exchange plus port-mapped modules | D1 (the core knows no device and no kind), D13 for the blind layer itself | Drafted in round 2 (`src/blind_core.rs`, `src/parts.rs`). A command, its refusal, a kind and a rule's override exist only as conventions between parts (D7 ~). The per-machine list of parts and of client-writable points was code in the draft; in a machine file it needs a registry and a wiring section (D14 ~). What the proposal defines as the server's contract (named targets, command outcomes, rules that have the last word) is outside the core, in parts every machine would still run | dominated by O1 (D4, D7, D14b): D13 counts all shared period code (user, round 2). Drafted in round 2 |
| F4 | Drivers and clients generated from the device descriptions | D9 (vendor file as the source), D12 | A generator to write and keep; vendor files have errors, so an annotation file carries corrections; a layout known only at run time and the drives' behaviour are written by hand in the device crate. `library-replacement.md:127` found the ESI crate unmaintained | cheap: it stays inside device crates | add-on: a way to write a device crate under any seam, not a seam; no decision needed now |
| F5 | Capabilities as versioned feature definitions, kinds stay closed per feature | | | | other decision: kinds for a capability no kind covers (open child) |
| F6 | Device code off the cycle thread, on a deadline-watched copy of the image. Merged into K5: device code off the cycle thread with a deadline | as K5 | as K5 | as K5 | merged into K5 |
| F7 | Device tree with connectors: a gateway device is a bus for its children. Merged into K4: the same tree, from the field's practice | as K4 | as K4 | as K4 | merged into K4 |
| F8 | No shared loop: each machine owns its period, the generic part is a toolkit | D1 and D13 by removing their subject: no loop is shared. D12 | Every machine carries and tests its own period: the order of the steps, rule evaluation when the exchange fails, command outcomes. Unless the toolkit provides the loop as a part, which is then the shared code again in a smaller form (the F report's own cost line). Not drafted (D8 ?) | dominated by O1 (D4, D13) |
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
| H2 | Device support as a verified, bounded program run by a fixed interpreter | D6 by construction, D12. D9 and D10 depend on the language chosen | A language, a verifier and an interpreter become the core (D13). The helper-call set grows with devices, as O1's moments do. Startup logic needs host code anyway (D8 ?). Device authors lose Rust's types and debugger in the period. D6 is wanted only at low cost | frontier with unknowns (D8b, D9, D10 ?): trades D13 for D6 and D12 |
| H3 | Descriptor-interpreting class engines: per-model data, no per-model code. One engine per kind reads a descriptor per model; a model that deviates gets an entry in a quirks table; a descriptor can be built at run time from what the device reports | D9, D12 (a descriptor per model); D7 (one engine per kind gives one client behaviour); the layout-read device and the sensors behind ports fit as descriptors | Whether one axis engine covers both drives is not known (D8 ?): `library-replacement.md:134` says the drivers "encode hardware-specific behavior that no library knows". A quirk entry per drive is a case for that device in code all devices of the kind share. The engine question is the open child *shared axis logic* | frontier with unknowns (D8b ?); same cells as F1; its engine part belongs to the child decision |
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
| K3 | Entries and plans: device code binds object entries and declares startup as data | D9 (layouts come from the device, no byte offsets in device code); startup as data can be logged, served as diagnostics and run again when a device rejoins | About 300 lines of entry-table code and a plan interpreter move into the core (D13). The plan's step list grows with devices, as O1's moments do. Not verified that every device on the current ring answers the assignment objects (D8 ?) | as a seam dominated by O1 (D13); as a library an add-on to O1 or O3, no decision needed |
| K4 | Devices behind devices: a ring position can carry slots with drivers of their own | D8 for devices behind devices and several axes per device, with the master's code naming no sensor model | A second level in the core's machine file, ring check, description and simulation (D13). The draft met the same two shapes without it: the IO-Link master keeps its own sensor registry and a drive declares several targets | dominated by O1 (D13) |
| K5 | Codec on the cycle thread, sequencer beside it | D6 by structure: a stalled or panicking sequencer costs its own device; the codec stays on the cycle thread. D1 | A second thread and a wait-free hand-over per device, miss accounting, and "Applied" needing the sequencer's acknowledgement, all in the core (D13). Tests need the sequencer steppable inline. D6 is wanted only at low cost | frontier through D6 alone, with D8b unknown: trades D13 for part of D6 |
| K6 | The machine is a Rust type: the ring is composed at build time | D1, D9, D12 (no registry, no list, no dynamic call); typed commands per device. D7 as decided, when devices implement shared kind traits for the wire form | A change to a machine's ring is a rebuild. The gRPC part is not generic over the machine, so each device's command and state types need a wire form (shared kind traits). The generic binary keeps only built-in terminals. Not drafted (D8 ?) | back after D14b (round 2's answers), in the variant with the ring as a type and the wiring read from the machine file: level with O1 on every known cell, D9 unknown. Not drafted, not independently checked |
| K7 | A kind is a vertical slice with its own lane through port, protocol and client | | | | other decision: kinds for a capability no kind covers (open child) |
| K8 | Make a core change safe instead of rare: conformance kit, recordings, pinned core | D1's reason (risk and cost of a core change for other machines): each machine builds against the core version it was checked with; a conformance kit and recordings make a core change cheap to check. D6 by test | D1 as worded is not met (changes don't get rarer) and D12 not at all. Several core versions are in the field; recordings need a recorder and upkeep | add-on to any seam (round 2's rejection check): the kit and the pin work under every row. With O2 it is "make a core change safe instead of rare" |
| K9 | Link-time self-registration: each driver file submits itself to a distributed slice, so no shared list exists (`linkme`; the LinuxCNC driver's `ADD_TYPES`). | As O1, without the one list line that two device branches both edit. Variants: a linker-collected slice (`linkme`), or a build script that scans a drivers directory (H19) | A dependency with a linker mechanism (reported linker breakages; a crate linked only for its registration can be dropped), or a build script. The order of devices in the list is undefined. A machine's binary still names its device crates as dependencies | cheap | add-on to O1: open, question 3 |
| K10 | One data-driven terminal driver: simple terminals become profile rows with a bit and word layout (`N/library-replacement.md:132-136`; the generic slave types fo | Simple terminals become rows; a new terminal model is data. In the draft as `devices/terminal.rs`, an ordinary device under O1 | One generic device to write; rows of one table are a small shared list (one file per profile avoids it) | cheap | add-on to O1: taken into the draft |
| K11 | Drivers and rules as one "part" trait: the core is exchange plus ordered parts over images and a shared table of values.. Merged into F3: drivers and rules as one part over images and a value table | as F3 | as F3 | as F3 | merged into F3 |
| K12 | Capability lookup by type (`device.get::<dyn Axis>()`) in place of one `as_<kind>` method per kind on the enum (`subdevice.rs:186-211`).. Merged into O1: only relevant to 0.0.5's `as_<kind>` methods, which the interface removes | as O1 | as O1 | as O1 | merged into O1 |
| K13 | Schemas composed from closed primitives: a target is a record of bool, integer, float and enum fields with typed commands; the port carries generic records and  | | | | other decision: kinds for a capability no kind covers (open child) |
| K14 | One CiA 402 axis core with a quirk table per drive, shared by the iX7NH and the ECOMODUL. | One axis state machine for both drives | `library-replacement.md:134`: the iX7NH and EL6224 drivers "encode hardware-specific behavior that no library knows". It is about what device crates share with each other, not about the seam |  | other decision: shared axis logic (open child) |
| K15 | Generate profiles and entry tables from vendor files (ESI, IODD) at build time (`N/layered-refactor.md:181-188`).. Merged into F4: the same generator | as F4 | as F4 | as F4 | merged into F4 |
| K16 | Time budget and quarantine per device: the core times each device's step, catches a panic, skips that device and drives its fallback. | The cheap part of D6: the core times each device's calls and names the device that overran; a panic in a device is caught and that device is taken out | Two clock reads per device per period. A long loop is detected, not cut off. After a caught panic the device's state can't be trusted, so it needs a defined safe output and stays out until restart | cheap | add-on to O1: open, later round |
| A1 | Allocation counter in the simulated run (from round 2's checks): a counting global allocator fails a test when a period allocates. The prototype has `tests/no_alloc.rs`; the drafts use one | The allocation part of D6 by test, on every platform (D10) | Catches allocation only, not a lock or a long loop | cheap | add-on to any seam; exists in the prototype |
| P1 | Process (from round 2's bias check): short-lived device branches, merged to the main line before the next device branch starts from it | D12's reason without a design change: fewer and smaller meetings in shared files | Needs a main line that half-finished device work can live on (a feature flag or an unlisted device). Not measured; the check counted `feature/beckhoff-ek1960` merged into the deploy branch at least four times | cheap | add-on to any seam: open |
| A2 | The device interface in a crate of its own (from the spike and the bias check after it): device crates depend on it and on the port, not on the realtime crate | Keeps a device crate from depending on the crate that can pull in EtherCrab; a smaller thing to review when the interface changes | One more crate; the simulated ring's device trait has to move with it | cheap | add-on to O1, O3, K4, K6; not built |
| A3 | Rule handles that come with a kind (from the bias check after the spike): the crate that defines a kind of target supplies the rules' handle and view for it | A new kind then needs no edit of the rule interface (misfit 6); belongs with the kinds child decision | The port's value type is still edited per kind unless that child decides otherwise | costly | add-on, open with the kinds child; not drafted |
| A4 | **The user's proposal (2026-12-14):** the binder takes everything a factory doesn't need for the hardware. A factory gets, per signal, only the device's own keys and returns what the channel is (kind, initial value, range, unit); the binder holds the name and the group, makes the target and prefixes error texts | D17 for names and groups; D2 | A cross-reference between a device's table and one of its signals (the EK1960's stop trigger) becomes a key on the signal. Does not cover the port's kinds and value types in device code | cheap | not judged yet; add-on to O1, O3, K4, K6; drafted with U1 (*The redraft*) |
| U1 | One binding seam for devices and rules (researcher, 2026-12-14, after the user's "some parts could become unified"): one registry of kinds by name, one binder that both declares targets and resolves them by name, one call for a command to a target whoever owns it (a rule's held guard today has a path of its own: `Binding::Guard`, `Rule::may_apply`) | D13 (two registries, two binders and two command paths become one each); D17 (one place that knows names) | A device and a rule keep different calls in the period (a device has a process image and a start-up, a rule reads other parts' targets). Not F3: kinds, outcomes and the rules' precedence stay in the core | costly | not judged yet; variant of O1, O3; drafted (*The redraft*) |
| U2 | Conditions as targets, events as changes of targets (researcher, 2026-12-14): a device's fault is a digital target it declares at binding; the port reports a change of any target | Removes `raise` and `clear` and the condition codes (misfits 4, 5); a rule can read a device's fault; change notification, which the port lacks (*Lost function*), comes by the same means | A target no signal of the machine file names needs a naming rule; the event queue's size with many changing targets; the bus's and the rules' own conditions need a home. **The user (2026-12-14):** "The proposal has an events queue, couldn't that be used to pass watched change events?" It can: a change event is droppable as a condition is (the state buffer holds the current value, `events_lost` says when to read it again), outcomes keep their reserved slots. A value that changes every period (a position in a move, a distance) must not be watched or the queue fills. Open: whether the watched set is fixed by kind or chosen by a client | one-way once clients use it (port and wire form) | not judged yet; variant of O1, O3; drafted with the watched set fixed by kind (*The redraft*) |
| U3 | A command is a set of writes taken in one period or not at all (researcher, 2026-12-14) | Misfit 7: the light lift's both-or-neither move, a masked write of several outputs | One outcome per set; admission across several devices. The set has to be put to the rules' `admit` as a whole: today each command is admitted on its own (`device-support-growth.redraft/crates/ethercat-realtime/src/cycle.rs:522`), so a client-held guard can refuse one write of a pair and admit the other (from another session's collection, 2026-12-15; the line checked by the researcher). The guard need not be applied when the pair is sent: if the two writes land in different periods, a guard applied in between passes its apply condition (the second target is still at rest) and then refuses the second write (flipper interlock chat, 2026-12-15) | costly | not judged yet; add-on |
| S1 | A device does not declare its image sizes: it gets the sizes the ring granted before SAFE-OP and refuses the start there if it can't work with them (researcher, 2026-12-14) | Removes `Device::image_sizes` and the cycle's comparison, which two devices switch off for themselves (misfit 1) | The check moves into every device | cheap | not judged yet; add-on to O1, O3, K4, K6; drafted (*The redraft*) |
| S2 | Simulated devices out of the device factory, in a registry of their own (researcher, 2026-12-14) | Removes `Factory::simulated` and misfit 3; D9's "written from the manual, not from its driver" becomes a separate place | A second list per test or binary. **The user (2026-12-14):** "The simulated devices should probably be buit in the test, as mainly the full integration test would use simulated devices." So no registry: whoever wants a simulated ring builds it (`SimBus::with_ring` exists). The ring is then stated twice per test (machine file, list of simulated devices), and a simulated device no longer takes the device's table from the machine file. Checked against the spike: the simulated devices are used by the tests of every device crate, not mainly by the whole-machine test, and the proposal has a simulated server for the Python end-to-end tests (`ethercat-server-split-architecture-proposal.md:616`), which needs the same list from the machine's crate | cheap | not judged yet; add-on; drafted in the user's form (*The redraft*) |
| S3 | Flat points instead of composite kinds (researcher, 2026-12-14, for the user's "simplified in some radical or tangential ways"): the port carries scalars (a level, an integer, an enumerated state); an axis is a named group of points and a move is a set of writes (U3) | No port edit per device family, which the spike needed for every family (D7 item of *The spike*); rule handles shrink to the scalar types (misfit 6) | Reopens the closed-kinds decision of 2026-11-11 (D7): what an axis is moves from a Rust type to a schema or a convention, and client typing has to come from that schema | one-way (port, wire form, clients) | not judged yet; belongs to the kinds child decision |
| A5 | **The user's proposal (2026-12-15):** drivers for devices behind a terminal (IO-Link, serial) as a layer at the non-realtime end ("Could they become an abstraction layer at the non-realtime end?"). The terminal's own driver stays on the cycle (image, handshake); what the bytes mean runs past the port and publishes ordinary targets | A serial device's protocol (framing, polling, timeouts across many periods) and IO-Link parameter and event access need no period code and may block and allocate; no realtime edit per such device (D1, D6) | The port has no channel that carries bytes in order without loss (state keeps the latest value, events are dropped when full, a command carries one value): a stream channel is a port edit, made once. A value decoded past the port reaches no rule in its period (D4) and is stamped by nobody on the cycle; IO-Link cyclic data is a fixed block in the master's image and costs a few lines to decode on the cycle. A second place and a second interface for drivers. Near K5, but past the port, so the cycle's threading stays. Collected from the user's other chats by another session (2026-12-15), none put to the user: the master's start-up needs the sensor's profile (device id, vendor id, cycle time, process-data lengths) wherever the decode runs, so the sensor's entry stays in the machine file (a simulation bridge keyed on machine-file names would read it there too; that keying is proposed in the split proposal's question 14, not settled); a simulated terminal has to include what is behind its ports (the redraft's simulated EL6224 already takes its simulated sensors); the proposal's *Later expansion* reads as a serial device's protocol in the realtime driver, which this changes; a value only the layer has reaches a rule only through a target the layer writes, and a rule in the redraft owns only a held guard and a condition, so a number has no such target | costly (a port channel, a second driver interface) | **not taken** for IO-Link sensors (the user, 2026-12-17: their drivers stay on the realtime end, as in `split-architecture.draft/`); serial devices not judged; add-on to any seam; the proposal's *Later expansion* of *IO-Link sensors* notes the split; the layer it would live in is `composition-layer.md` (another session's note, 2026-12-15) |
| A6 | **The user's proposal (2026-12-16):** "The guards would become generic functions that run in the realtime part, with the user-defined guards becoming virtual outputs and conditions becoming virtual inputs." Read by the researcher as: a guard's client-facing ends are ordinary targets (a held guard a digital output no terminal backs, a condition a digital input no terminal backs) and the kinds `HeldGuard` and `Condition` leave the port. Not confirmed: whether "user-defined" means client-held, and whether "generic" means a fixed set of guard functions in the generic part | D13 (two kinds fewer in the port; a guard reads a condition or a held guard with the binder's `input` and `output`; `may_apply` folds into `admit`); a held number (a threshold, a value from a layer above the port) gets a target, which A5's note says a rule lacks; a wait on a condition is a watch on an input | Close to the redraft, where both are already targets of kinds of their own (`ethercat-port/src/types.rs`, `TargetKind`). The core still has to know which targets no exchange carries: they are never stale (`TargetKind::own_state`, used in `cycle.rs`), so the fact moves from the kind to a mark on the target. A client can no longer tell a guard's switch from a wired output, or a fault from a wired input, by kind: the description needs that mark too. The holder stays in the front end (proposal, *Client-held guards*) | one-way once clients use it (port and wire form) | not judged yet; variant of U2. **Widened by the user (2026-12-16):** ""guards" are no longer just for machine protection, but instead for any behavior that must run in the realtime subsystem"; what that does to the order of the period (a protective one has the last word) is not worked out. Not for the layer's cases: reported by the chat that owns `composition-layer.md` as the user's words of 2026-12-16 in that chat, "This would not apply to the composition layer, disregard it for now" (not heard here). **The user (2026-12-16):** the name is "function block"; "The function blocks and virtual in- and outputs would be specified in the main of the machine repo's server crate"; their numbers too: "For now they would be specified as code only". **The user (2026-12-16):** holder tracking is dropped; a client-held guard is a virtual output that a function block reads, written by one client by arrangement ("the actual startup and orchestration of the machine will ensure there is only one process for every client"). Changes the split proposal's Q8 ("only the holder releases") and its *Client-held guards*, which are not edited here |
| K17 | Sandboxed drivers with metered execution (WebAssembly with fuel). Unlikely: latency and tooling.. Merged into H2: the same, as WebAssembly | as H2 | as H2 | as H2 | merged into H2 |
| K18 | A process per device group, joined to the cycle by shared-memory images (the proposal's "two processes" alternative, moved down a level). Unlikely.. Merged into K5: the same with a process per device group | as K5 | as K5 | as K5 | merged into K5 |
| K19 | Take an existing realtime device layer (LinuxCNC's, or ros2_control with its EtherCAT driver) and keep only port, gRPC and client. Unlikely: D5 and a kernel-mod. Merged into F19: the same | as F19 | as F19 | as F19 | merged into F19 |
| K20 | Vendored core: each machine copies the core's source at a version, so nothing is shared at run time. Unlikely: drift against D2.. Merged into F14: the pin by copying the source | as F14 | as F14 | as F14 | merged into F14 |
| K21 | A purchasing rule: only devices that fit an existing kind or standard profile are bought, so new shapes don't arrive. | No new shape, no core change | The current machine's devices are already bought and need support (D8). The user expects future machines with capabilities nobody can name (2026-12-14) | cheap | not a design of the seam: the current machine's devices are bought (D8b); a purchasing preference is the user's to add |
| K22 | A rate per device: a device declares the period it needs (the ECOMODUL, known limit 1) instead of the core's one period changing for it. | | | | out of scope: the machine keeps one period (proposal Q4, user, 2026-11-11) |
| K23 | Diagnostics owned by the driver: SDO read list, code texts and capability names are data the driver publishes, which empties `ethercat.rs:380-480`, `diagnostic_. Merged into O1: diagnostics as data the device publishes is one more default method | as O1 | as O1 | as O1 | merged into O1 |
| K24 | A table of optional phase functions per device (init, read, write, reinit) instead of a trait, so a new moment is a new optional column.. Merged into O1: optional phase functions are the interface's default method bodies | as O1 | as O1 | as O1 | merged into O1 |

## Matrix

One row per design of the seam. Add-ons combine with any row and are not rows: K8 (conformance kit, recordings),
F14 (version pin), K9, K10, K16, H16, A1, A2, A3, A4, P1, F4, and K3 as a library. D11 and D15 are won'ts and have no column.
Scoring rules, the same for every row; made even after round 2's checks:
- D1: ✓ where a device of any class is added outside the code the period runs through, and that code is edited only
  for a new startup operation, moment or master feature; ~ where it is also edited per device class, or for a new
  kind of target or a new rule of the cycle that a class brings; ✗ per model. Since the spike every row that keeps
  the contract and the closed kinds in shared code has ~: four device families brought four port edits, a rule of
  the cycle, an interface method and a rule handle, and left a list of edits still owed (*Where the interface did
  not fit*). What F1 and H3 edit on top of that (behaviour per class in the interpreter or engine) no longer shows
  in this column; it shows in D13 and in their last cell.
- D4: ✓ where the prototype's rule step stays as it is (its tests cover it), ~ where rules move elsewhere.
- D5: ✓ only where simulated devices plug in below the real device code in a form that ran; an open design whose
  seam for them is not designed or did not run has ~.
- D6 counts what the design prevents by construction: ✓ for all device code, ~ for part of it, ✗ where only tests and
  review stand in the way. Tests (A1, K8's kit, H16, K16) can be added to every row and score nothing here. What
  prevention costs shows in D13.
- D8b: ✓ where the driver logic of every device of the current machine ran in the split form, at least on a
  simulated ring; hardware is then a known gap, named in the row. ~ where a device is ordinary Rust code with the
  startup and image access under which the five shapes ran as skeletons, or where part of the real devices run; ?
  where device behaviour has to fit a format, an engine, a language or a thread split nothing has tried. What the
  port can't carry (see the spike's *Lost function*) is the same for every row and scores nothing here.
- D9: ~ where a target's kind is stated where the device declares it and again where it matches the value (designs
  with device code in Rust against the port's values), or a model's facts sit in several match arms; ✓ where a
  model is one file of data or the kind is in a type.
- D12, for the server only (the problem's scope): ✓ no shared edit for any device; ~ one shared line, or a shared
  edit for some device classes; ✗ shared arms per device.
- D13 against O1's core, counting everything every machine's period runs through (the user's reading, round 2): ✓ smaller with fewer reasons to
  change; ~ about the same; ✗ adds mechanism to it, changes per device or class, or is not shared.

| Option | D1 | D2 | D3 | D4 | D5 | D6 | D7 | D8b | D9 | D10 | D12 | D13 | D14b | ✗ or ~ |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| *priority, verified* | should, yes | must, yes | must, yes | must, yes | must, yes | could, yes | should, no | must, yes | should, yes | could, yes | should, yes | should, yes | must, yes | |
| O1 | ~ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ | ✓ | ~ | ✓ | ~ | ~ | ✓ | ✓ D5, D8b from the spike: simulated ring only, never on hardware, simulated devices partly assumed; ~ D1 since the spike (see the rule); ~ D12: one line per device family in a binary's list; D13 is the baseline |
| O3 | ~ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ | ✓ | ~ | ✓ | ~ | ~ | ✓ | as O1, the same code: in its best form the device list sits in the server binary; the interface is not published |
| O2 | ✗ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ | ~ | ~ | ✓ | ✗ | ✗ | ✓ | ~ D8b: five terminal models run in the prototype (`model.rs:8-14`), the drives, the safety PLC and the IO-Link master don't; 0.0.5 runs every device in a closed set, unsplit and with stand-in simulation |
| K4 | ~ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ | ✓ | ~ | ✓ | ~ | ✗ | ✓ | as O1, the spike's code with a device tree added to the core, which no device of the machine needed |
| K3 | ~ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ~ | ~ | ✓ | ~ | ✗ | ✓ | as a seam. ~ D8b with a static entry table for a device that doesn't answer the assignment reads; ~ D9: its device code keeps the value match |
| F1 | ~ | ✓ | ✓ | ✓ | ~ | ~ | ✓ | ? | ✓ | ✓ | ~ | ✗ | ✓ | ~ D1, D12 and ✗ D13: the interpreter is edited for each class that is not a mapping, and those are the devices whose branches met; ~ D6: a device that is only data can't misbehave |
| H3 | ~ | ✓ | ✓ | ✓ | ~ | ~ | ✓ | ? | ✓ | ✓ | ~ | ✗ | ✓ | as F1, with an engine per kind where F1 has an interpreter; ? D8b: one axis engine for both drives |
| H2 | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ? | ? | ? | ✓ | ✗ | ✓ | ✗ D13: a language, a verifier and an interpreter in the core; ? D9, D10: depend on the language chosen |
| K5 | ~ | ✓ | ✓ | ✓ | ~ | ~ | ✓ | ? | ~ | ✓ | ~ | ✗ | ✓ | ~ D6: the sequencer is contained, the codec stays on the cycle thread; ✗ D13: a second thread and a hand-over in the core |
| F3 | ~ | ✓ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ✓ | ~ | ~ | ~ | ~ D13 with the standard parts every machine runs counted (✓ for the blind layer alone); ~ D4, D7, D14b: see its record |
| F8 | ~ | ✓ | ✓ | ~ | ~ | ✗ | ✓ | ~ | ~ | ✓ | ~ | ✗ | ✓ | a loop per machine; D14b allows its device list in code. ~ D12: two devices of one machine meet in that machine's loop; ✗ D13: not shared |
| K6 | ~ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ✓ | ? | ✓ | ~ | ~ | ✓ | its device side is the spike's, so D8b is ✓ as O1's; its ring type did not run, so D5 stays ~. Variant: the ring is a type per machine binary, the wiring is read from the machine file. ? D9: whether a kind stays stated once when targets are wired by name from a file is not known; ~ D12: two devices of one machine each add a line to that machine's ring type, as O1's list line |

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

`frontier.py` on the matrix, 2026-12-14, after round 2's checks made the scoring even: 12 designs, 7 on the
frontier, 4 dominated, 1 not applicable. After round 2's answers (D14 replaced by D14b): 8 on the frontier, 4
dominated, none not applicable. After the spike and the checks on it (*Independent checks (after the spike)*): 7 on the frontier, 5
dominated; the table below is in that state. Before the checks it gave 9, 2 and 2 of 13; what moved is in *Independent
checks (round 2)*.

| Design | Verdict | What it trades |
|---|---|---|
| O1, O3 | frontier, level with each other | No device knowledge in the loop, the contract stays in the core. ~ on D1, D9, D12, D13; ✗ on D6. The one design whose form ran with every device of the machine (simulated ring) |
| O2 | dominated by O1 (D1, D12, D13; D8b by the rule) since the spike | The prototype as it is. It was on the frontier through D5 alone; the spike gave the open interface a seam for simulated devices that ran. Its best variant (one enum line per model in the realtime crate) is dominated on D1 and D13. With the pin (F14) and the kit (K8) it is "make a core change safe instead of rare" |
| F1, H3 | frontier, same cells, D8b unknown | A model is a file (D9 ✓) and a device that is only data can't misbehave (D6 ~), for an interpreter or engines in the core that are edited per device class (D1 ~, D13 ✗) |
| H2 | frontier, with D8b, D9, D10 unknown | Device mistakes prevented for all device code (D6 ✓) and no shared edit (D12 ✓), for a language, a verifier and an interpreter in the core (D13 ✗) |
| K5 | frontier through D6 alone, D8b unknown | Part of the device code contained (D6 ~) for a second thread and a hand-over in the core (D13 ✗) |
| F3 | dominated by O1 (D4, D7, D14b) | D13 counts all shared period code (user, round 2): see its record |
| K3 | dominated by O1 (D5, D8b, D13) as a seam | An add-on as a library beside O1 or O3 |
| K4 | dominated by O1 (D13) | The same interface with a device tree added to the core |
| F8 | dominated by O1 (D4, D5, D8b, D13) | A loop per machine |
| K6 | frontier through its unknown D9 alone | The ring as a type per machine binary, wiring from the machine file: no registry and no dynamic call, for a rebuild per ring change, which D14b allows. Its device side is the spike's (D8b ✓); its ring type is not drafted, so D5 stays ~ where O1 has ✓ |

How firm the frontier is:
- The spike moved D5 and D8b to ✓ for O1 and O3 (and for K4, which is their code plus a tree; D8b for K6, whose
  device side is theirs). Those ✓ rest on a simulated ring, on simulated devices that are partly assumptions and
  were not written from manuals for three of the four families, and on three ports the researcher checked by
  their tests and diffs, not line by line. D5's reason is testing without the rig, and a simulated device written
  beside its driver tests less than one written from the manual. O2 fell off the frontier, and K6 now stays only
  through its unknown D9.
- The spike also moved D1 down, for every row but O2: no design on the table adds a device class without an edit of
  shared code when the class brings a new kind of target, and this machine's classes each did. D1 no longer
  separates the interface designs from the data-driven ones; the frontier's members did not change with it.
- The lists in the seam grow: the moments, the start-up operations, and since the spike a method for commands
  during a bus failure; five of the misfits ask for another addition.
- Two places rest on few cells. K5 is there through D6 alone, and H2 through D6 and D12; D6 is a could
  that the user wants only at low cost, and both pay for it with D13 ✗.
- Two verdicts turned on a reading the user settled in round 2: D13 counts all shared period code, so F3 stays
  dominated; D14's reason is wiring changed on site and the ring may be static, so K6 is no longer ruled out.
- K6's return is scored from its description after that answer and was not put to an independent check.
- F1, H3, H2 and K5 have unknown cells: nothing ran for them.
- O1 against O3: no requirement separates them. The candidate is "a machine repo brings a device of its own without
  a release of the generic part". The notes read M4 both ways: the proposal's limit 11
  (`ethercat-server-split-architecture-proposal.md:749`) and `capability-set-options.md:72` tie it to M4, while
  `generic-polymx-split.md:66` puts one driver per model in the generic part. With it as a requirement O1 is ahead;
  without it O3 is ahead on reversibility, which no requirement covers either. The user's answer (round 2): unsure of
  the implications, "My gut feeling is that it's fine for the generic repo to hold all device drivers, possibly in a
  separate crate or a crate per manufacturer". Recorded as D16, a won't for now: nothing asks for O1's publication
  yet, and O3 with device crates inside the generic repo is the form that matches.
- Not in the cells, because no requirement covers it: the work each design takes, and reversibility.

**F3 device-blind core: dominated by O1 (D4, D7, D14b).**
- Requirement as worded (D13): "The shared core is small enough to be reviewable, has few reasons to change, lets
  its bugs be worked out once, and leaves little to re-test".
- Scenario: a machine on F3 needs named targets, command outcomes and rules that have the last word. They are
  conventions each part follows, and then the bugs in them are not worked out once; or they are standard parts every
  machine runs, and then they are shared code that every machine's period runs through, about O1's core in two
  layers. The copy between two devices' images and the DC time are core in both (growth scenario).
- Scored with everything every machine runs counted, D13 is ~ and O1 is at least as good everywhere and better on
  D4, D7 and D14b. Scored for the blind layer alone, D13 would be ✓. The user's answer (round 2) to what counts as
  the core: "All shared period code". So the verdict stands.
- Best variant: the blind layer inside O1's core, as its lowest layer, without making it the published interface.
  That is O1 with a layered core, not another row.

**O2 closed enums, the prototype as it is: dominated by O1 (D1, D12, D13; D8b by the rule) since the spike.**
- Requirement as worded (D5): "simulated devices below the real driver code" was the one cell where O2 was ahead:
  its simulated devices plugged in, the open interface had no seam for them. The spike gave the interface that
  seam, and it ran for every device; O2's ran for five terminal models and keeps ✓, which is lenient.
- Scenario: the next device model is added. In O2 it is a variant and match arms in the realtime crate (D1 ✗,
  D12 ✗, D13 ✗). In the spike the three families after the first drive were added without an edit of the realtime
  crate, each with its simulated device built by its factory; the port was edited for each new kind, which O2
  needs as well.
- Best variant, scored on its own: one trait, with an enum in the realtime crate as the only line per model, as
  0.0.5 has with `enum_dispatch` (`server/lib/src/subdevice.rs:163-175`, which also keeps arms per kind,
  `:186-211`). D12 would be ~ as O1's; D1 stays ✗ (an edit of the realtime crate per model) and D13 ✗ (the core
  changes per device). Still dominated by O1, on D1 and D13. It is not O3: O3's list sits in the server binary.
- D8b is ~ by the rule (the form did not run with the drives, the safety controller and the IO-Link master), and
  is not a reason: the driver logic would be the same code in O2's form, and the porting work was done for one
  form only. The verdict rests on D1 and D13.
- Costs both carry, which don't count: what the port can't carry, the port edit per new kind, D6 ✗, D9 ~.

**K3 entries and plans: dominated by O1 (D13; D5 and D8b by the rule, its form did not run) as a seam.** Its device code keeps the value match, so D9 is ~ as
O1's; what it adds (layouts read from the device, startup as data) is covered by no requirement. With the entry
table and the plan runner in the core, D13 is ✗. As a library that a device crate may use, it costs the core
nothing: an add-on.

**K4 device tree in the core: dominated by O1 (D13).** The first draft's IO-Link master and two-axis drive fit O1
without a tree in the core, so K4 adds mechanism to the core for no cell. The spike confirms it with the real
drivers: the IO-Link master takes sensor models through a trait of its own crate, and the two-axis drive declares
two targets.

**F8 no shared loop: dominated by O1 (D4, D13; D5 and D8b by the rule, its form did not run).**
- Each machine's package holds its own period. Under D14 it was not applicable as generated (a device added was a
  rebuild); D14b allows that, and a loop that reads its wiring from the machine file meets it.
- The loop is not shared, so its bugs are worked out per machine (D13 ✗, against "lets its bugs be worked out
  once"), rules run in each machine's loop (D4 ~), and two devices of one machine still meet in that machine's loop
  (D12 ~).
- Against the other requirements: D2 accepts a toolkit as the generic part; D13 does not accept an unshared loop.

**K6 the machine is a Rust type: back on the frontier after D14b.**
- It was not applicable on D14 ("a device added" had to be a machine-file change). The user's reason for D14 is
  wiring changed on site, and "the ring positions could be left static if that helps": D14b.
- Variant scored: the ring (which device type at which position) is a type in the machine's binary; signal names
  and channels come from the machine file. A ring change is a rebuild; a wiring change is not.
- Cells: as O1 on every known cell. D9 is ? where O1 has ~: typed targets state a kind once, but whether that
  survives wiring by name from a file is not known. D12 is ~ as O1: a line per device in the machine's ring type.
- What it adds over O1 that no requirement covers: no registry, no dynamic call, a ring checked by the compiler. What
  it costs that no requirement covers: every machine has its own binary, and the gRPC part needs a wire form per
  kind that is not generic over the machine.
- O4 (a core generic over the device set, merged into O1) is the same idea inside O1's interface; a static ring
  being allowed makes it cheaper.
- Not drafted. Not put to an independent check.

**Not designs of the seam, so not rows:** K8 (a kit and a pin work under every row), K21 (a purchasing preference;
the user expects capabilities nobody can name), F19 (the open `ros2_control` decision in `library-replacement.md`),
F4 (a way to write a device crate), and the add-ons K9, K10, K16, H16, A1, P1, F14.

### The spike: every device of the current machine behind the device interface (after round 2)

Open question 1's stress test, with the user's go-ahead ("yes, port the iX7NH onto the interface", then "Implement
the others too, I want a full stress test of the design"). It is O1's and O3's form: one interface, a list of
device factories in the binary. Where: `device-support-growth.spike/` (`HANDOFF.md`; the brief, the three tasks
and the three porting reports in `porting/`). A copy of the prototype's port and realtime crates, changed; the
prototype and the 0.0.5 repository were only read.

**What ran** (2026-12-14, by the researcher, in the merged workspace):
`cargo test --offline --workspace --no-default-features`: 224 tests, none failed. `cargo build --offline
--workspace` (the EtherCrab bus included): compiles. Nothing ran on hardware; the EtherCrab bus was never run.

| Crate | Holds | Lines, tests included |
|---|---|---|
| `ethercat-realtime` | the cycle, the interface (`device.rs`), staged bus, simulated ring, EtherCrab bus | 3240 |
| `ethercat-port` | commands, state, events; the closed kinds | 821 |
| `ethercat-testkit` | stepped cycle on a simulated ring, allocation counter | 192 |
| `ethercat-devices-beckhoff` | terminals as data rows, EK1960, EL6224 with a sensor trait | 3180 |
| `ethercat-devices-ls` | iX7NH | 2492 |
| `ethercat-devices-jat` | ECOMODUL, two axes | 3345 |
| `ethercat-devices-micro-epsilon` | ILR1040 on the EL6224's ports | 618 |
| `polymx-machine` | the list of factories; 0.0.5's `machine.toml`, `axis.toml` and `light-lift.toml` translated into the split's machine file at test time | 604 |

Each port carries the 0.0.5 driver's logic over (state machines, checks, refusals) and rewrites its edges: start-up
through `Startup` at three `Moment`s, readings through `Io::set`, commands through `apply`, log lines and fault
latches on the cycle path as conditions. Each model has a simulated device below the real driver code.

**How it was made, and what that is worth.** The interface, the terminals and the iX7NH: by the researcher. The
ECOMODUL, the EK1960 and the EL6224 with the ILR1040: one agent each, in its own copy of the workspace, with the
decisions on kinds and machine-file shape given to it. Checked by the researcher: each copy's diff against the
base (no file outside the agent's own crate changed, apart from `Cargo.lock`, the crate's `Cargo.toml` and the
`mod` lines), every test run again after merging, one mutation of the whole-machine test. Not checked: the
agents' code line by line (about 6,000 lines), their mutation checks (their claim), and every simulated device's
behaviour against a manual: each report lists what its simulated device assumes.

**Per requirement**

- D8b. The driver logic of every device family of the current machine runs in the split form, in one ring built
  from the machine's real files: sled homing and moves, both lights enabled, homed and moved in one period, a
  sensor read, an interlock refusing an output (`polymx-machine/tests/machine.rs`). Simulated ring only.
- D1, D13. The core was edited for the first drive: the bus got start-up stages (SDO write, register write,
  process image layout, SAFE-OP and OP as separate steps), the interface got `Startup` and `Moment`, and the cycle
  one rule the matrix's D1 rule doesn't list: a command a device declares it takes while the exchange fails (a Stop
  must reach the first image after the failure), and the rules got a handle for an axis. For the three families
  ported after that the realtime crate was not edited: `diff -rq` of `ethercat-realtime` between the copy the
  agents started from and the merged workspace is empty. The port's diff is empty too, but only because the
  researcher had edited the port for those families beforehand (D7 below), and the agents were told not to edit
  outside their own crate. Where the core did not fit they worked around it inside the device (misfits 1, 2, 3 and
  8 below). So the spike shows that three families could be added without editing the realtime crate, not that
  the crate needed no edits: the misfits are edits still owed. The realtime crate's source went from 2271 lines in
  the prototype to 2522.
- D7. The port was edited before every family: an axis vocabulary, then its widening for the second drive (a unit
  per target, enable and disable, a disabled state, optional speed and torque), a measurement kind, a safety-block
  kind: 167 lines. Closed kinds hold only if a port edit per capability is accepted; this is the kinds child
  decision, with evidence now: four device families, four port edits.
- D5. The seam for simulated devices exists and ran: a factory builds its model's simulated device, the simulated
  ring runs start-up (SDO, registers, SAFE-OP refusal) and the period below the real device code. The IO-Link
  sensor's simulation nests under the master's. How much such a test is worth depends on the simulated device:
  the iX7NH's follows CiA-402 and the driver's rig notes; the EK1960's, the EL6224's and the ILR1040's had no
  manual behind them; the EL6224's assumes a mapping the 0.0.5 driver itself leaves unexplained; the ECOMODUL's
  let one mutation of the driver pass (a fault reset pulse sent twice).
- D4. The prototype's rule and outcome tests pass with unchanged assertions. A rule stops an axis in the period
  its input arrives; a rule reading a safety controller's input stops the sled, and the image built in that
  period carries the Halt; a rule that reads an input stops the axis when the exchange fails, because the input
  is then not fresh.
- D14b. A signal moved to another terminal and channel by editing the machine file's text reads from the new
  place; nothing rebuilt.
- D12. A device family is one `.with(...)` line in the machine's list. A sensor model defined in a test file works
  on the IO-Link master without a change to the master, as long as its process data has the length of the
  ILR1040's: the master's PDO mapping is that sensor's shape.
- D6. Nothing is prevented by construction. The no-allocation tests (one per device crate, one for the whole
  ring) are tests.
- D9. Unchanged: a device states a target's kind when it declares it and again where it takes the value.
- Cost of a period, whole ring, simulated bus included: 2.2 µs mean over 900 periods (release build, one run, the
  researcher's machine), against a 10 ms period.

**Where the interface did not fit** (each from a port; the reports give the detail)

1. The cycle requires a device's image sizes to equal what the ring mapped. A device that learns its layout at
   start-up (EK1960) or tolerates a short image (ECOMODUL) returns the granted sizes, so the check checks nothing
   for it.
2. `encode` has no access to readings and conditions. The ECOMODUL steps its state machine in `encode`, to keep
   0.0.5's frozen outputs during a bus failure, and raises the step's conditions a period late; the iX7NH steps in
   `decode`. The interface doesn't say where a device's step belongs, and "Applied" during a bus failure means
   something different for the two drives.
3. A factory's simulated device is built before `bind` checks the table, so it must accept tables `bind` refuses.
4. A condition is a fixed code per device, without a parameter and without a target: per-axis and per-port codes
   are spelled out as literals, which brings a count bound back.
5. `Startup` can't raise a condition or leave a notice: "power cycle required" and "setup unverified" exist only
   as log lines and as a later refusal.
6. Rules have no handle for a measurement or a safety block (an additive change, not made).
7. No command to several targets at once: the light lift's both-or-neither move and 0.0.5's masked write of
   several output channels have no counterpart. Two commands sent together are taken in one period in the test;
   nothing guarantees it.
8. The signal table's `kind` key, a check in the binder, is used as a selector by the EK1960 (a channel number
   exists on both sides).
9. Model names follow two conventions (the name the device reports, a short name), and the interface lives in the
   realtime crate, so a device crate depends on the crate that can pull in EtherCrab.
10. The IO-Link sensor belongs to another manufacturer than its master: a crate per manufacturer works through a
    sensor trait the master's crate publishes.
11. A factory sees each signal's name (`machine.rs:33-41`, `Signal.name` is public). From the user, on the
    walkthrough: "It seems like the device driver shouldn't know about the signal names? That smells like improper
    separation of concerns". Checked in the spike: the device object of the period holds no name, only its own
    target numbers. The factories use the name for error texts, and the EK1960 compares names to find the signal
    its table's `stop_trigger` key names (`ek1960.rs:469-471`). No driver branches on a particular name, but
    nothing in the interface prevents it, and that would be machine knowledge in a generic driver (D2). Neither
    use needs the name: the binder can prefix error texts itself, and the trigger can be a key on the signal, as
    `at_stop` is. Not changed in the spike. Since then requirement D17 and add-on A4.

**Lost function** (what the 0.0.5 drivers offer and the split's port has no place for; the same for every design
of the seam, so it scores in no row, and it is the finding that weighs most for the split itself)

- A time of acquisition per reading. 0.0.5 attaches a monotonic time to every distance reading and its gRPC side
  computes the reading's age from it; `fresh_at` is a period number, the state's time is the period's start, and
  computing age from periods is the method `docs/knowledge/ilr-acquisition-timestamps.md` records as disproven.
- A record latched at an edge. The EK1960's stop record (block table, inputs word, sequence number, time of the
  cycle in which the run bit fell) is carried only as extra targets that keep the blocks' status as of the last
  stop, which overloads freshness; the inputs word, the sequence number and the time are not carried.
- Notification on change. The port publishes the latest state every period; a consumer compares.
- Counters and statistics: the sensors' quality tallies and longest poor run, the drives' fault counts with first
  and last cycle.
- Raw and diagnostic values: statusword, mode display, any mapped entry of the safety controller, the status of
  an axis without a signal, the last fault code after a reset.
- Texts: the fault rows of the device profiles (text, severity), state-change log lines, mapping lines.
- A stale reading keeps its last value: the client must honour `fresh_at`, where 0.0.5 showed state 0.
- Not in the prototype at all, so dropped by the machine-file translation: `supervised` and `fallback` on outputs,
  `on_supervision_loss` on the axis.
- Not ported: the light lift's coordination of its two axes and the µm conversion (machine logic above the port,
  `server/src/light_lift_impl.rs`), and the gRPC crate: the new kinds have no wire form.

**What it does not show.** Hardware behaviour; the EtherCrab bus's staged start-up on a ring; any other design's
form (K6's ring type, K4's device tree, the data-driven and interpreter designs); that the simulated devices
behave as the real ones do.

### The redraft: the spike with one binder, no declared sizes, test-built rings and change events (after the spike)

With the user's go-ahead ("redraft the spike with all four"), the spike's interface changed in four ways and every
device ported again: A4 with U1, S1, S2 in the user's form (no registry), and U2 with the watched set fixed by
kind. Composite kinds stay (S3 not built); a command to several targets (U3) not built. Where:
`device-support-growth.redraft/` (`README.md`; the brief and the three porting reports in `porting/`). A copy of
the spike, changed; the spike is as it was.

**What ran** (2026-12-14, by the researcher, in the merged workspace):
`cargo test --offline --workspace --no-default-features`: 234 tests, none failed. `cargo build --offline
--workspace` (the EtherCrab bus included): compiles. Nothing ran on hardware. Five mutations, each restored
afterwards, each failed a test: no change events; conditions not stamped every period; the terminal not checking
its image; a rule's stated condition dropped; the machine file translated without the stop trigger.

**What changed in the interface**

| Item | Before (spike) | After (redraft) |
|---|---|---|
| One binder (A4, U1) | A list of factories and a separate `RuleKinds`; a factory got `Signal`s with name, kind and group; a rule had a binder of its own; a held guard had a command path of its own | One list, `Parts` (`bind.rs`), holds device factories and rule kinds. One `Binder` is given to both. A device walks `entries()`: per signal its own keys and nothing else, and declares the entry's target (kind, initial value, range, unit); the binder holds name and group and prefixes errors (`Entry::error`). A rule resolves targets by name and may declare targets of its own. One command path: the cycle's checks, then `apply` of the part that owns the target |
| No declared sizes (S1) | `Device::image_sizes`, compared by the cycle | Gone. A device reads the granted sizes at `Moment::BeforeSafeOp` and refuses the start there (`Startup::expect_image` for the exact case) |
| Simulated rings built by tests (S2) | `Factory::simulated` built a simulated device from the machine file's table; the IO-Link sensor trait had `simulated` too | Gone. A test lists its simulated devices (`ring![..]`, `SimBus::with_ring`) and prepares them as plain values before the start |
| Change events (U2) | `Event::Condition` with a source and a code; `raise` and `clear` as edges, each device with its own latch | A condition is a read-only digital target (`TargetKind::Condition`) declared at binding, set as a level every period. The cycle compares every target with what it last reported and sends `Event::Changed`; what counts as a change is `Value::changed` in the port (a level, a state, a code; not a position, a speed or a measured value). Dropped and counted as a condition was. The cycle's own `bus.exchange_failed` and a rule's condition are targets like a device's |

**The spike's misfits after it**

- Closed: 1 (no size to echo back), 3 (no simulated device built before `bind`), 4 (a condition belongs to a
  target or carries a name built at binding: the literal per-port and per-axis tables are gone, and with them
  the EL6224's limit of eight ports), 8 (the EK1960 tells an output by the signal's own `output` key).
- 11 closed for what the interface shows: no device source reads a signal's name, kind or group. Left: the text
  `Entry::error` returns contains the name, and the EK1960 keeps such a text per block to name the signal in
  start-up errors after binding (`ek1960.rs:596`), so a driver could still read a name out of it. An error about
  two signals can name only one (`ek1960.rs:494`).
- Unchanged: 2 (`encode` without readings), 5 (`Startup` can't state a condition), 6 (no rule handle for a
  measurement or a safety block), 7 (no command to several targets), 9 (the interface lives in the realtime
  crate), 10 (a sensor of another manufacturer than its master).

**What the redraft brought that did not fit** (from the ports and the reports)

1. A reference from one signal to another can't be a key any more: the EK1960's stop trigger became `stop_trigger
   = true` on the trigger's own input, with "at most one" checked by the driver, and the machine-file
   translation moves it there.
2. A part's target numbers follow the order of declaration, so a condition must be declared after all entries'
   targets (`ek1960.rs:502`); a driver that mixes both has to keep that order by hand.
3. The ring is stated twice in a test: in the machine file and as the list of simulated devices. The
   whole-machine test derives the list from the machine file's models (`ring` in
   `polymx-machine/tests/machine.rs`); a simulated server for the Python end-to-end tests
   (`ethercat-server-split-architecture-proposal.md:616`) needs that function in the machine's crate.
4. The test kit's `Rig::start` gives no handle on the simulated ring when the start fails, so two ports call
   `build` directly to assert that the bus was not touched. Forcing a wrong image size takes a wrapping simulated
   device of about 30 lines.
5. Two ports first lost a report, because a condition's code had to be a literal: an ECOMODUL axis without a
   signal and a populated IO-Link port without a signal no longer reported their fault. Fixed in the binder (a
   name built at binding), both behaviours and their tests are back. It is the one core edit the ports forced.
6. The watched set is code in the port. A digital input that toggles every period produces an event every
   period and fills the droppable part of the queue; a measured value is never reported as a change. Changing
   either is a port edit.
7. The ECOMODUL takes any granted size, as in 0.0.5: a wired axis on a short image never powers and nothing
   says so. Since S1 that is the driver's own choice, no longer a check it switches off.

Not a misfit, noted for whoever writes a guard over an axis: the built-in held guard refuses every command to a
target it lists, a stop to an axis included (`builtin.rs:94`, `:105-110`), and its apply condition takes digital
levels only (`builtin.rs:81-88`). Checked in the code, no test. The flipper interlock chat proposed an exemption
for stops and withdrew it: by its report the user rejected that on 2026-12-15 as far too narrow for what guards
are meant to be. What a guard refuses is the guard's own logic, and the generic mechanism gets no exemption per
command. The researcher's reading: a guard over an axis is then a rule kind of its own with its own `admit`.

**Per requirement, beyond the spike**

- D17. Met for names and groups, apart from the error text above. Not touched: device code still sets and takes
  the port's kinds and values (open question 12).
- D13. Fewer concepts in the core: one list of parts for two, one binder for two, one command path for two,
  conditions without an event type, a source type and code tables of their own. Not fewer lines: the realtime
  crate's source without the EtherCrab bus went from 2213 to 2306 lines, the port's from 654 to 678.
- D1. The redraft itself is a core edit in four places, plus item 5. After that the three agent-ported families
  needed no further edit of the realtime or port crate (`diff -rq` against the copy they started from: only
  their own crates' files), under the same limit as in the spike: they were told not to edit shared code.
- D4. The rule and outcome tests keep their assertions; the bus-failure test now reads the changes of
  `bus.exchange_failed`. New: a rule reads a condition another part declared, so a rule can act on a device's
  fault (`a_rule_acts_on_a_condition_another_part_declared`).
- D5. The seam is `SimBus::with_ring`; the real drivers and the sensor trait no longer know of a simulator.
- D7. The port was edited again (a kind, an event). The change event is one-way once clients use it.
- *Lost function*: notification on change now exists for levels, states and codes. The other items stand.
- Cost of a period, whole ring, simulated bus included, release build, five runs each in one session: 2.9 to
  3.0 µs, against 2.2 to 2.6 µs for the spike. The cycle compares every target with its last reported value.

**How it was made, and what that is worth.** The core, the terminals, the iX7NH and the whole-machine crate: by
the researcher. The ECOMODUL, the EK1960 and the EL6224 with the ILR1040: one agent each, in its own copy, with a
brief. Checked by the researcher: each copy's diff against the base, every test run again after merging, the
five mutations. Not checked: the agents' code line by line, and their own checks (the EL6224 agent's mutation of
its image test, the EK1960 agent's reading of each refusal's reason).

**What it does not show.** What *The spike* does not show; and a consumer of change events: the gRPC part does
not exist here, so the queue's size under a real machine's changes and the wire form are untested.

**Scoring.** Not scored: A4, U1, U2, S1 and S2 are variants and add-ons of O1 and O3 with a draft now, D17 has
no column, and no check ran on this section. `frontier.py` reads as before.

### Growth scenario: the whole Beckhoff catalogue (round 2)

The user's question (round 1 remarks): "if I were to ask to implement all beckhoff ethercat devices, would that be
possible without growing the core significantly?" The finding, with the table of master features and the table per
frontier design, is in `beckhoff-catalogue-coverage.md`; its facts are in
`device-support-growth.discovery/r2-beckhoff-catalogue.md`. Nothing was run for it.

- The core grows with the number of master features, not with the number of devices. The features are a short list
  known in advance, and every design carries them: no cell changes and the frontier stands.
- What differs per design is where data-only devices and class code land, which D1 and D13 score: O2 edits shared
  enums per model and per class, F1 and H3 edit the core per class, O1, O3, F3 and K5 edit nothing in the core for
  either.
- It adds two facts to the designs' records. F3: a copy between two devices' images and the DC time are core
  features even in a device-blind core, since a part sees one device's image. K5: a drive class that computes a
  setpoint every period needs that in the codec, not in the sequencer beside the cycle.
- The port grows by device class (sample arrays, timestamps, byte streams, gateway images): that is the kinds child
  and D7's gap, not the seam.
- Five of the features are missing in EtherCrab 0.7.1 as its docs read: that weighs on the open library decision in
  `library-replacement.md`.

### Independent checks (after the spike)

Two fresh agents on extracts of the log, 2026-12-14, with the spike, the prototype and the 0.0.5 server to read.

Adopted:
- **D1 for the interface designs was ✓ against the rule's own wording** (both checks). The researcher had first
  reworded the rule to keep ✓. Now ~ for every row that keeps the contract and the closed kinds in shared code,
  with the rule saying why. No verdict moved.
- **"The core was not edited for three families" was empty by construction** (both checks): the port had been
  edited beforehand and the agents were not allowed to edit shared code. The text now says what the spike shows.
- **The O2 record had the spike's facts wrong and folded O2's best variant into O3** (rejection): the record now
  scores the variant with one enum line per model on its own (dominated on D1 and D13) and no longer uses D8b as a
  reason.
- **K6's D8b** (bias): its device side is the spike's, so ✓ under the rule as worded; K4 likewise, with D5.
- **The table and the records named different cells** for K4, K3 and F8 (rejection): aligned.
- **D5 ✓ shows that the seam runs, not that the simulated devices are faithful** (bias): said in the spike's D5
  item and in *How firm the frontier is*.
- **Two options were missing** (bias): the device interface in a crate of its own (A2), and rule handles that
  come with a kind instead of an edit of the rule interface (A3). Added as add-ons.

Not adopted, with the reason:
- **O2's D5 to ~** (rejection): its seam ran, for five terminal models; the rule does not ask for every device.
  Kept ✓, said to be lenient in its record. It is the dominated option's cell, and ✓ is the reading in its favour.
- **D13 can't be anything but ~ for O1** (bias): O1 is the baseline of that column by its rule; known.

Left for the user: D8b lists "terminals with startup SDO configuration", and no plain terminal in 0.0.5 or in the
spike is configured by SDO (open question 11).

### Independent checks (round 2)

Two fresh subagents, each given only its extract of this log and pointers to the code. Claims of theirs that the
researcher re-ran are marked.

Adopted:
- **K8 is not a design** (rejection 1). Its row said "keep any device seam, add a kit", and the pin holds under
  every option, so both cells in which it beat O2 were add-on credit. K8 is an add-on now and O2 is the row.
- **D8b ✓ came from two code bases** (rejection 4, bias 9). O2 and K8 had D8b ✓ from 0.0.5 and D5 ✓ from the
  prototype. Re-ran: the prototype's `Model` has five terminal models (`model.rs:8-14`). No row has D8b ✓ now, and
  "the only design proven with every device" is withdrawn.
- **D6 was scored three ways** (rejection 2, 3; bias 7). One rule now: what is prevented by construction. Tests score
  nothing, since they fit every row. H2 ✓, K5 ~ (its codec stays on the cycle thread), F1 and H3 ~ (devices that are
  only data), the rest ✗.
- **D13 for F1 and H3** (rejection 6): an interpreter or engines edited per class is ✗, as for K3, K4 and H2.
- **D13 for F3** (rejection 5): ~ with the standard parts counted, which takes F3 off the frontier; the reading
  under which it stays is in its record.
- **K3's D9** (rejection 8): ✓ scored byte offsets, which D9 does not ask for; ~ as O1. K3 is an add-on as a
  library.
- **F1 and H3 on D12**: ~, by the rule that made their D1 ~. The devices whose branches met are the ones that are
  not a mapping.
- **F8** (rejection 10): judged in its best variant, which passes D14 and is dominated.
- **K5's D10 ~ and D12, H2's D5** (rejection 13): rows and cells made to agree; K5's D10 had no reason and is ✓.
- **K21** cited the retired D8 (rejection 11). **Reversibility** corrected for F3, H2 and K3; an unsourced claim
  about recordings removed (rejection 12).
- **O1 against O3 lacks its separating requirement** (bias 1): open question 7.
- **D14's reason is "Not stated"** and it alone rules out K6 (bias 6): open question 8.
- **D12 reaches further than the seam** (bias 4). The check counted, over 119 merges, the files changed on both
  sides most often: `server/src/io_impl.rs`, `server/src/main.rs`, `subdevice.rs`, `grpc_server.rs`, single driver
  files, `ethercat.rs` (its count, not re-run). The seam covers two of those; two branches in one driver file are
  solved by no design; whether the gRPC handlers inside the server are in "Keep it to the server" is open question
  9. P1 (short-lived branches) added as an add-on; K9's "D12 in full" reworded.
- **0.0.5 already has O3's shape one level up** (bias 2). Re-ran `git show --stat` on `ecc8391`, `b75cca0`,
  `6f53a2e`: adding the EK1960, the ECOMODUL and the EL6224 left the period file `ethercat.rs` untouched and edited
  `machine.rs`, `profile.rs`, `subdevice.rs` and `server/src/main.rs`. Under O1 and O3 a factory with its own config
  table takes the loader and profile edits; the line in the binary and the gRPC side remain.
- **A1** (bias 8): a counting allocator catches allocation on every platform; H16 is needed only for locks.

Not adopted, with the reason:
- **O1's D1 to ~** (bias 3) and **K3's and H2's D1 to ~** (rejection 7): a new startup operation or moment edits the
  core under O1, K3 and H2 alike (a `Startup` call, a plan step, a helper call). The three-step scale can't show it,
  so the D1 rule names it and all three keep ✓. The harm text that said otherwise for K3 is corrected.
- **O3's D1 to ~** (rejection 9): holds for a device enum in the realtime crate; O3's best form keeps the list in the
  server binary, as O1. The row says so now.
- **D1 reworded to its reason** (bias 5): "a core that is done" is the user's own wish (round 0), not only a means.
  Read by its reason alone, O2 with the pin would meet D1.
- **O1's D8b to ?** (bias 9): the rule states what ~ means; the check's driver sizes did not match `wc -l` (the three
  hard drivers are 1,375 to 2,363 lines).
- **O1's D9 to ✓** (bias 12): the kind stated at declaration and again at the match is a device fact stated twice;
  kept ~ with that reason. With ✓, nothing moves.
- **K18 and H11 as rows** (bias 10): a process or wire boundary scores as K5 on D6, D10 and D13 under the rules
  above. J5's variant (guards inside the device unit) is worse than K5 on D4.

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

The other designs follow under *Harms of the other scored designs*.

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

### Harms of the other scored designs

- **O2, with the pin and the kit.** The pin keeps a core change away from a machine until it upgrades; the upgrade
  then carries every change since the pin at once, which is the cost the user named for D1 ("Upgrades to machines
  would have to be checked more carefully"). Two devices in parallel still meet in the shared enums (D12 ✗).
- **F3.** Named targets, command outcomes, the rules' last word and conditions are conventions among parts. A part
  that skips one compiles and runs; the fault shows at a client. The point table's values are one integer type, so
  a structured value is several points that can be half-updated by a part that writes them in two phases.
- **K3 as a seam.** A new kind of startup operation is a new plan step in the core, as it is a new `Startup` call
  under O1; the entry table and the plan runner are in the core on top of that.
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
| O3 | cheap until published, then as O1 | the same interface, not published |
| O2 | cheap | the prototype as it is |
| F1, H3 | one-way for the file format once device files exist outside the generic repo | a stored format |
| H2 | one-way once devices are written in the language | every device is a program in it |
| K5 | costly | the threading model changes under every device |
| F3 | costly, one-way once parts and machine-file wiring exist outside the generic repo | as O1: an interface plus a stored format |
| K3 | costly as a seam, cheap as a library | |
| K4, F8, K6 | not rated: off the frontier | |

The one-way designs (O1 once published, F1, H3, H2) get a stress test on a real device before any is chosen: open
question 1. This round's drafts are skeleton devices on a fake ring.

## Open questions

Answered in round 1: D8's clause (not a must: D8b), D13's meaning, where the PolyMX branches met, D1's cost, the
rebuild (D14), D10, D9, the scope (the server), what the research delivers (a frontier overview).

1. Done for O1 and O3 (*The spike*): every device of the machine ported onto the interface, simulated ring only.
   Open after it: a run on the rig; the places where the interface did not fit (*The spike*, and *The redraft* for what a
   second version closed); and, for the split as a whole,
   what the port can't carry (a time per reading, a record latched at an edge, change notification, counters, raw
   values, texts, supervision and fallback).
2. D7 is unverified in this log, and its known gap stands: whether a capability no existing kind covers may change
   the port, the protocol and the client library ("Can't say yet", user, 2026-12-14). The spike's evidence: each of
   the machine's four device families beyond the terminals needed a port edit (an axis kind, its widening for the
   second drive, a measurement kind, a safety-block kind).
3. The add-ons are not decided: registration without a shared list (K9), timing per device (K16), a realtime
   sanitizer in the simulated run (H16).
4. Whether one axis engine fits both drives (child decision); H3 rests on it.
5. Which master features a future machine will need (`beckhoff-catalogue-coverage.md`): each is one core change,
   and five are missing in the bus library.
6. F1, H3, H2 and K5 are on the frontier with unknown cells: nothing ran for them. A draft of each would settle
   D8b; not made, since each is a costly draft.
7. Answered in round 2: a machine repo bringing its own device is not needed as far as the user sees (D16, a won't
   for now, on a gut feeling).
8. Answered in round 2: D14's reason is wiring changed on site; the ring may be static (D14b).
9. Not asked; answered from the proposal: its gRPC part is one `Machine` service over the closed kinds
   (`ethercat-server-split-architecture-proposal.md:796`), so a device of an existing kind adds no handler and no
   proto. The meetings the bias check counted in 0.0.5's handlers are removed by the split itself for existing
   kinds, and belong to the kinds child for a new kind.
10. K6's variant with a static ring is scored from its description. A draft would settle its D9.
11. D8b names "terminals with startup SDO configuration". The bias check after the spike found none in 0.0.5's
    drivers, and the spike's terminals have no start-up code. To confirm with the user whether that item means a
    device of the current machine.
12. D17's reach. Device code in the spike sets and takes the port's values (`Value::Axis`, `AxisCommand`,
    `Reason`), and the rules read and act through the same kinds. Asked 2026-12-14: do names, groups and
    presentation stay out of device code, or the port's kinds as well. The second is another design of the seam
    (a driver with its own typed state, mapped to kinds outside it), not an add-on.
13. The redraft is not scored. To settle in a next round: a column for D17, cells for A4, U1, U2, S1 and S2, and
    the two independent checks on *The redraft*.
14. Change events: the redraft fixes what is reported by kind, in the port. Open whether a client chooses what
    it watches, and what an input that toggles every period should do to the queue.
    **The user (2026-12-15):** "Could it be handled by giving a buffer overrun error when the queue is full? I
    would assume that if the queue is large enough it could always be handled in time." The redraft already drops
    and counts (`events_lost`); the proposal adds a size that makes an overrun mean a broken consumer, and an
    explicit error. The size has a hard bound: one change per target per period plus the outcomes of the commands
    taken in it (`max_commands_per_period`), so a capacity is a number of worst-case periods. Measured in a
    scratch copy of the redraft, whole machine: 107 targets, 48 bytes per event; the default capacity
    (`Capacities::default`) holds about two worst-case periods. Asked back: whether any client needs every
    change (a pulse counted, a complete fault history), since after an overrun only the current values are known.
    From the debug panel chat (2026-12-15), lines checked by the researcher: today's panel reads the sled, the
    light lift and the distances from streams of their state (`client/debug_panel.py:793-795`), so it needs a
    stream of the state and no event per change of a position. A target without a group goes into a panel by
    kind (`grouped`, `client/debug_panel.py:505`); a condition would land under "Inputs" until the panel knows
    the kind.
    **The user (2026-12-15, in the debug-panel chat, relayed by that session at the user's request):** "Periodic
    information through gRPC is handled with the `Watch` structure, while change events or edges would go through
    the event stream, possibly with custom events provided by a user-specified guard." This is the redraft's
    split: the event queue for edges, outcomes and codes, the state for what moves every period. A rule's own
    event exists in the redraft: a rule of any kind, built-in or the machine's, declares a condition, states it
    in the period, and its change is sent as an event
    (`a_rule_states_a_condition_that_reads_as_a_target_and_is_reported_when_it_changes`); a rule reads an axis
    through its handle, so a position crossing a threshold can become such a condition, which a sampled stream
    would miss when it lasts one period. Not settled by it: whether "guard" means a client-held guard or any
    rule, and whether a client chooses which edges it watches. Proposed by the panel chat, not judged: a `Watch`
    in the gRPC part that takes a set of targets and a deadband or maximum rate per subscription.
15. A stalled non-realtime part and the fallback. **The user (2026-12-15):** "I suppose an overrun should trigger
    the safety fallback immediately, but there should maybe also be a mechanism to bubble up the error
    immediately so that other safety fallbacks can trigger." Unverified, and it meets a recorded decision: the
    proposal's GA1 (won't, verified 2026-11-09: no leases or heartbeats in either part) and its failure row for a
    stalled gRPC part (the realtime part keeps cycling, nothing else)
    (`ethercat-server-split-architecture-proposal.md:43`, `:593`). 0.0.5 does act: a client lease of 200 ms by
    default, supervised outputs going to their fallback, and `SafetyEthercatSafe` dropped so that the safety
    logic stops the cell (`config/machine.toml:530-537`, `README.md:311-347`). What the redraft has for it: a
    condition target owned by the cycle, which rules read and act on in the same period; not built for this
    case. An overrun is a late sign of the stall (the queue is sized so that it is), so a time since the last
    drain, measured by the cycle, would be the trigger. Belongs to the split proposal, not to the device seam.
    Asked back: whether GA1 is withdrawn for a stall of the server's own non-realtime part.
    With a composition layer between the port and the gRPC part (`composition-layer.md`), the layer is what
    drains the cycle's port, so it would have to pass a stall above it down.
    Follows from it (the user's question of 2026-12-15 on a client reading a serial port's byte stream, A5): if a
    stall of the drain trips the fallback, the drain must never wait on a client, or one slow client stops the
    cell. A client gets its own bounded buffer and loses its own stream when that is full.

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
| Every device family of the current machine runs its 0.0.5 driver logic behind one device interface, in one simulated ring built from the machine's real files; the three families ported after the first drive needed no edit of the realtime or port crate | `device-support-growth.spike/`: `cargo test --offline --workspace --no-default-features` (224 tests), `diff -rq` of the two crates against the copy the porting agents started from | 2026-12-14 | tests and diffs run by the researcher; three of the four ports written by one agent each and not reviewed line by line; simulated devices partly assumed (`porting/report-*.md`); no hardware |
| What the 0.0.5 drivers offer that the split's port has no place for | `device-support-growth.spike/porting/report-ek1960.md`, `report-el6224.md`, `report-ecomodul.md`, sections 5 and 6 | 2026-12-14 | each from one porting agent reading the driver and its gRPC consumer; the time-per-reading and stop-record items match what the researcher read in `ilr1040.rs` and `ek1960.rs`; the rest not re-read |
| The same devices run with one binder for devices and rules, without declared image sizes, on simulated rings the tests build, with conditions as targets and change events; no device source reads a signal's name | `device-support-growth.redraft/`: `cargo test --offline --workspace --no-default-features` (234 tests), five mutations, `diff -rq` of each agent's copy against its base, a search of the device crates' sources for a signal's name, kind and group | 2026-12-14 | tests, mutations, diffs and search run by the researcher; three of the ports rewritten by one agent each and not reviewed line by line; no hardware; not scored and not put to the independent checks |
| Five device shapes fit one interface; a thousand periods allocate nothing | `device-support-growth.draft/`, `cargo test -- --test-threads=1` | 2026-12-14 | run by the researcher; skeleton devices on a fake ring, no real device |

## Round checklist

Walk-through of the open points (2026-12-28). Not a round of the research on the device interface: the user
asked to be led through every open question of the split server by the question tool.

Checklist:
- [x] Log (first round): its path in the report; new or resumed, and what was outdated — n/a: resumed log, no first round
- [x] Problem (first round): confirmed by the user (the line in *Problem*) — n/a: the line stands
- [x] Scope: split, widened or unchanged — widened by the user on 2026-12-28 to every open point of the split server (`server-architecture.unsettled.md`)
- [x] Requirements: new or changed ones, each a need (no mechanism) with reason, source, priority and verified — n/a: none new; the user's answers are recorded in the rounds file as they come
- [x] Replaced requirements: new IDs, old rows moved; options re-checked from the old matrix column — n/a: none replaced
- [x] Written requirements: evidence found for each (commit, decision log) — n/a: none new
- [x] Deciding unverified requirements: asked this round, or assumptions after "can't answer" — asked: the walk-through's questions are the open points themselves
- [x] Options: added, by the categories of Phase 3 — n/a: no research round; the options and their weighing are in `open-points.proposals.md` and `first-step-call-map.proposal.md`
- [x] Searches: recorded in the round's entry; or "no web search", said in the report — no web search
- [x] Deciding claims: cross-checked against a second source, or marked unverified — both proposal documents were checked against the code by the session "EtherCAT architecture explanation"; what it could not confirm is marked in them
- [x] Matrix: updated — n/a: the matrix is of the device interface, which is not asked about
- [x] Rejection records: one per trailing or not applicable option (scenario, best variant, leader's cells compared) — n/a: no research round; the options and their weighing are in `open-points.proposals.md` and `first-step-call-map.proposal.md`
- [x] Harms: scenarios for the leading option — in the proposal documents, per point ("To know", "What changes for today's application")
- [x] Reversibility: every option rated; one-way means extra stress-testing, said in the report — n/a: nothing is built from an answer before the user's final review of the draft
- [x] Draft and stress test: of the leading option; the draft's path in the report — `split-architecture.draft/`, 902 tests on 2026-12-28
- [x] Bias check: findings in the log and the report; or "not independent" — not independent: the explanation session's check stands in for it, and it knew the proposals
- [x] Rejection check: findings in the log and the report; verdicts corrected — as the line above; its corrections are worked into both documents
- [x] Ranking change: recorded — n/a: no ranking
- [x] Report: what changed, recommendation, runner-up, must rejections, the checks' findings — given in the chat with each proposal document
- [x] Questions: deciding unverified ones first, ordered by ranking impact, through the question tool, remarks last — about 40, in rounds of three with remarks last, on the user's "Use the question tool to walk me through all questions including the review items"
- [x] Pushback: if the user picked a worse option, asked what makes it better — done per answer where it applies

## Decision

Draft (2026-12-24). Written afterwards by Claude, on the user's request, from this log and from
`device-support-growth.rounds.md`: the run ended by building, and no decision was written then. Not reviewed;
*Why* and *Rejected* are not confirmed by the user in this form.

**Choice.** O1's device interface, which O3 shares: support for a device model is code behind one interface of
the realtime crate. A device family is a crate of its own; it gives a factory per model, a device with its
moments in the cycle, and declares its targets through a binder; a simulated device per model sits beside the
driver. A machine's `main` names the families its machine file may use. The interface is public in the trial,
and the device crates live in the generic repository (D16 is a won't for now). The kinds of target stay a closed
set in the port (D7; D19 is a won't). Protection rules are function blocks, code of the machine that runs in
the cycle (A6, the user's proposal of 2026-12-16).

How it was decided: the user asked this research for the frontier of options, "instead of a single decision".
The choice came from building. The spike, its redraft and the trial (`split-architecture.draft/`) all use
O1's interface, and on 2026-12-22 the user said of it: "The system that is built seems good for now (it will
count as settled unless I mark it in the final review)".

**Why.**
- D1, D13: the loop holds no device knowledge; the contract between the loop and a device is the one shared
  piece, and it is small.
- D8b, D5: it is the one design whose form ran with every device of the current machine, on a simulated ring
  with the real driver code.
- D2, D3, D12: a family is a crate, so the generic part holds no machine's knowledge, the parts can move to
  repositories of their own, and work on two devices meets in one line of a machine's list at most.
- D9: a model's facts are in its driver; its simulated device is the deliberate second statement.
- D14b, D17: wiring and names come from the machine file through the binder; a driver sees neither.

**Rejected.**
- O2, drivers as variants of one enum in the realtime crate: dominated by O1 on D1, D12 and D13 since the
  spike. Every new device edits the shared crate.
- F3, a device-blind core: dominated by O1. D13 counts all shared period code, and what F3 takes out of the
  core comes back as shared modules.
- F1 and H3, devices as data or as descriptors for an engine per kind: the interpreter or engine is edited for
  each device class that is not a mapping, which are the devices whose branches met (D1 ~, D13 ✗); whether one
  axis engine covers both drives is not known (D8b ?).
- H2, device support as a verified program: a language, a verifier and an interpreter become the core (D13 ✗),
  for D6, which is a could.
- K5, a sequencer per device beside the cycle thread: a second thread and a hand-over in the core (D13 ✗), for
  part of D6.
- K6, the machine as a Rust type: level with O1 on every known cell and never drafted, so D5 stays ~ where
  O1 has ✓. Not pursued once O1 had run.
- K3, K4, F8: dominated by O1 in round 2.

**Known gaps.**
- D6 is not met: a mistake in one device's code can delay or stop the period for the whole machine. The user
  took tests and reviews for it ("tests and reviews are absolutely fine").
- Nothing ran on hardware; the simulated devices are partly assumed.
- The frontier was scored up to the redraft (2026-12-14). What changed in the design after it was decided in
  chat and is in `device-support-growth.rounds.md` and `design-history.md`, not in this log's matrix.

**Open child decisions.** What the log parks as other decisions: a capability no kind covers (F5); a model of
the machine between the simulated devices (D15, D18); and the side of D12 outside the server (gRPC handlers,
protos, client, panel), which `frontend.md` took up.

**Where it is written down.** `server-architecture.md`, section 13 (*The device interface*);
`server-architecture.unsettled.md` for what is not final.

Decision checklist:
- [x] Stop condition: n/a as the skill words it: the run ended by building, after the redraft; later changes are in the rounds file
- [ ] Why and Rejected: each on a requirement the user confirmed; confirmed by the user
- [x] Known gaps and open child decisions: listed in *Decision*
- [x] Documentation: `server-architecture.md` section 13 describes the interface; no commit message proposed (the notes commit themselves)
- [x] Out of scope: the side outside the server is in `frontend.md`; the rest in `TODO.md`
- [ ] Overview: choice, pros and cons, rejected, gaps, plan, files
- [ ] Review: in open chat; nothing implemented before it

## Rounds

- Walk-through (2026-12-28): the user asked to be led through all open questions of the split server and the
  review items by the question tool, "however many questions that takes". The questions come from
  `server-architecture.unsettled.md`, `open-points.proposals.md` and `first-step-call-map.proposal.md`; the
  answers are recorded in `device-support-growth.rounds.md`. No requirement, cell or verdict of this log
  changed.

- After the redraft (2026-12-14): the spike rebuilt with A4 and U1 (one binder), S1, S2 and U2 on the user's
  "redraft the spike with all four" (*The redraft*). No requirement, cell or verdict changed; scoring it is open
  question 13.

- After the spike (2026-12-14): every device of the current machine ported onto the device interface and run on a
  simulated ring (*The spike*). O1 and O3: D5 and D8b to ✓. After two independent checks on this update: D1 to ~
  for every row but O2, K6's D8b and K4's D5 and D8b to ✓, add-ons A2 and A3. `frontier.py`: 7 on the frontier
  (O1 and O3 level, F1, H3, H2, K5, K6), 5 dominated; O2 is now dominated by O1 (D1, D12, D13).

- Round 2 (2026-12-14): matrix re-scored with D8b, D13 (verified), D9, D10, D14 (new, must); F3 drafted; the
  all-Beckhoff scenario added. Before the checks `frontier.py` gave O1 and O3 (level), K8, F3, K3, F1, H3, H2, K5.
  After the checks made the scoring even: O1 and O3 (level), O2, F1 and H3 (same cells), H2, K5 on the frontier; F3,
  K3, K4 and F8 dominated by O1; K6 not applicable (D14); K8 an add-on.

- After round 2's answers (2026-12-14): D13 counts all shared period code, so F3 stays dominated. D14 replaced by D14b
  (wiring from the machine file; the ring may be static), so K6 is back, level with O1 on known cells. D16 (a machine
  repo brings its own device) recorded as a won't for now, which fits O3 with device crates in the generic repo.
  `frontier.py`: 8 on the frontier, 4 dominated. No checks were run on this update.

- After round 1's first answers (2026-12-14): D8 replaced by D8b (the no-special-case clause is not a must), so O2, F1
  and K8 are no longer not applicable; D13 verified with its meaning; D12 reaches the gRPC handlers, protos, client
  and panel, so the problem is being widened and re-confirmed; the user wants the Pareto frontier of options as an
  overview for a later discussion, not a single decision, and a draft of F3 either way.

- Round 1 (2026-12-14): 90 options from four generators, two of the researcher's, two from the bias check. After the
  checks: O3 (O1's device interface, private until a second repo needs it), O1, F3 and K6 are level on the
  requirements; O3 is ahead on reversibility, a tie-break. O2, F1 and K8 alone are not applicable on D8 as the
  researcher reads its clause, which is put to the user.
