# Device support growth: rounds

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
