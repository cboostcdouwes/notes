# Device support growth: rounds

> 2026-12-16: notes this log names were moved to `old/` (proposals, review sheets, diagrams, spikes, earlier
> trials, the discovery reports). The log's paths are as they were written; a path that no longer resolves is
> under `old/`.

## Replaced requirements
| # | Requirement | Reason | Source | Replaced by (round) |
|---|---|---|---|---|
| D8 | Every device of the current machine is supported without a special case for it in the shared code: two kinds of axis drive (one with several axes per device), a safety PLC whose layout is read from the device at startup, an IO-Link master with sensors behind its ports, terminals with startup SDO configuration | PolyMX is the first machine on the generic part (D2); a special case is shared code changed for one device (D1) | user, 2026-12-14. Asked: "Must every one of them be supported without a special case for it in the shared code?", with the option "Yes, all of them: a design that needs a special case in shared code for any of them fails". Answer: "All of them, but try to keep the shared core extremely small." Read here as: a variant or match arm per device in shared code is such a special case; this reading is the researcher's and is put to the user in the round 1 report | D8b (round 1) |

## Dropped requirements
| # | Requirement | Why it isn't one (user's reason) | Source | Round |
|---|---|---|---|---|

## Round 0 (problem formulation, 2026-12-14)

Three question calls. Answers, in the user's words:
- What goes wrong when shared code changes: "A risk to other machines, A cost per change, Code change in the cycle
  thread; I was thinking that it would be nice to have an ethernet core that is \"done\" at some point, for stability."
- For which machines: "The current machine, but also future machines with unknown capabilities."
- Who writes device support: "Probably only me (or the people that own ethercat), but work on different devices may
  be in parallel (as has happened in polymx)."
- A capability no kind covers: "Can't say yet".
- Isolation: "Prevented would be nice if there is a cheap way, but tests and reviews are absolutely fine."
- Freeze point: "No fixed point".
- Parallel work in PolyMX: "It caused real trouble".
- Current devices: "All of them, but try to keep the shared core extremely small."
- The problem as written back: "Confirmed".

## Round 1 (2026-12-14)

Discovery: four generators, each given only the title, *Problem* and *Requirements* and a lens. Reports in
`device-support-growth.discovery/`: `r1-automation-field.md` (F), `r1-other-engineering.md` (H), `r1-far-fields.md`
(J), `r1-project.md` (K). 90 options; each is a row in *Options*.

Design-space map. Axes: where device behaviour runs (on the cycle thread as code; on the cycle thread as data or
bytecode; beside the cycle), and what the core knows (devices by name; an interface; nothing but bytes and order).

| | Core knows devices by name | Core knows an interface | Core knows bytes and order only |
|---|---|---|---|
| Code on the cycle thread | O2 | O1, K9, K4, K16, K6 | F3 |
| Data or bytecode on the cycle thread | | F1, K10, K3, F4, H2 | |
| Beside the cycle | | K5 | (H1, J5: merged into K5) |

Empty cells: "devices by name" with data or beside the cycle is 0.0.5 with profiles, covered by O2 and K10; "bytes
only" with data is F3 with configuration-only modules, not generated separately. No further generator was run.

Outside the map: K8 (process), F19 (replace the stack), K21 (fewer shapes), and the two child decisions.

Categories of Phase 3: do nothing (O2); the user's proposal (O1); the documented route (the field's practice is a
unit per device behind a fixed interface with its own registration, and configuration for simple devices: O1 with
K10; EtherCAT's own description files: F1, F4); existing libraries (`linkme`, `inventory`, `ethercat-esi`,
`assert_no_alloc`, the realtime sanitizer: in K9, F4, K8; whole frameworks: F19); how others solved it (the four
reports); the standard library and what the project has (the `Rule` and `RuleKinds` pattern, `SimDevice`: O1); what
was built to judge (the draft is O1's seam); the simplest thing (O2, then O1 with a plain list); radically different
framings (F3, K6, K5, K8, K21).

Draft and run: see *Evaluation* in the log.

Searches: the researcher ran no web search; the four generators did, and each report lists its queries and what
they turned up (F: 34, H and J: in their reports, K: 13 web and four code and notes passes). The researcher read
the prototype (`cycle.rs`, `driver.rs`, `model.rs`, `rules.rs`, `bus.rs`, `runtime.rs`, `types.rs`), the proposal,
`capability-set-options.md`, `generic-polymx-split.md`, `library-replacement.md`, and checked `git log` of
`server/lib/src/subdevice.rs` and commits `7b2c864`, `3af1fcb`, `4087c13`.

Checks: both ran on extracts of the log (`log-sections.py`), without the chat. Their findings and what changed are
in the log's *Independent checks (round 1)*. Ranking before the checks: O1 leading, F3 runner-up, K6 trailing.
After: O3 (added), O1, F3, K6 level; O3 first on reversibility.

Answers to round 1's first question call (2026-12-14), in the user's words:
- Which counts as a special case: "Neither is a must".
- What a small core should give: "A combination: reviewable, few reasons to change, the bugs can be worked out of the
  core once, and there is little to re-test. Make a draft of the bytes and call order either way, although I don't
  know how it would differ from using ethercat directly."
- Where the PolyMX branches met: "Shared Rust device code, gRPC handlers and protos, Python client and panel".
- Remarks: "I would like the pareto frontier of options instead of a single decision; this will be discussed later
  and I need a good overview of the options available."

Answers to round 1's second question call (2026-12-14), in the user's words:
- Widen the problem to the layers above the server's device code: "Keep it to the server".
- What a change to the shared core costs: "Re-testing on the rig, Review of risky code, Upgrades to machines would
  have to be checked more carefully for failures caused by the shared core".
- A ring or wiring change: "Machine file only".
- Remarks: "Consider this: if I were to ask to implement all beckhoff ethercat devices, would that be possible
  without growing the core significantly?"

Answers to round 1's third question call (2026-12-14), in the user's words:
- Windows: "Nice to have".
- One source per device fact: "Once, sim is separate".
- Who reads the overview: "Make all three, I'll pick the right ones based on what seems appropriate".
- Remarks: "This may be separate from this decision: it would be nice for the simulated drivers to be able to talk
  to a digital twin of sorts, some kind of simulation program of the full machine".

## Round 2 (2026-12-14)

Requirements: D8 replaced by D8b; D13, D9, D10, D1's cost verified; D14 added (must); D15 recorded as a won't for
now. Scope unchanged (the server). Deliverable: an overview of the Pareto frontier in three versions, no decision.

Work:
- Second draft, F3 (`device-support-growth.draft/src/blind_core.rs`, `parts.rs`, `tests/blind.rs`), run with
  `cargo test --offline -- --test-threads=1`.
- Matrix re-scored with the changed requirements and with the scoring made even across designs; `frontier.py` run on
  it, and run again after the scenario below with the same result.
- Growth scenario for the whole Beckhoff catalogue: one fact-finding agent
  (`device-support-growth.discovery/r2-beckhoff-catalogue.md`, which lists its pages), read against the prototype and
  the drafts by the researcher; the finding is `beckhoff-catalogue-coverage.md`, saved as its own file on the user's
  request ("Save the beckhoff catalogue finding in a file for later reference."). The researcher checked one claim
  itself: a search of the 0.0.5 server's `server/` for EtherCrab's DC calls and for AoE found none.
- Harms written for every frontier design; reversibility rated per frontier design.

Searches: the researcher ran no web search this round. The fact-finding agent's pages are in its report; they were
read through a summarising fetch tool, with generic terms only.

Options: none added this round.

Checks (round 2): both ran on extracts of the log, without the chat. Before them `frontier.py` gave nine designs on
the frontier (O1 and O3 level, K8, F3, K3, F1, H3, H2, K5). They found the scoring uneven (D6 three ways, D13, D8b
from two code bases, K8 scored as a design). With even rules: seven on the frontier (O1 and O3 level, O2, F1 and H3
with the same cells, H2, K5); F3, K3, K4 and F8 dominated by O1; K6 not applicable; K8 an add-on. What was adopted,
what was not and why: the log's *Independent checks (round 2)*. Re-run by the researcher: the prototype's `Model`
list, `wc -l` of the 0.0.5 drivers, `git show --stat` of `ecc8391`, `b75cca0`, `6f53a2e`. Not re-run: the bias
check's count of files changed on both sides of 119 merges.

Options added in round 2 after the checks: A1 (allocation counter), P1 (short-lived device branches).

Overviews written: `device-support-growth.overview-own.md`, `-ethercat.md`, `-wide.md`. The score table in the
second is generated from the log's *Matrix* and is a snapshot of 2026-12-14.

Replaced requirement (round 2's answers), old row:

| D14 | A change to one machine's ring or wiring (a device added, a signal renamed) is a change to the machine file only, without a rebuild of the server | Not stated | user, round 1: "Machine file only" | must | yes (2026-12-14) |

Answers to round 2's question call (2026-12-14), in the user's words:
- Must a machine's own repo be able to add a device without a release of the generic part: "I'm unsure of the
  implications of the choice. My gut feeling is that it's fine for the generic repo to hold all device drivers,
  possibly in a separate crate or a crate per manufacturer."
- What counts as the core: "All shared period code".
- Why a ring or wiring change may not need a rebuild: "The wiring could be changed on site (possibly to fix a defect
  or something similar), the ring positions could be left static if that helps."
- Remarks: "No remarks".

Not asked: the scope edge (answered from the proposal, open question 9) and the go-ahead for porting a real drive
(put to the user in the chat).

## After round 2: the spike (2026-12-14)

The user's go-ahead, in their words: "yes, port the iX7NH onto the interface", then, while it was being built,
"Implement the others too, I want a full stress test of the design." Later: "restart the agents on opus" (the three
porting agents).

What was built and run: the log's section *The spike*; the workspace is `device-support-growth.spike/`, the three
porting reports are in its `porting/` folder as the agents returned them.

Decisions the researcher took for the ports, none put to the user: one axis kind for both drives, widened (a unit
per target, enable and disable, a disabled state, optional speed and torque) instead of a second kind; a
measurement kind and a safety-block kind in the port; the EK1960's stop record as extra targets that keep the
blocks' status as of the last stop, with a `stop` condition; the IO-Link sensor as a trait the master's crate
publishes; the ECOMODUL's axes in increments, with the light lift's coordination left above the port.

Scoring change: O1 and O3, D5 and D8b to ✓, with the two scoring rules reworded so that they say what ✓ needs.
After the two independent checks on that (the log's *Independent checks (after the spike)*): D1 to ~ for every
row but O2, with its rule reworded; K6's D8b and K4's D5 and D8b to ✓; add-ons A2 and A3; open question 11.
`frontier.py`: 7 on the frontier, 5 dominated; O2 dominated by O1.

No web search in this step.

Walkthrough of the spike's interface (2026-12-14, in the chat). The user's remark: "It seems like the device driver
shouldn't know about the signal names? That smells like improper separation of concerns". Recorded as misfit 11 of
*The spike*. Asked whether this is a requirement or a remark on this interface. The user: "All abstraction that is unnecessary
for the proper operation of the hardware with the guards should go into the binder. Guards were originally
conceived as lambdas defined in the machine implementation, how does that map to the current proposal (O3)?"
Recorded as requirement D17 (not scored, reach open: open question 12) and add-on A4. The mapping of guards was
answered in the chat from `layered-refactor.md:236-281` and the spike's `rules.rs`.

The user, after that answer: "My gut feeling with this design is that it should be able to be simplified in some
radical or tangential ways, while other parts could become unified". Candidates from reading the spike for parallel
structures, added to *Options* as U1 to U3 and S1 to S3, none judged, no generator agents run for them, no web
search.

The user, on those candidates: "The proposal has an events queue, couldn't that be used to pass watched change
events? The simulated devices should probably be buit in the test, as mainly the full integration test would use
simulated devices." Recorded in the rows U2 and S2 of *Options*.

The user, on the four candidates the researcher listed as worth building together (one binder for devices and
rules with names, groups and error context only in it; no declared image sizes; no simulated devices from the
factory; change events on the events queue with conditions folded in and the watched set fixed by kind):
"redraft the spike with all four". Built and run: the log's section *The redraft*; the workspace is
`device-support-growth.redraft/`, the three porting reports are in its `porting/` folder as the agents returned
them, each with what the researcher changed afterwards.

Decisions the researcher took for the redraft, none put to the user: composite kinds stay; a device is labelled
`<model>@<position>` and a rule by its name; a condition is named `<label>.<code>` or `<target>.<code>`; what
counts as a change is fixed per kind in the port (`Value::changed`); the EK1960's stop trigger is a key on the
trigger's own input signal and its outputs carry `output = true`; the exchange failure is a condition target of
the cycle; a target name used twice stops the start.

Not scored, no independent checks, no web search in this step (the log's open question 13).

The user (2026-12-15), after asking what would block drivers for the most common Beckhoff devices: "How would
drivers for io-link or serial devices be made? Could they become an abstraction layer at the non-realtime end?"
Recorded as add-on A5 in *Options*, not judged. Answered in the chat from the redraft's EL6224 and ILR1040, the
port's channels and the proposal's section *IO-Link sensors*; the serial terminal's handshake detail is from the
researcher's memory, unverified. Asked back: whether a protection rule must ever act within the period on a
value from such a device.

The user (2026-12-15), on A5's stream channel: "Would a bounded stream channel have the same dropping issue? Is
there a more general solution to prevent seeped events?" Answered in the chat, nothing built or run: a stream can
refuse bytes and push the wait back to the terminal, a change can't be made to wait; for changes, a change counter
and the period of the last change per target in the state, latching until acknowledged for what must be seen, and
a queue sized from the target count. Not recorded as an option row: the user asked a question and proposed
nothing.

The user (2026-12-15): "Could it be handled by giving a buffer overrun error when the queue is full? I would
assume that if the queue is large enough it could always be handled in time." Recorded under open question 14
with the measured bound (107 targets on the whole machine, 48 bytes per event). No option row: it is U2's drop
and count with a size rule and an explicit error.

The user (2026-12-15): "I suppose an overrun should trigger the safety fallback immediately, but there should
maybe also be a mechanism to bubble up the error immediately so that other safety fallbacks can trigger. Would any
of the existing mechanisms work, or would the hardware STO/PLC be enough to for example stop the robot arm?"
Recorded as open question 15 with the decision it meets (the proposal's GA1) and what 0.0.5 does. Read for the
answer: the proposal's requirement table and failure table, 0.0.5's `config/machine.toml` and `README.md`. Not
read: the safety project, so whether the safety logic's stop includes the robot arm is not known here.

From another session of the user ("Ethercat server higher-level abstractions", 2026-12-15), constraints it
collected from the user's other chats, none put to the user: added to the rows A5 and U3 of *Options*, marked as
such. Checked by the researcher: the per-command `admit` in the redraft's cycle, and which targets a rule owns.
Not recorded here: that session's own topic, a composition layer between the port and the gRPC part (two axes as
one target, the light's gamma curve, the lift offset); it belongs to the split proposal and is written nowhere in
the vault.

The user (2026-12-15), asked whether the composition layer and its constraints should be written into the split
proposal's notes: "Yes, write it in. Be sure to communicate with the other chats about the progress and
orchestrate their work." Found before writing: the session "Ethercat server higher-level abstractions" had written
`composition-layer.md` that afternoon. No second copy made. Added: open question 15 in the split proposal pointing
at the note, and pointers from A5 and open question 15 of this log. The other sessions were told who writes which
file.

Replies from the other sessions (2026-12-15). Debug panel chat: no conflict; its two facts are under open question
14. Simulation chat: the keying of a simulation bridge on machine-file names is proposed, not settled (A5's row
reworded); "`SimBus` is not affected by the layer" was not its statement; repeatable runs under lockstep hold
below the port only, with or without the layer, and it puts a rewording of the proposal's question 14 to the user
in its own chat.

Replies from the other sessions, continued (2026-12-15). Abstractions chat: `composition-layer.md` updated (status
line, the division of files, the three refinements); the EL6224 writes its port settings in OP, not before it
(checked: `Moment::Op` in the redraft, `op_init` in 0.0.5; the log never said otherwise, an answer in the chat
did and was corrected there). Flipper interlock chat: the interlock names only real targets; the proposal's open
question 13 is unchanged; one sequence added to U3's row; one finding recorded as item 8 of *The redraft* (a held
guard over an axis refuses a stop).

From the session "Simulated bus digital twin feasibility" (2026-12-15), which is closing: the user parked
simulation beyond the devices as a future extension point that other designs must not rule out. Checked: the
entry is in `TODO.md`. Recorded as requirement D18, unverified here and not scored.

The flipper interlock chat (2026-12-15) withdrew its proposed rule that a held guard over an axis must not refuse
a stop: by its report the user rejected it as far too narrow for what guards are meant to be; what a guard
refuses stays the guard's own logic. Item 8 of *The redraft* is no longer a misfit and no proposed rule; the
fact about the built-in held guard stays as a note under the list. The user's words on this are not known here.

The user (2026-12-15): "Create a high-level overview of the proposal for someone that only knows of the current
0.0.5 code." Read as the split proposal. Written:
`ethercat-server-split-architecture-proposal.overview-0.0.5.md`. Existing overviews found first: the proposal's
own *Summary*, and the three overviews of this research, none for this reader.

The user's statement on periodic values and edges (2026-12-15, in the debug-panel chat, relayed by that session):
recorded word for word under open question 14, with what the redraft already has for it. Open: what "guard"
means there.

The user (2026-12-15): "I think there are several more fundamental design decisions that are central to this
proposal or the derivations, start a list of the fundamental questions, I will choose the ones to focus on."
Written: `split-design-fundamental-questions.md`, sixteen questions with their standing and sources. Found while
reading for it: the generic split's assumption A1 (0.0.5's leases and fallback carry over) and a reversal of GA1
noted as pending in `TODO.md` since the review of 2026-11-11; both bear on this log's open question 15.

The user (2026-12-15): "For the design discussion I will have, I want to make a overview of the concrete
high-level choices that have already been made by me, and the open points (I will review them and possibly
reorder them) each with SHORT bullet point pros and cons, possibly with the plantuml architecture diagrams as a
reference. I will also make more diagrams later such as for the driver interface." Written:
`split-design-discussion.md`. Overlapping notes found first: `split-design-fundamental-questions.md` (the
questions, without options) and the proposal overview for readers of 0.0.5.

The user (2026-12-15), an aside on the proposal's thread-structure diagram, three requests: "in the proposal
thread structure, make the ethercat ring and simbus two separate boxes inside one box to show their
interchangability."; "Does the SimBus not have SDO reads/writes?"; "Both would go through a Bus trait instead as
far as I can tell, could the two theads connect to the trait, then the trait to the two implementations?"
Changed: `proposal-thread-communication.puml` (diagram `proposal-thread-structure`): cycle thread and mailbox
thread connect to a `Bus` trait node, which connects to a box holding `EthercrabBus` and `SimBus`. Checked
against the prototype's `bus.rs` and `sim.rs` (`Bus` with its `BusMailbox`, both implemented by each). SVGs
rendered again.

The user (2026-12-15) gave the list of points for the review, with the note "I will use "machine protection"
instead of "safety"", and asked: "rework the split-design-decision document to be about these points in a
logical top-down reading and discussion order, grouping the items into larger sections in the process."
Done: `split-design-discussion.md` rewritten in sections (the shape, machine protection, what clients see,
putting a machine together, devices, a composition layer, growth), each open question inside its section. Blocks
of the first version that are not on the list: moved unchanged to `split-design-discussion.parked.md`. New points
on the list that had no block before: front ends, a client waiting on a specified condition, the configuration
at start, the 0.0.5 stop record and counters in the layer, raw values as a client option, exotic hardware; their
options are the researcher's, not judged by the user. Three diagrams the list names are not drawn.

From the chat "Ethercat server higher-level abstractions" (2026-12-15): three refinements to the sheet's section
on the layer (a counter of every reading can't be built from change events; the layer has a time only for the
periods it saw; a per-client view is the front end's work), checked against `ilr1040.rs` and
`ilr-acquisition-timestamps.md` in 0.0.5 and applied. Reported by that chat as the user's question there: "With
the frontend being swappable, would the current gRPC interface fit onto it, so that clients can use the new
server architecture without much change?" Its answer (Claude's, not judged by the user) is summarised in the
sheet's block on front ends and pointed at from fundamental question 16.

The user (2026-12-15): "Make the cycle diagram a really simple graph with the loop shown and possibly where the
guards would act and the communication to each subsystem in every part." Made: `proposal-cycle.dot`, rendered
to `proposal-cycle.svg` with Graphviz neato and fixed positions (PlantUML's layout did not keep the steps in
order); embedded in the sheet's block on guards in the realtime part. Content from the proposal's *Realtime
part*, *The port* and *Mailbox channel*.

From the chat "Ethercat server higher-level abstractions" (2026-12-15), as findings of the release-integration
chat, not checked here: every client goes through the Python package `ethercat_client`, pinned in four places;
clients branch on gRPC's error type and status codes. Added to the sheet's block on front ends as reported.

The user (2026-12-15): "Make the other diagrams". Made, each a Graphviz file with fixed positions and its SVG,
embedded in the sheet where its placeholder stood: `proposal-config-start.dot` (the machine file's parts and the
start order, from `machine.rs` and `build` in the redraft's `cycle.rs`), `proposal-driver-interface.dot` (the
parts list, binder, factory, device, guard kind, bus trait and simulated device, from the redraft's `bind.rs`,
`device.rs`, `rules.rs`, `sim.rs`), `proposal-simulation.dot` (simulated devices, a plant step, a bridge, the
Gazebo world and the robot simulation, from the proposal's open question 14; proposed parts dashed).

The user (2026-12-15): "If possible add an image of the simulated gazebo world under the diagram". The spike
folder held no picture. Rendered one: a copy of its generated world with a camera and the sensors system added,
run headless (`gz sim -s -r --headless-rendering`, software rendering) in a container of its own from the
spike's image, one saved frame; the container was removed and the spike folder not touched. The camera renders
only while its topic has a subscriber. Saved as `proposal-simulation-gazebo-world.png`, embedded in the sheet
under the simulation diagram.

The user (2026-12-15): "Make a diagram of the draft of the composition layer too". Made:
`proposal-composition-layer.dot` with its SVG, from `composition-layer.md` (*Proposal*, *What it needs from
outside itself*, *Limits*), embedded in the sheet's block on the layer. The chat that owns the note was told.

The user (2026-12-15): "Would it be possible in the current achitecture to have a debug switch to allow
arbitrary SDO read/writes for diagnostic purposes?" Answered from the proposal's *Mailbox channel* and the
prototype (`ReadSdo`, `sdo_read` in `ethercat-port/src/mailbox.rs`): reads of any object exist; the channel is
designed with a write path (Q6) that the prototype leaves out; client writes are excluded by an assumption of
the proposal, not by a decision of the user, and a planned test asserts it. Not recorded in the sheet.

The user (2026-12-15): "The gRPC state is copied from the state tripple buffer, what advantages does that have
over using the tripple buffer directly?" and "Would this keep stable immutable snapshots for the readers?"
Answered from the prototype (`ethercat-grpc/src/lib.rs`, the pump; `service.rs`, `latest` and the watch stream):
the buffer has one reader, the pump, which puts each period's state in a new `Arc<State>`; a handler clones the
`Arc` and keeps that state unchanged while it holds it. Not recorded in the sheet.

The user (2026-12-16): "The guards would become generic functions that run in the realtime part, with the
user-defined guards becoming virtual outputs and conditions becoming virtual inputs." Recorded as option A6, not
judged. Checked against the redraft: guards are kinds bound from the machine file and run in the period
(`rules.rs`); a held guard and a condition are already targets, of the kinds `HeldGuard` and `Condition`
(`ethercat-port/src/types.rs`); the cycle treats both as never stale (`own_state`). Asked the user what
"user-defined" and "generic" mean here. Not recorded in the sheet.

The user (2026-12-16): "Here is the direction I want to move in: "guards" are no longer just for machine
protection, but instead for any behavior that must run in the realtime subsystem. What would be a better name
for this system?" A direction, not yet a requirement of the log: it widens A6 from protection to any realtime
behaviour. Names in use, checked: the proposal and the code say "rule" (`Rule`, `RuleKind`); the sheet says
"guard"; "block" is the EK1960's (`TargetKind::SafetyBlock`, the sheet's "block table"); "function block"
appears in neither the sheet, the proposal nor the layer note. Names weighed in the chat: function block, rule,
behaviour, logic, controller, component. Open from the earlier answer: what "user-defined" means in A6. Asked:
which behaviour that is not protection has to run in the period. The chat that owns the layer note was told, in
the user's words.

**Withdrawn by that chat, see the next entry.** From the chat "Ethercat server higher-level abstractions" (2026-12-16), its reading of the widened A6, not
judged by the user and not checked here beyond the rule interface (`rules.rs`: `admit`, `evaluate`, `apply`,
`may_apply`; `Actions` forces a level, forces analog counts, stops an axis). Recorded in `composition-layer.md`
by that chat.
- Below the port, as functions: two axes as one (a virtual axis target; both drives commanded in one step of
  one period, so both-or-neither holds without U3 and a guard can name the combined axis), the light curve (a
  virtual output that writes the real one), the lift offset (a virtual output holding a number; needs a kind
  for a number), the stop record and counters (latched or counted in the period of the edge, shown as virtual
  inputs; covers two items of *Lost function*).
- Gone with the layer for these cases: the second port and its thread, the pass-through of period numbers and
  `events_lost`, open question 15 (the layer hiding a stalled front end), which description a front end sees.
- Missing in the rule interface: a command of any kind to a function's own target, with its own outcome;
  actions per kind on other targets (move an axis: misfit 6, A3); readings of any kind on its own targets; a
  defined order between functions, a protective one last.
- Costs: more logic on the cycle thread, bounded by tests and review only (D6); it reverses the premise of the
  user's question of 2026-12-14 that put such logic outside the realtime part, and the user has not said that
  premise is dropped.
- Stays above the port: work that may block or allocate (A5), anything per client, history that needs storage.

From the chat "Ethercat server higher-level abstractions" (2026-12-16): it withdraws the reading above. Reported
as the user's words in that chat, not heard here: "This would not apply to the composition layer, disregard it
for now". So the layer's cases (two axes as one, the light's curve, the lift offset, the stop record and
counters) are not read as realtime functions under A6; `composition-layer.md` says nothing follows from A6 for
the layer. The same holds for this chat's own remark to the user that the direction "moves work out of the
proposed composition layer". Which behaviours A6 is meant for stays asked here and unanswered.

The user (2026-12-16): "Stop communicating for now, the communication seems to cause misunderstandings while I
work on the draft." From here no messages to the other chats, and nothing relayed to them, until the user says
otherwise; this replaces the instruction of 2026-12-15 to keep them informed.

The user (2026-12-16): "I think function block would be a good name, let's adopt that. The function blocks and
virtual in- and outputs would be specified in the main of the machine repo's server crate." The name is the
user's decision: "function block" for what the proposal and the code call a rule and the sheet a guard. Whether
"guard" stays as the name of a protective function block was proposed by the researcher and is not answered.
The second sentence is the sheet's option "All in code" for function blocks (devices and signals stay in the
machine file, decision of 2026-12-14). Checked against the redraft: the machine's list (`polymx-machine`,
`parts()`) is a library function its tests call, there is no `main.rs`; a rule's own targets are named by the
binder after the machine file's entry (`bind.rs`, `held_guard`, `condition`). Put to the user: a list written
in `main.rs` itself is out of reach of tests and of a simulated server; a block's numbers are then compiled in;
a check of the machine file needs the machine's own binary. Asked: whether any number of a block has to change
on site without a build. Not sent to the other chats (the user's instruction of the same day). The sheet, the
diagrams and the proposal still say guard and rule.

The user (2026-12-16), on whether a function block's numbers have to change on site without a build: "For now
they would be specified as code only". So function blocks, their virtual inputs and outputs and their numbers
are code in the machine repo's server crate; nothing of them is in the machine file. "For now": not a
requirement that they never move to the file.

The user (2026-12-16): "With the safety triggered the machine should be completely safe, as the safety
controller disables all moving parts. Could spikes be ran on the IPC with real hardware? For instance, I've
connected output 6 at index 4 to input 6 at index 2 for a latency test." Answered, nothing run and nothing
written. Read in the 0.0.5 repo (`config/machine.toml`, `docs/knowledge/drive-sto-and-homing.md`,
`hardware-qualification.md`): the slide drive's STO on an e-stop is documented; the EK1960's program stops the
cell when the server's output `SafetyEthercatSafe` reads false; what removes power from the light lift's
amplifier and the flipper's air on a trip, and whether the trip stops the robot arm, is written nowhere read
here. Every channel at index 4 is assigned in the machine file: counted from 0, channel 6 is
`ResetButtonLight`; counted from 1, the sixth is `VisionLightSideEnable`. At index 2 both candidates are
unassigned. Not checked on a datasheet in this session, from memory: the EL1008's input filter is 3 ms. Asked:
which numbering, and whether a loopback spike is wanted.

The user (2026-12-16): "A trip disables all motors (including the light lift), all air pressure through the
safety valve, and the robot arm (with its safety stop). The vacuum and release valves would be ineffective
without the air pressure. None of the safe systems can be reset or triggered without an explicit user reset
(using the reset button), so any spike code run on the system should in theory be completely safe." This is
the user's statement of what a trip covers, robot arm included (open until now). Checked in
`config/machine.toml` of the 0.0.5 repo: the reset buttons are inputs of the EK1960 itself
(`saf_reset1_pressed`, `saf_reset2_pressed`, a reset in steps), not signals the server passes on; the server
writes three bits to the EK1960 (`ErrorAcknowledgement`, `saf_ethercat_safe`, `saf_cmd_dv_test`). Not read
anywhere: what `saf_cmd_dv_test` does to the air while the cell is stopped. Outside motors and air: the
`BarcodeLaser` output.

The user (2026-12-16), correcting the loopback: "the indexes would be 2 and 5, with "6" being another mistake,
it's 4 for both as shown on the EL*008, counted from 1". So: output 4 of the EL2008 at ring index 5 to input 4
of the EL1008 at ring index 2; in the machine file's counting from 0 that is channel 3 on both. Checked in
`config/machine.toml`: nothing is assigned at index 5, and at index 2 only channels 0 and 7 are. The remark
above about `ResetButtonLight` and `VisionLightSideEnable` no longer applies.

The user (2026-12-16): "write the loopback spike and try to run it directly on the IPC". Written:
`ring-loopback.spike/` (EtherCrab as in 0.0.5 and the prototype; only the two looped terminals go to OP, the
rest of the ring stays in PRE-OP; refuses OP unless the output index holds an `EL2*` and the input index an
`EL1*`; per period the wake-up lateness and the exchange time, per edge the periods until the level is read
back and a bracket for the signal's delay). Its tests pass and it builds as a static binary
(`x86_64-unknown-linux-musl`, the target was already installed); started without a ring it ends with a PDU
timeout, as expected. Not run on the rig: `ssh` with this PC's key is refused by both hosts of `~/.ssh/config`
(`cboost-dd-test`, `polymx-qc`; publickey offered, password asked). Nothing was started or stopped anywhere.

The user (2026-12-16): "Ssh should be open, transfer the binary into `~/ethercat-split-spikes/`". Copied to
`polymx-qc` over the user's open connection (`cboost-dd-test` still refuses the key); checksum equal on both
ends; the binary starts there. Read only, nothing changed on the host: the containers `polymx-ethercat-server`,
`polymx-ethercat-panel` and `polymx-hmi` are up, the server on the interface its command line names; the login
is in the `docker` group and has no password-less `sudo`. Not run.

The user (2026-12-16): "yes, stop the server, run it and start it again". Done on `polymx-qc`: `docker stop
polymx-ethercat-server`, one run of the spike in a privileged container from the server's image, `docker start`
of the same container; it reached OP again and its update loop started. The mailbox error line for the slide
drive in its start-up log is also in the start before the run. Output and reading in
`ring-loopback.spike/RESULTS.md`. This is the first run of anything of this research on the real ring; it is
the spike only, not the prototype or the redraft.

The user (2026-12-16): "I think this proves that testing on real hardware is feasible. For now, let's use the
simulated bus to design the system further, first by working out the details on how the function blocks and
virtual inputs/outputs should work. Show what code the machine's main would write to create a function, like
for instance the green lamp turning on when a pallet is at input A." Answered with a sketch in the chat, not
compiled: the machine crate's library function binds names to handles and registers a closure per function
block; `main` passes that function to the server library. Based on the redraft's binder and rule calls
(`bind.rs`: `input`, `output`; `rules.rs`: `View::input`, `Actions::force`), where the same lamp today takes a
kind, a config type, two impls and a machine-file entry. Put to the user as open: who may write an output a
function block drives; what a block does while an input is not known; whether a block is a closure, a type, or
both. Nothing written to the redraft.

The user (2026-12-16), on the sketch: "I don't like the `main_with` pattern, the machine main should construct
the server instead as a local object". So the server library gives a server type; the machine's `main`
constructs it, adds its devices and function blocks to it and runs it. `main_with` is the prototype's entry
point (`ethercat-server/src/lib.rs`). Sketch redone in the chat, not compiled. The three questions of the
previous entry are still open.

The user (2026-12-16): "The realtime server should not know anything about machine files, that would be a
utility of the generic server crate, which the machine would use to create a configuration for the realtime
server." So the realtime part takes a configuration built in code; reading a machine file into such a
configuration is a utility one layer up, and the machine's `main` calls it. In the redraft the machine file's
types and the TOML decoding are in the realtime crate (`ethercat-realtime/src/machine.rs`, `bind.rs`
`Entry::config`; `toml` and `serde` in its `Cargo.toml`), so this moves them out. Sketch redone in the chat,
not compiled. Asked: whether device crates may still carry the decoding of their own table.

The user (2026-12-16): "What would the interface be for adding a frontend to the machine server?" Answered with
a sketch in the chat, not compiled, from the prototype's port (`ethercat-port/src/channels.rs`: `Commands`,
`Updates`, `Mailbox`, the description) and its server (`ethercat-server/src/lib.rs`: `start` gives the port and
the cycle thread, `serve` of the gRPC part takes the port). The port has one reader and one writer, so one
front end can own it; several at once need the parts that today sit in the gRPC part (pump, gate, ledger,
holders) moved under all of them. Put to the user as the choice: a front end takes the port itself, or a shared
handle from a part that owns the port.

The user (2026-12-16): "The name "block" should be changed as right now it does not indicate that it is a
function that runs in the cycle." Said of the sketches' `config.block(...)`. Proposed in the chat: "cycle
function" (`config.cycle_function(...)`), with `every_period`, `cyclic` and `function_block` as the others
weighed. Asked: whether this replaces the term "function block" adopted earlier the same day, or only the
call's name.

The user (2026-12-16): "Option A for the port ownership. Rename the block function to `function_block`."
Decided by the user: a front end takes the port itself, so a server has one front end; the fan-out of state,
the routing of outcomes and the holders stay in that front end, as in the prototype's gRPC part. The call that
adds a function block is `function_block`; the term stays "function block". Still open from the same sketches:
who may write an output a function block drives; what a function block does while an input is not known;
closure, type or both; whether device crates carry the decoding of their own table of the machine file.

The user (2026-12-16): "Holder tracking is dropped with virtual outputs as its semi-replacement: its use was for
client-held guards, a virtual output could be read by a function block, then used as a machine protection guard
in a function block; as long as a virtual output is used by only one client that should be enough, since the
actual startup and orchestration of the machine will ensure there is only one process for every client."
Decided by the user; recorded on A6. It changes the split proposal's Q8 (from the user, 2026-11-12: "The gRPC
part enforces that only the holder releases") and its section *Client-held guards* (holders, `Hello` with a
client id, the refusal of a second apply and of a release by another client); the proposal is not edited.
Put to the user: one process per client does not cover another kind of client (the debug panel, the HMI)
writing the same virtual output; a release by anyone is also the operator release the proposal lacks (its open
question 11); and a guard as a per-period closure can override an output but cannot refuse a command or an
apply, which the redraft's rules do in `admit` and `may_apply`. Not sent to the other chats.

The user (2026-12-16): "The panel will not be used during production, and allowing it to toggle guards is a
positive feature for testing. Yes, function blocks should be able to override commands, which would make it a
special kind of function. The server could allow a function to be run every cycle (currently `function_block`)
or on every command (would be more like a guard), could there be a unified interface for the two?" Decided by
the user: any client may write a guard's virtual output, the panel included; a function can act on a command
before it reaches its target. Proposed in the chat, not compiled: one trait with a call per command and a call
per period, both with a default that does nothing (the shape of the redraft's `Rule`: `admit`, `evaluate`), and
two closure shortcuts that each fill one of the calls; a write to a virtual output passes the same per-command
call, which replaces `may_apply`. Asked: whether a function may only refuse a command or also change its value.

The user (2026-12-16): "I would rather not have the functionblock trait in between, I think making config have
`on_cycle` and `on_command` would be a clean way to implement it. The guards and functions would be executed in
the order they are added, so that the configuration code reads cleanly and has a clear logic." Decided by the
user: no trait; the configuration takes closures through `on_cycle` and `on_command`; each runs in the order
added. This replaces the call name `function_block` of earlier the same day. Follows, said in the chat: a
reusable function block is a plain function that takes the configuration and makes these calls; state shared
by an `on_command` and an `on_cycle` closure goes through a virtual target or a value the configuration hands
out, since both closures move to the cycle thread.

The user (2026-12-16): "Leave out config.variable, on_command may set virtual inputs." Decided by the user.
Then an example to work out: a sorter where a client, after a camera's verdict, sets a virtual output that
asks for the next item to be ejected; the realtime part waits for a distance sensor to show the item has
passed, opens an air valve several cycles later and closes it several cycles after that. Narrowed by the user:
"keep it simple and only consider reading the output from the cycle function, I'm confident that setting the
output from the function would work." Answered with a sketch in the chat, not compiled: one `on_cycle` closure
whose captured variables hold the step and the last sensor state. It assumes a function can read a
measurement, which a rule of the redraft cannot yet.

The user (2026-12-16): "It should probably be settled which directions the virtual inputs/outputs face
semantically, I am thinking of framing everything from the client's point of view, or could there be a better
naming scheme?" Answered: the client's point of view, as the port's kinds already are for wired signals
(`TargetKind::writable`: a client writes outputs, reads inputs); a function block then stands on the hardware
side of a virtual signal, reading virtual outputs and setting virtual inputs, as a device's driver does with its
image. Weighed against it: the function block's point of view (the PLC's `VAR_INPUT`, `VAR_OUTPUT`, the
opposite), and names without a direction (request and status). Not yet confirmed by the user.

The user (2026-12-16): "Is there any difference at all between the two, as they can both be read, written, and
watched?" Answered: one difference, whether a client's write is accepted (and so whether a write passes
`on_command`); a function block reads and sets both, a client reads and watches both. Proposed: one thing, a
virtual signal, with that as a property, which also removes the question of direction. Not decided.

The user (2026-12-16): "Use virtual_signal with client_writable". Decided by the user: one kind of virtual
signal, made with `config.virtual_signal(name, initial)`; `client_writable()` lets a client's write through as
a command, otherwise it is refused. The terms "virtual input" and "virtual output" remain only as what a client
sees in the description (the port's kinds for read-only and writable).

State of the sketched interface after this day's decisions by the user, nothing compiled: the machine's `main`
constructs the server as a local object; a utility of the generic server crate turns the machine file into the
realtime part's configuration, which itself knows no file; function blocks are code only, added with
`config.on_cycle(name, closure)` and `config.on_command(name, closure)`, no trait, each run in the order added;
`on_command` may refuse a command and may set virtual signals; no `config.variable`; a client-held guard is a
client-writable virtual signal, no holder tracking, any client including the panel may write it; a front end
takes the port itself (one front end per server). Open: whether `on_command` may change a command's value;
whether a function that drives a wired output owns it; what a read gives while an input is not known; whether
a device crate carries the decoding of its own table of the machine file; whether "guard" stays as the name of
a protective function block.

The user (2026-12-16): "The sorter example is a state machine, could the function be an async function with
`io` having a method that waits for a cycle?" Checked with a spike, `async-sequence.spike/` (no dependencies;
its tests pass): the cycle polls the function's future once per period with `Waker::noop()`, a `next_cycle`
future is the only thing that suspends it, the future is boxed once at the start, and the function's `io` is an
owned handle to the cycle's values so that it can be kept across cycles. The ejector written that way opens the
valve in the same cycles as the explicit state machine would. Said in the chat as its costs: where a suspended
sequence stands cannot be read or reset from outside; awaiting anything but the cycle never completes, or
panics for a future that needs a runtime; outputs are set at transitions, not recomputed every cycle. It can sit
on top of `on_cycle` without a change to the core.

The user (2026-12-16): "I would rename the `cycles` function to `wait_cycles`. The example could maybe refuse a
high write to the eject signal if the server is still waiting on an object to blast, would that work with this
proposed system?" Renamed in `async-sequence.spike/` (tests pass). Answered: yes, with an `on_command` function
that refuses a write of true to the request signal while the signal is still true; commands run before the
cycle functions, and a function's own `set` of the signal is not a command. Refusing also during the delay and
the blast needs a signal the sequence sets itself, since where a sequence stands cannot be read from outside.
Sketch in the chat, not compiled; the spike has no command path.

The user (2026-12-16): "If the valve could be refused by a later `on_command`, what would happen to the sequence
writes?" Answered: under the rules sketched so far nothing, because a function's `set` is not a command and
passes no `on_command`; a guard that has to stop a function's write overrides the output in an `on_cycle` added
later, and the sequence does not learn of it. Put to the user as the alternative: a function's write that
changes a value passes the `on_command` functions too, `set` returns the refusal, and the command names who
wrote. Either way a condition that appears while an output is already on needs an `on_cycle` override, since
`on_command` judges only the moment of a write. This also withdraws the earlier remark that two functions
driving one output is a start error: with overrides the order added decides, the last `set` in a cycle wins.
Not decided.

The user (2026-12-16): "This would open the door to a lot of internal loops and cycles, let's keep it simple and
assume that anything that runs in the realtime loop is vetted and behaves properly, it will have to be
documented that user should take great care when writing realtime functions, and leave most work for clients."
Decided by the user: a function's write is not a command and passes no `on_command`; what runs in the realtime
loop is trusted. To document with the interface: realtime functions are written with great care and kept few,
and most work belongs in clients. Taken by the researcher as following from it, said to the user and not yet
confirmed: no ownership of a wired output either; within a cycle the commands are applied first and the
functions run after, in the order added, and the last `set` wins.

The user (2026-12-16): "on_command would also get the full `io` (without waiting utilities), so it could drive
outputs in any way." Decided by the user: an `on_command` function reads and sets any signal, wired or virtual,
as an `on_cycle` function does; it cannot wait. Taken by the researcher as following from it, said to the user:
the command itself is not altered; a function that wants another value refuses the command and sets that value
itself, so the client is never told "applied" for a value it did not send. Per command the functions run in the
order added, the first refusal ends it, and what earlier functions set before that stays. If none refuses, the
command is applied after them, over anything they set on its target.

The user (2026-12-16): "`io.read` gives `None`, device crates could decode their own table, but I'm not entirely
happy that the end-user configuration format would be mixed with device driver code." Decided by the user: a
read of a signal that is not known gives `None`. Allowed, with a reservation: a device crate decodes its own
table of the machine file. Put to the user as ways to keep the format out of driver code: the device crate has
only a typed configuration type, and filling it from a file is (a) a derive on that type behind a feature of
the crate, (b) written in the machine's crate per model, or (c) driven by a list of parameters the device
declares as data. Not decided.

The user (2026-12-16): "The trials are your scratch space, build it with the derive behind a feature and try
running a test. The ring could be built in code (it would have a config flag to allow/reject a topology
mismatch), with the wiring specified in the machine file, or it could be entirely in the machine file. What
would be the advantages be of either?" Standing permission taken from it: the trial folders in the notes are
the researcher's to build in. The question answered in the chat with a comparison; the researcher's pick, not
confirmed: the ring in code, the wiring in the file, the file naming a device by a name given in code. Build
started: `function-blocks.draft/`, a copy of the redraft, with `BRIEF.md` (the day's decisions, two stages:
function blocks in the cycle; configuration in code with the machine-file utility in a crate of its own and the
derive behind a feature). Given to one subagent; its report goes to `function-blocks.draft/REPORT.md`.

The user (2026-12-16): "It doesn't sound like there is much advantage to putting the ring in the code. What
would the cost be (in binary size or compile time) of having all drivers in the machine binary?" The first
sentence is a leaning towards the ring in the machine file, not worded as a decision. Measured on the redraft
(unchanged), with three scratch binaries outside the notes that only build the list of parts, release,
stripped, without the EtherCrab bus: no device family 468488 bytes, the Beckhoff terminals 514336, every family
of the current machine 1389784. A clean release build of the last, 12 cores: 8.2 s wall; compiler time per
device crate between 1.4 s and 2.4 s (`cargo build --timings`), simulated devices included. For scale: the
0.0.5 server binary in its image is 10005440 bytes.

`function-blocks.draft/` built by the subagent (2026-12-16), both stages; its own account is `REPORT.md` there.
Checked by the researcher: the workspace's tests pass (`cargo test --offline --workspace --no-default-features`,
exit 0); `cargo tree -p ethercat-realtime --no-default-features` names neither `serde` nor `toml`; the example
`main` (`crates/ethercat-machine-file/examples/clamp.rs`) runs on the simulated ring; the tests of the green
lamp, the flipper hold and the ejector are in `crates/polymx-machine/tests/machine.rs`, a machine built in code
without a file in `crates/ethercat-devices-beckhoff/tests/in_code.rs`. Not met: the device crates still depend
on `serde` and `toml` without the `machine-file` feature, because they read their embedded profile files with
them; the feature gates the derives of the machine-file types only. Choices the subagent made where the brief
was silent are listed in its report (among them: virtual signals are digital only; a handle asked by a wrong
name is reported at `start`, not at the call; a command to a virtual signal that a cycle function sets again in
the same period is still reported applied; the realtime crate's integration tests moved to the machine-file
crate). One baseline build wrote its intermediates to the user's cargo build cache instead of the scratch
directory.

The user (2026-12-16): "Could the simulated bus be compared to the real bus while the tests run?" Answered: yes
in structure, as a third bus that wraps the real and the simulated one behind the same `Bus` calls
(`function-blocks.draft/crates/ethercat-realtime/src/bus.rs`), passes every call to both and reports where
they differ. Comparable exactly: the start-up (identities, SDO reads and writes, image sizes). Comparable with
a tolerance in time: what a device answers to outputs (a drive's status word, the EK1960's echo). Not
comparable: inputs that depend on the world, since a test moves the simulated world and cannot move the real
one, unless the signal is wired back as in the loopback. Related: the parked block "How is a simulated device
checked against the real one?" (recordings from the rig, none exist). Nothing built.

The user (2026-12-16): "I think the recording would be the better shape." Chosen by the user over a live
comparison on the rig: the real ring's start-up and answers are recorded once, and the tests check the
simulated devices against the recording. Put to the user as the next choice: what makes the recording, the
draft's own drivers started on the ring through a recording bus, or a capture of the 0.0.5 server's start.
Nothing built.

The user (2026-12-16): "I think the recording would mostly be a one-time sanity check, it might be better if it
isn't some large baked in functionality in the generic server." So no recording or replay in the generic
server or the realtime crate. Proposed in the chat: a tool of its own beside the server, whose only hook is the
`Bus` trait (a wrapper that passes calls on and writes them down), run once on the rig, then the same start
run on the simulated ring and the two compared in a report; the recording kept as evidence, no test bound to
it. Nothing built.

The user (2026-12-16): "Build it, then I would like to move on to the other design aspects that are yet to be
settled. Start a design document for the final server architecture and its parts, with specific detail about
the interfaces and contracts between the parts." The recorder: given to a subagent as one new crate in
`function-blocks.draft/`, with the realtime and port crates not to be changed. The document: started as
`server-architecture.md` (the parts; the start; the configuration with function blocks and virtual signals;
the machine file; the device, bus and port interfaces with their contracts; one cycle; failures; what changed
against the split proposal; open points in a proposed order). Each item carries decided with its date, built,
carried over or open. The split proposal is not edited.

**Code blocks in the design document (2026-12-16).** You: "I'd like to have code blocks for every part to make
them concrete in the design and so that I can review the usage and interfaces." Added to every section of
`server-architecture.md` that describes an interface: the signatures and a usage example, taken from
`function-blocks.draft/` with the file named above each block. Two blocks are not the trial's: the `main` on a
real ring (a sketch; its front-end step and the block in *Front end and clients* are the prototype's gRPC
entry, which the trial does not have).

**Overview at the start of the design document (2026-12-16).** You: "I would like to have the extremely
high-level overview at the start, for example the crates, what a machine would use or how the systems interact
as a whole. Could a diagram help?" Added an *Overview* section before *The parts* with two diagrams
(`server-overview.puml`: `server-crates.svg`, the crates and their dependencies as the trial's `Cargo.toml`
files give them; `server-runtime.svg`, one process at the start and while it runs) and a table of what a
machine's server crate takes from the generic part. Also asked and answered: a machine file does not exclude
building in code, but in the trial a device comes wholly from one of the two (devices are added in ring order,
and a device's signals are given with it).

**Bus recorder built (2026-12-16).** The subagent's crate `function-blocks.draft/crates/ethercat-bus-recorder/`
(its account: that crate's `README.md`). Checked here: the workspace's tests pass with the new crate; no file
of `ethercat-realtime` or `ethercat-port` is newer than the recorder's start; two recordings of the simulated
ring to PRE-OP compare equal, an edited answer is reported as a difference with a non-zero exit code, and a
call without `--sim` or `--interface` opens nothing. Not checked: the path on a real interface, which compiles
and never ran. Found by it:
- The static build for the rig's PC fails in `ethercat-realtime/src/runtime.rs` at the `libc::sched_param`
  literal (musl's struct has more fields); the same fault and fix as in the loopback spike. Not fixed, the
  realtime crate was not the subagent's to change.
- A recording to PRE-OP is not read-only on the real ring: the drivers make their start-up writes, among them
  the iX7NH's parameters that the drive saves when they differ.
- A refused SDO will always show as a difference: the real bus turns every SDO error into text
  (`ethercrab_bus.rs`), the simulated ring gives the abort code.
- Its own choices, open: a PRE-OP recording stops before the process data mapping, so it lacks the mapping,
  the image sizes and the writes before SAFE-OP; the recorder depends on `polymx-machine` and so is that
  machine's tool, not a generic one.

**The design document cut down to what is final (2026-12-16).** You: "I'd like the final design document to be
readable for people that know only the 0.0.5 design, so the high level overview of the systems will have to be
laid out at the start. Think of it as a pitch or a presentation with some extra text. For the parts of the
design that are not settled yet, replace the whole section with a `# TODO: section about the part` so the
document does not contain any information that is not considered final." Done as: `server-architecture.md`
rewritten (0.0.5 against the split in one page with two diagrams, why, terms, the parts, where each piece of
0.0.5 goes, `main`, function blocks, virtual signals, the machine file, one cycle, testing). Taken as settled:
what you decided, with the dates in this log and in `split-design-discussion.md` (*Made*). Replaced by a TODO
heading, their text moved to `server-architecture.unsettled.md`: a ring that does not match; the machine
file's format and where the ring is listed; the device family interface; the bus interface; the port's
contract; the front end and the client protocol; a quiet client; a stop path; failures; machine logic above the
port; diagnostics and SDO access; converting 0.0.5. Claude's own calls in this, for you to correct: the bus and
port interfaces count as not settled in their detail (carried over, never confirmed), while "a bus interface
with a real and a simulated ring" and "commands down, state and events up" are stated as settled; small open
points inside settled sections (a function moving an axis, numeric virtual signals, the name "guard") are left
out of the document and stay in the unsettled file's *Open points*. New diagram `server-today.svg` (0.0.5 at the
same height as the other two); the mailbox thread is no longer drawn.

**Decisions after the first read of the final document (2026-12-16).** You: "The bus and port interface is
accepted. Function blocks can do anything. Virtual signals can have values other than bools, just like any
sensor. Guard stays as a name only for specific function blocks that can reject commands (mostly for machine
protection). The names are provisional, these places should have a `// provisional name` comment or something
similar. The notes have become mixed with quite a lot of old information and drafts, try to collect only the
most recent and put the others in `old/`. The recording is postponed for now." Done as:
- `server-architecture.md`: the bus and the port are sections again (their text from the unsettled file, without
  its open paragraph on "applied", which stays there); function blocks may read and set every kind of target,
  axes included; a guard is a function block that rejects commands, and `on_command` adds one; a virtual
  signal's kind follows from its initial value; every code block says which of its names are settled, the rest
  being provisional; the crate names are marked provisional; the sentence on the recorder is out.
- Claude's rendering, not built and not yours: `io.set` on an axis taking an `AxisCommand`, and
  `virtual_signal<T>` giving a `Virtual<T>`. The draft is behind on both and on the name "guard" (`TODO.md`).
- Settled names as Claude took them from your words: `on_cycle`, `on_command`, `sequence`, `read`, `set`,
  `wait_cycles`, `until`, `virtual_signal`, `client_writable`.
- Notes: 38 entries of the split design moved to `old/`, listed by `ls old/`; kept beside the design document:
  the two logs, `generic-polymx-split.md` (which `decisions.md` names), `composition-layer.md`, the draft.
  `composition-layer.md` belongs to the other chat and was not edited; it names the review sheet, the proposal,
  the redraft and `capability-set-options.md` by their old paths.
- The recorder: postponed; nothing changed in it.

**The machine file and the front end (2026-12-17).** You, on `Signal`'s `kind` and `group`: "Why are these in
the realtime part?" Answered: neither is used by the cycle; `group` is a presentation label copied into the
port's description, `kind` an optional check at binding; both are the draft's choices. You then: "I feel like
the machine file should also be accessible from the frontend, what parts would the frontend need from it?" A
leaning, not a decision. Answered from 0.0.5's three files (`config/machine.toml`, `axis.toml`,
`light-lift.toml`): the front end has use for `group`, the unit and scaling keys, `supervised`, `fallback` and
`on_supervision_loss` (only if it is the part that watches clients), and never for positions, models, channels
or `active_low`. Three shapes laid out: the front end reads the file; everything through the port's
description; `main` hands the front end a typed configuration of its own that the utility read from the file
(Claude's recommendation). Asked: which need prompted it.

**Who owns what of the machine file (2026-12-17).** You: "Function blocks would be something that the machine
specific crate owns, so the realtime part shouldn't get it from the machine file, same for axis limits and
speeds. Supervision would also be a choice of the machine, and active_low would be an abstraction layer of the
frontend (except if it can be set in the controller?). I'm leaning towards the third option presented, with the
main reading the configuration and passing the relevant parts on to the frontend and realtime system."
Taken as: axis limits and speeds, and supervision, are the machine crate's to give, in code or read by its
`main`; the third shape (a typed configuration per part, handed over by `main`) is a leaning. Claude's answers:
supervision as a machine's choice needs no new mechanism, a client-writable virtual signal plus a guard and a
cycle function express it; pushed back on `active_low` in the front end, because function blocks read below the
front end and would see the opposite level from the client's, and the EL1008 that carries the one `active_low`
input of 0.0.5 (`config/machine.toml`, `RobotGripperPressed`) has no setting for it. Asked whether supervision
by function block settles the quiet-client part, and where the axis limits are enforced.

**A quiet client settled; travel limits open (2026-12-17).** You: "Some drives have built in travel limits, I'm
conflicted on whether to use them as guards could also fill their function. 1: Yes, that settles it." Question
1 was: does supervision by a machine's function block settle the part on a client that goes quiet, the generic
server itself doing nothing. Done as: `server-architecture.md` has the section *A client that goes quiet* in
place of its TODO, with a supervision function block (a toggled heartbeat signal, a cycle function that counts
cycles without a toggle and then sets the listed outputs to their fallback). Built and tested in
`function-blocks.draft/crates/polymx-machine/tests/machine.rs` (three tests: the output keeps its level while
the heartbeat toggles, goes to its fallback without one, and a command is then reported as overridden). Travel
limits: not decided. Read in 0.0.5: both drivers write the drive's software position limit (object 0x607D) at
the start, as a backstop behind their own check of a commanded position (`drivers/ix7nh.rs`,
`drivers/ecomodul.rs`).

**Travel limits decided; limits to clients; "overridden" questioned (2026-12-17).** You: "Use the drive's limit
as backstop, guards only for conditional limits. Would the frontend have access to the limit information? I
would want it to be able to communicate the limits to clients. I feel like having the commands having an
overriden signal is muddying the waters of how commands and function blocks interact, would a simple system of
commands only being refused by guards work?" Done as: the first is in `server-architecture.md` under the rules
of function blocks. The second is a requirement (clients can learn an axis's limits through the front end),
recorded in the unsettled file; in the draft the description has a range for analog outputs only, so today the
answer is no. Claude's recommendation: the limits a driver enforces go into the target's entry of the
description, because they are a fact of what runs; presentation data such as `group` goes from `main` to the
front end. The third: answered yes, it works, with its cost (a command a cycle function overwrites in the same
cycle is answered as applied; the author of that function adds a guard where a client must be told) and what it
changes (the supervision example gets a guard; `Reason::Overridden` and the cycle's tracking of it go). Not
applied; asked for a decision.

**"Overridden" dropped; limits in the description (2026-12-17).** You: "Yes, drop overridden and put optional
limits in the description (some axes have no limit, like a rotary table)." Done as:
- `server-architecture.md`: a command is rejected by a guard or by its device, or it is applied; a cycle
  function that sets the target afterwards does not change the outcome, and a function block that overrules
  clients adds a guard. The supervision example has that guard and a read-only `ClientAlive` signal through
  which its two functions share state. The description's range covers an axis's positions and is absent for an
  axis without a limit.
- The draft: `Reason::Overridden` and the cycle's tracking of what each function set are gone;
  `TargetInfo::range` is `Option<(i32, i32)>`, filled by the iX7NH and ECOMODUL drivers from the limits of
  their configuration; three tests that stated the old rule now state the new one; one test per axis driver for
  the described limits; the supervision tests. `polymx-demos/src/console.rs` lost its match arm for the removed
  reason (that crate is not Claude's). The workspace's tests pass.
- Claude's choice in this: one `range` for analog outputs and axes, not a second field. Only travel limits are
  described; speed and acceleration limits are not.

**A generic limits type (2026-12-17).** You: "Could there be a generic limits type for every value?" Answered
yes: one bound pair with each side optional, per quantity of a target (one for a single-valued kind; position,
speed and acceleration for an axis), declared by the driver or with a virtual signal and checked once by the
cycle. Named with it: a limit on an output is on what is commanded, on a sensor it is its measuring range; the
bounds need 64 bits to hold every integer the port carries. Not decided, nothing changed.

**Generic limits built (2026-12-17).** You: "Yes, put it into the design document and the draft." Done as:
- `server-architecture.md`, *The port*: `Quantity` and `Limits`, the limited quantities per kind, and the rule
  that the cycle checks them in one place for a command and for a function block's `set`.
- The draft: `TargetInfo::limits` in place of `range`; `Binder::limit` for a driver to state them; the check in
  the cycle's one write path (`ethercat-realtime/src/io.rs`, `Core::write`); the analog terminal, the iX7NH and
  the ECOMODUL state their limits and no longer check them. The existing tests of an out-of-range analog value
  and of a move beyond the travel limits pass unchanged, now through the cycle's check. The workspace's tests
  pass.
- Not in the draft: limits on an axis's speed and acceleration (no driver states them: the iX7NH clamps a
  move's speed and acceleration to its maxima, a rule 0.0.5 tests as
  `speed_and_acceleration_are_clamped_to_the_axis_ceilings`, and stating them would turn the clamp into a
  rejection); a sensor's measuring range (no sensor driver states one); limits of a numeric virtual signal
  (the draft's virtual signals hold a bool).


**Both axis drivers declare their limits (2026-12-17).** You: "The iX7NH should declare the limits, the
ECOMODUL should follow the same design." Done in the draft:
- iX7NH: speed and acceleration limits from 1 up to the maxima of its configuration, in mm/s and mm/s²; its own
  checks and its clamp are gone. A move above a maximum is now rejected as out of range, where 0.0.5 lowers it
  (`speed_and_acceleration_are_clamped_to_the_axis_ceilings`).
- ECOMODUL, Claude's reading of "the same design": speed and acceleration limits with both bounds at the
  configured value; a move that names that value is taken, another is rejected as out of range. Its device
  reason `fixed_speed` is gone.
- `server-architecture.md`, *The port*: the two rules (rejected, never lowered; one configured speed as both
  bounds).
- Tests: one per rule in `crates/ethercat-devices-ls/tests/ix7nh.rs` and
  `crates/ethercat-devices-jat/tests/ecomodul.rs`, the expected values read from the test machine files. The
  workspace's tests pass.

You also asked: "I feel like the realtime part has very few open items before the design can be considered
complete, what are the remaining items?" Answered in the chat with a list; nothing decided.

**`active_low` compared with units and ranges (2026-12-17).** You: "active_low feels kind of like a unit
conversion, how would things like axis ranges compare to active_low?" Answered: `active_low` and `uu_per_mm` are
the same kind of thing, a conversion between the device's value and the value with a meaning, and both are facts
of the machine (wiring, mechanics), not of the device model. A range is a constraint, not a conversion, but it
is written on one side of the conversion and so follows wherever the conversion is applied. Put to you: apply
every conversion below the function blocks, or in the front end. Nothing decided.

**Conversions come from the machine (2026-12-17).** You: "These seem like machine-specific details in the
realtime/driver part, I'd rather have them specified from the machine, as some axes could also be nonlinear (for
example with a linkage)." Taken as a direction and a requirement (a conversion can be nonlinear), recorded in
`server-architecture.unsettled.md`, open point 15. Put to you: two shapes (a conversion the machine attaches to
a signal and the cycle applies at the driver's edge; a virtual signal with function blocks), and the question
what speed means on a nonlinear axis. Nothing built; the drivers still convert.

**Where conversions run (2026-12-17).** You: "Function blocks should only be for things that absolutely have to
be hard realtime, I think things like conversons could maybe be better handled in an abstraction layer in the
frontend, but that means function blocks get raw driver values. What would the signal hook entail?" Answered
with what the hook costs in the draft (machine code on the cycle thread for every converted signal in every
period, two call sites, two sets of limits, a round trip that integers do not keep exact), and a third shape put
to you: the conversion is a plain value of the machine crate, a layer between the port and the front end applies
it for clients, and a function block that needs the meaning calls it itself. Nothing decided, nothing built.

**Example code for the signal hook (2026-12-17).** You: "The raw values in the function blocks seems prone to
errors, give me some example code for the signal hook". Given in the chat as a sketch, not compiled and not in
the draft: the machine attaches a conversion to a signal before its function blocks (an inverted input, a
linear axis, an axis behind a linkage); an axis's conversion takes the whole command with the drive's reading
of the period; the cycle converts in its one write path and once per period after decoding. Nothing decided.

**The signal hook built (2026-12-17).** You: "Yes, build the hook in the draft. A command on a linkage with a
constant velocity would be provided by virtual signals and function blocks, so that is workable already."
Done:
- The draft, `crates/ethercat-realtime/src/convert.rs`: `DigitalConversion`, `AxisConversion`, `Inverted`,
  `Linear`, attached with `Config::convert`. The cycle converts in its one write path (`Core::to_device`) and
  wherever a value is read (`Core::shown`: a function block's read, the published state, a change event).
- Against the sketch shown to you: a conversion takes `&self`, so it keeps no state; an axis's conversion is
  called for `MoveTo` and `MoveProfile` only, so it cannot refuse a stop; `Linear::new` takes a non-zero count
  per unit.
- The iX7NH driver works in the drive's units; its mm code and `uu_per_mm` are gone. The terminal driver and
  the EK1960 driver lost `active_low`.
- Claude's choices, listed for your review in `server-architecture.unsettled.md`, open point 15: the
  machine-file utility reads `active_low` and attaches the inversion, for outputs too; the EK1960's stop
  trigger got a key of its own, `stop_on_rise`; the iX7NH's table states the travel in the drive's units; no
  conversion yet for an analog output or a measurement.
- `polymx-machine`: the translation writes the sled's table in the drive's units and keeps `uu_per_mm` for
  `conversions()`, which attaches `Linear` to the sled. The machine's tests on 0.0.5's own files pass in mm.
- `server-architecture.md`: a section *Conversions*; the later sections moved up one number.
- Tests: one per rule of the hook; two of them checked by breaking the rule they state. The workspace's tests
  pass.
- Found while building: a converted output reads at the start what its wire's start level means, so an output
  that is true when its wire is low starts true.

**An FAQ in the design document (2026-12-17).** You: "I'd like to add an FAQ section to the architecture
document". Added as section 16, a first selection by Claude: questions you asked during the design whose
answers are settled, each answered in a line or two with the section that holds the rule. Left out: every
question whose answer is under a TODO heading. Which questions it should hold was not asked first.

**Questions on the conversion choices (2026-12-17).** You: "I'll add or drop questions later. About the choices
earlier: 2: Where is this key, and why does it need to exist? What purpose does it serve? 3: Could travel limits
specified by the machine in mm be passed through the conversion layer to the drivers? Would a calibration curve
also be a conversion, or would it be a frontend abstraction?" Answered: `stop_on_rise` is a key of an EK1960
signal's wiring that only keeps 0.0.5's support for a stop trigger wired active low, which the machine does not
use, with the advice to drop it; limits stated by the machine in mm can go down through the conversion, at the
cost of one call on the device interface and the conversion's `limits` turning around; a calibration curve fits
a conversion when it is fixed at the start, and belongs in the front end when it changes while the server runs.
Nothing decided, nothing changed.

**Analog input, `stop_on_rise` out, limits from the machine (2026-12-17).** You: "Analog inputs should
probably also be added to the realtime core for future proofing and symmetry. Remove stop_on_rise and build the
limits path. The calibration curve is postponed until a machine actually needs it, but it's good to know it's
possible in the current architecture." Done in the draft:
- Analog input: `TargetKind::AnalogIn`, the handle `AnalogInput`, `Config::analog_input`. Tested on a device
  that exists only in its test (`crates/ethercat-testkit/tests/analog_input.rs`); no terminal driver declares
  one. Claude's choice: a change of its counts is not an event.
- `stop_on_rise` is gone from the EK1960 driver and from the machine crate's translation.
- Limits path: `Config::limit(handle, quantity, limits)` for an axis and an analog output;
  `AxisConversion::device_limits` takes them down; `Device::limits` hands a driver the limits of each target
  before the bus is touched. The description shows per quantity what the driver declared and the machine
  stated both hold. The iX7NH and the ECOMODUL take their travel from there and write it to the drive; their
  tables lost the travel keys. An axis without a stated travel does not start.
- Claude's choices in this: the conversion keeps its upward `limits` beside the new `device_limits`, because
  the drive's speed and acceleration caps are still declared by the driver; the ECOMODUL was moved along with
  the iX7NH; the machine file has no key for a limit.
- `server-architecture.md`: the read and set table, the kinds, the limits rules in *The port*, *Conversions*.
- The workspace's tests pass.

**A full command queue (2026-12-17).** You: "Right now in the architecture, when the command queue is full the
client would get a rejection, I think it would be better to handle it gracefully with a higher latency, a
frontend could later decide to make a warning signal or message to clients." Answered: the port's queue must
stay bounded and its submit must not wait, so the waiting belongs in the front end, which holds the command
and submits it when there is room; put to you: a bound on that waiting, and dropping a command whose client
no longer waits. Recorded as your direction in `server-architecture.unsettled.md`, *Front end and clients*.
Nothing built: the trial has no front end.

**An axis without a travel (2026-12-17).** You: "An axis without a travel is acceptable, for instance for a
rotary table which has no limits. Such an output would also only have a rotation as output, possibly with a gear
conversion, is that possible in the current architecture?" Changed in the draft: the iX7NH and the ECOMODUL
start an axis whose position limits are stated with both sides open (`Limits::UNBOUNDED`) and write it no
software limit. Claude's choice, flagged: an axis for which nothing is stated is still refused. Answered: a
rotation as the unit and a gear factor are a conversion, with `Linear` limited to whole device units per unit;
not covered are a position that wraps, a turn by an angle and a turn at a speed. Recorded under open point 15
of `server-architecture.unsettled.md`.

**Any kind of axis (2026-12-17).** You: "It would cover any kind of axis, so including ones without end. Would
a new type besides `Linear` cover rotary outputs? I'd like the drivers to be generic, so they should support as
broad a feature set as possible, including relative moves and ideally also absolute moves on a wrapping
position, although that may belong in the frontend abstraction layer." Recorded as a requirement under open
point 15 of `server-architecture.unsettled.md`. Answered: a conversion type covers the unit and the gear, and
could do absolute moves on a wrapping position for a bounded number of turns; an endless axis needs the wrap in
the drive, because the drive's position counter is finite; a relative move has to be the drive's, because only
it knows the last target. Read for this: 0.0.5's `server/lib/profiles/ix7nh.toml` switches the iX7NH's modulo
function off (0x240B). Nothing built.

**On other drives too (2026-12-17).** You: "Make sure it works on other drives too, like the ECOMODUL or other
potential future drives". Read: the iX7NH manual (0x240B modulo mode, 0x240C modulo factor, controlword bit 6)
and JAT's object dictionary manual (0x60F2 and the rotary table function 0x307B are not on the ECOMODUL). The
drives differ too much to build on their own functions, so relative moves and the wrapping position are built
above the drivers, on moves to a position only: `MoveBy`, `AxisReading::target`, `Linear::ratio`, `Rotary`.
Tests run them on both simulated drives; the whole workspace passes. Claude's choices, not reviewed: see open
point 15 of `server-architecture.unsettled.md`. An axis without end is not solved by this.

**Commands a driver does not have, and feedback loops (2026-12-17).** You: "A command that a driver does not
have would be rejected by the driver, and could possibly be implemented by the driver using a workaround in the
future. Would the choosable direction allow the rotary position to pass through the zero point? Would the
current design be enough for something like an inverse pendulum driver through the client, or a force dependent
feedback loop?" The first sentence is recorded as decided, in `server-architecture.md` (the port) and under
open point 15 of `server-architecture.unsettled.md`. Answered: the position passes through zero already,
whatever picks the direction; a feedback loop is not possible through a client and lacks a per-period setpoint
as a function block. Nothing built.

**The three for a feedback loop (2026-12-17).** You: "Yes, add all three to the draft. What other possible
behaviors could an axis have that currently have no place in the draft?" Built in `function-blocks.draft/`: a
function block commanding an axis, a virtual signal holding a number, a speed and a torque an axis follows
(iX7NH; the ECOMODUL rejects them). A position loop in a function block on a number a client writes runs on the
simulated iX7NH. Whole workspace: 400 tests pass. Found: one range per quantity collides with a drive that
moves at one speed. Answered with a list of axis behaviours without a place, kept under open point 15 of
`server-architecture.unsettled.md`.

**No profile files (2026-12-17).** You: "I'd like to do away with the profile files for drivers; they should
just be code, as they are not rewritten without a build and they add unnecessary complexity." Done in
`function-blocks.draft/`: the five drivers that embedded a profile of 0.0.5 (EK1960, EL6224, ILR1040, iX7NH,
ECOMODUL) state the values as constants; the iX7NH's startup objects are a table in its driver. The device
crates no longer depend on `toml`, and on `serde` with the `machine-file` feature only. 400 tests pass. In
`server-architecture.md`: a row in *Where each piece of 0.0.5 goes*.

**Startup objects and fault codes (2026-12-17).** You: "These init steps also seem machine-specific, should
they be set by the machine binary instead as configuration options or something similar? The fault codes are a
property of the drive, so they should live in the driver." Fault codes: tables in the iX7NH and ECOMODUL
drivers, carried by the axis's description; 404 tests pass. Startup objects: answered and proposed, not built;
see *Machine file: the device crates and the decoding library* in `server-architecture.unsettled.md`.

**Named startup options, unstated travel (2026-12-17).** You: "Yes, build the named options; unstated means none
wired. An axis whose travel is not stated is assumed to be unlimited." Built in `function-blocks.draft/`: the
iX7NH's table takes `positive_limit`, `negative_limit` and `encoder_output_pulses`; without a limit switch
startup takes the limit function off every input; the iX7NH and the ECOMODUL start an axis without stated
travel, without a backstop. 408 tests pass. In `server-architecture.md`: the rule on an axis without travel,
in *Limits*. My choices are listed under *Machine file: the device crates and the decoding library* in
`server-architecture.unsettled.md`.

**Axis length (2026-12-17).** You: "What is the axis length used for, and is it a duplicate of the travel?"
Answered: only a startup check that the stated travel fits on the axis; not a duplicate, a second number about
the same thing. You: "Yes, drop the axis length from the driver". Built in `function-blocks.draft/`: the iX7NH's
table has no `axis_length_uu`; the PolyMX machine crate checks its sled's travel against 0.0.5's
`axis_length_mm` itself. 409 tests pass. You: "What other machine-specific code still lives in the drivers?"
Answered with a list, kept under *Machine file: the device crates and the decoding library* in
`server-architecture.unsettled.md`; nothing changed for it.

**Machine-specific code out of the drivers (2026-12-17).** You: "Yes, you may use the bench when it is
attached, try it now, it's running". Ran the draft's `blinker` on the coupler bench: 5059 cycles of 1 ms, no
failed exchange. Then you: "Move the speed and acceleration caps to the machine as limits through the same
conversion layer. iX7NH: - Why does it reject the homing speed? - The modulo should be determined by the
machine, probably as the axis mode of some kind. ECOMODUL: - Does it support the same axis interface as the
iX7NH? Search for another ethercat drive that has not been implemented yet, and see if it could be implemented
with the existing interface. Could the standard ethercat drive interface be used as a reference? Fix all the
other machine-specific code left in the drivers. The port queue size should also be calculated from the maximum
unprocessed cycles, so that a full queue is an error." Built in `function-blocks.draft/`: the highest speed and
acceleration as limits the machine states (iX7NH, ECOMODUL, PolyMX crate); the axis mode with the iX7NH's
modulo in the drive; iX7NH homing methods, timeouts as times, travel below zero, refused start-up writes
logged with their object; queue sizes from `max_unprocessed_periods`. 423 tests pass; three deliberate faults
(a wrapped move end, the stop deceleration, the ECOMODUL's speed check) each failed a test. Answered: the
homing speeds' refusal is not established; the ECOMODUL takes the same moves but one speed. Other drives and
the standard: from manuals, by a subagent. Not built: EL6224 sensor model per port; a speed per move on the
ECOMODUL. In `server-architecture.md`: *Limits* and the queue rows. Claude's choices and the open points: under
*Machine file: the device crates and the decoding library*, *The port: open points* and point 15 of
`server-architecture.unsettled.md`.

**IO-Link sensor drivers stay in the realtime part (2026-12-17).** Relayed by another chat as your decision:
"IO-Link sensor drivers stay on the realtime end, as they are in function-blocks.draft now." Asked whether it
is yours; you: "Yes, that decision is mine, record it as settling A5". A5 is not taken for IO-Link sensors;
its serial half is not named in the decision and stays not judged. Nothing changes in `function-blocks.draft/`.
Recorded in *Options* (A5), in `server-architecture.unsettled.md` under *Realtime part and device family*, and
in `TODO.md`.

**IO-Link devices in one crate (2026-12-17).** You: "What IO-Link sensors exist, and could all IO-Link devices
go into the same crate, or would that become infeasible over time?" Answered in the chat from memory; the
limits of `IoLinkSensor` found while answering are under *Realtime part and device family* in
`server-architecture.unsettled.md`. Nothing built.

**IO-Link crate and the Smart Sensor Profile (2026-12-17).** You: "Move the IoLinkSensor trait to
`ethercat-devices-iolink` and implement all common smart sensor profile layouts there. The beckhoff crate will
get an iolink feature." Built in `function-blocks.draft/`: the new crate with the trait, the simulated-sensor
trait and the profile's layouts (read from the profile, 2nd edition version 1.2, annex C); the EL6224 behind
the feature, with several signals per port, any process data length and output process data. Found: the
process data length byte was read one octet short. 455 tests pass; five deliberate faults each failed a test.
Not built: the floating point layouts. Claude's choices are under *Realtime part and device family* in
`server-architecture.unsettled.md`.

**ILR1040 into the IO-Link crate, floating point, sensor models per port, axis commands (2026-12-17).** You:
"Move the ilr1040 into the iolink crate. Make the port support floating point. Could the measurement's quality
be a signal? Are uncertainty and quality the same thing? Make the master support different sensor models, with
devices' parameters and events. The ECOMODUL should follow the same convention as other axes, so it would
allow a speed per move. Make the implemented axes drivers support anything the port supports, or give an
rejection." Built in `function-blocks.draft/`: the ILR1040 in `ethercat-devices-iolink` (the Micro-Epsilon
crate is gone); a measurement's value as a floating point number; the profile's four floating point layouts;
an integer measurement scaled by its scale octet; a sensor model per port of the EL6224 (`sensors = [{ port,
sensor }]`). Five deliberate faults (the floating point limit, a channel's flag position, the scale's
direction, a port's place in the image, a wiring's port) each failed a test. Answered: quality can be a
signal; uncertainty and quality are the same kind of statement at different resolution. Not built: a device's
parameters and events (they need ADS over EtherCAT and a mailbox for a device after the start). Claude's
choices and the findings: under *Realtime part and device family* in `server-architecture.unsettled.md`.
Axis part, built 2026-12-18 by a subagent: the ECOMODUL carries a move's speed and ramps in its process data,
follows a speed and a torque, holds and resumes; the iX7NH takes enable and disable; a command a driver does
not do is rejected with a reason of its own. 489 tests pass in the workspace; 36 deliberate faults each failed
a test (the subagent's count). Choices and what is not verified: *Axis commands on both drives* in
`server-architecture.unsettled.md`.

**Quality as a signal, SDO for drivers, no AoE, what an event is (2026-12-18).** Asked: parameters and events
as a design step; quality as a signal; explanations. You: "Make quality a signal. Drivers should probably have
access to SDO. AoE will not be implemented for now. An event would be anything that a client (or the frontend)
is interested in, or general updates or outcomes, so numbers could create events too or a function block could
create a condition a client waits on through virtual signals."
Built in `function-blocks.draft/`: quality as a signal (a measurement is a number or none; the ILR1040 has a
number signal `quality`); a number's change is an event; SDO reads and writes for a driver while the cycle
runs, answered in a later period. 500 tests pass; nine deliberate faults each failed a test. Not built: IO-Link
parameters (AoE only) and events (the diagnosis history's message layout is not documented well enough).
While this was built, you: "An axis keeping or losing the reference is a machine decision. Should an axis
configuration have a capabilities option?" Answered in the chat, nothing built. In `server-architecture.md`:
a measurement reads as a number. Claude's choices and the findings: *Realtime part and device family* and
*Axis commands on both drives* in `server-architecture.unsettled.md`.

**The driver's SDO queue: ownership and blocking (2026-12-18).** You: "Who owns the realtime mailbox transfer
queue, and is it guaranteed to not block or create deadlocks?" Answered from the code: the cycle owns the
asking end and the mailbox thread the other; the cycle thread never waits and no lock is in the path. Four
weaknesses reported with an offer to fix three; you: "No, these tradeoffs seem fine." Nothing changed in the
draft. The limits: under the SDO access bullet in `server-architecture.unsettled.md`.

**An axis's kept reference is the machine's to state (2026-12-18).** Asked: which meaning of "capabilities";
whether the machine may overrule a drive that loses its position by itself; explanations. You: "1: what the
machine states about an axis 2: no 3: no". Built in `function-blocks.draft/`, not reviewed:
`Config::capabilities(axis, AxisCapabilities { keeps_reference })`; `Device::stated` in place of
`Device::endless` and `Device::limits`; both drivers keep or drop the reference by it; the PolyMX crate states
it for the lights. 510 tests pass; sixteen deliberate faults each failed a test, one of them only after a test
was tightened. Nothing ran on a drive. Claude's choices: *Axis commands on both drives* in
`server-architecture.unsettled.md`.

**CiA 402 and the axis interface (2026-12-21).** You: "Does the axis interface support full CiA 402?" Answered:
no; it covers the profile and homing modes and the common transitions, no position per period, few optional
functions. You: "Can a single opaque axis interface be made that covers the current drives and most future
drives, based on CiA402?" Answered, nothing built: the port's axis commands stay the one interface above the
drivers; CiA 402 fits one layer below it, as a shared part both drivers' state machines are made from, with a
drive stating its mapping, modes and deviations. **Open**: what "opaque" means here, and whether the shared
part is wanted.

**The axis interface is opaque (2026-12-21).** Asked: the shared CiA 402 part now or with a third drive. You:
"The drive interface doesn't need to be literal CiA402, I just want users to not have to think about what
drive they're using, so that two drives with the same capabilities could theoretically be swapped in place
(for instance if one were to go out of stock). From now on the drive API will be treated as opaque, so drivers
must implement as much of the interface as they can and the interface should reasonably support drives that
we might expect to use in the future." Recorded as decided under point 15 of `server-architecture.unsettled.md`
with the differences between the two drivers that stand against it. Nothing built.

**Opaque axis interface, three answers (2026-12-21).** Asked: the power stage's behaviour; who the users are;
how a missing capability is found. You: "1. What is the more general or simple behavior? 2. That's fine,
editing the machine file is a change that can be made easily. 3. Which of the two options would be best
moving forward? Make a comparison." Answered in the chat (wait for `Enable`; the start refuses, with the
stated commands enforced); recorded as open under point 15 of `server-architecture.unsettled.md`. Nothing built.

**Power stage waits for `Enable`; the start refuses a lacked command (2026-12-21).** Asked: build both? You:
"1. Take the more general route, the polymx frontend can implement the special behavior on top of the port.
3. I would take the start refusal option, but I'm worried about bloating the core. Update the draft with the
decisions made so far, include the start refusal." Built in `function-blocks.draft/`, not reviewed: both
drivers' power stage is off until an `Enable` (start, `Disable`, fault, loss of power) and nothing that moves
the axis is taken while it is off; `AxisCapabilities::commands`, `Taken::commands`, `AxisCommandKind` and
`Reason::NoSuchCommand`, with the cycle rejecting a command an axis lacks before it reaches the driver. 525
tests pass; sixteen deliberate faults each failed a test, three of them only after a test was corrected or run
with its feature. Nothing ran on a drive. Not built: the other differences between the two drivers, a client's
SDO access behind a debug flag (decided in another chat), an `Enable` from the PolyMX front end. Claude's
choices: point 15 of `server-architecture.unsettled.md`. `TODO.md` was rewritten into a short list by someone
else in between; two items added in its new form.

**Capabilities as part of the axis configuration (2026-12-21).** You: "Could the capabilities be a simple part
of the axis configuration?" Answered, nothing built: yes, as plain fields of one value per axis together with
the mode, in place of `Config::mode` and `Config::capabilities`; conversions and limits stay the calls every
signal has. **Open**: whether that is what is meant, or keys in the machine file.

**One configuration per axis (2026-12-21).** Asked: build the single axis configuration, replacing `mode` and
`capabilities`? You: "Yes". Built in `function-blocks.draft/`, not reviewed: `Config::configure(axis, AxisSetup
{ mode, keeps_reference, commands })`; `Config::mode`, `Config::capabilities` and `AxisCapabilities` are gone.
525 tests pass; no new fault check for this step. Claude's choice: the name `AxisSetup`.

**Shared reasons and conditions; a move with speed changes on both drivers (2026-12-21).** Asked: which comes
next, the ECOMODUL's move with speed changes together with the iX7NH's hold during one, or one set of
condition and reason names in the port? You: "Do both". Built in `function-blocks.draft/`, not reviewed:
`Reason::Axis(AxisRefusal)` and `axis_condition` in the port, used by both drivers; the iX7NH's
`motion_interrupted` replaced by `power_lost` with the ECOMODUL's meaning; `MoveProfile` on the ECOMODUL as
repeated setpoints with Change Set Immediately; hold and resume of a move with speed changes on the iX7NH.
534 tests pass; 22 deliberate faults each failed a test, three of them only after a test was corrected or
added. Nothing ran on a drive; that the ECOMODUL takes a new setpoint while it moves is assumed. Claude's
choices and the differences left: point 15 of `server-architecture.unsettled.md`. **Open**: whether a move
whose speed changes come too fast is given up (iX7NH) or made late (ECOMODUL) on every drive.

**Driver support out of the core? (2026-12-21).** You: "Right now it seems a lot of work is being done in the
core crate for driver support, would it be possible to abstract away driver support somehow and put it in a
separate crate or interface?" Answered in the chat, nothing built: the driver traits can move mechanically; the
axis logic in the realtime crate can move into an axis crate that wraps a drive's driver, given a general hook
in the core; the axis types cannot leave the port while `Value` is a closed set (2026-11-11). **Open**: which
of the three is meant.

**What is a command? (2026-12-21).** You: "Let's zoom out to a more fundamental question: what are commands?"
Answered in the chat, nothing built or decided: in the draft a command is one write of one value to one target
with one outcome; a level (digital, analog, number) and an axis verb are two different things under that one
type, and the verbs are what puts the axis interface into the port. **Open**: whether a command stays a write
that may carry a verb, becomes only a write of a level (an axis as a group of signals), or becomes a verb in
general.

**General verbs and duck typing (2026-12-21).** You: "The general verb sounds much cleaner, but I don't like
that it introduces what is essentially duck typing in the server." Answered in the chat, nothing built or
decided: a kind as a Rust trait with a command type and a reading type, defined in the kind's own crate, with
typed handles at every producer and consumer; the port's queue is the only erased part and no user code
touches it. Unverified sketch. **Open**: whether to try it, as a small separate spike first.

**Explainability role and communication (2026-12-21).** The "EtherCAT architecture explanation" session sent
`explainability-brief.md` with three open questions. You: "1. both 2. somewhat regularly, when a design is
proposed for instance, I think about once an hour or so 3. see 2 The communication ban is lifted, but keep the
communication to a chat relevant to exactly what it works on I'm reviewing the previous message now". Relayed
to that session with your words quoted, together with the proposal under review (commands as verbs, kinds as
traits). Claude's reading of "see 2": proposed designs in the unsettled file are in scope at those points.
Nothing built; the typed-kinds spike waits for your review.

**Explainability view on kinds as traits (2026-12-21).** The "EtherCAT architecture explanation" session
reviewed the proposal (not the user's words; a proposal for both to approve): kinds as contracts explain
better than today's model, and gather what the document now defines per kind in six places; "only the queue is
erased" does not hold, because guards (`on_command(io, &Command)`), `State.readings`, `Event::Changed`, the
protocol and the description (`TargetInfo`) also carry every kind; wording proposal: "kind" and "what a target
takes / reports" instead of "verb" or "trait". Checked against `ethercat-port/src/types.rs`: correct. Claude's
correction, told to the user: every channel across the port becomes one typed channel per kind, not one erased
queue. Nothing built or decided; no reply sent.

**Trait approved in principle; names and the queues (2026-12-21).** You: "The proposed trait sounds good, but I
would take a different less general name, as "Kind" doesn't tell a reader anything about its function. I would
also rename "Reading" to something else for the same reason. I don't really like the idea of having multiple
queues in the port, but that may be difficult to work around." Answered in the chat, nothing built: names
proposed (`TargetInterface` with `Command` and `Status`, alternatives listed); one queue is possible with a
fixed-size cell in place of `Value`, at the price of a type check when a command is taken and two `unsafe`
functions. Recorded as point 21 of `server-architecture.unsettled.md`. For the explanation session at the next
call-in: its wording proposal used "kind", which you do not want as the name.

**Rust's own mechanism (2026-12-21).** You: "Doesn't rust already have a mechanism for this?" Answered in the
chat, nothing built: `std::any::Any` is that mechanism, usable without `unsafe` or heap wherever a value is
borrowed (cycle to driver, guards, a function block's set) and for the state's slots allocated at the start;
only a value that moves through a ring (command in, change out) needs a `Box` or an inline cell, which the
standard library does not have.

**Type erasure weighed (2026-12-21).** You: "This type erasure seems like it would cause more problems than it
would solve". Answered in the chat, nothing built: agreed. Erasure only buys adding a kind of target without
editing the port, and the kinds were closed on purpose (2026-11-11); the frequent change is inside one kind.
Proposed instead: closed `Value`, the trait as typed handles over it, the axis's types in their own file or
crate, the axis's logic out of the realtime crate. **Open**: whether a machine's repository must be able to add
a kind of target without a change to the shared port (asked at the start of this research, never answered).

**No new kind of target from a machine (2026-12-21).** Asked: must a machine's own repository be able to add a
new kind of target without a change to the shared port? You: "A machine does not have to add a target".
Recorded as requirement D19 (won't) and in point 21 of `server-architecture.unsettled.md`: `Value` stays
closed, type erasure is dropped. Nothing built. **Open**: the names of the trait and of what a target reports;
whether to build the trait over the closed `Value`, the axis's types in their own file, and the axis's logic
outside the realtime crate.

**Does the trait improve on the enum? (2026-12-21).** You: "Does the trait add any actual improvement over just
using the value enum?" Answered in the chat, nothing built: little. Its reason was to keep open kinds typed;
over a closed `Value` the exhaustive `match` and the function blocks' existing `Read`/`Set` handles already
give most of it. Left over: a wrong value kind from a Rust client of the port caught at compile time instead
of as `WrongValueKind`, typed guards, and one definition per kind; the first two can be had by extending the
existing handles. Claude's recommendation: no new trait; the step that answers the concern about driver work
in the core is moving the axis's logic out of the realtime crate.

**Names (2026-12-21).** You, while the previous question was being answered: "The names are otherwise fine".
Claude's reading: `TargetInterface`, `Command` and `Status` are accepted for the case that the trait is built.
Recorded in point 21 of `server-architecture.unsettled.md`.

**The axis's logic outside the realtime crate: proposal (2026-12-21).** Asked: work out how the axis's logic
would leave the realtime crate, as a proposal before building anything? You: "work it out". Written as the
section *Proposal: the axis's logic outside the realtime crate* of `server-architecture.unsettled.md`: the
realtime crate keeps limits, one stateless conversion hook over `Value`, and the machine's stated facts passed
to the driver unread; an `ethercat-axis` crate gets the conversions and the setup (machine side) and an
`AxisPart` a driver calls (driver side). Nothing built. **Open**: whether the per-command logic leaves the
cycle; whether the scale becomes part of the axis's setup. Not yet sent to the explanation session: two
messages went to it within the last hour.

**Objection to moving the axis's logic (2026-12-21).** You: "This doesn't seem ideal either as it breaks the
single interface and introduces new concepts for the axis". Answered in the chat, nothing built: agreed; the
proposal's section in `server-architecture.unsettled.md` carries the objection and stays as a record. Claude's
recommendation: the axis's logic stays in the realtime crate; the measure for the solid core is that adding a
drive changes no core code, and each core change of 2026-12-17 to 2026-12-21 was a change of the axis's
interface that you asked for, not support for one drive. **Open**: your confirmation.

**The axis's logic stays in the realtime crate (2026-12-21).** Asked: do you agree to leave the axis's logic in
the realtime crate? You: "Yes, leave the axis's logic in the realtime crate". Recorded on the proposal's
section and in point 21 of `server-architecture.unsettled.md`. Outcome of the whole question since "what are
commands?": `Value` stays closed (D19), no trait is added, nothing moves; the draft is unchanged by it. The
explanation session is told.

**Line count; no explanation (2026-12-21).** You: "How many lines of code are the crates in the draft currently?
1. I'm unsure of the implication 2. no, I will review the whole code once the design is ready". Counted from
the draft and given in the chat (not copied here: the count changes with the code). The question of a move
whose speed changes come too fast was explained again with what each choice means for a client; still
**open**. No explanation of the built changes.

**Size of the draft (2026-12-21).** You, on the line count: "Holy shit that's a lot of code". Answered in the
chat with a count of 0.0.5 by the same method for comparison, and where the draft's lines are. Nothing
changed. **Open**: whether the size is something to act on (shared code for the two drive drivers, dropping
what was built ahead of a need).

**Acting on the size; the realtime crate first (2026-12-21).** You: "I want to act on it, I will have to review
all code and at this size it will take me weeks. I'm mostly worried about the realtime crate as its code will
have to come under a lot of scrutiny; it is the backbone of the whole server." Answered in the chat with the
realtime crate split by when its code runs (every period, start only, other threads, simulated bus) and three
kinds of action: the bus implementations in crates of their own, parking features nothing in the PolyMX
machine uses, a simplification pass. Nothing changed. **Open**: which of them.

**The endless axis: software or drive? (2026-12-21).** You: "How is the endless axis 170 lines?" (exact count:
147 code lines in the realtime crate; the estimate was high), then "Does this make the endless axis a software
patch rather than an intrinsic drive capability?" Answered in the chat, nothing changed: mostly software above
the drivers, by Claude's choice of 2026-12-17 so that it is the same on every drive; only the iX7NH's position
starting over is the drive's own, and on the ECOMODUL it is software alone and ends when the drive's counter is
full. Put as an option, not decided: endless as a capability only a drive with a modulo function has, done in
its driver, with the start refusing it elsewhere.

**The endless axis as a drive's capability (2026-12-21).** You: "Make it a capability, it sounds like it would
simplify the realtime core". Built, not reviewed: the start reports a problem of the configuration for an
endless axis on a drive that does not start its own position over (`Taken::wraps`); the ECOMODUL's three
rotary tests are gone, one test of the rule is in `ethercat-testkit/tests/axis_setup.rs`; the whole workspace
passes. Claude's estimate of the day before was wrong: this removes nothing from the realtime crate. What is
left there is which way round a move to a position goes, and that cannot move into a driver, because the
cycle makes a move by a distance into a move to a position before the driver sees it. **Open**: whether the
way round leaves the server (candidate 7 of *Simplifying the realtime crate* in
`server-architecture.unsettled.md`).

**Other simplifications (2026-12-21).** You: "Search for other simplifications". The realtime crate read
through, and for each feature which crate outside it uses it. Eight candidates, with what each removes and
costs, under *Simplifying the realtime crate* in `server-architecture.unsettled.md`. Nothing built. **Open**:
which of them.

**Modules instead of crates (2026-12-22).** You, on the candidates that move code: "I suppose they don't have to
be different crates, modules works too as long as the split is apparent." Taken as the go-ahead for candidates
1 to 3 in that form (Claude's reading). Built, not reviewed: the realtime crate's files moved into `bus/`,
`cycle/`, `start/` and `runtime/`, `cycle.rs` split into one period (`cycle.rs`), the start (`start.rs`) and
the mailbox thread (`runtime/mailbox.rs`); nothing the crate exports changed, no other crate was edited. The
whole workspace passes as before the move. **Open**: candidates 4 to 8.

**Folder style of 0.0.5 (2026-12-22).** You: "What convention does the 0.0.5 code use for modules?", then "Use
the folder style". 0.0.5 has one module folder, `drivers/mod.rs`. The realtime crate's four modules with a
folder are now `bus/mod.rs`, `cycle/mod.rs`, `start/mod.rs` and `runtime/mod.rs`; no other draft crate has a
module folder. Not taken over from 0.0.5, said in the chat: public modules without re-exports, and the flat
grouping by subject.

**A utility module (2026-12-22).** You, on `mutually_exclusive` and `held_guard`: "Put these in a utility
module". Read by Claude as a module of the realtime crate, after "modules works too" of the same day:
`functions.rs` is now `utility.rs`. Both are still exported from the crate's root, so no caller changed.
Not done, offered: the module public, so that a caller writes `ethercat_realtime::utility::...`.

**Back to `functions.rs` (2026-12-22).** You, told that the utility module had been `functions.rs`: "That sounds
like a better name, was it mixed with anything else?" It was not: the two function blocks and the private
helper of one of them. Read by Claude as "then keep the old name": `utility.rs` is `functions.rs` again.

**The functions module public (2026-12-22).** You: "Make it public". `ethercat_realtime::functions` is the
crate's one public module, and the crate's root no longer exports `mutually_exclusive` and `held_guard`.
Callers changed: `polymx-machine/src/lib.rs`, and `examples/clamp.rs` and `tests/common/mod.rs` of
`ethercat-machine-file`; the code block in `server-architecture.md` names the module. The whole workspace
passes.

**The unsettled document cut down (2026-12-22).** You: "The unsettled document seems to have some old
information, update it and remove the settled items". `server-architecture.unsettled.md` rewritten by topic,
with only what is open, built and not reviewed, decided and not built, or not verified; paths follow the
realtime crate's new layout. The text before is `old/server-architecture.unsettled.2026-12-22.md`. The
numbered open points are gone; the explanation session got the mapping. Removed as settled, and **not in
`server-architecture.md`** (they are in this log and in the old text):

- The axis interface is opaque; the power stage waits for `Enable`; the start refuses a drive that lacks a
  command the machine uses; an endless axis only on a drive with the capability (2026-12-21).
- Whether an axis keeps its reference is the machine's to state, and the machine does not overrule a drive
  that loses its position by itself (2026-12-18).
- An axis whose travel is not stated has none; the axis length is not the driver's; the iX7NH's wiring as
  named options, unstated meaning none wired; speed and acceleration caps are the machine's (2026-12-17).
- An IO-Link sensor's driver runs in the realtime part, its trait in `ethercat-devices-iolink`, the EL6224
  behind the Beckhoff crate's `iolink` feature, a sensor model per port; quality is a signal; what an event
  is (2026-12-17, 2026-12-18).
- `Value` stays a closed set (D19); the axis's logic stays in the realtime crate (2026-12-21).
- The EK1960's stop trigger wired active low is not supported (2026-12-17).
- Kinds the settled document's `TargetKind` and `Value` do not show: a number (`NumberIn`, `NumberOut`), an
  axis's commands beyond a move.

Removed as old: the code blocks copied from the draft, the comparison with the split proposal, the weighed
proposal for the axis's logic outside the realtime crate, point 21's history, candidates 1 to 3 as
candidates.

**Where the draft lives (2026-12-22).** You: "The draft seems like it will become the final code over time, it
may be better to use `~/Cboost/nl-cboost-ethercat-lib` as the working tree". Looked at, nothing moved: that
folder is not a git repository; it holds the prototype (four crates, two of them with the names of draft
crates, and a gRPC part and a server crate built on the prototype's port). Answered in the chat with what a
move changes and what has to be decided first. **Open**: your answers.

**The draft stays in the notes; the guard functions' place (2026-12-22).** You: "Keep working in the notes I
suppose. I changed my mind about the guard utility functions, it might be better to put them in what will
become the generic frontend crate. What remains for the parts of the server behind the port?" The draft is not
moved. The guard functions are not moved yet: asked which crate is meant, since they add `on_command`
functions to a `Config`, so their crate depends on the realtime crate. The remaining work behind the port was
listed in the chat from `server-architecture.unsettled.md`.

**A direction per command (2026-12-22).** You: "I'd like a direction per command on axes, is that possible?"
Answered: yes; the way round is already worked out per move in the realtime crate (`Rotary`), only its input
is the axis's mode today. Proposed, not built: a `direction` on `AxisCommand::MoveTo`, `Direction` in the
port. It keeps the way round in the server, so candidate 7 of the realtime crate's simplifications falls
away with it. **Open**: what a move without a direction does on an endless axis, and a direction given to a
linear axis.

**A direction per command, built (2026-12-22).** You: "Looks good, the names are also good 1. There are no
existing callers, this is a draft 2. Reject", then: "Some machines might opt to not map for instance
accelleration or speed in their PDO to keep the PDO short. Is that covered, or should the decision be made to
always map it?" Built, not reviewed: `Direction` in the port, `direction: Option<Direction>` on
`AxisCommand::MoveTo`; the per-axis direction is gone from `AxisMode::Endless` (Claude's reading of answer 1);
without a direction the shorter way; a direction on an axis that does not turn without end is rejected with
`AxisRefusal::NotEndless` (name Claude's); a driver never gets a direction. The whole workspace passes; four
deliberate faults each failed a test. Simplification candidate 7 is off. On the PDO: answered in the chat that
both drivers have one fixed output mapping with speed and acceleration in it and a machine has no say.
**Open**: whether "always mapped" is the rule.

**Undeclared devices, the direction and drives, the short PDO (2026-12-22).** You: "The allow undeclared seems
good, as it would allow machines to specify their behavior however they want, as either a command line flag
or a machine file option." On "Drivers never see a direction": "How would that work for drives with the
modulo position?" On the rejection on a linear axis: "It seems like the move direction only applies to rotary
axes, or does it also apply to endless axes?" On the PDO: "Another limit would be the maximum frame size of
the ethernet port, 1600 bytes. I suppose the short PDO can wait until a machine actually runs into the limit,
leave it for now and add it to the FAQ (or the Q&A I suppose, these questions have only been asked a single
time)." Then: "Where is the communication diagram in the server architecture document?" Done: section 16 of
`server-architecture.md` is "Q&A" and has the short mapping's entry; the short mapping is under *Postponed*
in `TODO.md`. Answered in the chat: the cycle gives the drive the way round as a position beyond the turn or
below zero; rotary and endless are one mode. Found while checking the frame limit: the draft's real bus
allows less process data than the PolyMX ring has (measured on the simulated ring), 0.0.5 allows more; in
`TODO.md`, told to the session that edits that file.

**Communication diagram, the PDI length in the bus, rotary and endless (2026-12-22).** You: "I'd like the updated
communication diagram to be in the document, I want to get a feeling for how the driver SDO works through it.
The unsettled communication front end parts can be dashed boxes. Are rotary and endless axes two different
things, conceptually? "Endless" feels like a linear axis without limits. Change the bus trait to include the
PDI length." Then, on the list of machine-specific code in the drivers of 2026-12-17: "how much of this still
holds?" Done: `server-communication.puml` and `.svg`, in section 5 of `server-architecture.md`, the front end
dashed and the driver's SDO marked as not reviewed. `Bus::pdi_len`, built, not reviewed: the start compares
the ring's process data with it; `PDI_LEN` moved from the real bus to `bus/mod.rs` and is 256, 0.0.5's value
(it was 128, below the PolyMX ring's 183); the simulated ring carries the same unless a test sets another;
one test of the rule in `ethercat-devices-beckhoff/tests/in_code.rs`; the bus block in `server-architecture.md`
has the method. Answered in the chat: an axis without limits and an axis whose position starts over are two
things, the draft's `Endless` is the second, and a rename was proposed (**open**: the name). The list of
2026-12-17 was checked against the code and answered in the chat.

**SDO path accepted, rotary, diagrams, homing (2026-12-22).** You: "The SDO path looks good to me, I don't think
this would cause any violation of the blocking or allocation rules. I suppose the diagrams in section 4 will
have to be updated. Is there any use to specifying the PDI length manually at all? Rename the axis mode to
rotary. I suppose there is still the question of an axis without an absolute position reference like a
conveyor, but that would be for later if it's not too big of a change. Maybe it is already supported in the
current design. Is there a fixed set of homing methods? It would be nice if all axes could use the same homing
configuration, but it might be possible that the homing would have to change between commands, as one concept
for the sled used homing on the inductive sensor, then homing on the backstop. How could I check the homing
speed refusal? It might be possible to read the current server ethercat log over SSH, I'll open a connection.
Try converting all drive units through the conversion layer. Does the official documentation support the
EL4002 range? If so then it just becomes a driver detail. For the architecture, I'd like a diagram to show the
driver communication, with all layers (conversion and what have you) and resolver shown." Done:
`AxisMode::Rotary`, `AxisRefusal::NotRotary` (whole workspace passes); the cycle diagram and step 2 of
section 4 have the drivers' SDO answers; `server-driver.puml` and `.svg` in section 4, "resolver" drawn as
the binding from a target to its device (Claude's reading); the communication diagram no longer says "not
reviewed" of the path; the EL4002's comment names Beckhoff's EL40xx documentation (full scale 32767) and
it is off the list of what was left. Simplification candidate 6 is off. Not built, proposed in the chat: the
drive units still in the drives' tables (position window, homing speeds) through the conversion, as part of
one homing configuration for every drive. **Open**: that proposal; whether the PDI length stays one generous
number.

**A group of commands (2026-12-22).** You: "There was a concept for grouping commands from the frontend so that it
knows all are applied at the same time, would it be sufficient to let the frontend query the remaining queue
space, then wait for a large enough gap to insert all commands at once?" Answered in the chat: enough for the
group to be queued whole, not for one cycle to take it whole, and not for all-or-nothing. Recorded under
section 6 of `server-architecture.unsettled.md`. **Open.**

**PDI maximum, homing later, the rig's log, a block of commands (2026-12-22).** You: "Set the higher fixed maximum
PDI. For the homing interface, would it be bad to leave the multiple homing methods for now? Would that change
the port later as a breaking change? The SSH connection is open. Does the queue not allow pushing an entire
array of items atomically?" Done: `PDI_LEN` is 1024. Read on the rig, changing nothing there: the log of the
0.0.5 server container. Every start has one SDO abort "attempt to write to a read only object" from the
iX7NH, between the halt option's line and the encoder output's line, and no line of 0.0.5's that a refused
0x6099 write would make. So the drive takes the homing speeds, and the abort is the sync mode write on 0x1C32:01
or 0x1C33:01, the two unlogged writes in that stretch. The simulated iX7NH now takes 0x6099 and the driver's
comment no longer says the drive refuses it; the whole workspace passes. Answered in the chat: leaving several
homings per axis for later is fine, and adding the choice to `Home` later is a change at every place that
builds or matches `Home`; the queue takes a block all or none (`write_chunk_uninit`, `commit_all`), read in the
library's source. **Open**: the homing configuration in the axis's units, one per axis.

**One drives crate, the whole queue per cycle, libraries (2026-12-22).** You: "Would it be possible to move the
shared axis drivers into one crate now? Would it be better to combine both drives into that one crate, as
there are only two drives currently? I'm thinking it might be better to use some sort of double buffered queue
system, so that one cycle always takes an entire queue instead of a maximum number of commands. The refusals
are accepted as part of the design, if it ever becomes a problem then it will be redesigned." Then: "I've
noticed the current code is very light on library use, could other libraries be used to simplify and/or shrink
the current code?" Built, not reviewed: a cycle takes every queued command; `Commands::submit_all` queues a
group all or none; the command queue holds `max_commands_per_period`; no command is taken while the events
queue lacks room for every outcome; one queue with its block write, no second buffer (Claude's choice of
mechanism). Three tests rewritten for the new rules, three added; four deliberate faults each failed a test;
the whole workspace passes. `server-architecture.md` (the port's channels and `submit_all`) and the
communication diagram follow. This replaces your rule of 2026-12-17 for the command queue: full now means the
front end has more than one cycle takes. Answered in the chat, nothing built: one crate for both drives, and
where libraries could replace hand-written code. **Open**: both.

**One drives crate, libraries (2026-12-22).** You: "Do the axis merge. Use libraries where appropriate, I'd go for
`ethercrab-wire`, `thread-priority`, `thiserror`. `proptest` might also be nice to test behavior instead of
specific cases." Built, not reviewed:

- `ethercat-devices-ls` and `ethercat-devices-jat` are one crate, `ethercat-devices-drives` (name Claude's),
  with public modules `ix7nh` and `ecomodul` in the folder style; a pure move, nothing shared yet. The
  PolyMX crate follows.
- `thiserror` for five error types. `thread-priority` for `set_fifo` and the scheduling tests; the test that
  needs the capability passed through the bench launcher. `ethercrab-wire` for the two drivers' four process
  data layouts.
- `proptest`: six properties in `cycle/convert.rs` in place of four example tests, one in the port's channel
  tests. Three deliberate faults in the conversions each failed a test, one of them only a property.
- The whole workspace passes; the real-bus check is clean.

Told in the chat: `ethercrab-wire` made the drivers longer, not shorter; one `unsafe` block is left;
`architecture-map/model.toml` still names the two old crates (not Claude's file). **Open**: extracting
shared drive code; the homing configuration in the axis's units.

**Axis crate, nix, shared code, homing (2026-12-22).** You, on the open point of a ring that does not match: "What
is the implication of this, and what are the options? I would call the crate `ethercat-devices-axis` (as an
aside, ethercat is a reserved name so it will have to be renamed at some point) Merge the shared axis code and
build the homing configuration. Replace `thread-priority` with `nix` if the former does not have the required
utilities, I suggested `thread-priority` as it seemed to be the lighter crate." Then, on the ring's devices in
the file or in code: "I believe it's currently built in a way that both are possible, the final machines will
probably use the machine file, but it's nice that it's also possible in code. This is settled." Done:

- The crate is `ethercat-devices-axis`.
- `nix` for the memory lock and the core pinning; it cannot set a scheduling policy, so `thread-priority`
  stays for that. No `unsafe` is left in the realtime crate. A core number that cannot exist is now a start
  error, with a test.
- Shared axis code, first piece: `cia402.rs`. Both drivers' tests pass on it.
- Homing: `Homing`, `AxisSetup::homing`, `AxisSetup::position_window` and `Stated`'s two fields in the
  realtime crate. Not carried into the drivers: the sled's position window and zero search speed are below
  one millimetre, the sled's unit, so they cannot be stated in it. Put to you.
- The ring in the file or in code is in `server-architecture.md` as settled.
- The whole workspace passes.

**A ring that does not match is main's choice (2026-12-22).** You: "Leave the ring mismatch choice to main. The
partial ring flag is also already passed by main, so this matches that separation of concerns and the machine
could then choose to run the ring partially or to exit." Then: "Could various parts (such as speeds) use a
different unit than the position, or would that create more code to review?" The settled document has the
section in place of its TODO heading; the unsettled document's open point is gone. The second question
answered in the chat; **open**: the unit of the sled.

**The device interface counts as settled; the name `stated` (2026-12-22).** You, with the device interface's point
selected: "The system that is built seems good for now (it will count as settled unless I mark it in the final
review), but the `stated` name is confusing. How are acceleration units handled?" Recorded; nothing renamed
yet: names proposed in the chat. The acceleration question answered in the chat. **Open**: the new name; the
sled's unit.

**Names, the sled in micrometres, homing, the bus's device count (2026-12-22).** You, on `configure`, `TargetSetup`
and `Capabilities`: "Those names seem good. I suppose the finer unit is good enough for now, if another machine
needs the split then it will be built at that moment." Then, on the real bus's device count: "This one should
be in the bus too I suppose, after that that part is settled." Then, on a second half of a driver on the
mailbox thread: "This will not be used, SDO in a driver should be rare enough that it's not needed.", and "By
that I mean the "second half of the driver"". Built, not reviewed:

- `Device::configure`, `TargetSetup`, `Capabilities` in place of `stated`, `Stated`, `Taken`.
- Homing and the position window stated per axis (`AxisSetup::homing`, `AxisSetup::position_window`), in the
  axis's unit, converted as the upper limit of their quantity is, so any conversion carries them. Both
  drivers take them from `TargetSetup`; their tables keep only when a stop counts as found (`stopper`,
  `end_stop`). The method stays a number.
- The PolyMX sled in micrometres (`Linear::ratio` of 0.0.5's `uu_per_mm` to 1000), with its homing and
  window from 0.0.5's files; the lights' homing from 0.0.5's light lift file.
- `Bus::max_devices`; both rings carry `MAX_DEVICES`; the start refuses a longer ring.
- Seven deliberate faults: six failed a test at once, the seventh after one test was made to isolate its
  rule. The whole workspace passes; the real-bus check is clean.
- `server-architecture.md` has section 13, *The device interface*, in place of its TODO heading (the later
  sections moved up one number), and `max_devices` in the bus block.

Decided and not built: no blocking half of a driver on the mailbox thread.

**Three leftovers from the explanation session (2026-12-22).** Sent on your request by "EtherCAT architecture
explanation"; each checked against the files and the draft, and corrected: section 5 of
`server-architecture.md` said a command a driver lacks is rejected by the driver with `Device`, against
section 13 and the draft (`Reason::NoSuchCommand`, before the driver), and its `Reason` block lacked
`NoSuchCommand` and `Axis`; the unsettled document still said `Taken::wraps`, and in one place that
`runtime/priority.rs` holds the crate's `unsafe`.

**Settled points out, device count, shared driver code (2026-12-22).** You, on the serial device's open point:
"This will be settled when a serial device is added that needs a driver, which may be never. Remove the
settled points, the review will be done on the final design. Can the vendor specific homing methods be unified
under shared names? I would set the max devices to the maximum allowed by ethercat, or is there a reason to
not do that? Make the axis drivers share as much code as is reasonably possible. Remind me on the
simplification candidates." Then: "Is it possible right now for a machine to pass through a device's raw
values without unit conversion?" Done:

- `server-architecture.unsettled.md` holds only what is open, decided and not built, not verified, or
  postponed; the version before is `old/server-architecture.unsettled.2026-12-22b.md`. What was built went
  into `server-architecture.md`: a new section 14, *Axes*, the number kinds in the port, and more in section
  13 (Claude's reading of "the review will be done on the final design": the settled document has to hold
  what is built). The later sections moved up one number.
- `MAX_DEVICES` is 128, not EtherCAT's 65535: EtherCrab reserves a record per device up to that number,
  whether the device is there or not, some of it while the ring starts (read in its source).
- The serial device is under *Postponed*.
- A subagent is merging the two drivers' shared code; its result follows.

Answered in the chat: the drives' own homing methods can have shared names (both manuals read: the iX7NH's
-1 to -4 and 35, the ECOMODUL's -1, -2, -17, -18 and 34), proposed, not built; a signal without a conversion
is in its device's values; the simplification candidates left are 4, 5 and 8.

**Device count, homing names, candidates (2026-12-22).** You: "The maximum devices constant would affect all
previous machines when a machine with more devices is made, should it be decided by the machine instead? Build
the homing change, I assume it's only an extension of the enum with non-standard methods which is fine. What
does simplification #4 entail? I'd like to keep sequences, as they are a nice facility for future machines.
Could the sequence/function block code be unified somehow, for instance by making one a superset of the other
with a wrapper? Or could the function blocks become a stateful type where sequence is a special wrapper that
keeps its own state? (I think that could pull the sequence code into its own file) Drop #8, conversions should
be an open set as machines may specify their own." Recorded: sequences stay; candidate 8 is dropped;
conversions are an open set. Answered in the chat: the device count, candidate 4, and how a sequence can be a
wrapper. The homing names are to be built once the subagent that merges the drivers' shared code has
finished, since both touch the two drivers.

**Shared driver code and homing names, built (2026-12-22).** Built, to be reviewed with the final design:

- A subagent merged what the two drivers share into modules of `ethercat-devices-axis`: `limits` (the
  machine's travel and highest speed and acceleration), `interface` (declaring an axis, the shown state),
  `speed_changes`, `power` (enable, off, fault reset, lost power), and two mode numbers in `cia402`. Both
  drivers use the port's `AxisRefusal` in place of an enum of their own. Its counts: 2,947 code lines before,
  2,836 after, with 25 unit tests added. Claude ran the build, all tests and the real-bus check again and
  counted the lines: as reported.
- Left separate, with the difference that keeps them so: the walk to Operation Enabled, stop and hold, the
  homing and move handshakes, what a held move keeps, the conditions at bind, the start-up SDO helpers.
- It found nine places where the drivers behave differently in the same situation, fixed none; they are in
  `server-architecture.unsettled.md` under *Axes, Open*. One it showed with a probe: a `Disable` raises
  `power_lost` on the iX7NH when the drive answers an exchange late.
- Homing methods have shared names (`HomingMethod`: `Here`, `NegativeStop`, `PositiveStop`, `Standard`,
  `Own`), mapped by each driver to its drive's number, from both manuals: the ECOMODUL's numbers from 32 up
  are one below CiA 402's. The PolyMX crate turns 0.0.5's numbers into the names.
- The whole workspace passes; the real-bus check is clean.

**Records, sequences, unsafe, three driver fixes, names (2026-12-22).** You: "What if a future machine needs the
maximum number of devices that ethercat allows? The same situation would occur as is now, so why not raise it
to the maximum now? Make simplification #4, this is the reason I will leave the review until the design is
settled, so changes like these do not have to be re-reviewed. The sequence wrapper concept works, but "maker"
is a terrible name that is not descriptive at all. I think it would be a good idea to mark the crates as not
allowing unsafe. The guard helper function location will be figured out once the generic shared frontend crate
exists. Fix the `power_lost` defect, it probably doesn't affect the real drive but it is a good conceptual fix.
Not enabled should be refused first, as an axis that is not enabled cannot home. Switching what is followed
should probably be the iX7NH's behavior, as it seems more general. Can the homing enum explicitly list the
standard names, or would that break future drives? `Own` should probably be more descriptive, such as
`AxisInternal` or `DriveInternal` or something else. This descriptive naming problem have come up a lot lately,
it should probably be a rule in the global claude.md." Built:

- One record per target (`Target` in `cycle/io.rs`) in place of the parallel lists of the core, the cycle
  and the start.
- A cycle function is started on the cycle thread by a `StartCycleFunction` the configuration holds (name
  Claude's, in place of "maker"); a sequence is one that starts its future, in `cycle/sequence.rs` with
  `SequenceIo` and `NextCycle`. The configuration's special case for sequences is gone.
- `#![forbid(unsafe_code)]` in every crate without unsafe code; the test kit denies it outside its counting
  allocator; `polymx-demos` is not Claude's and has one unsafe block.
- iX7NH: a `Disable` no longer raises `power_lost` when the drive answers an exchange late; "not enabled"
  is answered before "not homed". ECOMODUL: a speed or torque to follow is taken while one of the other
  kind is followed, and sent once the drive shows its mode. A failing test came first for each.
- `HomingMethod::Own` is `DriveSpecific` (Claude's pick among "or something else").
- `MAX_DEVICES` is 256. Measured: a group reserves about 232 bytes per possible device (31 kB at 128,
  239 kB at 1024, 15.2 MB at 65536), part of it on the stack of the thread that starts the ring.
- The whole workspace passes; the real-bus check is clean.

Postponed by you: where the guard functions live. Answered in the chat: why not EtherCAT's maximum; that
the standard homing methods can be named. Proposed, not done: a naming rule for the global `CLAUDE.md`.

**The device count is the machine's; `CycleFunction` (2026-12-22).** You: "I'm sorry but that means that 256 is
NOT safe, as machines may want to use more of the stack themselves. That means it should really be a machine
option. Could `StartCycleFunction` be simply `CycleFunction`? Draft the homing names with the fields. I would
change the claude line to state that it should be named after its purpose; what a thing does or holds can
still leave the name unclear." Built: the real bus's type carries the device count
(`EthercrabBus<const MAX_DEVICES: usize>`), `EthercrabBus::open` is a ring of the default 16, which ran on
the rig and the bench, and `EthercrabBus::<N>::with_max_devices` a machine's own; the simulated ring carries
the default unless a test sets another. `polymx-demos` is untouched and still opens the default. The
configured cycle function is `CycleFunction`; what the cycle calls after starting it is
`StartedCycleFunction` (Claude's name). The whole workspace passes; the real-bus check is clean. The homing
names are drafted in the chat, not built. The global rule is not added: proposed again with your wording.

**No name for a started cycle function; the naming rule (2026-12-22).** You, on `StartedCycleFunction`: "Could it
just be an anonymous lambda, or does that not work well?"; on "turns round": "turns around"; on the homing
draft's `on_towards`/`reference`: "I don't quite get the distinction", and on `start`/`edge`/`reference`: "This
is also a little unclear. Otherwise the names seem good."; "Add the line to the claude.md". Done: the type is
written out where it is used and has no name; the naming line is in `~/.claude/CLAUDE.md`. The two home switch
variants explained again in the chat with other field names; **open**: those fields. Not built yet. Looked up
for it: neither drive manual tells the home switch methods 8, 9, 12 and 13 apart.

**The machine file for the front end goes with the front end (2026-12-22).** You, with that open point selected:
"This goes with the frontend decisions, to be worked on later." Moved to *Front end and clients* in
`server-architecture.unsettled.md`. On the homing names: "I will not read the description of the homing, the
names in the code and the small comment should make it apparent in itself, as other people will read it too.
Show the draft code, I'll read the description after I understand it from the code alone. Make sure the
comment does not become a novel; keep it short and descriptive." The draft shown in the chat as code only.

**The homing names built (2026-12-22).** You, on the last draft: "Good, accepted. I still don't quite get why a
passing reference depends on the direction, but this is clear enough to predict what the drive will do."; then,
on the comment of `on_side`: "I would word this: "the side of the switching point at which the switch is on"".
Built: `HomingMethod` names every CiA 402 method, with `Side` and `SwitchReference`; `Standard(number)` is gone.
The standard's numbers are in `cia402.rs`, shared by both drivers; each driver adds its own numbers for the
stops. `homing_method(number)` of each driver gives the name of a drive's number, which `polymx-machine` uses
for 0.0.5's numbers. **Not verified**: the names of 8, 9, 12, 13 and of 24, 25, 28, 29. The whole workspace
passes; the real-bus check is clean.

**Check by the explanation session (2026-12-22).** It read the settled document against the draft and reported
fifteen points. All hold. Corrected in the settled document: everything but two that are yours to decide, which
are in `server-architecture.unsettled.md`: a list of axis commands without `Enable`, and when a command counts as
applied. Correction to the entry on the device count: the real ring of 16 ran on the bench with a coupler only,
never on the rig.

**The drives made alike; axis features; what "applied" means (2026-12-22).** You, on the homing methods that are
not verified: "Could the server give a warning, or would that message allocate? Maybe just change these to
`todo!()` so it is always caught at first use." On the differences: "Failed homing should probably be
reported. Is fault code 0 an actual fault, or is it no fault? If it is no fault then follow the ECOMODUL."; on
equal travel limits: "I don't quite understand this one"; "Can axes be commanded at all during a failed
exchange?"; "I don't think a hold has any reason it should require a home."; on the kept reference: "Follow the
iX7NH I suppose."; "We have noticed that the debug panel on PolyMX could hang when homing the sled, could that
have been caused by the failed homing behavior?" On the list of commands: "It would be better to switch it per
feature/capability instead, for instance for an axis that can be powered on or off at will. (do all of them
support this? if so omit it entirely)". On applied: "The draft is correct, "applied" means the device on the
ring (or the virtual signal) received it." And: "How large would the virtual signal limits and measurements
be? Are virtual signals their own file? If yes, could that file be omitted without breaking the rest of the
code? (as a test for proper separation of concerns)"

Built, a failing test first for each driver change:
- The start refuses the eight homing methods whose number is not verified. Not `todo!()`: the search for the
  name of a drive's number tries every method, so it would panic for the others too.
- iX7NH: `homing_failed`; a fault without a code reads as no code; a hold needs no reference.
- ECOMODUL: a fault takes a kept reference at once.
- Both take only a stop and a disable while the exchange fails (Claude's choice: the disable too).
- `AxisFeature` (Claude's name) replaces `AxisCommandKind` and the lists of commands. Both drives can be
  enabled, disabled, homed, stopped and reset, so none of those is a feature.
- Virtual signals are in `cycle/virtual_signal.rs`. With that file taken out, the realtime crate compiles but
  for `functions.rs`, whose `held_guard` makes one.

Open: equal travel limits, explained again in the chat; the size of limits and measurements for virtual
signals is given there. The whole workspace passes; the real-bus check is clean.

**Travel limits; virtual signals stay as they are (2026-12-22).** You: "1. Make the drives refuse limits that are
zero or a negative distance. 2. Would the limits and measurements make them match with the device interface?
Probably leave it for now, put it under postponed. 3. No need, this will be the basis for the next version."
(3: the failed homing in 0.0.5.) Built: the check both drivers share refuses a travel whose upper limit is not
above its lower; the ECOMODUL's own check is gone. Limits and measurements for virtual signals are out of the
settled document and postponed. The whole workspace passes; the real-bus check is clean.

**The fault reset (2026-12-22).** You: "Yes, follow the ECOMODUL for the fault reset". The ECOMODUL's driver
dropped a reset given during the fault reaction, though Claude had said in the chat that it would wait. Built
in the code both drivers share: the reset waits until the drive is in the fault state, and is dropped when the
fault goes away by itself. A failing test on each drive came first. The whole workspace passes; the real-bus
check is clean.

**A move whose speed changes come too fast (2026-12-22).** Asked whether the ECOMODUL should give up the move as
the iX7NH does, you: "Could an axis driver give an overrun count, or could it be a configuration option?"
Claude proposed an option (stop, or catch up with a count) and, without a machine that needs it, only the stop.
You: "Build only the stop on both drives for now, the CatchUp option could be added later to the config without
breaking the interface, as I believe the configuration can be marked as non exhaustive, any users would then
use the default for all unknown options. The stop option might not be ideal for the current machine, where the
move profile would trigger a stop on for instance the sled and stop the whole machine, but I don't think that
will ever happen on the machine, as its moves and speed changes are far apart."

Built, a failing test first: the rule is in `speed_changes.rs`, shared by both drivers, with four conditions of
the same name on both (names Claude's, in place of the iX7NH's `profile_…`). New on the ECOMODUL: the deadline
for the drive's answer to a setpoint. `AxisSetup` is not marked `non_exhaustive`: Rust then forbids another
crate the `AxisSetup { .. }` form altogether, `..Default::default()` included. A machine that ends its setup
with `..Default::default()` keeps building when a setting is added. The whole workspace passes; the real-bus
check is clean.

**The deadline, `non_exhaustive`, and what may still change the port (2026-12-22).** You, on the 1 s within which
a drive has to take a speed change: "Could this be generalized to all commands?" On marking `AxisSetup`: "Ideally
I'd like to enforce this in code, why does this not work exactly?" And: "What items are still open that might
change the port as an interface? If there are none then I'd like to start work on the generic frontend crate."
Claude compared the port with what 0.0.5's gRPC services give their clients; what is missing or undecided is in
section 5 of the unsettled document. Nothing built yet.

**The deadline for all commands, the port made stable, the front-end crate (2026-12-22).** You: "The shared deadline
seems like a good change." On writing a setup as changes to its default: "I suppose this is acceptable if the
builder pattern is used, use a crate for the derive. Make sure it works with in combination with reading the
config from the machine file." "Apply the recommendations for keeping the port stable." "I want to make the generic
frontend two crates, one for general utilities as mentioned, and another with utilities for creating a gRPC server.
1. This seems like it would be a good configuration option with a sane default. 2. No, the gRPC server will come
later, after the generic frontend crate. 3. Go ahead, see my comments." (1: the longest a command waits for room in
the queue. 2: `research:design` for the gRPC interface.)

Built, a failing test first for the deadline:

- `command_not_taken` on both drives, in place of `speed_change_not_taken`. 1 s for a homing, a move or a followed
  setpoint. 10 s for `Enable` (Claude's choice): the iX7NH takes it up to 3 s after its supply came on (V1.7
  p. 3-23) and can search its commutation for up to 5 s (0x201C). The ECOMODUL's manual gives no time.
- `AxisSetup` is `#[non_exhaustive]`, with setters made by the crate `derive_setters` (MIT/Apache-2.0). `bon` and
  `derive_builder` make a separate builder type; with setters on the setup itself, code goes on from a setup read
  from the machine file. That file has it as a `setup` table on the axis's signal.
- Port: `TargetInfo::features`, `Description::devices`, no `TargetInfo::group`, the enums a front end reads
  `#[non_exhaustive]`. `Event` is not: the demos, which are not Claude's, match on it. Added for the shared port:
  `Commands::capacity`, `Updates::last`.
- `ethercat-frontend` (names Claude's): `SharedPort`, `ClientLimits` (`queue_wait`, 1 s), and the two guard functions
  as `guards`, moved from the realtime crate.

**`SharedPort` questioned (2026-12-22).** You: "I'm not sure SharedPort is the right solution, what are the
alternatives? I'll get to the other questions later." Claude laid out: two handles (sending, reading) on one
reading thread, which it recommends; loose parts with the loop in each front end; one thread that owns the port;
many clients in the port itself; the code in the gRPC crate only. Nothing changed; your choice is open.

**Answers to six questions; `SharedPort` not accepted (2026-12-23).** You:

- On marking `Event`: "I'd say mark it, the demos are a draft, and I don't want new events to break previous
  machines."
- On `Homing` built from required values: "Seems good, I'm not sure a frontend will ever list homing exhaustively
  but it's good for future proofing."
- On names: "I'm not sure where `ClientLimits` is used. `command_not_taken` is fine."
- "I don't really like the `signal.Sled.setup` as it leaks implementation details, why can't it be in
  `signal.Sled`?"
- On a `Stop` going ahead in the queue: "This smells like a safety system, which is explicitly not something that
  this library is designed to do. Either the entire system would have one privileged message type or none at all."
- On `Hold`: "I'm not sure what Hold here means exactly, but it seems to me that `Hold` shouldn't require
  positioning? I may misunderstand the purpose of the command."
- On the guards' place: "What crate does the main use to define the function blocks? I would put them there, so
  they would probably go in the original `functions.rs`. Maybe collect all the function block files into one
  module?"
- "I don't really like the `SharedPort` because it exposes all information to all clients, while the system is
  designed to only provide messages to those clients that need it, for instance to clients waiting for a signal.
  Have a look at the original concept for the frontend, it had a pump thread and a possible abstraction layer,
  which also still needs to be designed. As an aside, it would be nice to be able to support multiple transport
  layers, possibly simultaneously. For instance, communication within the machine could use a shared memory
  transport, while the debug panel uses a network socket."

Built: `Event` is `#[non_exhaustive]`, with one line changed in the demos' `console.rs`, which is not Claude's.
`Homing::new(method, switch_speed)` with setters. The setup's keys are in the signal's own table; what is left
goes to the device, which refuses a key it lacks. `Hold` and `Resume` need no feature (Claude's reading of your
answer: every axis takes them, and one without a move under way refuses with `NoMove`). The two guard functions
are back in `ethercat-realtime/src/functions.rs`. No command goes ahead of another: nothing to build.

Not built: a module for all function block files (asked back), and a replacement for `SharedPort`, proposed in
the unsettled document, section 6.

The explanation session checked the proposal on 2026-12-23 (13 points); the proposal in the unsettled document
now answers them, and what it could not answer is open there: the terms "front end" and "transport".

Relayed by the explanation session, 2026-12-23, as your words in its chat: "agreed on #1, the abstraction layer
will get some investigation before settling" (#1: the front end is the pump with its transports; another protocol
is another transport). Claude changes the settled document once you confirm it here.

**The functions module, what belongs where, and a design run for the front end (2026-12-23).** You:

- "Put the two functions files in the module `functions`, then the current `functions.rs` goes in
  `functions/utility.rs`."
- "The port-to-port layer sounds like it would be too restrictive, but that is my gut feeling. It would probably
  also cause delays because of the extra queues, I'm thinking of maybe something like a trait instead."
- "I would let all commands that are submitted by a client execute, as a client could for instance also be a bash
  script that runs one command and disconnects immediately."
- "Here is how I see the responsibilities of the different parts of the machine, with the example of a plotter on
  a linkage: The clients are for general system behavior, their latency can be large, so their commands should
  describe broad movements or behaviors. In the example this would be (batches of) nodes on a bezier path. The
  front end is for fast, but not realtime, behavior. In the example it would take the nodes, convert it into
  linear moves, then submit that to the port with enough speed. The realtime system is for hard realtime
  behavior; without that behavior the system fails to function or takes a wrong action. In the example it would
  execute the linear moves by interpolating and doing IK on the linkage. Write this general split down in the
  architecture, and tell the explanation chat."
- On a condition checked by the pump: "That's fine, if a client really needs a fast reaction on a condition it
  can become a virtual signal."
- "Run `research:design`, I want to get to the bottom of this." The `functions` module: "Make it." The term
  front end: "Accepted". Whether the pump waits for the layer: "Wait until after (or during?) the design run."

Built: `ethercat-realtime/src/functions/` with `sequence.rs` (from `cycle/`) and `utility.rs`; callers name
`functions::utility`. Written: *What belongs where* in section 2 of the settled document, the terms front end
and transport. The design run's log: `frontend.md`.

**A log of what the redesign fixes (2026-12-23).** You: "By the way, I'd like to keep a log of the bugs or problems
fixed in the new design grouped by if they were known beforehand, as it would give a nice overview of the utility
of this redesign." Started as `redesign-fixes.md`, from the notes; three of its rows were looked up in 0.0.5's code.

**A history of the design (2026-12-23).** You: "Besides that a chronological list of the design of each solution in
the program would also be nice." Started as `design-history.md`: one row per solution under the day it was
designed, made from the titles of this log's entries and `decisions.md`. Claude's reading of "each solution": each
part of the design, such as function blocks or the limits type.

**The front end's problem confirmed (2026-12-23).** Your seven answers, in your words, are in `frontend.md`
(*Situation*, *Requirements*) and its rounds file. Also on your request: the flipper hand-over as a performance
test to run later, `flipper-handover-performance-test.md`, and a test of gRPC between two containers.

**The front end decided and its generic crate built (2026-12-23).** The design run is `frontend.md`, with your
words in `frontend.rounds.md`. After the review you: "Step 1 will stay minimal, as its plan is to be replaced
later either way. Make sure the worked out design is properly split into generic and gRPC, then add the design as
it would be in its final form to the function blocks draft, I need it to be complete so I can do a review on the
code as a whole. Only after the whole final design is settled the two separate PRs will be made. Next I'd like to
work out how the machine writes and receives the configuration, what exists currently and what would the
configuration for the PolyMX machine look like?" Built: `ethercat-frontend` in the trial (pump, client handle,
abstractions), with a test per rule; `SharedPort` moved to `old/shared-port.rejected/`. Not built yet: the gRPC
crate. The whole workspace passes; the real-bus check is clean.

**gRPC draft, diagrams, section 6, configuration from the file (2026-12-23).** You: "Draft the gRPC interface.
Update the diagrams in the architecture document. I would name section 6 "a client that goes quiet: an example"
as we have not fully settled how heartbeats or client supervision will work in the end, the current system works
but could potentially also be changed later. One idea I was thinking of is automatic generation of machine
documentation: in the redesign a client would have to connect to the machine to find out about its capabilities,
so writing a description file through a git hook would mean clients can be sure they know the whole system
before implementing anything. Behavior of the system that is not apparent from the interface would also live in
the same place." On `increments_per_revolution = 8000` and `encoder_output_pulses = 1024`: "These seem
suspiciously similar." On limits, conversions and the axis setup living in code: "These should come from the file,
and will be handled after the gRPC draft. The function blocks could also come from configuration if the
predefined ones have a way to create them."

Done: `grpc-interface.draft/machine.proto` with its open points; the communication, crates and runtime diagrams
redrawn with the pump thread, the client handle and the two front-end crates; section 6 renamed and marked as an
example; clients reach the SDO read path through `Clients::mailbox`.

**The gRPC draft reviewed once; the SDO diagram; two ideas (2026-12-23).** You, on `Connect`: "If a client sends
this command, isn't it already connected? Remove the separate `Command` and `Read` calls, a bash script would
just use the normal calls and should not get special functions in the protocol." On the draft's points: "1. This
will have to be added to the gRPC protocol 2. I think the speed would barely matter, it's probably better to
stick to names only. 3. good 4. Add the SDO write too". "The communication of the driver SDO transfer is quite
messy in the diagram in section 5." On the sled drive's encoder output: "The laser scanner is wired to it; it is
very important." "For the documentation idea, the general hardware setup would be described too, not just what
is in the function blocks; sometimes clients need to know about the hardware to know how to implement a
function. Another idea: could axes be a collection of targets? Would that simplify the unit conversion and gRPC
interface?"

Done: the draft revised (the long call is `Operate` for now, name open); the driver's SDO has a diagram of its
own, `server-driver-sdo.puml`, and the communication diagram shows only that the path exists.

**No long call; the drive restarted; axes stay as they are (2026-12-23).** You: "I don't think `Operate` needs to
exist at all, if a client is connected it is already operating the machine. "compatible" is defined
semantically, 0.0.5 has a function for it, use that." On the encoder output: "Can it automatically restart the
drive? Otherwise stop the start. Does the same problem exist in 0.0.5?" On axes as a collection of targets: a
move "could possibly be a grouped set of commands"; a move with speed changes: "could a target still support
that, if it is an `AxisCommand` target, for example?"; and on the targets of one axis belonging together by name
only: "Alright, maybe it is not a good idea."

Done: the draft is plain calls now. The iX7NH's manual has a Software Reset (9.9; 0x2700 = 9 with 0x2701 = 1),
"similar to re-applying the power"; the driver uses it after saving a changed encoder output and stops that
start, a failing test first. 0.0.5 has the same problem: it logs "DRIVE POWER CYCLE REQUIRED" and runs on.
PolyMX's simulated drive now holds the machine's value, as a machine that ran before does. The whole workspace
passes; the real-bus check is clean.

**One follow with a rate; the version; the modulo restart; groups of targets (2026-12-23).** You: "Could `Follow`
and `Every` be unified into one request with a rate limit throughout the entire design? Why is the interface
version in the Hello and Give commands? (Give is a bad name by the way) Give the modulo setting the same
restart." And while that was being built: "Could there be a generic system for grouping targets? I quite like
the idea of having a smaller set of target types."

Done: following takes a least time between readings, in the pump, the client handle, the gRPC draft and the
settled document; readings at an interval are gone as a request of their own. `Give` is `Command` in the draft
(Claude's choice, alternatives offered). A changed modulo setting restarts the drive and stops the start, two
failing tests first. A new test hung once in 60 runs, by a race in the test itself (it commanded before it had
its present reading); fixed, 300 runs clean. The whole workspace passes; the real-bus check is clean.

**The version by Hello or metadata; three questions; the grouping spike (2026-12-24).** You: "Would the `Hello` as
an authenticate call work, with it returning a write command handle, or would the metadata be better? What is the
purpose of `Measurement` as opposed to `AnalogOut`? How is the difference between commanded and current position,
speed and torque apparent in the current design? Spike the grouping on one driver." The spike is a throwaway
copy, `target-groups.spike/`, on the ECOMODUL driver, built by a subagent.

**The grouping spike's result (2026-12-24).** A subagent converted the ECOMODUL driver and what it needs in
`target-groups.spike/`; Claude ran its tests again (440 passed, 0 failed, 1 ignored) and counted its changes
against the trial. Numbers and findings are in its `RESULTS.md`. Not decided.

**Two proposals for `Event::Changed` from a peer session (2026-12-24).** The session "Ethercat server
higher-level abstractions" sent them and wrote that you asked it to, and that you decided on neither: the
variant marked `#[non_exhaustive]`, and a documented rule that one target can have several changes in one
period. Claude checked both against the trial and changed no code. They are in
`server-architecture.unsettled.md`, section 5. Not decided.

**Grouping dropped; the two changes to `Event` applied (2026-12-24).** You: "I mostly meant that `Hello` would
return what was `Operate` in the original design, but that would probably also introduce more state. How does
0.0.5 handle commanded position and speed? Remind me on the smaller steps. I suppose the grouping could be
dropped, although it's a shame that these multiple ways of specifying speed and acceleration cannot be
combined. Apply the two suggested changes." Done: both values of `Event` are `#[non_exhaustive]` (Claude
proposed `Outcome` with `Changed` in its question), the rule is on `Event::Changed`, and a test feeds the pump
two changes of one target in one period. `RealtimeConfig::capacities` is unchanged. Not decided: the version
in `Hello` or in metadata, commanded speed and torque as readings, the two smaller steps, and what combining
the ways of giving speed and acceleration means.

**Rename, analog merge, version as metadata (2026-12-24).** You: "Maybe the "function-blocks" draft should be
renamed to the "split-architecture.draft", as it has taken over the main role of being the new design. Merge
the analog counts, I don't think there is a special reason they need to be their own type. MoveProfile
currently takes multiple speed changes, how is that passed through the port as a command? What do the axis's
conditions currently entail? How could the gap between the sensor distance and quality and the axis be closed?
`MoveTo` and `MoveBy` have their own speed and acelleration, which is functionally the same as commanding
speed/acelleration and then a move command, so this is technically redundant. The one place where this split
would break down is the `MoveProfile`. Use the version metadata gRPC interface." Done: the folder is
`split-architecture.draft` (entries above this one name the old folder, as do the files in `old/`); the analog
kinds and value are merged into the numbers; the gRPC draft carries the version as metadata. One reason for
the analog input's own kind was found and kept in another form: its counts move every period and send no
change events, which its device now states (`moves_every_period`, a provisional name). Not decided: whether a
move keeps its own speed and acceleration, and how a sensor's signals and an axis's conditions are tied to
what they belong to.

**A postponed option from a peer session: a second exchange per cycle (2026-12-24).** The session "Ethercat
server higher-level abstractions" sent it and wrote that you asked it to, as an option to record and not to
build. It is in `server-architecture.unsettled.md`, section 8, as that session's analysis; Claude checked one
claim of it in the trial and built nothing.

**Correction from the peer session: the postponed option is where the cycle waits (2026-12-24).** It passed on
your words: "I mostly meant the wait location as a machine configuration option, some machines may find that
potentially useful." The entry in `server-architecture.unsettled.md`, section 8, now has that as the postponed
option, and the second exchange as that session's own later idea.

**A fix for the fixes log (2026-12-24).** You: "One issue that the new design fixes is that commands to devices
would not take effect deterministically within cycles, is that already in the design fixes document?" It was
not; a row is added to `redesign-fixes.md`, under *Found during the redesign* until you say which group.

**The flag removed; the declared tie built; questions on moves (2026-12-24).** You, on the description field in
the gRPC draft: "I'm not sure this is needed, as some devices could now report more than once per period. I'll
get to the other points in a moment." Then: "Yes, remove `moves_every_period` everywhere." and: "Go for the
declared tie in the description with the naming rule. How do drivers execute `Move*` commands on the bus? Is
there a special PDO for commands? Doesn't a speed setting in the debug panel already affect a running move
command? Axes already have a speed and acelleration target, why would they need new kinds? I don't think
commanded speed and torque need to be readable." Done: the flag is gone from the port, the cycle, the binder
and the gRPC draft, with the test of its rule; `TargetInfo::part_of` and `Binder::part_of` are added, a
condition of a target is a part of it, and the EL6224 takes one signal per port and declares the sensor's
further signals as its parts. Five tests of wiring a single signal of a sensor went with the key `signal`; one
test of the new rule was added. Answered from the trial: a move goes out in the drive's cyclic output data
with the controlword's new set-point bit; a speed command during a move is refused as busy; an axis has no
speed or acceleration target. Not decided: whether a move keeps its own speed and acceleration.

**The gRPC interface accepted; the safety blocks (2026-12-24).** You, on a key of the translated machine file:
"What does `at_stop` mean?" Then: "The gRPC interface is accepted, I'll do a more thorough review during the
final design review. Add it to the draft. Is there a cleaner way to express the safety blocks?" and: "Yes,
build the latched copy as a part". Done: every block of an EK1960 with a stop trigger has the part
`<block>.at_stop`; the key `at_stop` and three start checks are gone; PolyMX's translation writes seven block
entries where it wrote fourteen. The gRPC crate is built by a fork of this session; its result is recorded
when it reports.

**A block's two addresses stay (2026-12-24).** You, on Claude's open point that `block = 0x12` might replace
the two addresses: "I believe this was tried earlier and rejected, remove it as open." Found in
`safety-function-block-status.md`: the addressing by an entry number was dropped after the rig run of
2026-12-03, and each block names its `state` and `diag` entries. The open point is removed.

**The gRPC crate built (2026-12-24).** By a fork of this session; Claude ran the whole workspace again after
it: 658 passed, 0 failed, 1 ignored, and the real-bus check is clean. The choices the interface left open are
in `grpc-interface.draft/README.md`, *Settled while building*; none of them is confirmed by you yet.

**A start utility; the simplest option for a move's speed; the configuration (2026-12-24).** You: "I think the
gRPC crate soups probably have a utility for starting the server, as that is mostly specific to gRPC. Move's
own speed and acceleration: what is the simplest option? Work out how the configuration would get all of the
missing parts." Done: `ethercat_grpc::serve(clients, options, listener, until)`, with reflection and three
tests on a TCP address of this computer; the workspace has 661 passed, 0 failed, 1 ignored.

**The configuration proposal (2026-12-24).** Written to `machine-configuration.proposal.md` from an inventory a
subagent read out of the trial and 0.0.5's files. Not decided; six questions. On a move's own speed and
acceleration Claude answered that the simplest option is to keep them as they are.

**The explanation session's check of the configuration proposal (2026-12-24).** Fifteen points; all taken
into the proposal. The ones that changed its content: the sled is device 11; the lift's offset is no example
of the machine's own table, since it is no longer needed; the lights' direction does not fit a scale (new
question 7); a start function that is handed the machine's code would call it back, so `main` is two calls,
`load` and `run`; blocks from the file run before every block in code, which matters for supervision; the
key for a block's type is `type`, not `kind`. Also corrected in the settled document: section 8's `main`
shows the built `ethercat_grpc::serve`.

**How an axis is commanded, and speed and acceleration as targets (2026-12-24).** You: "I think I missed it
earlier, how is an axis commanded from the driver, and why can the move commands not use the commanded speed
and acelleration targets?" Answered: the drive has speed and acceleration as objects of their own in its
cyclic output data, and takes them with a new set-point; the port bundles them into the move command by
choice, not by need. Splitting them off as parts of the axis is possible. Not decided.

**Position as a target; `MoveProfile`; whether speed is writable (2026-12-24).** You: "Could the position also be
split from the axis, or would that break relative moves? It seems the drive itself does not actually have a
queue of moves for `MoveProfile`, so the driver interface seems like it is more complex than it has to be. Is
the speed currently a writable target at all? I may be misunderstanding the current interface." Answered: no
speed target exists, readable or writable; an axis is one target. A position target would not break relative
moves, but a write to it would be an action, not a setting. With speed as a setting that applies during a
move, `MoveProfile` could be a function block and leave the port and both drivers. Not decided.

**What the `Speed` command is (2026-12-24).** You: "As I understand it speed is a separate command on an axis
target, is that true? Or is it an active move command instead of a setting?" Answered: it is a command of its
own on the axis's one target, and it moves the axis; it sets nothing for later moves.

**Where `MoveProfile` comes from (2026-12-24).** You: "What is `MoveProfile` based on? How is it used in the PolyMX
machine?" Answered from 0.0.5's `docs/CONTINUOUS_SLED_PROFILE.md` and commit 8a333b7 (2026-09-28), and from the
QC application's `slide_controller/profile.py`: one use, the sled's return stroke with a slow zone, behind a
launch argument that is off by default and switched on in the release deployment
(`nl-polymx-automated-qc/flexcompose.release.yaml`).

**A spike of speed and acceleration as parts (2026-12-24).** You: "Spike speed and acceleration as parts on the
iX7NH, with `MoveProfile` as a function block that can be added by the machine. I would make the set-point
replacement also a behavior in the function block, as that makes the driver more general. Does the move profile
function block also generalize to the ECOMODUL, or does it not have the required capabilities? If it does then
in theory the driver should allow it by construction, as they have the same interface." Started as a throwaway
copy, `speed-settings.spike/`, by a fork of this session. Claude's reading before the result: the handshake
with the drive stays in the driver, since a function block sees targets and not the controlword; what moves
to the function block is the decision, as a new move given during a move, which the driver then has to take
as a replacement where it refuses it as busy today.

**The complete split of an axis, again (2026-12-24).** You: "Previously, the only objection to splitting the axis
into targets completely (with one `AxisCommand` target) was the `MoveProfile`, with that objection gone,
reevaluate the complete split. The move profile parameters would probably be client writable signals, as that
means the 0.0.5 gRPC interface can be implemented on top of the new backend." The second is passed to the
running spike as decided. On the first Claude answered that `MoveProfile` was not the only objection (the
grouping spike of the same day found others), and re-weighed each of them against what changed since:
parts exist, and the axis target can read as its state.

**A gap reported by a peer session: no bus state for clients (2026-12-24).** The session "Ethercat server
higher-level abstractions" wrote that you asked it to report this. Checked in the trial and recorded as a gap
in `server-architecture.unsettled.md`, section 6; nothing designed or built. Its bench measurement of a gRPC
client's command to effect is recorded there too.

**The speed-settings spike's result (2026-12-24).** Built by a fork in `speed-settings.spike/`; Claude ran its
tests again (432 passed, 0 failed, 1 ignored) and the trial is untouched. Numbers and findings are in its
`RESULTS.md`. Not decided.

**Decisions on the speed-settings spike (2026-12-24).** You: "The objections would also hold for the ILR sensor,
where the tradeoffs have been accepted. Would this change also drop the special axis unit conversion? Tell the
explanation chat about the move profile function block, it seems like a good real-world example of why they're
useful. Virtual signals were planned to have limits later, would they be useful to add now? The move profile
block (name it `move_profile`, so it's recognizable) is fairly specific to the PolyMX machine for now, so it does
not have to work with all axis configurations. It could potentially even be moved to the final polymx crate,
but it may have enough utility for later machines to justify it being in the generic code as a utility. My
objection to commands executed by function blocks being checked by the guards was that it could cause
accidental infinite recursion, is that true, and is there a way around it? 1. Adopt it. 2. Remove, I think it
could be removed everywhere by using grouped commands. 3. I suppose so, yes. 4. Spike it, if it seems to work
then build it. The hold and resume on a speed change move is perfectly fine, no client depends on that
behavior." Under way: a fork builds the adoption in the trial (settings as parts, a move without a speed of its
own, the replacement rule in both drivers, `move_profile`, limits on virtual numbers). After it: the spike of
the complete split, then its build if it works. The explanation session is told about `move_profile`.
Answered: the axis conversion cannot go entirely (a move's position and the settings still need it, and a
conversion whose speed depends on the position needs the whole axis); a guard that sets a signal could recurse
if sets were checked, and a set made while a guard runs can simply stay unchecked.

**The linkage case given up (2026-12-24).** You: "I tink I'm willing to give up the linkage case entirely, a
linkage with multiple axes would need special handling either way." So an axis's conversion is a scale only,
and the special axis conversion can go with the complete split. Not built yet; the adoption that is running
keeps the conversion as it is.

**The guard check for a function block's commands; a property test (2026-12-24).** You: "Build the guard check
for function block commands too if it doesn't require a large amount of special handling in the realtime
code." and, on the shared test of the replacement rule: "Sounds like a good case for a property test." Both
passed to the fork that builds the adoption. Claude scoped the guard check to a function block's commands to
an axis: a set of a level or a number keeps today's rule, since making those sets fallible changes every
function block; the fork reports what the wider check would take.

**The guard check: all commands or none (2026-12-24).** You, on Claude's limit to axis commands: "I don't like
that axes would get special handling as that creates hidden conditions that a person writing function blocks
would have to remember. I would either apply it to all commands or none." The axis-only check is not built.
The trial keeps one rule for every set a function makes; the fork reports what checking all of them would
take, for your decision.

**Refusals or the allowed set, in theory (2026-12-24).** You: "In theory, which is the least of two evils, the
refusals or the allowed set? The build may clarify this." Claude's answer: the allowed set. A function block is
the machine's own code; a rule that must hold against it belongs in a cycle function that has the last word,
which the design has; a refusal inside the cycle has no one to report to and can block a fallback. A third
way was named: a second, explicit call that asks the guards, for every kind of target. Not decided.

**The adoption built (2026-12-24).** By a fork; Claude ran the workspace again: 670 passed, 0 failed, 1 ignored,
real-bus check clean. The guard check was built for axis commands, then taken out on your correction; what
checking every set would take: the guards' list shared with the functions' access, about 57 `io.set` calls by
functions that could then fail (most set a level), an exemption for a block refused by its own guard, and a
last-word function such as supervision that a guard could overrule. Found and open: a group of commands is
not all-or-nothing.

**Guards decided; a group that fails as a whole; back to the configuration (2026-12-24).** You: "In the
meanwhile let's work on the other items before this sidetrack, remind me on those, I believe it was the
configuration. Making a group fail as a whole would complicate the process by quite a lot, as the drivers then
have to have a rollback mechanism. Is that feasible without making a large amount of driver-specific code?
Keep function blocks as not guarded, the writer will have to know their own rules. I don't think the explicit
second call would add much value for the code size increase." Decided: function blocks are not guarded.
Answered: a rollback is not feasible without driver code; a group that stops at its first rejection needs
none, and closes the case of a rejected setting followed by its move. Not decided. The configuration
proposal is brought up to today's decisions.

**A list of what in 0.0.5 is not generic (2026-12-24).** You: "In the fixes document, also keep a list of things
in 0.0.5 that were not generic". Added as a section of `redesign-fixes.md`, fifteen rows, from
`generic-polymx-split.md` and from what the redesign found.

**The complete split built (2026-12-24).** Spiked by a fork in `axis-split.spike/`, a copy of the whole trial;
it worked in every crate, so Claude carried its 24 changed files into the trial, after checking that none of
them had changed in the trial since the copy, and ran the trial again: 675 passed, 0 failed, 1 ignored;
real-bus check clean; `protoc` accepts the proto.

**A group stops at its first rejection (2026-12-24).** You: "Build the group that stops at its first rejection,
document in the protocol that groups are always executed in one cycle, and that later commands are refused by
a failed one. A client that does not care about the one cycle or that does not want later commands refused
will have to send multiple commands." Built: the queue marks a command that follows in its group
(`Taken::follows_in_group`), the cycle rejects the rest of a group after a rejection with the new reason
`EarlierOfGroupRejected`, the pump gives its own stop commands one by one so that they are no group, and the
proto's `Command` call says all three points. Six tests added; the workspace has 681 passed, 0 failed,
1 ignored; real-bus check clean.

**Bus state as number targets (2026-12-24).** You: "Add bus state for clients as number targets". Built: the
cycle's own targets `bus.failed_exchanges`, `bus.overruns` and `bus.functions_max` beside
`bus.exchange_failed`, their names in `ethercat_port::bus_target`. Five tests added. One existing test compared
everything two runs publish and failed on the new clock-dependent number; that number is now left out of its
comparison, as the clock-dependent fields of the state were before. The workspace has 686 passed, 0 failed,
1 ignored; real-bus check clean.

**The old log's decision; the configuration questions (2026-12-24).** A question dialog was blocked because this
research log has no *Decision*. You: "Is device-support-growth an older document? If it is settled, it may be a
bug in the design skill." Then: "Write the old log's Decision, ask the seven questions through the dialog. I'll
read the proposal document first." Written as a draft in `device-support-growth.md`, from the log and this
file; its *Why* and *Rejected* wait for your confirmation. Seen in the skill, not changed: its gate counts any
change of a log's file in the session as writing the log, also a mechanical replacement of a path.

**First answers on the configuration; a diagram of 0.0.5's PolyMX parts (2026-12-24).** The seven questions were
put in the chat ("Never mind, state the questions here, I will add remarks freely"). You: "What was the reason
that signals can't use user defined conversions, like a calibration curve? Would it be possible to show in the
old architecture diagram which parts are polymx specific? (For the explanation chat) I don't like the idea of
having a note field in the configuration, it should just be a documentation file, where the generated
interface specification lands in the same directory. Having it in the configuration means it ships to the
customer. I don't see any use for creating a signal that is not used by any function." Decided: no `note` key;
no virtual signals of their own in the file. Made: the diagram `server-today-polymx.svg` (source in
`server-overview.puml`), from the list in `redesign-fixes.md`. Answered: nothing forbids a conversion a
machine writes itself; it is postponed for numbers and measurements since 2026-12-17, exists for levels, and
was removed for axes on 2026-12-24 with the linkage case.

**The configuration's answers (2026-12-24).** You: "What makes axes special that they cannot have the general
conversion in them? I'd like to enable things like spindle or worm wheel calibration, is that still possible
some other way, or should the conversion change? 1. On the signal 2. A list that can be added to 3. Command
line with `clap`, I think the load could be expanded a little in the main to show the configuration loading
steps, to make it clear how the machine is built. The function blocks should probably be defined in the main as
well, as it is one of the main pieces of machine configuration, so it should be visible as the first thing
when looking at the machine code. 4. The fallback function block, it will have to be worked out in a little
more detail. 5. Give it to the frontend as a display group 7. Direction in the scale". Recorded in the
proposal's section 6; the fallback block is worked out in its section 7 with four open points. Answered on
the calibration: it fits as a correction table for the position beside the scale. Nothing built.

**Conversion on axes as on other targets; the fallback's points (2026-12-24).** You: "What other signals in the
future could potentially be affected by the conversion limits? I want conversion on axes to use the exact same
code as the other targets, is that the case today, or if not what limits it? The calibration curve is only an
example, it will not actually be built for the split. 1. One heartbeat is fine for now, it will be discussed
when the design is presented. 2. The current proposal is fine. 3. Good for now. 4. The fallback waits for the
new interface." Recorded in the proposal. Answered from the trial's `cycle/convert.rs`: it is not the same code
today; what limits it is that an axis's scale is applied to a whole reading and to quantities inside a
command. Proposed: the scale as a conversion of any numeric target. Not decided.

**Go-ahead for the first configuration step (2026-12-24).** You: "Yes, build it with the scale as one conversion.
How many lines of code does it save to no longer have separate conversions? Conversion is designed as an
optional addon, make sure it is in its own file/module so the separation is clear." Under way in the trial, by
a fork: the scale as one conversion for every numeric target in a module of its own; `unit`, `scale` with a
direction and `limits` on a signal in the machine file; PolyMX's translation writing them. The line counts are
measured by the build and reported with it.

**The first configuration step built (2026-12-24).** By a fork; Claude ran the workspace again: 717 passed, 0
failed, 1 ignored; real-bus check clean. To your question on the lines saved: none; the conversion code grew
from 444 to 590 lines without tests (319 to 413 without comments and blank lines), and PolyMX's crate lost 24.
`polymx-machine.translated.toml` is regenerated: the sled's and the lights' tables carry unit, scale, limits
and setup.

**A scale's direction; configuration steps 2 to 4 built (2026-12-24).** You, on the `reversed` key: "Why does
scale have a direction? Couldn't it just use a negative number?" Answered: yes, a negative `device` is
equivalent, with the rule that only `device` may be negative; not decided, not built. Steps 2 to 4 were built
by a fork meanwhile, started without a separate go-ahead since every question of theirs was answered; Claude
ran the workspace again: 771 passed, 0 failed, 1 ignored; real-bus check clean. `polymx-machine.translated.toml`
is now written by the trial's `polymx-translate`.

**Three fixes ordered (2026-12-24).** You, on the scale's direction as a negative `device`: "1. switch", and on
the two findings: "2. I suppose the limits should be tested at the setup of the fallback. Fix the serve hang."
Under way in the trial, by a fork: the direction as the sign of `device` with `reversed` gone; the fallback
block's values checked against the machine's limits at the start; `ethercat_grpc::serve` ending its follows
and bounding the wait when it is told to end.

**The three fixes built (2026-12-24).** By a fork; Claude ran the workspace again: 780 passed, 0 failed, 1
ignored; real-bus check clean. The fallback fix also removed a wrong comparison: a fallback in the signal's
unit had been checked against the terminal's range in counts. `polymx-machine.translated.toml` is regenerated.

**What is open in the configuration; a check (2026-12-28).** You: "What parts are still open for the machine file
proposal?" Answered with a list, now in the proposal. Then: "Check the conversion in code with limits in the
file. Could the sled encoder output count be specified in the file by the driver?" Checked with a new test:
limits in the file are in the unit of a scale attached in code after the load. Answered: the encoder output
count is a key of the drive's table already; only the translation tool holds the number.

**Questions on PolyMX's file; the move profile's values out of it (2026-12-28).** You asked what the position
window is, and what the homing block would be for an inductive sensor with an index pulse at the negative side;
both answered from the trial. On the move profile's two changes in the file: "These are currently communicated
over gRPC, so it should probably not be fixed in the ethercat server." Done: the block takes only its axis;
its change signals start at 0, a first value is no longer checked against limits a signal takes from an axis,
and a change whose speed is 0 fits no move. Two tests added; the workspace has 783 passed, 0 failed, 1 ignored
after a rebuild (the scratch build folder had hit its quota); real-bus check clean. On the stopper table: "Should
this be part of the axis, or is it shared for all of them?" Answered: it is one drive's, which is one axis; a
driver could read it from the signal's table. Not decided.

**The sled's vacuum interlock (2026-12-28).** You, on the interlocks in PolyMX's file: "There should also be a
sled vacuum interlock, the current machine doesn't have one because 0.0.5 can only put interlocks on one
terminal." Checked: 0.0.5's `machine.toml` says so itself, and the two valves sit on devices 3 and 4. Added:
`polymx-translate` writes `SledVacuumInterlock` beside the three interlocks it carries over; one test, which
also checks that the two valves sit on two terminals. The workspace has 784 passed, 0 failed, 1 ignored;
real-bus check clean. A row is added to `redesign-fixes.md`.

**The configuration accepted; three more orders (2026-12-28).** You: "Yes, move the stop-detection keys onto the
axis's signal. This proposal is accepted, add it to the draft. This was an audit for duplication on 0.0.5, how
much duplication is present in the draft? Try making a really nice debug interface that would feel good to use,
and would be usable on all future machines that use this generic ethercat server code." Done: the proposal is
marked accepted and `server-architecture.md` has a section on the machine file's format (its code was in the
trial already). Under way: a fork moves the stop-detection keys in the trial; a subagent audits the trial for
hand-copied facts by the method of `single-source-interdependencies.md`. Queued behind the fork: the debug
interface.

**The duplication audit of the trial (2026-12-28).** By a subagent that only read; its report is
`single-source-audit/trial-duplication.md`. Far less than in 0.0.5: of the earlier audit's sections nearly all
are gone or moved. 45 findings remain; nothing is fixed yet.

**The stop-detection keys moved (2026-12-28).** By a fork; Claude ran the workspace again: 790 passed, 0 failed,
1 ignored. `polymx-machine.translated.toml` is regenerated: the sled's `stopper` sits in its signal's table.

**A schematic and a ring view for the debug interface (2026-12-28).** You: "Could the debug interface display a
small schematic overview of the machine like many chemical plants have, or would that add too much extra
communication protocol?" Answered: it needs no protocol; a drawing per machine with places bound to target
names, fed by the readings the panel follows already; a view of the ring can be generated from the description.
Then: "Yes, try adding both the schematic and the ring view. I'll get back to the duplication." Passed to the
fork that builds the debug interface (`crates/ethercat-debug-panel` in the trial).

**The duplication counted for the final code (2026-12-28).** You: "For the duplication, make sure only the final
code as it would be after the refactor is counted." Re-sorted by Claude from the audit's rows, without a second
reading of the code: 32 of the 45 findings are in code that stays; the translation from 0.0.5, the demos and
the trial's own leftover documents are left out. Added to the audit's file.

**Fixes ordered for the duplication (2026-12-28).** You: "Fix the three remaining in generic code if it doesn't
add a large amount of code. For the homing methods, use the CiA402 enum with an override for specific cases in
the driver. How much of the rest is in tests?" Answered from the audit's rows: of the 27 left after those
fixes, 9 are only in tests, 4 partly, 14 in the server's code or comments, 6 of those of weight. The fixes wait
for the debug interface's build, which occupies the trial.

**One machine file for the real and the simulated ring; a generic simulated ring (2026-12-28).** You: "Could the
real machine and the simulated ring use the same machine file?" Answered: they do in the trial; `--sim` is an
argument. Then, on a simulated device per model coming from the device family: "I would add it, but I'm worried
that it would complicate doing things like setting up an entire simulated machine (like the gazebo proposal) in
the future." Answered: it need not, if the generic ring is only the default and a machine can still give its
own ring, as `run` takes one today; a whole-machine simulation reaches the simulated devices through the same
handle either way. Not decided.

**The functions' time; a hardware interface on simulated devices; a small core (2026-12-28).** You, looking at
the debug interface's first screenshot: "The function blocks time diagnostic currently becomes increasingly
useless over time, is there a better way to communicate it? Could the simulated devices supply a hardware
interface instead so that it wouldn't have to be replaced? I want to keep the draft core small, so make sure
the simulated devices don't add too much noise for me and others to review." Answered: the longest time since
the start only ever grows; proposed are the last period's time and the longest of the last second, as
measurements. A simulated device can have a second face for what is wired to it, which a model of the machine
connects to, so no device is replaced. Measured: simulated devices are about 2300 of the device crates' 10100
source lines and 349 of the realtime crate's 6000, and always compiled. Proposed: behind a feature, in files of
their own, and a generic simulated ring that does not touch the device interface. Not decided.

**Three decisions queued; an abstraction in the debug panel (2026-12-28).** You: "Yes to all three, queue them
behind the debug interface. The debug panel does not have the light lift abstraction, is there a way it could be
shown, with the axes hidden under it? I would want the mechanism for it to be somewhat generic." Recorded as
decided: the functions' time as two measurements; simulated devices behind a feature with a generic ring beside
the device interface; a hardware face on simulated devices planned for the Gazebo work. Answered on the
abstraction: `part_of` is the mechanism; an abstraction says which targets it is made of and the front end
describes them as its parts. The panel's build is told to fold parts to any depth. The rest is not decided.

**The abstraction in the debug interface queued (2026-12-28).** You: "Yes, queue it behind the debug interface."
Queued: an abstraction states which targets it is made of; PolyMX's light lift is added to its server.

**The example schematic is to match the machine (2026-12-28).** You, looking at the debug interface's
screenshots: "The flipper is at the end of the sled travel, make the debug svg match the real layout of the
machine." Passed to the fork with the sources for the real layout: the Gazebo spike's measured geometry
(`nl-polymx-gazebo-spike/layout.py`), 0.0.5's configuration and the QC application's release settings. What no
source places is to be shown apart and listed, not guessed.

**A machine protection rule for the flipper and the sled; the schematic's form (2026-12-28).** You: "The flipper
should not be down while the sled is partially under it, and the sled should not move while the flipper is
down. I'd like to see this concept as a machine protection rule, but I'm not sure I'd want to keep it because
it could make testing more difficult." Shown in the chat as a sketch of a function block of PolyMX's own
(refuse lowering the flipper while the sled is partly under it, moving or not known; refuse a move of the sled
unless the flipper is confirmed up; stop a sled that moves while the flipper is not up), with where it makes
testing harder (in simulation, before homing, with a broken sensor) and ways around (a bypass a client holds,
a block type the file can leave out). Not built; the two positions of the zone are not known to Claude. Then,
on the redrawn schematic: "I liked the previous side view more, the current concept is too complicated. Can
the previous concept be used with the real sizes?" Passed to the fork.

**Where the light lifts are (2026-12-28).** You: "The two light lifts are at the sides of the sled at the start
of travel, they move the bar lights that are next to the plate up and down to rake the light across the plate's
face and adjust for plate thickness. It doesn't have to be represented exactly, but that information can be
useful for the layout." Passed to the fork for the schematic, and kept with the other hardware facts in
`server-architecture.unsettled.md`, section 1.

**The debug interface built (2026-12-28).** By a fork; Claude ran the workspace again: 830 passed, 0 failed,
1 ignored. 27 screenshots are in `debug-panel.screenshots/`, with the script that drew PolyMX's example
schematic. The fork's eleven points on what the gRPC interface made hard are in
`server-architecture.unsettled.md`, section 6, for your decision. Started after it: the duplication fixes with
the homing methods and the functions' time.

**The duplication fixes and the functions' time built (2026-12-28).** By a fork: 837 passed, 0 failed, 1
ignored by its run; the next build runs the suite again before it changes anything. One dependency was added,
`strum`, to hold the port's lists complete. The demos' closing summary prints the longest within the last
second now, where it printed the longest of the whole run; the other session is told.

**The protection rule decided; the schematic; the panel's bus line; the interface points (2026-12-28).** You:
"The carriage is about 70cm, assume 80cm for the protection rule. The flipper is straight on the middle of the
carriage when it is at the end and the flipper is down. The notes 2 and 3 sound good on a real machine, but
testing would be harder as mentioned. Make the protection rule a block type with a bypass. The top lights are
the same lights as the ones on the light lift, positioned about 1m above the lift and pointed towards the
middle of the plate. They could maybe be represented in the schematic drawing. I'd like the debug panel to
have less text, the explanation lines ("The sled's rail from (...)", "LIGHT LIFT a bar light (...)") are not
needed. The scan window probably is a duplicated value that has to be manually updated, but it could be fine
since the laser sensor doesn't move. Does the debug panel ask for a live view of the cycle function time?
Remind me on the gRPC debug interface points." Done by Claude in the drawing's script and the example file:
the two explanation texts are out, the top lights are in. Queued: the protection rule as a block type with a
bypass. Answered: the panel follows every target with one follow at 100 ms, the two bus times included; the
scan window is read from the application's release settings by the drawing's script, so it is a generated
copy, not a typed one.

**The schematic without exact sizes; the barcode laser (2026-12-28).** You, after the tilted top lights: "That's
wrong, the tilt isn't visible from the side." Then: "The lights don't have to be that far up in the drawing,
give them the height so that it doesn't take up extra vertical space." Then: "I think I'll give up on the idea
of exact sizes, as long as the relative positions are correct. It's more important that the interface is
easily usable. The barcode scanner laser is slightly behind the joint of the flipper, find a good way to
represent it schematically. The scan windows script will not be included in the final refactor, just like most
of the other scripts." Done in the example drawing: the top lights level and at the height of the raised
flipper's top; the lengths gone from its texts; the barcode laser as a housing with a beam down to the sled's
lane, just before the flipper, bound to `BarcodeLaser`. The file is kept by hand from here; the script that
first wrote it stays in the notes as a record.

**Simulated devices behind a feature (2026-12-28).** By a fork: 837 confirmed before its changes, 843 passed, 0
failed, 1 ignored after, from a full build; a server built without the feature refuses `--sim`. Started after
it: an abstraction stating what it is made of with PolyMX's light lift, and the flipper and sled protection
rule as a block type with a bypass.

**The interface points decided; the schematic rearranged (2026-12-28).** You, on telling a stale reading: "This
seems subjective, but a lot of code to write for little gain." On a marker for conditions: "Is that necessary?
Isn't the name self explanatory?" On a safety block's states: "Could do, if it's not too much extra code." On a
function block's targets: "I don't quite understand this one." On display groups: "Do it." Then: "The barcode
laser line doesn't have to be shown. Can the barcode laser get the toggle button/indication, like the operator
lamps? If possible I'd like the light and flipper controls to also be at their positions in the image.
Rearrange the drawing for usability, use your own judgement on good design as my input is only ideas at this
stage." Done by Claude in the example drawing, by hand: the barcode laser is a lamp without a beam; the lights'
enables and brightness sit at the lights, the flipper's valves, vacuum and sensor beside the flipper, the
sled's vacuum on the sled; a circle is an output and a square an input throughout, with a small key; the two
button lights and the supply's battery signal are in. Checked as a drawing in a browser, not yet in the panel.

**The light lift and the protection rule built (2026-12-28).** By a fork: 843 confirmed before its changes;
Claude ran the workspace after it: 871 passed, 0 failed, 1 ignored. `polymx-machine.translated.toml` is
regenerated with the block `SledFlipperProtection`. The rearranged drawing was then looked at inside the
running panel against `polymx-server --sim`; three screenshots are added, and one text that did not fill in
(the sled's state) is out of the drawing, since the sled's outline shows the state by its colour.

**Display groups and a safety block's states built (2026-12-28).** By a fork, on "Do it." and "Could do, if
it's not too much extra code." (132 lines added and 40 removed outside tests, so the second was not stopped).
The fork's run and Claude's own run of the workspace after it: 884 passed, 0 failed, 1 ignored.
Of PolyMX's 152 targets 103 have a display group; the 49 without are those the file gives none: `Sled` and
its parts, the three distance sensors, the seven safety blocks, `EK1960-0000@9.stop`, and the signals of the
function blocks. Provisional names picked by the fork: the groups "Light lift" and "Ring and cycle".

**The user (2026-12-28):** "Can the simulated server be run to let me test the panel?" Started by Claude from
copies of the two programs in the scratch folder: `polymx-server --sim` on 127.0.0.1:50973 and the panel on
http://127.0.0.1:8973, with `polymx-machine.translated.toml` and the example drawing.


**The user (2026-12-28), after trying the panel on the simulated machine:** "I think the debug tool could use
some usability improvements, and the schematic as the first panel." Which improvements is not said. Claude
starts a build for the schematic as the first view and for what a walk through three first-time tasks finds
(picked by Claude: targets pinned in every view, the page remembering its state, a group's count), and asks
the user what got in their way.

**The user (2026-12-28), on what got in their way:** "Toggling things on the schematic took multiple clicks,
the heartbeat was hard to find, I couldn't move the sled by dragging or clicking the axis, and some more I
forgot right now." Added to the running build: one click on a writable level in the drawing switches it; an
axis moves by a click or a drag on its travel bar, and by dragging its element in the drawing; the heartbeat
is covered by the pinned strip. Claude named the cost to the user: on a real machine one misplaced click now
switches a valve or starts a move.

**The user (2026-12-28):** "The flipper up box is hard to click on, and the at up and at down boxes do not
have the same size." Added to the running build: the inside of an outline and a lamp's label take the click
(read by Claude as the cause, not confirmed); the two flipper outlines get one length and thickness about
one joint.

**The user (2026-12-28):** "The axes should have a way to send them to the end or start." Added to the
running build: a control at each end of an axis's travel bar that moves it to that end of its travel.

**The user (2026-12-28):** "When the build is done, could I try it from my phone and laptop simultaneously?"
Asked which address the panel should listen on (Tailscale or the office Wi-Fi, the page having no login):
"The wifi address."

**The usability pass built (2026-12-28).** By a fork; the workspace run again by Claude: 887 passed, 0 failed, 1 ignored. Clicks from a fresh load, before and after: homing the sled and moving it to the middle
11 clicks and 41 keys by the list, 13 clicks and no keys on a first visit, 6 with pins kept; the flipper
task 9 clicks and 25 keys, then 11 and 6. The new panel is started by Claude on the Wi-Fi address the user
chose, http://10.72.1.33:8974, beside the first one, both on the one simulated server.


**The user (2026-12-28):** "The page doesn't seem to load on my phone. Could the light lift have a control
for the abstraction in the schematic? How general is the panel's code?" The panel listens on the Wi-Fi
address and only this PC had connected to it; what stops the phone is not found (asked whether the phone is
on the same network). The example drawing got a carriage on the lift's post that shows `LightLift`, is
dragged to move both lights, and opens the lift's widget, with the lift's height beside it: two elements in
the drawing, no change to the page. Checked in a browser; the Wi-Fi panel restarted with it.

**The user (2026-12-28):** "It was my mistake, I had a VPN on. The panel wouldn't normally be enabled on the
production machine, how could someone doing repairs still get access to the machine via the panel without
restarting the machine?" Answered: the panel is a client program, started at any time against the running
server; only the Objects view depends on a start argument of the server (`--debug-objects`). Named as not
designed: nothing decides who may connect, and the panel and the production client command side by side.

**The user (2026-12-28):** "The sled now has a follow torque option, would that option be refused on the
real sled drive? Using it may damage the ends of the rail because of the momentum, and I'm unsure if the
travel limits would be respected. The gRPC may potentially only listen on local ports, with the debug panel
not being shipped with the machine. Because the debug panel is generic that shouldn't matter, but the SVG
wouldn't come with the machine. How to solve this?"
Found in the trial: the iX7NH driver states the features speed and torque and takes both commands once the
axis is enabled and homed (`ethercat-devices-axis/src/ix7nh/mod.rs`, `follow`); the cycle checks the range of
a move only, so a followed speed or torque is checked against no limit of the file; the one backstop is the
drive's software position limits (0x607D), written at the start, and whether the drive keeps to them in the
cyclic torque mode is not known. 0.0.5's sled interface has moves only. Proposed, not decided: the machine
file states which of a driver's features an axis offers; the drawing reaches the panel through the gRPC
interface from a file named in the machine file.

**The user (2026-12-28):** "How much CPU load does a debug connection from the panel that watches all
outputs cause?" Measured by Claude on the simulated machine (below, once the run ends).
**The user (2026-12-28)**, on "the machine file states which of a driver's features an axis offers, and
PolyMX's sled offers positioning only": "Seems like a good solution." And: "What would shipping the drawing
over gRPC entail, would it add much complexity?"

**CPU time of the server with the panel watching (2026-12-28, measured by Claude).** Simulated PolyMX
machine, 10 ms cycle, debug build, this PC (i7-10750H, frequency scaling on), 20 s per figure from the
process's own CPU time, in percent of one core; script
`/tmp/claude-1000/s/312215487008/scratchpad/usability-run/load.sh`, two runs.
No client 1.35 and 1.75; panel connected without a page 1.45 and 1.60; one page watching all 152 targets,
machine at rest 1.95 and 2.25; one page, three axes moving and a heartbeat toggling at 100 ms 3.45 and 9.55;
the same movement given by a script with no page (second run only) 5.45. The two runs differ by more than
the page's share while moving, so that share is not pinned down: at rest about half a percent of a core,
moving at most a few percent. Not measured: a release build, the rig's PC, the cycle's own time or overruns.

**The user (2026-12-28):** "The gRPC interface would get a file and a call that production normally does not
use, what about adding the file in the release?" And on "an axis whose signal leaves features out offers
everything its driver states": "This would probably be fine."
Claude agrees on the drawing: it is a file of the machine's release, beside the machine file, and reaches a
panel on a service laptop by a copy; nothing is added to the gRPC interface or the server. The proposal to
hand it out through the interface is dropped.

**The user (2026-12-28):** "The function's time is currently in the debug information in the port, but the
whole cycle time is not, what would be the best way to make the timing information available, in general?"
Proposed by Claude, not decided: the cycle's own targets get the whole period's work time, how late the
cycle woke, and the exchange's time, each as the longest of the last second, on the same path as the
functions' time (read from the state, no events); and a log line with the period's breakdown when a deadline
is missed. A histogram and a metrics endpoint were weighed and not proposed.

**The axis features built (2026-12-28).** By a fork; the workspace run again by Claude: 894 passed,
0 failed, 1 ignored. Most of the rule was in the trial already (the key, the refusal of a feature the driver
lacks, the description, the cycle's rejection); added: an empty list stops the start, a function block
states the feature it needs, the translation writes the sled's `features`. `polymx-machine.translated.toml`
has the line. The simulated server the user tests with is still the build from before this change.

## Moved from `server-architecture.unsettled.md` (2026-12-28)

The user, 2026-12-28: "Remove the points that are closed from this document." and "The document also has a
lot of what is log instead of undecided points, trim it and put the log in the log file." The records below
stood in that document until then, word for word, under its section titles. What of them is still open
stays there in short.

### From its section 1. The machine file

- **To work out next** (you, 2026-12-23, after the gRPC draft): an axis's limits and conversions "should come
  from the file", as its setup can; "The function blocks could also come from configuration if the predefined
  ones have a way to create them." The start parameters (realtime settings, the bus's interface, the front
  end's limits) have no file either. PolyMX's file as the trial translates it from 0.0.5's three:
  `polymx-machine.translated.toml`. **Proposed, not decided** (2026-12-24, on "Work out how the configuration
  would get all of the missing parts"): `machine-configuration.proposal.md`; revised after the explanation
  session's check, which found fifteen points. **Accepted on 2026-12-28** ("This proposal is accepted, add it
  to the draft"); `server-architecture.md`, section 12, has the machine file's format. **Decided, not built** (2026-12-24, your answers in its section
  6): limits, unit and scale on the signal; function block types as a list a machine adds to; the command
  line with `clap`, and a `main` that shows the loading steps and the machine's function blocks; `group` to
  the front end as a display group; a direction in the scale; no notes and no virtual signals of their own in
  the file. The fallback function block's four points are answered (its section 7): one heartbeat
  per block for now, to be discussed when the design is presented; it waits for the new interface. A
  calibration table was an example and is not built. **Built in the trial** (2026-12-24, on "Yes, build it with the scale as one conversion";
  by a fork, the workspace run again by Claude: 717 passed, 0 failed, 1 ignored; real-bus check clean): the
  first step of the configuration. The scale is one conversion for every numeric target, in a module of its
  own (`ethercat-realtime/src/conversion/`); `unit`, `scale` and `limits` are keys of a signal, the scale's direction being the sign of its `device`
  (you, 2026-12-24: "Couldn't it just use a negative number?");
  PolyMX's translation writes them and the axis setup, and its lights read in micrometres upwards. **It saved
  no lines**: the conversion code went from 444 to 590 lines without tests, because numbers and measurements
  take a scale now, a scale has a direction, and each part of an axis has a conversion of its own. **Chosen
  while building, for your review**: a number is rounded and a measurement is not, so an axis's position,
  speed and move end read as decimals; a reversed scale does not turn a homing method's sides, which stay the
  drive's. **Not built**: a scale on a virtual signal. **Not verified on a drive**, the lights under a reversed
  scale included.
- **Built in the trial** (2026-12-24, steps 2 to 4 of the configuration, by a fork; the workspace run again by
  Claude: 771 passed, 0 failed, 1 ignored; real-bus check clean):
  - Function block types in the machine file: `[function.<name>]` with `type`; a list `main` builds
    (`FunctionBlockTypes`), with `mutually_exclusive`, `held_guard`, `move_profile` and the new `fallback` from
    the generic code. PolyMX's file names its three interlocks, its sled's move profile and one fallback block
    for twelve outputs and three axes; its code adds no block.
  - Optional tables `[realtime]` and `[clients]`; a signal's `group` as the display group, kept by the front
    end and passed on by the gRPC interface (`display_group`).
  - A crate `ethercat-server` with the arguments (`clap`) and `run`; PolyMX's `main` (`polymx-server`) and a
    tool that writes its machine file from 0.0.5's three (`polymx-translate`). Only `light-lift.offset_um` is
    not carried over.
  - **Changed on 2026-12-28** (you: "These are currently communicated over gRPC, so it should probably not be
    fixed in the ethercat server"): `move_profile` takes only its axis from the file. Its change signals start
    at 0 and are held to the axis's limits when written; a change whose speed is still 0 fits no move.
  - **Built on 2026-12-28** (you: "Yes, move the stop-detection keys onto the axis's signal"; 790 passed, 0
    failed, 1 ignored): how a drive notices the mechanical stop while homing is a key of the axis's signal
    that the driver reads, `stopper` on the iX7NH and `end_stop` on the ECOMODUL; in the drive's table it is
    refused as unknown. Left in the ECOMODUL's per-axis tables, though they could move the same way: the
    increments per revolution, the inputs and the rated current.
  - **Chosen while building, for your review**: a
    fallback's `axes` takes only `"stop"`; a heartbeat toggle revives at once; PolyMX's tests run with a test
    function that toggles the heartbeat, or the fallback would stop them after 200 ms.
  - **Not built**: the machine's own table; nothing needs it. **Fixed the same day** (780 passed, 0 failed, 1 ignored): a fallback
    value is checked at the start against the limits the machine states for its output, in the signal's unit;
    `ethercat_grpc::serve` ends the follows it serves when it is told to end and gives calls under way two
    seconds. **Limits of that fix**: a peer that stopped answering keeps its connection until the keepalive
    closes it; a call that needs longer than the two seconds gets no answer. **Not verified** on a drive or the
    real bus; `--interface` is only compiled.
- **Built in the trial** (2026-12-24, on "Spike it, if it seems to work then build it"; spiked in a copy by a
  fork, `axis-split.spike/RESULTS.md`, then carried over by Claude, who ran the trial again: 675 passed, 0
  failed, 1 ignored; real-bus check clean): an axis is a target with parts. The target reads as its state;
  `position`, `speed`, `torque`, `move_end`, `held`, `fault_code` and `safe_torque_off` are read-only parts the
  cycle makes. An axis's conversion is a scale only; the conversion a machine wrote itself is gone, and three
  tests of it. `AxisReading` belongs to the realtime crate. A published reading is 32 bytes where it was 56;
  PolyMX's whole state is 142 targets in 4544 bytes where it was 122 in 6832. **Changed against the first
  idea**: `safe_torque_off` is a part on every axis and not a condition, so that "unknown" is not lost.
  **Provisional**: the parts' names, 0 for no fault code, the torque's unit text. **To know**: a function
  block that reads a part right after another gave a move still sees the old value; reading the axis itself
  shows the new one. **Not verified on a drive.**
- **Reopened** (you, 2026-12-24, the same evening): the complete split of an axis into targets, with one
  target that takes the commands. What changed since it was dropped: a target can be a part of another
  (`part_of`), so no grouping concept is needed; the axis's own target can read as its state, so the command
  target has a reading; `MoveProfile` may leave the port (`speed-settings.spike/`, running). Still true: the
  kinds do not get fewer, and the cycle keeps the whole reading inside. Claude's re-weighing is in the chat
  of that evening.
- **Decided, not built** (you, 2026-12-24): an axis's conversion is a scale only. "I tink I'm willing to give
  up the linkage case entirely, a linkage with multiple axes would need special handling either way." The
  conversion a machine writes itself for an axis (`AxisConversion`, the linkage example of
  `server-architecture.md`, section 11) goes with the complete split; a rotary axis keeps its mode.
- **Built in the trial** (2026-12-24, on your decisions; by a fork, the workspace run again by Claude: 670
  passed, 0 failed, 1 ignored; real-bus check clean): speed and acceleration as the parts `<axis>.move_speed`
  and `<axis>.move_acceleration`, kept by the cycle; moves without a speed of their own; a move during a move
  replacing it in both drivers, held by a property test both run; `MoveProfile` gone from the port, both
  drivers and the gRPC interface; the function block `move_profile`, added for PolyMX's sled; limits on a
  virtual signal that holds a number. **Found and closed** (2026-12-24): when the write of a setting in a "settings and move" group was rejected,
  the move still ran at the old setting. A group now stops at its first rejection (you: "Build the group that
  stops at its first rejection"); nothing is rolled back.
  **Decided** (you, 2026-12-24): a function block's sets are not checked by the guards, "the writer will have to
  know their own rules"; no second, checked call either. **Provisional**: the new names (`MoveRates`, `Config::limit_as`, the block's signal
  names). **Not verified on a drive**: all of it, including the replacement on the lights' drive, which
  0.0.5 never used there.
- **Spiked first** (2026-12-24, `speed-settings.spike/RESULTS.md`, by a fork; its tests run again by
  Claude: 432 passed, 0 failed, 1 ignored): speed and acceleration as two parts of an axis that the cycle
  keeps (`<axis>.move_speed`, `<axis>.move_acceleration`), a move given during a move replacing it in the
  iX7NH driver, and `MoveProfile` gone from the port and that driver in favour of a function block
  `speed_changes` with client-writable signals (you: "The move profile parameters would probably be client
  writable signals"). It works on the simulated drive, in the same period as today. Of 115 iX7NH tests, 109
  pass unchanged. Server code: about 384 lines added, 280 removed. What it leaves open: whether a move keeps
  its own speed fields; an overspeed in a change is found only when the change is due, since a virtual
  signal has no limits; a change the axis cannot follow leaves it Idle with the block's `failed` raised, not
  in Error; a replacement on a rotary axis has no direction; the ECOMODUL is not converted (by reading, it
  can be, the same small change). Not verified on a drive.
- **Dropped** (you, 2026-12-24): a generic system for grouping targets, asked on 2026-12-23 ("I quite like
  the idea of having a smaller set of target types"). Spiked on the ECOMODUL driver
  (`target-groups.spike/RESULTS.md`): it works, and it does not make the kinds fewer. You: "I suppose the
  grouping could be dropped, although it's a shame that these multiple ways of specifying speed and
  acceleration cannot be combined." Done on your word of 2026-12-24:
  - Analog counts are numbers, so the kinds go from nine to seven. An analog input's own rule (its counts move
    every period and are no events) was first kept as a statement of its device and then removed on your word
    ("Yes, remove `moves_every_period` everywhere"): every change of a number is an event. A terminal whose
    counts should not be events can declare a measurement.
  - A target can be a part of another: the description states it (`TargetInfo::part_of`) and the name shows it
    (`<whole>.<part>`). You: "Go for the declared tie in the description with the naming rule." An axis's
    conditions are parts of the axis. A machine names an IO-Link sensor once, by one signal on its port; the
    sensor's further signals and its condition are parts under the sensor's own names. What this took away: a
    machine can no longer name one signal of a sensor itself or leave one out, and the key `signal` of a
    signal's table is gone. For a sensor with several channels the first channel's measurement carries the
    sensor's name and the other channels are its parts; no such sensor is on a machine yet.
  - A safety block is written once in the machine file. Its copy latched at the stop is a part the EK1960's
    driver declares, `<block>.at_stop`, for every block of a device that has a stop trigger (you, 2026-12-24:
    "Yes, build the latched copy as a part"). The key `at_stop` is gone; a machine cannot pick which blocks get
    a copy. Each block keeps its two entries, `state` and `diag`: a shorter way of
    addressing a block was tried and dropped on 2026-12-03 (`safety-function-block-status.md`, "Change after
    the rig run"), and you confirmed on 2026-12-24 that it stays dropped.
  - Commanded speed and torque are not readable (you: "I don't think commanded speed and torque need to be
    readable").
  - **Open**: whether a move keeps its own speed and acceleration (you: with speed and acceleration commanded
    apart, the ones in `MoveTo` and `MoveBy` are "technically redundant"; `MoveProfile` is where that split
    breaks down). Checked on 2026-12-24: a move's speed is fixed when it is taken, and a second move or a
    speed command during a move is refused as busy; an axis has no speed or acceleration target today.
- **Idea that led to it** (you, 2026-12-23): an axis as a collection of targets. A move could be commands given
  together, and an axis-command target could keep the move with speed changes; what stays is that the targets
  of one axis belong together by their names only. You: "Alright, maybe it is not a good idea."
- **Open**: the machine file has no key for an axis's limits and conversion, so a machine states them in code. The
  rest of what it states about an axis can be in the file. Where it reads the numbers from follows from how the front end
  gets its part of the file (section 6).

### From its section 5. The port

- **Built in the trial** (2026-12-24, decided 2026-12-21): a server started with a debug option gives clients
  SDO read and write; without it, none. The option is the gRPC service's (`ServiceOptions::object_access`);
  the port's mailbox always has read and write. The write has no test of its own below the gRPC crate.

### From its section 6. Front end and clients

- **Built in the trial** (2026-12-23, to be reviewed with the whole): the pump thread, the client handle and the
  abstractions' trait, in `ethercat-frontend`.
- **Built in the trial** (2026-12-24, to be reviewed with the whole): the new gRPC interface, accepted by you
  ("The gRPC interface is accepted, I'll do a more thorough review during the final design review. Add it to
  the draft."), as the crate `ethercat-grpc`: plain calls, targets by name, the client's version as call
  metadata with 0.0.5's compatibility rule, SDO read and write behind the debug option. A machine's `main`
  binds a TCP address and calls `ethercat_grpc::serve` (you, 2026-12-24: the crate "should probably have a
  utility for starting the server, as that is mostly specific to gRPC"); the utility also serves gRPC
  reflection, as 0.0.5 does, and probes connections so that a client that went away is found. A `main` that
  wants another transport adds `service` to a tonic server of its own. What the interface did not settle and
  how it was built is in `grpc-interface.draft/README.md`, *Settled while building*. **Provisional**: the
  interface version's value (`proto/INTERFACE_VERSION`) and the crate's public names. **Not measured**: a follower that does not read is ended only after
  the connection's own buffer is full, a few thousand small readings with default window sizes.
- **Built in the trial** (2026-12-28, on "Try making a really nice debug interface that would feel good to use,
  and would be usable on all future machines"; by a fork over about an hour, with a headless browser driving
  it against `polymx-server --sim`; Claude ran the workspace again: 830 passed, 0 failed, 1 ignored): the crate
  `ethercat-debug-panel`, a program of its own that is a normal client of the gRPC interface and serves one
  web page, built from the description alone. It has a list of targets with a widget per kind and parts
  folded to any depth, a view of the ring, a schematic from an SVG file the machine gives (`--schematic`), and
  object access where the server allows it. A level can be set to toggle by itself, which is how a person
  stands in for a client that a fallback block expects. Screenshots: `debug-panel.screenshots/`. PolyMX's
  example schematic is a side view with the lengths its sources give; the script that drew it is kept beside
  the screenshots. **Not built**: login or encryption, trends over time, several commands in one group from
  the page, a direction for a rotary move. **Not verified**: any browser but Chromium; the display of a single
  stale reading.
- **Your decisions on that list** (2026-12-28): point 1, telling a stale reading, is not built ("a lot of code
  to write for little gain"); point 2, a marker for conditions, is doubted ("Isn't the name self
  explanatory?") and waits for what the protection rule's bypass needs; point 3, a safety block's states as a
  list, "could do, if it's not too much extra code"; point 6, display groups, "Do it": a part takes its whole's
  group and the cycle's own targets get one. Point 4 was explained again and is not decided.
- **Built in the trial** (2026-12-28, by a fork; the workspace run again by Claude: 884 passed, 0 failed, 1 ignored): a part takes the
  display group of the nearest whole that states one, to any depth; the cycle's own targets are in a group
  of the front end's (`CYCLE_DISPLAY_GROUP`); an abstraction can state its group (`FrontTarget::display_group`).
  A safety block's states are one list, `BlockState` in the port and an enum in the proto; a number the list
  lacks still reaches a client as that number. **Provisional**: the group names "Light lift" and "Ring and
  cycle"; the proto's zero value is the safety logic's own "undefined". **Left to you**: 49 of PolyMX's 152
  targets have no group, since the file gives none (`Sled`, the distance sensors, the safety blocks, the
  signals of function blocks).
- **Built in the trial** (2026-12-28, a usability pass on the debug interface after you tried it; by a fork,
  the workspace run again by Claude: 887 passed, 0 failed, 1 ignored; page behaviour checked in headless Chromium only, with no
  automated test): the drawing is the first view where a machine has one; any target can be pinned into a
  strip shown in every view, kept per machine in the browser; shut groups are remembered; one click on a
  written level in the drawing switches it; an axis moves by a click or a drag on its travel bar, by buttons
  at the bar's ends, and by dragging its shape in the drawing; a group in the drawing that carries a target
  takes the click as a whole; a function block's name in a rejection shows the block's signals. The gRPC
  interface and the server are unchanged. **To know**: a click on a travel bar or on an output in the drawing
  acts at once, so a stray click on a real machine switches a valve or starts a move (a watch-only lock is
  offered, not built). **Open**: `Esc` both clears the filter and closes the widget beside the view; on a
  narrow screen that widget sits under the whole view; a refusal by `collision_protection` names neither
  the confirming input nor the bypass (`ethercat-realtime/src/functions/utility.rs`).
- **Built in the trial** (2026-12-28, on your "Seems like a good solution." and, for the default, "This
  would probably be fine."): an axis's signal in the machine file can state `features`, the features of its
  driver the axis offers; left out, it offers all the driver states. The description carries only those, the
  cycle rejects a command of another feature before any driver sees it, an empty list or a feature the
  driver lacks stops the start, and a function block states the feature it needs of an axis
  (`Config::will_use`). Most of this was in the trial already; the build closed the gaps. PolyMX's sled
  offers positioning only. **To know**: PolyMX's two lights still offer "follow speed", which is held to no
  travel limit, as the sled's was; an abstraction's use of a feature its parts do not offer is not caught at
  the start, its command is rejected.
- **Decided** (you, 2026-12-28): the debug panel is not shipped with a machine, and a machine's drawing is a
  file of its release, beside the machine file. A repair person brings the panel, reaches a gRPC address
  that listens locally through an SSH port forward, and copies the drawing from the machine. The interface
  gets no call for it. **Not laid down**: where in a release the file lies; who may connect and command on
  a production machine (the interface has no login).
- **What the debug interface found hard in the gRPC interface** (the fork's list, for your decision):
  1. `Follow` tells value changes only, so a reading that goes stale is never told; the panel reads everything
     once a second beside it.
  2. Nothing marks a target as a condition; the panel infers it.
  3. A safety block's states exist only as a comment; the page has its own list of words.
  4. A function block's targets are found by their name's prefix, and a refusal names the block by index.
  5. The bus's targets are found by a prefix the panel derives from one name.
  6. 79 of PolyMX's 147 targets have no display group (axes, sensors, safety blocks).
  7. A device's ring position is only its place in a list, and nothing says whether a device is present or
     running.
  8. A rejected group reports only its first rejection.
  9. A command to an unknown target fails the call, while a reason "unknown target" also exists.
  10. The boot id uses all 64 bits, so a page gets it as text.
  11. The torque's unit is a scale, which reads badly beside a value.
- **Built in the trial** (2026-12-24; the gap was reported by the session "Ethercat server higher-level
  abstractions", and you: "Add bus state for clients as number targets"): the cycle's own targets, which every
  machine has, are `bus.exchange_failed` (as before), `bus.failed_exchanges`, `bus.overruns` and
  `bus.functions_max` (in microseconds; replaced on 2026-12-28, see section 8). They are numbers a client reads and follows like any target, and a
  function block too. A count stops at the largest a number holds. Whether the ring exchanges at all while it
  mismatches the configuration is in the description's `ring_mismatches`, not in a target.
- **Measured by that session** (2026-12-24, bench, 1 ms cycle, virtual signals only): from a gRPC client's
  command to the effect the client sees, about 0.7 ms on average and 1.6 ms at most
  (`split-architecture.draft/crates/polymx-demos/RESULTS.md`, last section). Its binary `client_latency`
  calls `ethercat_grpc::serve`; a change to that function's signature breaks it.
- **Found while building** (2026-12-24): gRPC's own buffering does hide a client that stopped reading from the
  pump, until the connection's window is full; how many readings that is on the rig's settings is not
  measured.
- **Decided** (you, 2026-12-23): the first step stays minimal, as it is replaced later; no function block for a
  client that goes quiet is added there, though 0.0.5's sessions gave that fallback.
- **Open**: how the front end gets what it needs of the machine file (you, 2026-12-17: `main` reads the file
  and hands each part a typed configuration of its own). The signals' groups are no longer in the port;
  `ethercat_machine_file::Machine` has them for `main`.
- **Built in the trial** (2026-12-28, taken out of the postponed items by you; by a fork, the workspace run
  again by Claude: 871 passed, 0 failed, 1 ignored): an abstraction states which targets of the machine it is
  made of (`FrontTarget::made_of`), and the front end describes those as its parts in the description clients
  get. A target that is already a part, or that the machine lacks, stops the front end's start. PolyMX's light
  lift is in its server (`polymx-machine/src/light_lift.rs`): an axis made of `Light1` and `Light2`, with its
  height as a part; the lights stay reachable. The debug interface shows it with the two lights folded under
  it, without a change. **Not built**: move settings on the lift itself; a display group for the lift.
- **Built in the trial** (2026-12-28, on "Make the protection rule a block type with a bypass"): the function
  block type `collision_protection`. It refuses lowering the actuator while the axis stands in a stated
  stretch, moves or is not known; refuses a move of the axis unless an input confirms the actuator is clear;
  and stops an axis that moves without that confirmation. A client-held `<block>.bypass` lifts all three and
  shows as the condition `<axis>.protection_bypassed`, which a function block can now give a target
  (`Config::condition_of`). PolyMX's block `SledFlipperProtection` has the stretch 506 000 to 1 204 000 um,
  **provisional, not confirmed by you**. **To know**: a disabled sled counts as "position not known", so the
  flipper cannot be lowered while the sled's power stage is off; the bypass is not in the fallback block, so
  it stays on when clients go quiet; a person at `polymx-server --sim` needs the bypass before the sled
  moves, since nothing in the simulated ring connects the flipper's valve to its sensor.

### From its section After section 6: the realtime part

**Decided** (you, 2026-12-28: "Yes to all three"); the first two are built:
- **Built on 2026-12-28** (837 passed, 0 failed, 1 ignored): the functions' longest time since the start said
  nothing about now once it had grown. In its place are two measurements in microseconds,
  `bus.functions_time` (the last period) and `bus.functions_longest` (the longest within the last second).
  Neither is an event. The cycle's own targets are five now, so every other target's id moved up by one.
- **Built on 2026-12-28** (843 passed, 0 failed, 1 ignored; the run before it confirmed the previous build's
  837): simulated devices are behind the feature `simulated-ring` and each in a file of its own, so that a
  reviewer of the core can leave them aside ("I want to keep the draft core small"). A server built without
  the feature holds no simulated device and refuses `--sim` with a message. `--sim` gets its ring from the
  file for every machine: a device family says how to simulate each of its models, beside the device
  interface, which is not touched; PolyMX's own ring is gone. A machine can still give `run` a ring of its
  own. Measured: the core is 14612 source lines, with 2931 behind the feature; before, about 200 lines of
  simulated devices sat in core files and nothing was behind a feature. **To know**: the feature is not
  additive: with it on, every family and every sensor model must offer a simulated device or the build fails,
  and a machine's crate has to pass the feature on to its device crates. **Found, low**: `run` binds the
  address before it refuses `--sim`, so a taken address hides the real reason.

**The user (2026-12-28):** "Move the drawing." On the three time measurements and the log line for a missed
deadline: "Yes, but make sure the log isn't spammed. Make the simple version if that turns out to be too much
code." "Limit the lights to positioning too, and restart the simulated server. (close the older server if
it's still running)" On an abstraction's feature not being caught at the start and `polymx-translate --help`
failing: "These don't seem important to me."
Done by Claude: PolyMX's drawing is `polymx-machine/polymx-schematic.svg`, with a test that every target it
names is one the machine describes (read as the debug panel reads it); the panel's README points to it; the
two lights offer moves only, as the sled (`MOVES_ONLY`); `polymx-machine.translated.toml` regenerated. The
three programs of the earlier trial run were stopped by their process ids; a new simulated server
(127.0.0.1:50973) and one panel (http://10.72.1.33:8974) run from the new build. The whole suite for these
edits is run by the fork that builds the time measurements, before its own change.


**The user (2026-12-28):** "How much of the open points could you work out yourself? How can I set the update
rate in the debug panel?" Answered: the rate is the panel's start argument `--at-most-every-ms` (default 100),
with no control in the page. The open points sorted by Claude into: finished without the user, a proposal
for the user to decide, and only the user or the hardware.

**The cycle's times built (2026-12-28).** By a fork. Before its change it ran the suite on Claude's edits
(drawing moved, lights limited): they did not compile as tests, from an ambiguous comparison the new
dev-dependency caused and an unused import in `polymx-machine/tests/machine.rs`; fixed by the fork, then 895
passed. After its build, run again by Claude: 902 passed, 0 failed, 1 ignored. Built: `bus.cycle_time`,
`bus.cycle_longest`, `bus.wake_late_longest`, `bus.exchange_longest`; a task in `ethercat-server` that logs
missed deadlines at most once a second with their count and the cycle's times (58 lines, no new thread, the
cycle thread logs nothing); the panel's header shows `bus.cycle_longest` as its one time. The cycle's own
targets are nine, so every other id moved up by four. Claude shortened the lift's carriage in PolyMX's
drawing, which lay over the sled's box at height 0. The simulated server the user tests with is the build
from before the times.

**The user (2026-12-28):** "Make the default update rate 20ms." On the points Claude can finish alone: "Go
ahead." On the points Claude can work out as proposals: "Go ahead, keep a focus on simplicity and elegance."
On restarting the simulated server on the new build: "yes". On an update-rate control in the page: "yes,
that would probably be nice".

**The user (2026-12-28):** "How was the sled acceleration and speed determined?" Answered: both are 0.0.5's
`axis.toml` values (`speed_max_uu`, `accel_max_uu`), converted by `polymx-translate` into the sled's limits;
the axis's move settings start at those maxima, where in 0.0.5 a move carried its own. Recorded as a review
point and as proposal 15.

**Proposals written (2026-12-28):** `open-points.proposals.md`, fifteen points, by Claude; the first step's
call map is being written by a fork into `first-step-call-map.proposal.md`. Sent to the session "EtherCAT
architecture explanation" for its check. None is decided.

**The explanation session's check of the proposals (2026-12-28).** Fine as written: condition marker, boot id
and unit, fault code table, out-of-range direction. Corrected: the front end already tells a follower what
differs from what it was told last at every update, so a full events queue needs only a log line (Claude had
told the user a follower "can miss a change without knowing"; wrong for a value, true only for a change and
its return); the answer to a group does not say which command was rejected; `--describe` needs the
description put together without a ring; a move-settings change alters a settled rule and leaves the light
lift without settings; 0.0.5 listens on every address by default, so "local and SSH" changes how it is used.
All findings are worked into `open-points.proposals.md`, now fourteen points (group rejection and unknown
target became one). The session will take proposals into its overview only once decided.


**The first step's call map written (2026-12-28).** By a fork: `first-step-call-map.proposal.md`. 0.0.5's
proto files hold 9 services and 47 calls: 34 a rename onto the handle, 5 need code in the PolyMX layer, 8
dropped. Twelve gaps and five questions for the user are in the document. Not read in full: the handlers of
`Safety`, `Diagnostics` and `Faults`. Found inconsistent: the decision of 2026-12-23 (no block for a quiet
client in the first step) against the translation, which always writes `Supervision`. Sent to the
explanation session for its check.

**The user (2026-12-28):** "The operator interface and electrical cabinet are at the other side of the sled
than what the schematic depicts, it should probably be flipped." Done by Claude: the rail part of PolyMX's
drawing is mirrored, so the view is from the side of the operator panel and the cabinet, with the start at
the right and the load end and the flipper at the left; the sled travels to the left. The boxes under the
rail are unchanged. Checked by rendering the drawing alone; the panel the user tests with is restarted with it.

**The explanation session's check of the call map (2026-12-28).** The sorting holds. Five things would change
what PolyMX's application does today and were missing or stated too lightly: 0.0.5 lowers a speed above the
maximum where the draft rejects it, and production asks for 1239 mm/s against a maximum of 1000; a receipt
without owned outputs silences the client's loss detection, which three nodes fault on; a Stop during the
wait in `Home`; gRPC status codes that make the client block all later commands; closing a session changing
outputs once the fallback block is there. Several rows need correcting (`LightLift.Disable` in motion, the
safety blocks on a dead ring, the stop record before any stop, `Diagnostics.Read`). Passed to the fork that
wrote the map, to verify against the code and revise.

**The call map revised (2026-12-28).** By its fork, after checking the explanation session's findings against
the code: confirmed are the lowered speeds, the empty receipt silencing loss detection, the status codes, the
fallback block's effects, a disable in motion, the safety blocks on a dead ring, the stop record before a
stop. Not confirmed: a Stop during the wait in `Home` (it follows from the proposed wait, there is no code),
the slide node's 5 s timeout, what each node does on loss. Nothing was found wrong. The document has a list
"What changes for today's application" before its table and seven questions for the user.

**The user (2026-12-28):** on the call map's "the port's mailbox reads dictionary objects only": "I meant it
to have full control over the machine, is that currently not the case?" And: "Use the question tool to walk
me through all questions including the review items, split it up into questions that have fairly simple
answers, however many questions that takes." Answered: the mailbox reads and writes any object of a device's
dictionary, on a server started for debugging, and nothing else of a device: no registers of its EtherCAT
controller (what 0.0.5's `Diagnostics.Read` returns), no change of its state, no EEPROM or firmware. The
answers to the questions follow below as they come.

### The walk-through's answers (2026-12-28, by the question tool)

1. Display groups for PolyMX's targets without one: "Rule plus device key" (a function block's name is its
   signals' group; `group` also on a device).
2. A refusal names its function block: "Name over gRPC".
3. Which command of a group was rejected, and an unknown name: "Only which command" (an unknown name keeps
   failing the call).
4. The torque's unit text: "It should probably be a percent with decimals."
5. Access to a production machine: "Every address during development (0.0.0.0:port), local only + SSH
   during production (127.0.0.1:port). It will be handled during the release process with docker, keep the
   general command line for now."
6. A watch-only start argument for the debug panel: "No".
7. A full events queue: "Log line only".
8. Following named in `features` where a travel is stated: "Keep: otherwise it would add special cases."
9. `--describe`: "Part of the draft, keep it well separated. Make it a feature?"

**The panel and server fixes built (2026-12-28, while the walk-through ran).** By a fork: 910 passed, 0
failed, 1 ignored (its run; Claude's own run pending). Built: the panel's default rate of 20 ms and a rate
list per page; a sheet for the picked target on a narrow screen; the click area in Firefox; `run` refusing
a ring the build lacks before binding; tests for the mailbox's SDO write; the end sequence documented and
tested; an object read that holds no thread (`Mailbox::transfer`). Not built: move settings on the light
lift (a setting's unit and limits are not known when an abstraction describes itself). Measured: a follower
that stops reading is ended by the server after about 74 s and 44 000 unread readings with the machine
moving; at rest its own HTTP/2 library closes the whole connection after about 150 s, which would take a
debug panel's other pages with it (read from the code, not tested).
10. The Python client: "Now, without the heartbeat".
11. What an axis's move settings start at: "Keep the maximum".
12. The five "change nothing" proposals: "How much code would the no measurement direction be? Close the
    other four." (closed: condition marker, ring position and presence, boot id, fault code table kept)
13. An out-of-range reading's direction (about 35 lines, two conditions per sensor): "Build it".
14. A quiet client in the first step: "Without, as decided" (the first step's file leaves `Supervision` out).
15. The two blocks 0.0.5 lacks, in the first step's file: "Only the vacuum interlock".
    Remark: "Another panel change to try: make the schematic representation able to be put into fullscreen."
16. The receipt in the first step (crediting a session with the outputs it commanded): "Keep it for the 0.0.5
    layer only."
17. `Faults.GetFaults` refused and `Diagnostics.Read` unsupported: "The diagnostics should stay."
18. The stop record's count and its inputs: "It's used for debugging, to see what triggered a stop."

**The axis open points built (2026-12-28, while the walk-through ran).** By a fork: 911 before its change
(the previous build's 910 plus one it did not look into), 924 passed, 0 failed, 1 ignored after; Claude's own
run pending. Built: the ECOMODUL's `inputs` and `rated_current` are keys of the axis's signal
(`increments_per_revolution` stays with the drive's channel); the iX7NH declares a torque limit of 300 %
and writes it to 0x6072; a drive's stored software limits are switched off where no travel is stated; a
guard can ask where a move ends (`Io::move_end`); torque reads in percent with decimals and is commanded in
whole percent; `move_profile` on a rotary axis stops the start. Found, not changed: with a stated travel the
iX7NH driver writes the software limits but never the object that switches them on (0x2400, factory value
0), so the backstop works only where the drive has it stored; 0.0.5 does the same.
19. The fault history in the first step: "It's somewhat useful, but it could potintially be left out as the
    server debug log also has the information."
20. The lift's offset and a disable in motion: "The offset would become a machine setting, the calibration is
    done through the raw light axis access. The braking behavior should be fixed in general, how could it be
    solved?"
21. The new interface beside 0.0.5's in the first step: "Both if that works without a lot of effort."
22. A disable given while an axis moves: "I think different behaviors may be wanted, is there a more general
    solution?"
23. What debug access covers: "I'm thinking also register writes, could the writes permanently damage the
    modules?"
24. The protection's stretch 506 000 to 1 204 000 um: "Good enough for now" (stays provisional).
25. A disable during a move, as a key on the axis's signal (refuse / stop first / at once): "Yes, default
    'stop first'".
26. Register writes through debug access: "Writes, but not the EEPROM".
27. The barcode laser's side of the flipper's joint: "Start side, as drawn".

**From the session "Issue #114 fix review" (2026-12-28), not the user's words:** the draft's iX7NH driver has
the bug of GitHub issue #114: a latched Halt (controlword bit 8) is still sent in Switched On, and on the
machine on 2026-12-14 the drive then stayed there, so an `Enable` after a stop would end in
`command_not_taken`. The draft's tests pass because the simulated drive looks only at the controlword's low
four bits. Its rule in 0.0.5 (uncommitted, branch `fix/sled-halt-enable`, not tested on the machine): the
bits that command motion are sent only in Operation Enabled. That bit 8 is the cause is inferred, not in the
manual. It changed nothing in the draft. Put to the user as a question of the walk-through.
28. The Halt bug of issue #114 in the draft's iX7NH driver: "Fix now".
29. A speed above the maximum in the first step: "Reject, the release file may be outdated, check the toml in
    nl-polymx-aqc."
30. Per-mille for the two analog lights: "A scale in the machine file".
    Checked on the user's word (2026-12-28): the application repository's copy of the server's
    `config/axis.toml` (`nl-polymx-aqc-application/deps/nl-polymx-ethercat/config/axis.toml`) states the same
    maximum as the server's own, 1000 mm/s. The application's launch file defaults `slide_speed_mm_s` to 124;
    only `nl-polymx-automated-qc/flexcompose.release.yaml` asks for 1239. With "Reject", that value has to be
    corrected before the switch, or the slide node's reset move is rejected.
31. The iX7NH's software limits, written but never switched on (0x2400): "Switch them on now".
32. A number is rounded and a measurement is not: "Could numbers also become measurements, or does that lose
    information?"
33. A reversed scale and the homing method's sides: "The homing is in the drive's units, and keeps the
    drive's behavior."

**The Halt fix built (2026-12-28).** By a fork: the motion bits (4, 5, 8) are in the controlword only while
the drive shows Operation Enabled (`ethercat-devices-axis/src/cia402.rs`, `with_motion`); the simulated drive
no longer enables with Halt set, which made five tests fail before the fix. Six tests added. The ECOMODUL is
not affected. The suite: 930 passed against the configuration the trial was written for, but **884 passed,
46 failed as it stands on disk**: three test files read 0.0.5's `config/` from its checkout by a fixed path,
and the session "Issue #114 fix review" switched that checkout to its branch `fix/sled-halt-enable` at
16:23, whose `machine.toml` states 32 inputs for the EK1960 where `deploy/test-machine` states 40. Also
found: `polymx-machine.translated.toml` and the file the user's simulated server runs on predate the move of
the ECOMODUL's `inputs` onto the signal.
34. How the trial gets 0.0.5's configuration: "A pinned copy in the trial".
35. The unit of an axis's homing speeds in the machine file: "Keep the axis's unit".
36. A number rounded, a measurement with decimals: "Keep as built". Remark: "Why can't things like analog
    in/outputs also become measurements, or are those measurements already?"

**From the session "Issue #114 fix review" (2026-12-28), a correction, not the user's words:** that Halt keeps
the iX7NH from being enabled is less certain than its first message said. The manual and LS's Modbus guide
define Enable Operation by bits 0 to 3 and 7 and do not mention bit 8; the evidence is the capture in #114
and earlier recoveries without Halt, and a second candidate is the safety circuit being released while the
drive is enabled. Sending the motion bits only in Operation Enabled matches the documentation either way.
The simulated drive refusing to enable with Halt set models unconfirmed behaviour: an assumption until the
machine test. The 0.0.5 texts on its branch are written as if confirmed, at the user's request, and are no
evidence before that test.
37. The fallback block reviving on one toggle and knowing only "stop" for an axis: "Fine as built".
38. A speed change the axis cannot follow leaves it idle with the block's `failed` raised: "Fine as built".
39. A function block reading an axis's part sees a move one period late: "Acceptable".
40. The protection counting a disabled sled as "position not known": "An axis that has home counts, but I
    believe the axis currently loses home when unpowered? Should that be changed?"
41. The bypass when clients go quiet: "No, it stays".
42. The protection's refusal naming the confirming input and the bypass: "Yes, name both".
43. The iX7NH keeping an axis's reference while its power stage is off (`keeps_reference`): "Yes, build it".
44. The names of the cycle's time targets: "With the final review. Is there a reason the wake and exchange
    don't have current values?"
45. A timestamp on the server's log lines: "I think the collector adds it already, but this should be a
    simple change in the logging framework later if not."

**The user (2026-12-28), during the walk-through:** "A thought experiment: if a malicious actor would get
access to the gRPC interface on the production server, what damage could they do to the machine?" Answered
in the chat from the design: everything a client may command within the machine file's limits and the
function blocks, the protection's bypass included; not the safety controller's logic, the limits, or the
devices' objects without the debug switch.
46. Last-period values for the wake-up lateness and the exchange: "Add both".
47. Esc in the debug panel: "One thing per press".
48. The draft *Decision* of `device-support-growth.md`: "I'll read it now".
49. Where PolyMX's file states the light lift's offset: "A table of the lift's own".
50. One heartbeat per fallback block: "I meant the entire heartbeat system and whether it will be used at all
    (or a different system) will be discussed with colleagues when the design is presented to them; do not
    waste too much effort on the heartbeat system."
51. All provisional names stay for the final review: "Yes, all names at the end".
    Last remarks: "No remarks". The walk-through ended here.

**From the session "Ethercat server higher-level abstractions" (2026-12-28), bench with EK1100 and EL2008, not
the user's words:** two faults in the draft. (1) After a cable was out for 10 s and back in, every exchange
failed until the server was stopped: `ethercat-realtime/src/bus/ethercrab.rs` runs EtherCrab's io_uring
loop, which waits for a frame without a time limit; by the code one lost frame is enough. In its scratch copy
the plain `tx_rx_task` recovered within 0.5 s; jitter and latency of that loop were not compared. After the
recovery an output takes its last commanded level again without a new command, which is a design question.
(2) With the server paused for 300 ms the EL2008's watchdog expired and its output was off for about 200 ms,
but the device stays in OP, so no failed exchange is counted; only the overruns show it. Details in
`split-architecture.draft/crates/polymx-demos/RESULTS.md`.

**The call map with the user's answers (2026-12-28).** By its fork: 33 calls on the handle, 11 in the layer
(the five session calls, `WatchStatus`, the two `Home`, the two stop record calls, `Diagnostics.Read`), 3
dropped (`ResetHealth` without effect; `Faults.GetFaults` and `LightLift.SetOffset` refused, the last placed
by the fork from the offset becoming a machine setting). Where the answers meet the code: the fault history
was left out on the ground that the log has it, and the trial's log has no drive fault, failed exchange or
lost power stage; a session is credited with the outputs marked supervised, a list that in the trial exists
only in the `Supervision` block the first step leaves out; `polymx-translate` writes `Supervision` and
`SledFlipperProtection` into every file today; with "refuse" per light, the lift would switch the first
light off before the second refuses. Its section 7 lists what is still open.

**The realtime builds of the walk-through (2026-12-28).** By a fork: 930 passed after the pinned copy alone
(`polymx-machine/config-0.0.5/`, from `deploy/test-machine`, commit 6af956d), 951 passed, 0 failed, 1
ignored at the end; Claude's own run pending. Built: `disable_while_moving` on an axis's signal (refuse,
stop first by default, at once), carried out in the cycle; the iX7NH's software limits switched on with a
stated travel (0x2400 = 3); a new part `<axis>.referenced`, with which `collision_protection` counts a
standing axis that kept its reference; refusals that name the bypass and the confirming input; the range
conditions of a profile sensor; `bus.wake_late_time` and `bus.exchange_time`.
Two things the user had been told wrongly by Claude: the iX7NH driver already honoured `keeps_reference`
(Claude read a cut-off search and said it could not); and PolyMX's ILR1040 has a decoder of its own that
reads every value as a distance, so the range conditions add no targets on PolyMX (Claude said six).
`polymx-machine.translated.toml` is regenerated from the pinned copy.

**The user (2026-12-28):** "The decision is reviewed. Switch to the plain loop if the timing is comparable.
Proper logging will have to be added to the refactor, is the `tracing` crate currently being used, or is it
`logging`? I think making a dummy stub for `Supervision` would be fine for the 0.0.5 translation layer, it
should be temporary. The machine file can be kept by hand. Lift disable: I think that's fine, it won't cause
any issues. The smart sensor profile should probably be tried on the ILR1040, I think it was mentioned that
it could potentially be used. What are the tradeoffs of `keeps_reference` on the sled? Could the torque
values also be specified in Nm (or mNm), or possibly in watts if so desired?"
Done on it: the *Decision* of `device-support-growth.md` is marked reviewed; the running build was told to
leave the lift's disable as it is; the abstractions session was asked for the timing comparison of the two
loops. Found: the trial and 0.0.5 both use the `log` crate (0.0.5 with `env_logger`, the trial with a
printer of its own in `ethercat-server/src/running.rs`); `tracing` is in neither.

**The two loops compared on the bench (2026-12-28, by the session "Ethercat server higher-level
abstractions", not the user's words).** 1 ms cycle, priority 80 on the cycle and the TX/RX thread, EK1100
and EL2008, one scratch binary alternated; full table in
`split-architecture.draft/crates/polymx-demos/RESULTS.md`, last section. The exchange's time is alike up to
the 99.9 % value (io_uring 195 to 458 us, plain 182 to 374 us over four runs each, PC as it was). The plain
loop has rare stalls the io_uring loop does not: a longest exchange of about 3 ms in one of four runs (3
overruns in 220 000 cycles) and in both runs beside twelve busy loops (7 overruns in 61 000); io_uring: 0
overruns, longest 581 us. Client latency does not tell them apart. The cause of the stalls is not examined;
its candidate is that `async_io::block_on` shares its reactor with a thread of async-io's own without
realtime priority. The recovery after a pulled cable was seen once with the plain loop; the bench is powered
down until tomorrow. That session also passes on that the user told it outputs go back to the commanded
value after a recovery; to be confirmed with the user here.

**The interface builds of the walk-through (finished 2026-12-29).** By a fork: 951 before its change, 995
passed, 0 failed, 1 ignored at the end; Claude's own run started after it. Built: display groups (a function
block's name, `group` on a device; all 163 of PolyMX's targets have one); a refusal by its block's name over
gRPC; `rejected_command` in an answer; a log line for dropped changes; `[abstraction.<name>]` tables in the
machine file, with the lift's `second_light_higher_by` carried over from 0.0.5's `offset_um`; the lift's own
move settings; per-mille for the two analog lights; register reads and writes through the mailbox and gRPC,
refused for 0x0500 to 0x050F, compiled only for the real bus; `--describe` behind the server's feature
`describe`; in the panel, `Esc` one thing per press, a fullscreen drawing, an axis's flags by rule. Not
built: registers in the panel's Objects view; the lift's disable was left as it is on the user's word.
The proto's `Refusal.function_block` changed from a number to a name on the same field number, which breaks
the wire format for a refusal; `INTERFACE_VERSION` is still 0.1.0. A clock-dependent test failed once under
load (`ethercat-machine-file/tests/cycle.rs`, the longest cycle time kept for a second).

**The user (2026-12-29)**, on outputs going back to their commanded value after a recovery of the ring: "Yes,
it seems to be the most sensible behavior to me."
`server-architecture.unsettled.md` is rewritten to what is still open after the walk-through and the builds.


**From the session "Ethercat server higher-level abstractions" (2026-12-29, bench), not the user's words:**
(1) A race in the front end's pump: requests are drained before the events, which pop the live queue, so a
client that connects and submits between the two can have its outcome read before its connect, the outcome
is dropped and a gRPC `Command` never returns. Seen once on the bench under load, reproduced on the
simulated ring with a sleep between the two steps. Passed by Claude to the running build as a bug fix,
failing test first. (2) A third TX/RX loop of about 70 lines on EtherCrab's public `PduTx`/`PduRx` with
`poll()` on the raw socket and no async-io (`tx-rx-loop.spike/poll_loop.rs`): commands applied again within
0.1 s after a cable was out, three times; with every core busy its longest exchange was 432 and 337 us
(io_uring 458 and 237, plain 4161 and 832) and 0 overruns (0, 7); with builds running at times 2 overruns in
169 383 cycles from one 2.7 ms stall (io_uring 0 in 230 861). The plain loop with async-io's own thread
raised to priority 80 had 0 overruns in 63 180 busy cycles, which fits that thread as the cause of its
stalls. The poll loop needs `libc` with `unsafe`, and `ethercat-realtime` forbids unsafe code, so it needs
a crate of its own.

**The Python client, the second ILR1040 model and the pump's race (2026-12-29).** By a fork: 1004 passed,
1 failed, 1 ignored in two full runs; the failure is the clock-dependent test of the longest cycle time
(`ethercat-machine-file/tests/cycle.rs`), which follows the PC's load (about 20, from another session's
runs). Built: `python-client/` (package `ethercat_machine`, stubs generated at build time, names checked at
connect, nine tests against a simulated server it starts itself; environment made offline from the `uv`
cache); the model `ILR1040-smart-sensor-profile` with the ILR1040's port settings and the profile's
one-channel 32-bit shape; the race fixed in the port, not as the reporter tried it: an update yields only
the events present when it was taken (`ethercat-port/src/channels.rs`), with failing tests first in the port
and the front end. The same order problem had made a follower of every change miss a pulse; that has a test
too.
Claude's own run after it, at a load of about 15: 1005 passed, 0 failed, 1 ignored.

**The pump fix checked by the session "Ethercat server higher-level abstractions" (2026-12-29), not the
user's words:** with the gap between taking requests and reading events widened to 1500 us on the simulated
ring, the version before the fix lost an outcome in its first run and the draft as it is gave 3000 commands
without losing one, also at 600 us. On the bench with 24 busy loops at 1 ms: 6000 commands all answered, 0
failed exchanges, 0 overruns, longest exchange 376 us, slowest answer 11 ms; one run in place of three,
since another session was on the ring.

**The clock-dependent tests fixed (2026-12-29).** By a fork: the cycle asks a clock for its own times
(`Cycle::time_by`, the computer's clock by default), and the six tests of the cycle's times use a clock that
stands still until told, with exact assertions; one test added that an untold cycle uses the real clock.
Three pump tests no longer depend on real sleeps. 1006 passed, 0 failed, 1 ignored at a load of about 20;
the fixed test 30 of 30 at a load of about 30. Found, not fixed: `ethercat-frontend/tests/abstraction.rs`
(`when_one_part_is_rejected_...`, depends on the pump's speed on a real cycle thread) and two tests in
`ethercat-machine-file/tests/runtime.rs` with upper bounds on real time.
Claude's own run after it: 1006 passed, 0 failed, 1 ignored.

**`server-architecture.md` brought up to date (2026-12-29).** By a fork, checked against the code: 1483 to
1755 lines; the document as it was is `old/server-architecture.2026-12-28.md`. New unnumbered sections "The
gRPC interface" and "Clients that come with the server" (the debug panel and the Python client); two new
subsections on function blocks. Corrected sentences that were wrong before the 28th: a group's commands
"while the others are applied" (a group stops at its first rejection), and `features` "empty: all its driver
has" (an empty list stops the start). Where the code differed from the records: a table for an abstraction
the machine lacks is caught by PolyMX's own code, not the generic loader; the ECOMODUL driver does not go
through the motion-bits rule (it sends none of those bits outside its own handling).


**From the session "Issue #114 fix review" (2026-12-29), a machine test, not the user's words:** the
assumption that Halt blocks enabling is disproved. Measured on the iX7NH (home, Stop, safety circuit open,
closed, home): with the circuit open, Halt (bit 8) keeps the drive in its current state, also in Operation
Enabled under 0x010F and 0x0106, where without Halt it goes to Switch On Disabled; if the circuit closes
while the drive is still in Operation Enabled, the next homing start drops it to Switched On, where it stays
also with 0x000F and Halt clear. Sending Halt only in Operation Enabled did not fix it. What worked: while
0x60FD bit 31 is set and there is no fault, send 0x0006 without motion bits; motion bits only in Operation
Enabled with the circuit closed. The 0.0.5 change is uncommitted on `fix/sled-halt-enable` and not reviewed
by the user. The draft's simulated drive and `with_motion` are being corrected to the measurement.

**From the session "Ethercat server higher-level abstractions" (2026-12-29, bench), not the user's words to
this session:** the plain loop's stalls are gone when async-io's own thread runs at the cycle's priority
from the start, which needs no unsafe code: async-io starts its thread at its first use and that thread
inherits the priority of the thread causing it, so a short-lived realtime thread uses async-io once before
the TX/RX thread starts. It only works if nothing in the process used async-io before. Bench, every core
busy, 3 runs, 100 477 cycles: 0 overruns, longest exchange 299 us; the plain loop without it: 14 overruns in
123 816 busy cycles, up to 4.2 ms. The cable was not pulled with exactly this version. It passes on the
user's words on the poll loop, said to it: "I don't think it would be the default because of the unsafe,
maybe as an option in a separate crate." It asked the user about the default and has no answer. The pump
fix's two missing bench runs are done: 6000 commands each, all answered, 0 overruns.
With this the condition of the user's instruction to this session ("Switch to the plain loop if the timing
is comparable") is met; Claude switches the draft after the running build.

**For the switch of the loop (2026-12-29, from the abstractions session):** async-io's thread is named
`async-io` in 2.6.0, the draft's version; its name appears only once the thread first runs, so the start's
check has to look again for a short time; on a mismatch the start should stop, as `spawn_realtime` does. Its
scratch lines are in `tx-rx-loop.spike/plain_loop_scratch.txt`. Also passed on, from a review session's
measurement under load: 10 of 189 starts failed with EtherCrab's default EEPROM time limit and 0 of 181 with
200 ms; that session's report should have it.

**The Halt fix corrected to the machine test (2026-12-29).** By a fork, after reading the record
(`docs/knowledge/drive-sto-and-homing.md` of 0.0.5, DSH-03, DSH-04, DSH-19, uncommitted on
`fix/sled-halt-enable`), which matches the peer's summary: 1015 passed, 0 failed, 1 ignored; Claude's own
run pending. The simulated drive models the measurement (an open circuit with Halt holds the power state,
without Halt it falls to Switch on Disabled, a circuit closed on an enabled drive leads to Switched On at
the next homing start); six new tests failed against the old driver. The driver sends Shutdown while the
safe-torque-off input is open and no fault stands, `with_motion` also takes that input, and an `Enable` or
a motion command with the circuit open is refused with `SafeTorqueOff`. In the draft the power stage stays
off after the circuit closes until an `Enable`, where 0.0.5 enables again by itself.
`server-architecture.md`, section 14, has the rule as it now is.


**From the session "Issue #114 fix review" (2026-12-29), an addition from the machine:** with the circuit
closed, a drive stuck in Switched On stayed there under 0x000F for 3 s; Shutdown (0x0006) took it to Ready
to Switch On, after which it was enabled and homing moved the sled. The 0.0.5 fix also held when the circuit
opened during a 200 mm/s move and during homing. The draft's simulated drive already left that state on a
command below Switched On; its header now names Shutdown as measured.

**The cable test of the plain loop with the priority set-up (2026-12-29, by the abstractions session, in its
scratch copy):** three pulls of 3.3, 2.2 and 1.6 s without a link, 1 ms, priority 80, the `async-io` thread
seen at SCHED_FIFO 80: commands rejected while out, applied again within 0.1 s of the link coming back each
time, no error from the loop. It passes on the user's words to it: "Yes, switch to the plain loop, set up
the cable test". It will run the draft's version busy once it is in, and asks for another pull only if the
loop or its error handling differs from its copy.

**The ring's loop switched (2026-12-29).** By a fork: 1015 before, 1023 passed, 0 failed, 4 ignored after;
Claude's own run started after it. The TX/RX thread runs EtherCrab's plain loop; when a priority is asked
for, async-io's thread is started from a short-lived realtime thread and the start checks its scheduling
from `/proc` (up to one second of looks) and stops otherwise (`ethercat-realtime/src/runtime/priority.rs`,
`runs_realtime`). io_uring is out of the dependency tree. Three ignored tests need the right to set a
realtime priority and passed through `ethercat-launch`, 30 of 30 for the two that involve async-io. The
loop's body runs only on a real ring and is compiled here; the abstractions session is told and runs it on
the bench.
Claude's own run after the loop switch: 1023 passed, 0 failed, 4 ignored.

**The draft's loop on the bench (2026-12-29, by the abstractions session):** it read `bus/ethercrab.rs` and
found the loop's call and error handling the same as in its copy, so no further cable pull. With priority
80, `async-io`, `ethercat-txrx` and `ethercat-cycle` run at FIFO 80; without a priority everything is at the
default policy. Every core busy, 1 ms, three runs, about 105 000 cycles: 0 failed exchanges, 0 overruns,
longest exchange 393, 356 and 1078 us (the last while other builds ran, not looked into; that cycle took
1090 us, which the overrun counter does not count, since it needs a whole missed period). The start takes
0.84 to 0.97 s with the check and 0.73 to 1.25 s without. Not tried: the refusal when async-io was used
before.


**The user (2026-12-29):** "The #114 review chat uncovered that the hold in the ECOMODUL driver is defined in
software rather than being a capability of the drive, is that true, and should it refuse the halt command?"

**The user (2026-12-29)**, on the ECOMODUL's hold: "Wait for the test, but I would advertise a drive as
having a capability that it does not support in hardware, as that would be a mismatch in hardware vs
reported capabilities, so I'd go for the explicit stated feature. Are there any other commands that are
supported in software but not in hardware?" Read by Claude as: a drive is not to be described as offering
what its hardware does not; hold becomes a stated feature that the lights' driver leaves out; built after
the test on the rig.

**The user (2026-12-29)**, on `MoveBy`, which neither driver takes and the cycle turns into a move to a
position: "Treat it the same as a hold, if the client then still wants relative moves the behavior can be
implemented on the client side." Being built now, since it waits for no test: a move by a distance is a
feature an axis states, no driver states it, and the cycle's own conversion goes; the debug panel's step
buttons compute the position themselves.

**From the session "Issue #114 fix review" (2026-12-29), a machine test, not the user's words:** on the
ECOMODUL a fault reset held for one 10 ms cycle usually does not clear the fault (0x5442 after the safety
circuit opened with the axes powered, circuit closed again): one cycle of 0x80 cleared 2 of 14 tries; 0x80
held for 20 cycles cleared 2 of 2, the fault going away about 11 and 8 cycles after the reset started.
Likely, not proven: the drive reads the bit about every 100 ms. The draft has the same one-cycle pulse
(`ethercat-devices-axis/src/power.rs`, `reset_requested`; `ecomodul/mod.rs`), and its simulated ECOMODUL
clears on any rising edge, so no test can catch it. Not measured: whether the iX7NH needs a longer pulse;
it shares `power.rs`. Its proposal for 0.0.5, not decided by the user: hold bit 7 until the drive leaves
Fault, with a limit that is a time, still one reset per request.

**A move by a distance as a stated feature (2026-12-29).** By a fork: 1023 passed, 0 failed, 4 ignored (13
tests of the emulation removed, 13 added); Claude's own run started after it. `AxisFeature::RelativePositioning`
(`relative_positioning` in a machine file) is what `MoveBy` needs; no driver states it. The cycle's
conversion of `MoveBy` into `MoveTo` is gone, and so is the light lift's own handling; the panel's step
buttons give a `MoveTo` to the move's end or the position plus the step. Kept in the cycle, each exercised
by a test with a test driver that states the feature: the distance's scale, the end held to the axis's
positions, the two settings, the end kept for the next move. `server-architecture.md`, section 14, is
corrected.

Claude's own run after it: 1023 passed, 0 failed, 4 ignored.

**From the session "Ethercat server higher-level abstractions" (2026-12-29, bench: EK1100, EL9410, EL2008),
not the user's words:** the draft does not notice a terminal that drops off the ring. With the EL9410's
24 V pulled, which takes the EL2008 off the bus, the process data's working counter was 0 instead of 2 for
about 67 s; the draft counted 0 failed exchanges and reported all 262 commands after the loss as applied.
The cause is the `TODO before the rig` in `bus/ethercrab.rs`, `exchange` (only `all_op()` is checked, which
by its reading of EtherCrab also misses a device that does not answer). The terminal did not come back when
its power did; a new start found it. What should happen when a terminal returns is a design question for
the user. Claude started the fix of the check itself (an exchange whose working counter is not the expected
one is a failed exchange); no recovery is built.

**Passed on by the abstractions session (2026-12-29), the user's decision given to it:** a lost terminal that
returns waits for a restart of the server; it is not set up again while the server runs; the loss has to be
reported clearly. That session wrote the row in `design-history.md`. It matches what the running fix does.

**The working-counter check built (2026-12-29).** By a fork: 1032 passed, 0 failed, 4 ignored; Claude's own
run started after it. The expected counter is derived from the layout (1 per device with inputs, 2 per
device with outputs), not learned as 0.0.5 does; an exchange with another value or a device not in OP is
`Incomplete`. Confirmed by reading EtherCrab 0.7.1: `all_op()` misses a device that does not answer. The
simulated ring has the rule and a silent device, with two tests at the level of the cycle that failed
before the rule. The draft's rule gives 21 on PolyMX's simulated ring, the value 0.0.5's log on the rig
names as complete. `server-architecture.md`, section 15, has the rule.

Claude's own run after it: 1032 passed, 0 failed, 4 ignored.

**The user (2026-12-29)**, on six open points: the fault-reset fix (hold the reset until the drive leaves the
fault, up to a time limit): "yes". After the safety circuit closes: "wait for enable, as has been decided".
A rated-torque key: "The conversion would happen as a scale, so I don't think the `rated_torque` key is
needed." PolyMX's sled: "Leave it without `keeps_reference` for now." The 200 ms EEPROM time limit: "Take
it." The simulated server: "restart".

**The working-counter check on the bench, first part (2026-12-29, by the abstractions session):** with EK1100
and EL2008 declared the draft's log says a whole exchange has working counter 2, and a listener sees 2 on
the returned frames; at 1 ms with 12 busy loops, 47 276 cycles gave 0 failed exchanges and 0 overruns. The
pull of the EL9410's 24 V is still to come: the terminal sits behind the EL2008 at the moment, and that
session asks the user to put it back in front.
The simulated server and panel were restarted by Claude on the current build (server 127.0.0.1:50973,
panel http://10.72.1.33:8974), with the machine file regenerated from the pinned copy.

**The user (2026-12-29):** "I'd probably do all scalar (percentage) values in decimal percent, including the
lights." Not built; put back to the user with its cost: a value a client writes is a whole number in the
port, so a written percent with decimals needs the kind of target that was postponed on 2026-12-22.

**The user (2026-12-29)**, on the drawing's fullscreen: "For the fullscreen button, I meant it to be a
fullscreen icon embedded at the top left of the schematic, so that the schematic takes up the entire window
and clicking on anything does not show the side panel. The window does not have to go fullscreen, there is a
keyboard button for that." Done by Claude in the page's files: a corner button with an icon; the drawing
then has the whole window and nothing else of the page is shown; an output is still switched by its click,
no other pick shows anything, and what was not carried out is said in a note over the drawing for a few
seconds; the browser's fullscreen is no longer asked for; `Esc` gives the window back first. Checked in a
headless browser against the user's running simulated server. In that check Claude's click on the sled
landed on the `SledRelease` lamp inside it and switched that output on; Claude switched it off again.
The user's panel is restarted with it.

**The user (2026-12-29)**, on written values with decimals ("measurement"): "It seems there are integer
values and floating point values, it would probably be good to have either for both input and output in a
more general sense."
Written up as proposal 15 of `open-points.proposals.md` (one more kind: a written value with decimals; a
signal with a scale is a value with decimals; percent with decimals for the lights, a torque command and the
stopper torque) and sent to the explanation session for its check. Not built.

**The explanation session's check of proposal 15 (2026-12-29).** The kind is sound. Corrected: the rule "a
signal with a scale is a value with decimals" would have turned an axis's two move settings into decimals,
which `move_profile` and the light lift write as whole numbers, so only a device's scaled number becomes
one; the rounding belongs in the conversion, not the driver; a written decimal does not read back exactly
(37.5 % reads back as 37.5011); a value that is not finite has to be refused in the cycle; a written decimal
needs a value of its own in the port or it makes no events; a whole-number handle on a signal that became a
decimal would stop the cycle; the fallback block and `limits.value` take whole numbers only; the torque
command's field in the interface would change type; `stopper.torque = 1000` would silently mean 1000 %.
Worked into the proposal as two steps: the kind and the lights first; the torque command and the stopper
torque later, with a new key name.

**The fault reset held and the EEPROM time limit (2026-12-29).** By a fork: 1039 passed, 0 failed, 4 ignored;
Claude's own run started after it. The simulated ECOMODUL clears a fault only after the reset bit stayed set
for 110 ms, which made three existing tests fail against the one-period pulse. In the shared power code the
reset is sent from the period the drive shows its fault until it has left it, for at most the time a step
of a command may take (1 s); after that the bit is cleared and `command_not_taken` is raised. The simulated
iX7NH still clears at once. `Timeouts::eeprom` is 200 ms (EtherCrab's default is 10 ms).
`server-architecture.md`, section 14, has the reset's rule.

Claude's own run after it: 1039 passed, 0 failed, 4 ignored.

**The user (2026-12-29)**, on proposal 15 as revised. On "an axis's amounts stay whole": "I don't see any
reason for this." On a client that waits for equality no longer getting it: "It gets the command applied
signal, so it should work either way; an equality check would be a bug in the client." On a scale changing
a signal's type for every client: "I think this is a fine tradeoff." On "there would be no scaled whole
number, such as pulses counted as pieces": "Elaborate on the example." On a virtual signal holding a value
with decimals: "Probably yes."

**The user (2026-12-29):** "This is a draft, nothing is in use yet and nothing has been reviewed, so changes
are cheap now." On the example of pulses scaled to pieces: "This does not seem like a good use of the scale,
as any errors would propagate in a weird way through the counter, so a virtual signal would be a better fit.
Is there a better example?" Claude found none: where a scale gives a whole result (a turned sign, a coarse
device step shown in a finer unit) the decimal type costs nothing real, and the one thing lost, an event per
change, matters for counts, which are not to be scaled. So the rule gets no way to state "stays whole".
Being built in one step: a written kind with decimals; a number with a scale is a value with decimals, an
axis's commands and move settings included; virtual signals with decimals; percent with decimals for the
lights, the torque and the stopper torque.

**The working-counter check on the bench, the pull (2026-12-29, by the abstractions session):** with the
EL9410's 24 V pulled for about 10 s, a listener saw the counter go from 2 to 0 and the draft counted every
exchange from then on as failed (19 867 of 36 365 cycles); all 79 output commands after the loss were
rejected with `NotExchanging`; it stayed failed with the power back, and a new start found all three
devices. With the EL9410 declared as an input terminal in its scratch copy, the expected counter was 3 and
the ring returned 3, which confirms that inputs count 1. It read the count, not the target
`bus.exchange_failed` itself.


**Passed on by the abstractions session (2026-12-29), a requirement the user gave it:** the cycle should raise
an error when it has missed more than a certain number of cycles in a row; how the error is raised or
handled is still to be decided, so nothing is built. It came from the bench finding that a stall over
100 ms lets the EL2008 switch its outputs off while it stays in OP. That session wrote it into
`server-architecture.unsettled.md` section 8, `TODO.md` and `design-history.md`.

**The build of values with decimals was cut off (2026-12-29)** by the organisation's spend limit, partway, with
the draft not compiling. The user switched the model and said "continue".

**From the abstractions session (2026-12-29):** (1) A suggestion the user asked it to pass on: say more
clearly that a terminal was lost and the server needs a restart, where clients now see only
`NotExchanging`. The user had switched the bench off and on, saw the link active and asked whether it was
expected. `ExchangeError` tells the two cases apart (`NoResponse`: no frame comes back, recovers by itself;
`Incomplete`: a terminal lost, or a passing fault). How to show it, its name and wording are the user's to
approve. (2) For the missed-cycles error: without a link each exchange waits about 30 ms, so at 1 ms about
30 periods are missed in a row. (3) At the user's request it added the EL9410 to the draft
(`ethercat-devices-beckhoff`: `src/terminal.rs`, `src/terminal_sim.rs`, `tests/terminal.rs`), tested on a
copy from before the decimals; its tests are to run with the next workspace run.

**Values with decimals built (2026-12-29).** By a fork, resumed after the spend limit; Claude's own run: 1061
passed, 0 failed, 4 ignored, the EL9410's tests included. `DecimalOut` / `Value::Decimal`; limits and axis
commands with decimals; `Config::scale` by name; virtual signals with decimals; the lights and torque in
percent; the stopper key is `torque_percent` and the old `torque` is refused. In the gRPC interface the axis
command's amounts and the limits changed type on the same field numbers. `server-architecture.md` corrected,
`polymx-machine.translated.toml` regenerated and accepted by `polymx-server --check --sim`.

**The user (2026-12-29):** "All of the information other sessions give comes directly from me, no need to
double check. The tests have been run and are successful"

**The user (2026-12-29)**, on four questions. The tests: "Nothing in the draft has been tested on the real
machine, but the #114 review chat has verified the light reset behavior on a copy of the 0.0.5 server." How a
lost terminal is shown: "This should probably be decided with the failed cycles fallback." The missed-periods
error: "TBD (see 2), maybe this should be worked on next, as I see it as the biggest unknown." The simulated
server: "Go ahead, just restart it whenever new updates come in."

**Start of the work on lasting failures (2026-12-29), facts read by Claude.** 0.0.5 ends its process after
100 ms of failed exchanges in a row (`server/lib/src/ethercat.rs`, `SM_WATCHDOG_TOLERANCE`, `after_fault`)
and Docker restarts it, so every output starts from its start level; overruns are only counted. The draft
never gives up: it counts, rejects commands, keeps running the function blocks on the last inputs, and after
a recovery of any length sends every output its last commanded level. Missed periods are only counted, and
nothing follows from them. Design research offered to the user.

**The user (2026-12-29)**, on lasting failures: "I think there needs to be a more general fallback mechanism,
combining the three deadlines is a good idea. The shape of the fallback will have to be thought out. 1. yes
[start the design research] 2. It would probably be good to make all failures behave the same, following the
principle of least surprise." The research has its own log, `failure-fallback.md`.

**From the review session (2026-12-29), on the user's word:** the review of the draft is done
(`split-architecture.review.md`, 13 findings to fix before the machine); the user has not set an order or approved
particular fixes. Findings are to be checked against the present code first. It also answers two open points: the
ILR1040's data layout is in the Micro-Epsilon manual p. 5, including the "no measurement" values that the draft now
decodes as a distance, and that manual gives vendor/device 1/1121043 where the draft has 1062/8019003 (still open);
0x1C33:01 is read-only on the iX7NH (manual p. 10-16), very likely the start-up write the drive refuses.

**The user (2026-12-29):** "Go through the review findings and have an agent fix the ones that still apply." Started:
an agent checks sections 1 and 2 of `split-architecture.review.md` against the present draft and fixes what still
holds, except finding 1, which `failure-fallback.md` is about.

**The user (2026-12-29):** "When the fixes agent comes back with its findings, make sure to write the fixes that also
apply to 0.0.5 into the fixes document."

**The review's findings fixed (2026-12-29).** By an agent; Claude's own run: 1116 passed, 0 failed, 4 ignored (1061
before). Section 1 is done except finding 1; of section 2 five points are left, with reasons in
`server-architecture.unsettled.md` section 3 or in `failure-fallback.md`. The faults 0.0.5 shares were checked in its code by Claude and
are in `redesign-fixes.md`. The simulated server and panel run the new build.

**From the abstractions session (2026-12-29):** `serve` and `run` take a machine's extra gRPC services, built at the
user's request and to be reviewed by them; PolyMX's crate serves 0.0.5's `Bus.Hello` that way as a start. In its copy:
1122 passed, 0 failed, 4 ignored.

**From the abstractions session (2026-12-29):** the whole 0.0.5 gRPC layer is in the draft, on the user's request and to
be reviewed with it (`polymx-machine/src/interface_of_0_0_5/`, machine file `polymx-machine/first-step/machine.toml`).
Every standard input of a safety controller with a stop trigger has a read-only part `<input>.at_stop`.

Claude's own run with the 0.0.5 layer in (2026-12-29): 1169 passed, 0 failed, 4 ignored. The simulated server and panel run this build.

**The user (2026-12-29):** "Split the fixes document up further into subsections by severity". Both problem groups of
`redesign-fixes.md` now have High, Medium and Low, by what a problem does at the machine; the levels are Claude's.

**The user (2026-12-29)**, on issue #114 in `redesign-fixes.md`: "Remove this issue, it was not found during the
redesign." Its row is removed.
On the row about the fault reset that is too short for the lights' drive, found by the same review chat: "yes", removed too.

**What happens when control is lost, step 1 built (2026-12-30).** By an agent: 1169 to 1204 passed, 0 failed, 4 ignored;
Claude's own run follows. Realtime crate +338 -71 lines outside tests. `server-architecture.md` has a section "When
control is lost" in place of a TODO heading. Tests let time pass for simulated devices that hear nothing.
Claude's own run of it (2026-12-30): 1204 passed, 0 failed, 4 ignored. The simulated server and panel run this build.

**From the #114 review chat (2026-12-30), measured on the machine with 0.0.5:** the sled's drive clears a fault with one
10 ms cycle of the reset bit, 81 of 81 tries (alarm AL-17 only), two cycles after the reset starts; holding it does no
harm. The lights' drive with the reset held until it leaves its fault (PR #119): 50 of 50, and once after a real safety
stop. After a mailbox alarm the next SDO read on the sled's drive failed once with a decoding error in every trial.

**From the #114 review chat (2026-12-30), read, not run:** the sled's drive cannot cause EtherCrab's panic (its emergency messages all carry 0xFF00); 0.0.5 can reach it with the lights' drive only while it starts.

**The user (2026-12-30):** on EtherCrab's panic: "How likely is this actually, and is it worth the extra code now?" On
bench runs: "Yes, any session may always run bench tests, just wait until the interface is available. If it's not
connected ask, because it may be unpowered." On the 0.0.5 layer ending its sessions when control is lost: "Probably
yes, that would match the previous behavior." Both passed to the abstractions session.

**From the session "Production risks in redesign-fixes.md" (2026-12-30):** that file has a matrix of severity against
chance at its top, and the row on the sled's old target no longer covers a safety stop. Claude updated its row on a
silent ring to what is built, and added one: outputs that come on again by themselves after a stall (High, unlikely).
The row on a stall was narrowed on that session's remark and after reading `sessions.rs` (deploy/test-machine): 0.0.5
applies the fallback of an expired lease before the first frame after a stall, so only some outputs come on again.

**Step 1 on the bench, first part (2026-12-30, by the abstractions session, EK1100 and EL2008, 1 ms and 10 ms):** pauses
of 20 to 75 ms change nothing; from 85 ms the output goes off and stays off, with one line for the loss ("the server
itself was late") and one for the return. On the wire the first frame after a pause of 100 and 300 ms already carries
the output off, 18 of 18. A `SIGTERM` with the output on ends the process in 0.02 to 0.06 s with the output off. The
undisturbed hour runs; the cable tests wait for the user. The 0.0.5 layer now ends its sessions when `bus.in_control`
goes off. Found: `polymx-server` refuses a machine file without the two lights, since the light lift asks for them.
Claude starts step 2, the ring set up again in the same process.

**Step 1 on the bench, the cable (2026-12-30, by the abstractions session, EK1100 and EL2008, 1 ms and 10 ms):** five outages
of about 1.7 s: every command meanwhile refused as `not_in_control`, the first frame after each return carries the
output off, and it stays off until a new command. `SIGTERM` with the cable out for 14 s: exit code 0 after 4.07 s, at both
periods. A cable cannot make an outage below the limit (1.7 s is the shortest by hand), so a short one is only tested by
pausing the server. The undisturbed hour at 1 ms runs until about 11:20.

**The user (2026-12-30), for after the review:** "could an extra driver layer on the axes give them functionality that
they lack, like was implemented directly in the drivers before?" Written down as `server-architecture.unsettled.md`
section 9, "Parked questions". On "a bunch of other parked or postponed questions in the document, collect them there": moved
there, with the old section 9 ("Larger questions") and the list of what is not in the draft. The point on a full events
queue is removed as closed by your answer of 2026-12-28 ("Log line only").

**From the session "Usage credits and reset times" (2026-12-30), simplifications for the draft, decided by the user there:**
built and tested in a copy, `~/.cache/split-draft-simplify/` (`base` = the draft of 2026-12-30 09:50, `work` = the result, its run: 1194
passed, 0 failed, 4 ignored). To be merged once step 2 of `failure-fallback.md` is built.
- The rules of an axis's commands stand once, in `ethercat-devices-axis/src/commanded.rs`; a driver only makes its drive's steps.
- Values: `TargetKind` is Digital, Number, Decimal, Axis or SafetyBlock, with `writable` beside it; `Value::Measurement` is gone.
- Dropped, each now a line of documentation: the start's checks of `move_profile` on a rotary axis, of a fallback outside its output's
  limits, and of a fallback that switches on a member of an interlock. This replaces the earlier wish to test the fallback at the
  setup. PolyMX's fallback only switches off or holds, so it is not touched. The user: "I didn't know about the start checks, can
  they be removed entirely?", then, on the three that session had kept: "I think `move_profile` doesn't have to have the rotary axis
  check, just a single documentation line is fine. Same for the fallback checks."
- `BusState` and `ControlLossCause` are gone; one enum `NotReached` says why devices are not reached.
- Hold is a stated feature: the sled states it, the lights and the light lift do not. The user, on whether hold and resume should work
  on both drives: "I don't think it should, they're not a hardware feature for the ECOMODUL." That it no longer waits for the rig
  test is that session's reading, not the user's words (2026-12-29: "Wait for the test").
- Pull requests, the user: "the 0.0.5 and new interfaces would be made as two separate pull requests simultaneously", then "I would
  include the core in the 0.0.5 interface pull request, then stack the new interface on top of that PR."

**Step 2 of the lasting failures built and the simplifications merged (2026-12-30).** Step 2 by an agent; Claude's own run 1236 passed,
0 failed, 4 ignored (1204 before). Claude's reading found two faults and fixed them, each with a test: after a short dip of a
terminal's supply the set-up took the power off the sled while it still braked; and a mailbox thread that had panicked left
the server without its ring for good, where the process now ends and is started again. Then the simplifications: 13 conflicts in 7 files;
1228 passed, 0 failed, 4 ignored (ten tests fewer by them). The Python client's 11 tests pass; the panel was driven in a browser: a
value with decimals, a move, hold and resume of the sled, no hold on the lights. `polymx-machine.translated.toml` is made anew
(the sled's `hold`). The simulated server and panel run this build. Not run: the bench and the machine.

**The user (2026-12-30):** "Leave it as it is, same as after a restart" (every axis needs a home after a set-up of the ring). "I'd
prefer to switch the server crates to `tracing` as it has more granular control over the log output." "IO-Link devices other than the
ILR are parked." Asked: what remains before a test on the machine, how many of the "decided, not built" items could be built, and "Would it
be better to remove the rotary axis code with a `todo!()` while leaving the protocol, so that it's properly tested when it would be
implemented?"

**`tracing`, and a late frame (2026-12-30).** The switch: every crate of the draft, the demos' console too; lines of a device's start-up
stand in the span `device` (position, model). On the bench at `ethercrab=trace` 172 000 lines in 9 s and no missed deadline at 1 ms, written to a
file. Then the fault the bench session found: `TxRxFut` of EtherCrab 0.7.1 ends on a frame whose place is free again; the same in its
main branch, in io_uring and XDP (issue 403, 2026-12-05, no answer). Built: the TX/RX thread ends the process when its loop ends or panics, and an
interface that cannot be opened is an error at once. Seen on the bench by Claude: 50 ms pauses of the server, at the 40th the loop and the process
ended (exit 134). 1232 passed, 0 failed, 4 ignored.

**The user (2026-12-30), on the late frame:** "How likely is the bug actually in production? A simple note in the documentation could
suffice." On what to build (the image, the logging, the hardware facts, the device's own error code): "Build them, I want to test the final version with the
new gRPC interface and debug panel. Make the rotary code a todo stub, that's obvious enough to any future user of a rotary axis, and would mean the
interface doesn't have to change later." So the first test on the machine is with the full machine file and the new interface, not with 0.0.5's
layer and the first step's file. The rig could not be reached to look for late frames in its log.

**The builds for the test on the machine (2026-12-30).** The rotary axis is a `todo!()` in the start, with the list of what has to be settled
(an agent's work, read by Claude; 21 tests of it gone, one new). Logged now: conditions, states of axes, switched outputs, what function blocks state, and
every command with its outcome (an agent's work; Claude added what function blocks state, since the log did not tell that a heartbeat had
stopped). A device's refusal of an object keeps its code on the real ring. 1229 passed, 0 failed, 4 ignored; the Python client's 11 tests pass. The image with
server and panel, its compose file and the steps of the test are in `polymx-machine/deploy/`; `polymx-machine/hardware.md` holds the facts about
the hardware. On the dev PC the image reaches the bench's ring with the three rights compose gives it, and refuses the ring as not the machine's; a bench
server ran on it with the same rights, its three threads at priority 80. Not run: the drives. Found: the software limits (0x2400) the draft switches on in the sled's
drive last until it loses its supply, since they are written without the drive's saving; 0.0.5 does not write that setting.

**The user (2026-12-30):** "Test this version first, simplify after. The ssh connection is open, start the new server and give me the panel address."

**The first start on the machine (2026-12-30, 11:55 UTC, by Claude):** 0.0.5's server and panel stopped, the full machine file (its source equal to the
machine's own three files), nothing commanded. The ring came up at the first try, working counter 21 as with 0.0.5. After 10 s: 0 failed exchanges, 0 overruns,
the cycle at most 90 us of 10 ms, a wake-up at most 13 us late. The sled's drive refuses 0x1C33:01 as read only (abort 0x06010002), with its own code in the
log. The ring is on `enp6s0`; port 8080 is the HMI's, so the panel is on 8081. 0.0.5's log of 2026-12-14 to 30 has no late frame.

**The first test on the machine (2026-12-30, 11:55 to 12:23 UTC, by the user; log in `machine-test-2026-12-30/`).** Under the new server: the sled
enabled, homed and moved over its whole travel, its settings, the lights and the light lift with homing, moves and a stop while homing, vacuum and release,
the vision lights, the barcode laser, the flipper protection's refusals. No failed exchange, no overrun, the longest cycle 99 us of 10 ms, a wake-up at
most 15 us late. The heartbeat was lost four times; twice `SafetyEthercatSafe` went off with it. Then the new server was stopped and 0.0.5's started again
(Claude, asked by the user).

**The user after it (2026-12-30):** "1. The readings on the page changing makes the elements jump around. 2. My laptop lost the heartbeat multiple times
with the message "stopped: this page did not take its readings". 3. When the safety went off because of it, no log was printed. 4. The safety is not on
the schematic page, but I don't know if that's possible in a generic way. 5. The start and reset lights are not by the button inputs. 6. The debug panel
hung after a while on my phone. 7. The limits of the sled are at the end stops, so commanding either end makes a large torque, the old debug panel has an
offset for this. 8. Related: the flipper safety block can only let the flipper down if the sled is on the endstop. 9. The light lift accelleration could
probably be lowered to 5000, but that would increase homing time significantly." Later: "I'm going to shut the machine down again and I'll boot it for the
next test."

**What came of the nine points (Claude, 2026-12-30):**
1. A value keeps the width of the longest it can have, its number of decimals too; the raised conditions have a line of their own that is always there; an
   outcome that went well is said over what is below it. In a browser no element moves up or down during a move or by an applied command.
2. The panel program heard nothing from the page for 3 s. Not the page's load: the page was at most 0.1 s late on that laptop in both browsers. A network cut of
   3 s does it. Now 10 s, and the page and the program log for how long nothing was heard. That it was the wifi is likely, not shown.
3. The server's log had it; the page's log had only the page's own commands. It now has what the machine did by itself. The server's log has the
   safety blocks' states too.
4. Any drawing can show a safety block or level by naming it. PolyMX's has the seven blocks, `SafetyEthercatSafe`, the acknowledgement and the door now, in a box: where each
   stands on the machine was not stated.
5. Each light stands under its button.
6. On a processor six times slower the list kept the page busy 99 % of the time, now 64 to 75 %; the drawing 90 %, now about 55 %. Hidden views are no longer drawn, a
   value that changes all the time is no longer marked at every change, and after a long frame the page waits as long again.
7. The sled's limits are 5 and 1206 mm, those of 0.0.5's panel (`SLED_CLEAR_OF_THE_STOPPERS_MM`).
8. Follows from 7: at 1206 mm the flipper may be lowered, its stretch ends at 1204 mm.
9. Not changed: homing has an acceleration of its own, so 5000 for the moves does not slow it. It also sets the ramp of a stop; to be answered by the user.

**The user (2026-12-30), before the second test:** "7. Did the previous server also limit clients? How was the limit made, and how much code was added for
it? 9. Yes, do it. The IPC is on again. Is there anything else useful that can be tested on the machine?"

7: 0.0.5 refuses a position outside 0 to 1207 mm for every client (`safety_margin_mm` and `max_travel_mm` of `axis.toml`); the 5 and 1206 mm were its
panel's only, which warns. 9: done (`LIGHTS_MOVE_ACCELERATION_UM_S2`); a stop has that ramp too.

**Decided by the user (2026-12-30, passed on by the session "Usage credits and reset times"):** the bus recorder is extended so that a normal test on the
machine records per period what each drive answered, what it was sent and every command its driver got; that session builds it. The second test's first
start (2026-12-30, 13:08 UTC, by Claude) was before that, without it: ring up at the first try, working counter 21, after 50 s no failed exchange, no
overrun, the longest cycle 88 us.

**The user during the second test (2026-12-30):** "The server started with the heartbeat toggling and ethercat marked safe, is that intended?" It had not: both
were switched on from the panel on the laptop, 21 to 34 s after the start. "I must've thought it was the simulated server panel, maybe add a simulated text at
the top to differentiate them of that's not too difficult". Built.

**The user (2026-12-30):** "The sled profile does not seem to work, or I'm using it wrong." The panel cannot give such a move: `SledProfile.count` counts only in one
group with the move and is back at 0 a period later, and the panel gives one command at a time. A group given with `curl` does it on the simulated machine.

**Seen in the second test's log so far:** the first move after homing, from 0 to 5 mm, was taken with the new limits; then the whole travel, moves that
replace one under way, hold and resume twice, all without a rejection by the drive.

**The emergency stop during a slow sled move (2026-12-30, 13:25:42 UTC, by the user):** S11 pressed 2 s into a move at 100 mm/s; the sled reported its power
stage off 50 ms after the stop was reported. The user after the reset: "I enabled the safety, but it triggered again immediately." Both resets that followed ended in a stop 3.0 s after the
circuit closed (13:26:18 to 13:26:21, 13:27:35 to 13:27:38), with every safety block at run and `SafetyDumpValveFault` on. `SafetyDumpValveSensor2` was
still on at those stops; at the stop that ended the first test's normal running it was off. So the safety logic saw no reaction of the dump valve within 3 s. The server
gave the valve nothing: `SafetyDumpValveTest` was never commanded. Cause at the valve not known yet.
The server's log does not tell this cause: it has the safety blocks' states and the stop, not the fault bits of the safety logic.

**After it (2026-12-30, 13:32 to 13:33 UTC):** the user acknowledged the fault and did the safety reset: "That seems to have worked"; the circuit stayed closed and
`SafetyDumpValveSensor2` went off. What was wrong at the valve is not known. Then the check of the review's finding 7 on the drive: `Enable` 1.5 min after the cut-off move left the
sled in `NotHomed`, `Home` 0.9 s later ran to its end, and the sled stayed idle at 0: the old move did not go on. Not checked: a longer wait between the two.

**The second emergency stop, and a move the drive did not take (2026-12-30, 13:34 to 13:36 UTC).** S11 again during a move; reset, `Enable`, `Home` (all right), 27 s
later a `MoveTo` 1206 mm: `Sled.command_not_taken` after 1 s, then `Error`. The user: "The sled had an unspecified error". The drive showed no fault; its statusword was 0x5637, with bit
12 (set-point acknowledge) high while bit 4 of the controlword was low (0x010F, Halt), in Profile Position mode: the driver waits for that bit to go low before it gives a
set-point (`Step::PpWaitAckLow`). The sled did not move. The three moves after a homing before it were taken. Cause open: the bit may be homing's "attained" left over (the same bit
in Homing mode), or the cut-off move's. New against 0.0.5 at this place: Halt is on from the end of homing. 0.0.5 waits for the bit too, without a deadline.
`ResetFault` is refused with `NotFaulted` in that state and `Home` clears it; the panel does not say so.
After homing the sled stands against the stopper with 84 % of its rated torque until it is moved.

**The user (2026-12-30):** "Home was greyed out". The panel marked it as probably refused, though it takes a press; it now marks `Home` as the way out of an error without
a drive fault, says so in words, and marks `Reset fault` only where the drive has a fault. Four homings from standstill followed, each with a move after it: the statusword's bit 12 was
low after each (0x4637), and every move was taken. So the bit stayed high after one homing of the seven in this run, and that one followed an emergency stop.

**The rest of the second test, with the recorder (2026-12-30, 13:47 to 14:11 UTC).** The user: "Yes, swap in the version with the recorder. The rest of the tests you can do yourself, go
ahead, the machine is clear and safe." On several commands in one group from the panel: "What would the simultaneous command change entail? I don't want to overcomplicate things." On the
sled pressing against the stopper after homing: "That's the same behavior of the old server, it's probably fine." Results ([logs](machine-test-2026-12-30-second-test/steps/)):
- **Sled:** hold (0.02 um of creep in 1 s), resume, hold then stop, replaced moves, stop, a move with two speed changes at 500 mm/s: all as asked.
- **Lights:** the fault of the open circuit reset in 100 ms; homed in 15.7 s; a stop at full speed takes 1.06 s and 2.9 mm, up and down; moves ended on target, `Light2` 2 mm higher.
- **Heartbeat ended in a sled move at 100 mm/s:** after 0.21 s the server stopped the sled and took `SafetyEthercatSafe` off, the circuit opened 20 ms later, the power was off 70 ms after
  that. The sled stood 24 mm past where the heartbeat ended.
- **Objects:** 0x2110 of the sled is 2, see [the open points](server-architecture.unsettled.md#3-axes); 0x2005 = 1, 0x2004 = 0, 0x2012 = 0, 0x607C = 0, 0x6091 = 1:1. Lights, both axes: 0x607C = 0,
  0x607E = 0, 0x6067 = 8, 0x6068 = 0, 0x6085 = 25000; the module: 0x6007 = 0, 0x3001 = 1, 0x2171 = 4, 0x2172 = 4, 0x2173 = 0.
- **The recording** replays with 0 differences over 180175 periods, also on the drivers as changed since.

**The move that is not taken has nothing to do with the emergency stop.** Homing and a move to 5 mm, again and again: the 11th move was not taken (14:10:10 UTC). Up to the change to Profile
Position mode, that homing has the same commands and statuswords, period for period, as the 14 others in the recording: bit 4 low for one period, then Halt and the mode in one period. In the others bit 12 is low as soon as
the drive shows the mode; in this one it stayed high. `Stop` does not clear it, `Disable` and `Enable` do. 0.0.5 changes the mode without Halt. Suspected then, and disproved by the homing test below: the drive no longer
handles bit 12 once it sees Halt, and sometimes sees Halt first. Prepared: a server whose driver uses four orders in turn (Halt with the mode; the mode, then Halt once bit 12 is low; Halt
5 periods before the mode; bit 4 low for 5 periods, then both), in `homing-test/` on the machine's PC. In the simulated drive a stopped move goes on for 0.5 mm in the second order.

**The user (2026-12-30):** "The sled should probably go back to mm now that it's a floating point value." Built: a homing's speeds and the position window are values with decimals, the
sled is in mm, the lights stay in um as their 0.0.5 file. Suite: 1242 passed, 0 failed, 4 ignored.

**The user on the simplifications (2026-12-30, through the session that wrote the report):** "the take section all sounds good. The others I need to think about", then on "Take after your
decision": "The rest of that section seems good." Still open there: the panel passing gRPC on as JSON, the machine file read directly, the small recorder. With a condition: a device as a
table, "Fine as long as the simulated device has the exact behavior, the driver the handling. In that way they carry separate responsibilities"; the one axis state machine only after its
comparison with the machine's recording. Merged after the machine test.

**The user (2026-12-30):** "Yes, go ahead with the homing test. I think I changed my mind about the panel change, it shouldn't matter too much if the panel has some more code, as its code will
come under less scrutiny." Built in the panel: **Together** collects commands and gives them as one group. Tried in a browser on the simulated ring: a move with a speed change at 100 mm ran at 300, then
50 mm/s; a refused group stays collected; a stop goes at once.

**The server killed during a slow light move (2026-12-30, 14:23:52 UTC):** the lights stopped by themselves, 1.5 mm past the last position the server had read.

**The homing test (2026-12-30, 14:25 to 14:40 UTC, 256 homings, each followed by a move):** statusword bit 12 stayed high after 14 homings, and the next move was not taken.

| What the driver sends at the end of homing | Homings | Bit 12 stayed high |
|---|---|---|
| Halt with the mode, as the draft | 64 | 3 |
| The mode alone, as 0.0.5; Halt once the bit is low | 64 | 8 |
| Halt 5 periods before the mode | 64 | 0 |
| Bit 4 low 5 periods longer, then Halt with the mode | 64 | 3 |

- Nothing the drive reports before the change of the mode tells the 14 from the others. So the drive does it by itself; Halt is not the cause, and an order that avoids it is not proven by 64 homings.
- In the 10 cases in which the next homing followed at once, the bit went low as soon as the drive was back in homing mode, before the homing started.
- A move stopped half way did not go on after a homing, in any of the four orders.
- Built: the driver looks at the bit once Profile Position mode is shown. Where it is high, it goes back to homing mode until the bit is low, and changes the mode again, all under Halt and within the 1 s
  a step may take. Not yet tried on the machine: that the bit stays low at the second change.
- 0.0.5 waits for the bit without a deadline and shows "moving" meanwhile. Its `docs/knowledge/drive-sto-and-homing.md` suspects this for the reset move of 2026-09-15 that ended in a 59 s timeout
  (DSH-13, DSH-15, open there) and could not show it.

**The user on the simplifications (2026-12-30, through the session that wrote the report):** two more accepted. The panel passes gRPC on as JSON, with the condition that the heartbeat a page toggles
stops when that page hangs, which the prototype does not do yet. The machine file is read directly, in its changed format (the unit inside the scale, `stops = [..]` for the fallback). The recorder is
still open: the user wants to keep the option of using it for simulated devices of new hardware, so it is not made smaller or removed.

**The user on the lights' homing (2026-12-30):** "The light homing currently takes most of the time in the upwards travel, calculate the optimal settings for a homing travel starting at a maximum of 40mm".
From the recording of 14:00:48 UTC, homing from 0: after the sensor switched on, `Light1` turned 1.50 mm and `Light2` 0.65 mm below the height where it switches off again; 0.25 mm of each is braking, the
rest is what the sensor switches off later than on. All of it is travelled up at `zero_speed_um_s`, 0.1 mm/s: 15.1 s and 6.5 s. The new reference was at most 18 um from the one before for `Light1`, 1 um for
`Light2`. Calculated for `Light1` from 40 mm (the model gives the measured times within 0.3 s): 23.6 s at 0.1 mm/s, 11.6 s at 0.5, 10.1 s at 1, 9.4 s at 2, 9.0 s at 5. Proposed: `zero_speed_um_s` 2000, the other two as they are:
5 mm/s is the highest search speed known to work (10 stalls), and twice the acceleration gains 0.2 s. The drive handles its data every millisecond, so 2 mm/s adds about 2 um. Not tried on the machine.

**The user on the recorder (2026-12-30, through the session that wrote the simplifications report):** decided. The recording of the drives and its replay stay, as a third pull request on top of the
0.0.5 interface and the new interface. The recording of the ring and its `compare` go once the simulated and the real ring need no more comparing, so not before the machine tests are done. The idea
"Small recorder, diff compares" is not merged.

**The user (2026-12-30):** "On the HMI, the stop button is the middle button, it's kind of annoying that it is in a different order." The schematic drew Start, Reset, Stop; it is Start, Stop, Reset now, as the
signals are numbered.

**The new end of the sled's homing on the machine (2026-12-30, 14:56 to 15:01 UTC; the user: "Yes, go ahead, I'll do the safety reset"):** 143 homings, each followed by a move, and every move was
taken. The bit stayed high after 9 of them; each time it went low in homing mode and stayed low at the second change of the mode. With the homing test: 23 of 399 homings left it high. The
recording (`drives-1798642431001`) replays on the draft with 0 differences.

**The lights homed upwards at 2 mm/s, same run:** from 40 mm in 9.4 s, as calculated; from 3 mm in 2.0 to 2.1 s. 24 homings, all without a fault. Each reference was within about 20 um of the one before.
It cannot be read finer: the drive tells a new position every 40 ms, in which a light goes 80 um. The number was set in the machine's own file only; 0.0.5's `light-lift.toml`, from which the draft takes
it, still says 0.1 mm/s.

**The user (2026-12-30), on the field `simulated`:** "I suppose it's alright, but I'd like to be consulted about such additions to the interface, it does make the interface larger after all." Then: "Also
extend that to changes in the port; gRPC and the port are the two most well defined interfaces, I'd like to have good oversight on them." So every change to `machine.proto` or `ethercat-port` is put to
the user before it is built, also where an approved simplification needs one.

**The user on the two interfaces (2026-12-30), idea by idea of the simplifications' table:**
- On speed and torque commands, a drive losing its supply and the safety circuit opening in a move, which no recording covers: "None of these have ever been tested, also not on the 0.0.5 drivers,
  so this isn't a blocking issue for the combined driver."
- "Machine file read directly": "Acceptable."
- On `wait_at_most`: "I don't know what this does, and I don't know if I accepted it in the first place." They were not asked: it was built on 2026-12-29 for a finding of the draft's review.
- Asked to be shown or explained before deciding: "Refusals and states carry their own words", "Conditions and codes as numbers with names", what a record is in "One record per target", the conversion
  of the one axis state machine.
- "Make the overview.", of every change in the two since the interface was accepted: [`interface-changes.md`](interface-changes.md).
- "I think the speed change of the lights would come in a separate PR after the refactor PRs."

**The shared axis driver merged into the draft (2026-12-30).** The patch of the session that wrote the simplifications, checked in a copy first. Its suite: 1157 passed. Both recordings of the
machine: every command gets the same answer, the lights are sent the same, the sled the same in the same order with 286 of 881 changes one period earlier. Deliberate faults in the new code showed that
rules had lost their only test with the old drivers' own tests: 14 of the first 28 were not found, among them the numbers of the homing methods, a stop the drive does not take, and a homing error left from the
run before. Tests are added for them, and for five more found the same way, such as that a move ends only within its window. Of 38 faults 37 are found now; the
last changes nothing but how long a homing error in the first period takes to show.
The test of a loss of control that failed now and then waits until every command has its outcome. `machine.proto` and `ethercat-port` are not changed.
Suite of the draft: 1175 passed, 0 failed, 4 ignored.
**Changed for clients:** the sled no longer has the condition `halt_unconfirmed`, raised when a stop had not ended after 1 s. Now, as on the lights, a stop after which the axis does not get slower for
1 s raises `command_not_taken`, and the axis has to be homed again.

**The user on the changes the simplifications make in the two interfaces (2026-12-30):**
- "Refusals and states carry their own words": the advice was to take the single `Outcome` and `DeviceReply` and to keep the enums. "Accepted."
- "Conditions and codes as numbers with names": "Accepted."
- `wait_at_most` out of the port, the front end times that wait itself: "Accepted."
- One record per target, with `TargetInfo::new` left out of the port: "Accepted, but put the function in the port if the TargetInfo definition would get smeared out otherwise." It would: the server's code writes
  the whole struct in nine places, six of them in the realtime crate, so the function goes in the port.
- On the conversion of an axis's refusal to a `Reason`: "This seems like a single line of `thiserror`: `#[from]`". It is, once both enums are `thiserror` errors with a sentence per value; today neither is.
- "One kind of number": "accepted, as long as the integer precision is respected for device counts in all cases". A decimal holds every 32-bit whole number exactly. The copy does not meet the condition yet: it rounds 40.5
  silently for a target that takes whole numbers, and it casts a fault code above 2147483647 to a negative number.
- Which of N1 to N12 in [`interface-changes.md`](interface-changes.md) are rejected: not answered yet, but for N4.

**The ILR1040 on the machine (2026-12-30; the user: "Can the new ILR driver be tested on the machine?").** Read through the running server, without a restart: the terminal's input objects 0x6000, 0x6010 and 0x6020,
40 samples per port, all three sensors with something in range.
- The two models set a port up the same and differ in the decoding alone, so `ILR1040-smart-sensor-profile` can be judged on bytes read this way. Its decoding ran over the 120 samples in a copy.
- The last octets were `fd 0c`, `fd 0c`, `fd 08`: the scale octet is -3, the switching signals are low, the quality is 3, 3 and 2. The manual's page 5 says the same ([review](split-architecture.review.md)).
- The running model reads 1718, 1464 and 1694, the new one 1.718, 1.464 and 1.694 on the same samples.
- The new model has no `quality`, which 0.0.5's `GetDistance` answers with. On PolyMX it cannot replace the present one as it is.
- The terminal's 0x9000 block gives vendor 1062 and device 8019003 for all three sensors, the numbers in the draft; the manual's 1/1121043 are not those of the fitted sensors.
- Then the user held an object under each sensor ("I can go put a reflective object under the sensor, just start a watch for it."), every change of the bytes recorded
  ([recording](machine-test-2026-12-30-second-test/distance-sensors-covered.txt): time, port, octets, port status):
  - Both models decode the same distance from every sample, and none from the 24 without one.
  - 23 times "no measurement data" (`7ffffffc`), on all three sensors, at the object's edge.
  - "Too near" (`80000008`) once, on port 2, for 2.2 s after 13, 12, 11 and 10 mm: the new model raises `below_range`, the present one gives no distance and no reason.
  - Five times, for 34 to 71 ms, a distance beyond anything under the sensor: 1605, 1833 and 1849 on port 1 with 1464 behind the object, 2443 on port 0, 2639 on port 2. Four had quality 0, the 1833 had quality 2.
  - Not seen: "too far", and a sensor unplugged.

**The user on the interfaces, second part (2026-12-30):** "Outcome accepted, and make one ILR1040 driver in millimeters. I will not pull the plug, the hardware is considered fixed and will not change for now."
- The messages of the single `Outcome`, with `Rejection.explanation` and `Rejection.command`: "This seems right for now."
- A sentence per refusal in the port, so that `#[from]` works: "yes".
- "N3 is rejected, it's unnecessary and adds bloat."
- N7: ""a loss shorter than a reader's interval goes unseen" any client can set a zero interval, so not a reason. Can the two be unified? Maybe the watch function should go back to being two separate functions so
  that this misunderstanding cannot happen again. Or make a good doc comment." The reader meant was the log's own task, which looks at the published state now and then instead of following the target.
  The overview was wrong too: the 0.0.5 layer follows `bus.in_control` at every change and does not use `State.control_loss`. Proposed, not decided: `bus.in_control` becomes a number with names, 0 for in
  control and else the cause, and `State.control_loss` goes. One `Follow` with a better comment, as it was joined at the user's request of 2026-12-23.
- N10: "explain". Found on the way: the lists exist because the port's enums are `#[non_exhaustive]`, which keeps the compiler from telling a forgotten conversion. Proposed, not decided: without that attribute the
  compiler finds it, and the lists go.
- "The rest is accepted as suggested including the N9 move."
- One ILR1040 driver: "Do it. Is that an extension over the generic driver?" It is: the generic profile driver, with the quality and millimeters added.
- Through the session on the abstractions: "No hardware changes will be made, including unplugging. The current hardware is considered frozen."

**0.0.5's own Python client against the new server on the machine (2026-12-30, 16:25 UTC, safety circuit open, reading only).** The client of `deploy/test-machine`, from the development PC: 68 signals, the
distances, sled, lift, safety blocks and stop, bus status, the diagnostics of all 12 devices and six streams answer. `faults()` is refused, as the new server keeps no history of faults. No commands were given.
The bus in the 2.5 h since the start: 0 failed exchanges, 0 overruns, the longest cycle 104 us of 10 ms in the last second.

**The third machine test goes to the session on the abstractions (the user, 2026-12-30):** "Run the tests in this session, I will continue working on the interface in the main session." Through that session also: "Yes,
replace the running server with the new version. Do all tests, the freeze is only for the machine." and "The safety circuit can be opened by disabling SafetyEthercatSafe". Handed over with the state, the
package with the shared axis driver and the [scripts](machine-test-2026-12-30-third-test/steps/), tried on the simulated machine but for killing the server and switching a supply.
**Custom conversions (the user, through the session that wrote the simplifications):** "the light bars may need a calibration curve and a mapping for 0->100%, 1000->35%". That session builds them on top of "One kind of
number", before "Machine file read directly", so that the scale's keys in the file change once. "A level is inverted or not" is not merged.

**Merged into the draft (2026-12-30): "A call has an answer, a follow has readings" and "One record per target".** Ported by an agent, checked by Claude: suite 1189 passed, 0 failed, 4 ignored; `machine.proto` the same,
the port without `wait_at_most` and `Waited` and with `TargetInfo::new`. Of 68 deliberate faults 67 are found, some by 16 new tests; the last has no effect that can be seen. Kept where the prototypes dropped it: a
group that names an abstraction is refused, an abstraction's stop after a rejection goes ahead of waiting commands, the driver's own limits hold after a conversion. Changed for clients: a command that an abstraction
turns into no commands is answered at once. Not run on a real ring.

**Third machine test (2026-12-30, 16:37 to 16:55 UTC, run by the session on the abstractions with the user at the machine; [results](machine-test-2026-12-30-third-test/results.md)).** The shared axis driver moved the
machine for the first time; tests 1, 3, 4 and 5 passed.
- Not run, the flipper's stretch: "The current flipper limits are good, I tested them." Not possible, a drive's supply off and on: "I don't think I can disable the drive's supply without unplugging cables."
- The recording of the drives (89 749 periods, with the safety circuit opened in a move) replays with the present draft without a difference.
- Read from it: the 62 first moves after a homing went from 0, outside the drive's limits of 5 to 1206 mm, to inside them; all were taken, and the drive's warning bit was never set. So the remark in the deploy README to set
  the limit to 0 is gone.
- While the circuit was open the sled's drive got Disable Voltage; after the safety reset it came up on the first `Enable`.
- The way back to 0.0.5 in the deploy README, the drive's supply off and on, is not possible. In its place: 0x2400 to 0 over the panel before the new server stops, done on the way back at 17:05 UTC (it read 3, then 0;
  0.0.5 came up at the first start). If it is forgotten, the drive holds 0.0.5 to the
  limits 0.0.5 itself writes at its start (0x607D, 0 to 1207 mm), which its own check refuses moves outside of.

**Merged into the draft (2026-12-30): one ILR1040 driver.** Built by an agent, read and checked by Claude: suite 1190 passed, 0 failed, 4 ignored; every deliberate fault found; all 4841 recorded samples decode as the
manual lays them out. For clients of PolyMX's machine `Distance<n>` keeps its number and now states the unit `mm`; new are `Distance<n>.SSC.1`, `.SSC.2`, `.below_range` and `.above_range`. 0.0.5's `GetDistance` answers as
before. The settings written to the terminal at the start are the same.

**0.0.5 back on the machine, and the bench run repeated (2026-12-30, by the session on the abstractions).** 0.0.5 runs on the machine since 17:05 UTC, with the user's yes. The recording of the second start replays with the
present draft without a difference. On the bench control came back after each of five failures of the supply or the cable, with a set-up only where the supply was off; a late frame, caused by pausing the process, ended the
process, and the next start was in control 0.8 s later ([RESULTS.md](split-architecture.draft/crates/polymx-demos/RESULTS.md)).

**Merged into the draft (2026-12-30): each simulated drive answers the recorded start-up as the machine's drive did.** The user's second condition for the shared object dictionary of the simulated drives, built by the session on
the simplifications. The test found one difference: the sled's drive refuses a write to 0x1C33:01 as read-only, the simulated one took it; it refuses it now, so a simulated start logs that warning as the machine does. Suite 1192
passed, 0 failed, 4 ignored; without the repair the test fails.

**Merged into the draft (2026-12-30): the accepted changes of the two interfaces.** One `Outcome` and `Rejection` as shown to the user, `DeviceReply`, `REASON_QUEUE_FULL`, N3 out, a sentence per refusal in the port, N9's three
functions in `ethercat-server`, `Follow`'s comment. Built by an agent, read and checked by Claude: suite 1205 passed, 0 failed, 4 ignored; the Python client's 15 tests pass; every one of 29 deliberate faults found, seven of them by new
tests. Changed by Claude: the sentence for an open safety circuit no longer names an E-stop, since the port knows no such thing and on PolyMX `SafetyEthercatSafe` opens the circuit too; `Follow`'s comment names the one case in
which a change is lost, a server that falls behind its own cycle. 0.0.5's clients keep every status code and get the port's sentences as text; no client in the PolyMX repositories reads the text, but for one test
(`client/tests/test_sled_fault_reset.py`), which did not match before either. Open: the interface's version is still 0.1.0, so a client built before this passes the check and misreads the answers.

**Order of the next merges, corrected (2026-12-30):** "One kind of number" first, then "Conditions and codes as numbers with names", since the second is built on the first. The first is being ported by an agent, with the user's
condition: a target that takes whole numbers refuses 40.5, and a fault code above 2147483647 keeps its value.

**Merged into the draft (2026-12-30): `move_profile` as a sequence.** Decided by the user ("Maybe" section: take it, before the review), built by the session on the simplifications, checked by Claude: suite 1210 passed, 0 failed, 4
ignored; on a simulated sled moves with two changes, both ways and with a hold, went as stated. One difference, seen by the user: after a hold an axis that braked past several changes goes on at the last one, where it could
be stopped with `failed`. Found while checking: two of the patch's nine deliberate faults went unnoticed, and so did three more; the draft's test for two changes passed in one period had the axis pass them in two. Now 21 of 21 are found.
Left out: the patch's test of a rule the draft already tests, and a check of `count` that had no effect. The recordings of the machine can't tell anything about it: they hold the commands to the drives, not the
function block. So a slow move with changes on the machine is open.
**The rest of "Maybe" (the user, through that session):** take the one log task for dropped changes and missed deadlines, and the stock server that runs any machine file, "now and not later"; drop the polling mailbox thread, whole periods in the port,
a scale attached by name, and the display group in the port.

**The user on the last open points of the interfaces (2026-12-30):** on the log line for 0.0.5's commands "Is that generic?"; "N7: yes"; "N10: use a library for enum iterators?". Claude's answers, not decided yet: the line as
proposed is not generic, and the front end can write it for every interface; `strum` is in use for the six enums without data, and its iterator fills the data of the other four with default values.

**Merged into the draft (2026-12-30): three patches approved by the user, from the session on the simplifications.** The simulated ECOMODUL shows homing mode for 80 ms after another mode is asked for, as the machine's did for 40 to 80;
five tests of drivers; `roxmltree` for the panel's drawing and EtherCrab's own commands for registers. Suite 1216 passed, 0 failed, 4 ignored; the new lights test fails with the fault it guards against. On the bench registers of
1, 2, 4 and 8 bytes read and write as with the version before; any other length up to a frame works now too, where it was refused, and `machine.proto` still says "1, 2, 4 or 8".

**The user (2026-12-30):** on the enums whose values carry data "Can `proptest` cover any value of an enum?"; on N7's change in the port "Show the change"; "let the front end log every command": "yes"; on the code names made at the start and
the register comment "Remind me". Tried by Claude, on enums as the port's: in 200 runs of 256 cases each, `proptest-derive` gave every command and every reason in each run, and all twelve refusals inside a reason in 48 of them.

**Merged into the draft (2026-12-30): one kind of number, and one `limit` method.** The numbers built by an agent, read and checked by Claude: every whole number of 32 bits, with a sign or without, reaches the device and comes back
exactly, also through gRPC, the panel and the Python client; 40.5 is refused where whole numbers are taken; fault codes above 2147483647 reach 0.0.5's clients too, which dropped them. `limit` by the session on the simplifications.
Suite 1243 passed, 0 failed, 4 ignored; Python client 22 passed; both recordings of the third machine test replay without a difference; moves with speed changes, a hold, homing and the lights went as before on the simulated machine.

**The user on `proptest` (2026-12-30):** "Is there a library like `proptest` that can do exhaustive checks on all members? I quite like the minification that `proptest` offers for example, and pretty much all enums could use the
exhaustive testing facility." and "It also has regression tests, so rare extra cases are reproduced reliably." Tried by Claude: `bolero` has an exhaustive mode, not for enums with decimals, and kept no file of a failing case.
`proptest` with 2000 cases gave every nested refusal in 100 of 100 runs, in 0.12 s each. Proposed, not decided: `proptest` with that many cases, its regression files committed, and the compiler to find forgotten values.

**The user (2026-12-30):** on N7's change in the port, as shown (`codes: Vec<(u32, String)>`, `State.control_loss` and `ControlLoss` gone, the number `bus.control_loss` in place of the level `bus.in_control`): "Accepted."; on the name and
the register comments: "yes". Not answered yet: `#[non_exhaustive]` with `proptest`, and the sentence for 40.5 to a target of whole numbers. The register comments are changed in the draft.

**The user (2026-12-30):** "What about 64 bit numbers? Do any ethercat devices have those?" Yes: time stamps of the distributed clocks (EL1252) and encoder positions of up to 64 bits (EL5042), by Beckhoff's documents. None of
PolyMX's devices has one in use. Noted in `server-architecture.unsettled.md`, section 5; nothing built.

**The user on kinds of numbers (2026-12-30):** "I would have three kinds of numbers, integers, floats, and booleans". It changes "One kind of number", merged the same day. Claude's advice: do it, with integers of 64 bits; the change of the
two interfaces is put to the user first.

**Merged into the draft (2026-12-30): one conversion for levels and numbers.** Built by the session on the simplifications, read and checked by Claude. On PolyMX's machine the light bars are set as a brightness, 35 to 100 %; 0.0.5's interface
keeps its per-mille. Suite 1253 passed, 0 failed, 4 ignored; on the simulated machine the light bars read back what was set and refuse 34.9 and 100.1, and homing, a hold and moves went as before. Not seen on the machine.

**Merged into the draft (2026-12-30): two more.** An `Enable` during a move no longer drops the speed changes ahead: found and fixed by the session on the simplifications, merged by Claude without asking, as a fault that touches neither interface.
The front end logs every call that gives commands, 0.0.5's included: built by an agent, read and checked by Claude. Suite 1264 passed, 0 failed, 4 ignored. Not decided: a line also for a call of 0.0.5 that is refused before its commands are given.

**Merged into the draft (2026-12-30): N7, and codes as numbers with names.** Built by an agent, read and checked by Claude; the port and `machine.proto` changed as the user had accepted, and no further. Suite 1266 passed, 0 failed, 4 ignored; Python client 23
passed; both recordings of the third machine test replay without a difference. Claude took the duration out of the log line "control is back": it said 10 ms for a server held up for 400. Not put to the user before: that the log no longer says how long.

**The draft is formatted with `cargo fmt` (2026-12-31).** The user: "Is cargo fmt being used?" (it was not, and 0.0.5's checks don't run it either), then on Claude's choice by the number of lines: "Formatting does not give less code to read, consider what makes
code easy to read. Format it 120 wide with small heuristics." Settings in `split-architecture.draft/rustfmt.toml`. Only layout and order changed; suite 1266 passed, 0 failed, 4 ignored. Proposed by Claude, not decided: `cargo fmt --check` in the checks of the pull requests.

**The user (2026-12-31):** on the three faults and the three kinds of values: "Yes, fix the three faults first, then build #2." On the port's enums: "I'm still unsure about removing `#[non_exhaustive]`, as that would break older machines on updates to the port. Would that be
bad, or would it actually be positive?" Claude's answer, not decided: no running machine and no client notices it; the build of a machine's repository can break where it raises the core's version and lists every value without a `_ =>`, and the compiler then names each place. The
price is that a new value is a breaking release of the port. Advice: out, but for `Event`.

**Three faults repaired in the draft (2026-12-31),** each with a test that failed before. `move_end` of an axis its drive braked by itself is none (the panel and clients count a distance from it; the drives in use take no move by a distance themselves). A homing the drive does
not start is given up after 1 s: it shows Target Reached all the time, which both drives lowered within 7 periods in all 543 homings recorded on the machine. The two loops of 0.0.5's interface that end sessions and count safety stops go on after they fell behind, and take it
that a loss or a stop was among what they missed. Suite 1271 passed, 0 failed, 4 ignored; the five recordings of the machine's drives replay with the same output as before. No change of the port or of `machine.proto`; a driver has one call more, `DeviceIo::drop_move_end`.

**The user, through the session on the simplifications (2026-12-31):** "Yes, rebuild the axis tests with both once that's merged. Also try the state machine crate." That session does it after the merge of the three kinds of values, in the tests of `ethercat-devices-axis` and `ethercat-testkit`, with `rstest`, and `proptest-state-machine`
if it reads better. The user looks at the result before it is merged.

**The user on N10 (2026-12-31):** "Yes, remove `#[non_exhaustive]` except on `Event`. Look at the simplification session's test simplification draft, it might cover this test case differently." It does: its test compares the name of each value with its name in `machine.proto` and finds 9 of 9 wrong translations; the
draft's finds none, since it only looks for "unspecified". Claude's advice, not decided: take that test, drop the proposal of `proptest` with 2000 cases (it supplies values, not the check, and a name does not depend on what a value carries), and take `Value::ONE_OF_EACH` out of the port, which the compiler replaces.
The lists of commands, reasons and causes stay, because the test goes through them. To add: the directions of a move, of which only one is tested.

**The user on the lists and the test (2026-12-31):** "Are the lists actually handwritten? I thought a crate generates them. Don't replace it yet, the other session will present all tests when it's done. You can suggest the improvement." `strum` generates the lists of the five enums without data (`ALL`); of the four with data (`ONE_OF_EACH`) it gives only
the length. Tried: `strum::EnumIter` makes the list of `NotReached`, whose only data is a number; `AxisCommand` it refuses, being generic, and `Reason` needs a default refusal and a default cause. The suggestions went to the session on the simplifications.

**Merged into the draft (2026-12-31): three kinds of values, and no `#[non_exhaustive]` but on `Event`.** The kinds built by an agent, read and checked by Claude; the port and `machine.proto` changed as shown to the user on 2026-12-30, and no further. Suite 1282 passed, 0 failed, 4 ignored, after each of the two; Python client 23 passed; both
recordings of the third machine test replay without a difference; the simulated server and the panel run it. What it changes for a user: a machine file says `boolean`, `integer` or `float` for a virtual signal, and the old words are refused; an integer refuses every float, `40.0` included; the bus's counters no longer stop at 2147483647, but 0.0.5's
interface shows at most that; a recording that holds a `digital` or `number` no longer replays (those of the drives hold none).

**The user on the recorder (2026-12-31):** "It may be better to put the recorder on the bus instead, as it is intended to improve the simulated drivers rather than the frontend." On the driver recording and its replay, kept until the axis driver is reviewed and tested on the machine: "The driver recording can go then." This replaces the decision of
2026-12-30, which kept the recording of the drives and dropped the one of the ring. Asked whether the simplifications' "Small recorder, `diff` compares" was evaluated: Claude read its code on 2026-12-31. Proposed, not decided: start from its bus wrapper, add the outputs, the period and writing to a file during use.

**Fault repaired in the draft (2026-12-31), found by the session on the simplifications with its new axis tests.** A homing given shortly after another could end as done, or as failed, by what a drive that answers late still shows of the one before it. The two bits of a homing now count only while the drive shows the mode of homings. Patch `split-architecture.evidence/homing-bits-only-in-homing-mode.patch`,
with a test that fails without it; read, checked and merged by Claude without asking, as a fault that touches neither interface. Suite 1283 passed, 0 failed, 4 ignored; both recordings of the third machine test replay without a difference. Not seen on a real drive.

**The user on the bus recorder (2026-12-31):** "Yes, build the bus recorder after the log task. Make sure it's a minimal design." Built from the bus wrapper of the simplifications' small recorder.

**Built in the draft (2026-12-31): the one log task and the bus recorder.** Neither changes the port or `machine.proto`. The recorder is a crate of its own, `ethercat-bus-recorder`, switched on with `--record-in <directory>`. The crate of the old recorder is now `ethercat-driver-recorder` and holds only the recording of the drives' drivers and its replay; gone with
the rest are a start that ends in PRE-OP without driving outputs, and `compare`, for which `diff` does. Suite 1266 passed, 0 failed, 4 ignored (fewer than before because the old recorder's tests went); both recordings of the third machine test replay without a difference. On the simulated PolyMX machine a homing of the sled and four moves gave a recording of
39 KB, with no line left out and no missed deadline. Not tried on a real ring. A program that feeds a recording to a simulated device and compares what it answers is not built.

**Merged into the draft (2026-12-31): 0.0.5's interface in a crate of its own, and the stock server.** The user: "Make both". The interface's files moved to `polymx-interface-0-0-5` with their tests, none lost and nothing changed in what clients see. The stock server is a `main` of about 40 lines with an example machine file; tested with that file and with PolyMX's of the first step without its light lift, which has a device of
every family. Suite 1268 passed, 0 failed, 4 ignored; both recordings of the third machine test replay without a difference; the simulated server runs the new build. No change of the port or of `machine.proto`. In the server's log the lines of 0.0.5's interface now come from `polymx_interface_0_0_5`, which a filter in `RUST_LOG` has to name.
Asked whether the recording is compressed: no, plain text; the 39 KB of the trial would be 4.7 KB with `gzip`.

**Merged into the draft (2026-12-31): the rebuilt axis tests,** version 1, `rstest` with `proptest`, passed on by the session on the simplifications with the user's yes. Checked by Claude: suite 1250 passed, 0 failed, 4 ignored; four deliberate faults in `axis.rs` of its own choosing were each noticed, among them the one of the unit test that went.

**The user on the recorder and the stock server (2026-12-31):** "I'd like to have a small stream compression adapter so I can leave it running for longer amounts of time with more happening. I suppose the stock server would also become a template for future machines." The recording is now compressed as it is written (`ring-<time>.txt.gz`).

**Merged into the draft (2026-12-31), with the user's yes through the session on the simplifications:** the names of what happens to a command (`send-queue-accept-ignore.patch`, with every change of the port seen by the user; `machine.proto` comments only), and the removal of `drop_abandoned_end` (`end-of-a-move-forgotten-once.patch`). Claude read the changes of the port and
the removal, and corrected the driver interface's text, which still said the cycle does this. Suite 1251 passed, 0 failed, 4 ignored; Python client 23 passed; both recordings of the third machine test replay without a difference; the simulated server runs it. The user also accepted the other "Do" rows of the tests and tests for three gaps in the drivers' tests; those come as patches per group.

**Built in the draft (2026-12-31): the machine file read directly.** The user: "Continue with reading the machine file directly. Can the old recordings be ported to the new format?" The loader went from 910 to 733 lines. In the port only what was approved: `Quantity` and `Limits` readable from a file, with the feature `machine-file`. An existing machine file needs its `unit` moved into `scale`, and its fallback block's `outputs` and `axes` written as `set`, `hold` and `stop`.
Suite 1248 passed, 0 failed, 4 ignored; Python client 23 passed; all five recordings of the drives replay exactly as with the build before; the simulated server runs it.

**The old recordings in the new format (2026-12-31):** the five recordings of the drives of 2026-12-30 now stand beside their originals as `ring-<name>.txt.gz` with a machine file in the present format, made by `drive-recordings-to-ring.py`. Checked by building every image of every period from them again: all equal to the originals. They hold only the two drives, and not the ring's state changes, the identities, the outcome of the exchanges or the commands to the drivers; the originals stay for those.

**Merged into the draft (2026-12-31): the four patches with tests for the three driver gaps and the other "Do" rows,** accepted by the user before. Claude read the changes outside the tests; the port and `machine.proto` did not change. Suite 1156 passed, 0 failed, 4 ignored; Python client 23 passed; the recordings of the third machine test replay without a difference, and those of the second with as many as before; the simulated server runs it. The iX7NH now refuses a homing on a switch that is not wired.

**The user (2026-12-31):** "Continue with the rest of the approved list. I think a good test for the usability of the whole would be to give an agent the draft and tell it to make the polymx machine, without it having access to the existing implemented version." Under way at the same time, each on a copy: the smaller core ones with the inherited priority; one CoE module, one simulated CiA 402 drive and the shared object dictionary; the panel passing gRPC on as JSON. After them the narrower driver interface, since it touches the same files.
The usability test: after the list, because some of it changes what a machine's author writes. The agent gets the draft without the PolyMX crates, demos and examples, and a description of the machine: its devices, wiring, mechanics and required behavior.

**The user on what comes after these three (2026-12-31):** "All are accepted, do them when possible if that was not already the plan." So also: the narrower driver interface, the demos on the normal server, several axes as one in the machine file, a device as a table (with its condition of 2026-12-30), no translation of 0.0.5's configuration, and the places in process data of the EK1960. A change of the port or of `machine.proto` that one of them needs is still put to the user first.

**The user's decisions (2026-12-31),** on the list of what is left before the pull requests:
- The driver of the sled's drive writes 1 to 0x2110: "yes".
- An emergency message that arrives during an object read: "I believe this one was not realistic to hit in practice, so just wait for an ethercrab fix."
- The log also tells the safety logic's fault bits: "yes". `cargo fmt --check` in CI: "yes".
- The version of `machine.proto`: "0.1.0 is already a version bump in the PR, so no second bump is needed."
- The stretch where the sled is partly under the flipper: "This was already verified, the current limits are good."
- "One more thing I thought of is adding proper logging everywhere where it might potentially be useful."

**Merged into the draft (2026-12-31): the smaller core ideas.** Threads inherit the cycle's priority, and the start asks async-io's thread itself for its priority instead of reading `/proc`; `Control` and `Timing` are types; a command in a guard is read with its own type (`commanded_by`, provisional name); the start and the running server reach the devices in one way. Control of the machine compared between old and new over 120 random histories of the simulated PolyMX machine: identical. Not tried on a real ring: the bench was not connected.

**The user on the log of inputs (2026-12-31),** about a key in the machine file by which any machine can have an input's changes logged: "Couldn't this just be a debug flag in the environment filter?" Yes: every input's changes are logged at `debug` within its device's span, without a key. PolyMX's `compose.yaml` turns them on for the safety controller, since a stop's cause has to be in the log before anybody looks for it.

**Merged into the draft (2026-12-31): the machine file by hand and the combined axis.** Parsed, the hand-written file equals the translated one but for the order of the signals, so the targets' numbers changed. The first step's file had the sled in micrometers where 0.0.5's interface passes millimeters on; corrected, and the interface now refuses an axis in another unit.

**Merged into the draft (2026-12-31): the panel on JSON.** Also fixed: bytes typed for an object write that are no bytes, such as `1G`, were written as `01`; they are refused now.

**The user (2026-12-31):** "Mildly crazy idea: can replay files be watched through the simulated server debug panel?" Answered: yes for what the devices report; outputs, an axis's moving and homing, and function blocks would show what the replaying server commands and not what was commanded then. A first version without those was suggested for after the approved list; it waits for the user's answer.

**Merged into the draft (2026-12-31): one CoE module, one simulated CiA 402 axis, one object dictionary for the simulated devices.** What the drivers send is the same as before in 300 random histories per drive, and both recordings of the third machine test replay with 0 differences. After it the write of 1 to 0x2110 was added, which is the one difference those replays give now.

**Merged into the draft (2026-12-31): the simplifications session's first test patch,** with the tests that describe what stops the start and the times of the cycle.

**Built (2026-12-31): the log lines** the user asked for ("adding proper logging everywhere where it might potentially be useful"), in every crate but the drivers', which are being changed at the same time. Tried on the simulated ring only.

**Done (2026-12-31): the demos on the normal server,** by the abstractions session. The code they had of their own for starting a server is gone.

**Merged into the draft (2026-12-31): the narrower driver interface, and a device as a table.** Old and new compared over random histories of the terminals, the IO-Link master with random profile sensors and both drives: every byte, reading and outcome the same. The table pays off for sensors and for the first analog input; a digital terminal was one line and still is. The EK1960 was not compared, only its own tests ran. Every write of a set-up is logged at `debug`, in one place for all drivers.

**Started (2026-12-31): the usability test.** The agent gets the draft without the PolyMX crates, the demos, the driver recorder and every text that names the machine, and a description of the machine in words, with the wiring by the numbers printed on the terminals. The EK1960's places wait for the bench and don't change what a machine's author writes.

**Result of the usability test (2026-12-31).** The agent made the whole machine as a file for the stock server, without code. 48 of our 49 machine tests pass on that file. The one that fails does so because the agent also lets `Supervision` switch off `SledFlipperProtection.bypass` when the clients are gone, which our file does not. Beside that only the machine's name, display headings and another way to write the lights' scale differ. It read about 25 source files to get there: no document lists the keys of the machine file. Found on the way: a light whose power goes off by itself during a move still counts as referenced, though it has no encoder. Report: `usability-test-2026-12-31/result/REPORT.md`.

**The user on the usability test (2026-12-31):** "Yes to the light homing and the reference. The light homing should be a generic rule." "The bypass is there explicitly so the protection can be turned off easily if it gets in the way, don't enable it automatically." "Did the agent not have to write code for the flipper/sled protection? Where is the code now?" Answered: no, `collision_protection` is a block type every machine has. "Did it also make an SVG for the debug panel?" Answered: no, its task did not ask for one. "Make the recordings replay but keep it separate, I might not want it after all. Maybe it could become an addon crate with both the bus/port recorder and replay."

**Built (2026-12-31): the generic homing rule.** The shared test of every drive was widened first and failed on both. It then found a case the first version missed: the iX7NH still shows itself on for a while after an open safety circuit took its torque, so an open circuit during a move counts as lost power too. 0.0.5 has the fault for the lights.

**Built (2026-12-31): the messages of `--check` and a complete example.** The example has every type of function block and a device of every family; the stock server's tests run on it and no longer on PolyMX's file.

**Tried (2026-12-31), not merged: the reference of the machine file.** The library `schemars` reads the keys, their choices and their comments from the types the file is read into, so nothing is written twice; a small program in the stock server's crate prints them as Markdown. Weighed against a page by hand (a second copy) and a derive of our own (more code than the library's use). It makes a misspelled key's message list every key there is. Price: the library in the server's build, and a few places where a number's type has to be written out. It needs the derive on three types of the port, so it waits for the user.

**Merged into the draft (2026-12-31): `ethercat-playback`.** Over 121 jumps in a recording of the simulated machine, 28,314 readings equalled in value and age what a client of the live server had read. About 8 MB an hour standing still, 17 MB with the axes moving. A value that is no longer fresh is only told to a client that asks, so the recorder asks every 100 ms. Not tried: a real ring, a 1 ms cycle, a recording of hours.

**The user on the reference (2026-12-31):** "The keys of the devices run through the function block description." Changed: a model's keys stand under the device's and the signal's table, a type's under the function block's. On the derive in the port: "yes". Merged into the draft.

**The user (2026-12-31):** "Does the playback include the real responses from the devices?" Answered: what the server made of them, as clients see it; the raw answers are in the ring recording.

**The user (2026-12-31), on the two recorders running at the same time:** "How would that work?" "If possible the port recorder and bus recorder would become one crate, that has an option to replay the two together." "`collision_protection` and `combined_axis` are really specific to polymx. `move_profile` is an edge case, but it can stay." "The instructions for setting up a machine should include the SVG format." "Continue with what is left before the PRs"

**Built (2026-12-31), in the draft:** all four. A usability test with today's draft would need code for the light lift and for the protection, which the one of this day did not.

**The review of 2026-12-27 gone through again (2026-12-31, by reading).** Most is fixed. Open with the drives: what the iX7NH's bits 7 and 11 and the ECOMODUL's bits 13, 11 and 7 say during a move, since a move the drive stops itself stays `Moving`; bits 12 and 15 after a homing is released; ECOMODUL speeds in steps of 1024 that read as zero. Kept for the step of the devices' own stored settings: iX7NH 0x2005, 0x609A, 0x2004, 0x6091, 0x607F, 0x6068; ECOMODUL 0x6007, 0x2171 to 0x2173, 0x607C, 0x607E, 0x6067, 0x6068, 0x2699, 0x6085, 0x607F; the EL4002's stored values. Small, not fixed: a `fallback` can switch on both members of an interlock; no limit on how many targets one read or follow names. The advisories: `serde_json` is updated; `heapless` 0.8 stays, since EtherCrab needs it.

**The user (2027-01-01):** "Yes, merge the iX7NH repair and ignore the heapless advisories. Playback stays, but only if it (port+bus, recording/playback) can be a single unified system. With the documentation updates and the polrymx specific code removed from the generic sever, run the usability test again."

**Done (2027-01-01):** the repair of a `Stop` right behind a `Move` or `Home`; the patch also held a second one, for an iX7NH whose safety circuit opens while it is switching on, which was not asked about and is left out. The advisories are ignored in the draft's `deny.toml`. One file per recording, written by the server; the recording client and its binary format are gone. Suite 1215 passed, 0 failed, 2 ignored.

**Result of the second usability test (2027-01-01).** The framework without PolyMX's code; the task now also asked for the drawing and a protection that a person can switch off. The agent made the machine file, the drawing and a server crate with 430 lines of code: the light lift 237, the protection of the flipper 61, a simulated flipper 84, `main` and the library 48. 17 of our 18 machine tests pass on it, with the names of its own block and keys put in; our tests of the lift and the drawing don't fit its code and were not run. The one that fails gives it wrong files: it accepts a stretch with its ends swapped, which protects nothing, and a `move_profile` after the protection. It read the keys from the generated reference and the example, and the code for how to write a block and an abstraction. It stayed inside its folder (checked in its tool calls). Report: `usability-test-2027-01-01/result/REPORT.md`.

**The user on the drawing's shapes (2027-01-01):** "I think this does cause a de-facto design language, which is good." A circle is an output and a square an input, as in `ethercat-stock-server/complete-example.svg`, which the agent of the usability test took it from. Nothing is changed for it: the example is what carries the convention.

**The user on the rest of the usability test (2027-01-01):** On swapped limits: "This should be generic for all limits." On a profile after the protection: "The protection for this should probably be removed to simplify the code, any competent programmer will know the protection should come after the movement." "Add some comments to the example SVG about shared design language, including the triangle for errors. Take a look at Cboost's design documents." "Do the rest."

**Done (2027-01-01):** all but the limits, which need a change in the port. An axis's text in a drawing is filled with the colour of its state, where the stylesheet stroked it. Of Cboost's documents only the brand guide of the style skill has a design language; it has nothing on machine drawings or states.
