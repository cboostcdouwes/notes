# Composition layer between the port and the gRPC part

Status (2026-12-15): proposed by Claude in a chat, from the user's question below. Nothing is decided and it has not
been through a design run. It belongs to `ethercat-server-split-architecture-proposal.md`, whose open question 15
points here; the proposal's design text is unchanged.

This note is the shared state for the chats that work on the split design. Facts that have a source elsewhere are
named by source, not repeated.

One writer per file (agreed between the chats, 2026-12-15):

- This note: the chat "Ethercat server higher-level abstractions". Other chats send it constraints on the layer.
- `device-support-growth.md` and `device-support-growth.rounds.md`: the device-seam research chat. Device-side
  points (A5, U3, the byte ring, the event queue, the stall) go there.
- The split proposal: each chat edits only the part of its own topic, re-reads the file right before editing, and
  tells the chat of this note what changed.

## Question

The user, 2026-12-14: "For the ethercat server proposal, the higher levels of abstraction (combining axes, light
curves/offset etc.) would be outside the core. How could they be implemented in the non-realtime part?"

Not confirmed as a problem statement.

## Proposal

A layer in the server process, between the realtime part and the gRPC part. The port has one owner (proposal Q5), so
the layer takes the realtime part's `Port` (below: the lower port) and hands a new `Port` (the upper port) to `serve`.
Neither part changes. The generic binary skips the layer.

```rust
let (port, cycle) = ethercat_realtime::start(machine, bus, rules, realtime)?;
let (port, layer) = compose::start(port, polymx_composites::all(&machine)?); // new, own thread
runtime.block_on(ethercat_grpc::serve(port, listen, stop));
```

- **Thread:** the layer's thread calls `updates.wait()` on the lower port and holds the `CycleEnd` of the upper one.
  The prototype's `ethercat_port::port()` constructor is public, so the port crate allows this as it is.
- **Description:** the upper port lists the layer's own targets. The real targets under them become read-only or are
  left out, or stay writable (open question 3).
- **Mailbox:** passed through to the front end unchanged. The layer uses it itself only if drivers move into it (A5).
- **Commands:** a command to a layer target becomes one or more commands on real targets. Their outcomes are merged
  into one.
- **Readings:** each update, the layer computes its targets' readings from the real ones.
- **Kinds:** a combined axis is of kind axis, so client code is the same as for a single axis (D7 of
  `device-support-growth.md`).

| Case | State | In the layer |
|---|---|---|
| Light curve | none | the light's uncurved target is replaced by one of the same name with the curve applied; `server/lib/src/curve.rs` as it is. Whether the uncurved value under it is counts or per-mille depends on where units are converted (open question 2) |
| Lift offset (`light-lift-offset.md`) | one number, in memory | a target whose reading is the layer's own value; a write changes it and submits nothing |
| Two ECOMODUL axes as one | the pending sub-commands | a move becomes two moves; state, fault and height merged as in `combined_state` of `server/src/light_lift_impl.rs` |

In 0.0.5 all three run in gRPC handler code, not in the cycle. What changes is that a handler can no longer call a
driver directly and get an immediate refusal.

## What it needs from outside itself

| Need | Recorded in | State |
|---|---|---|
| A set of writes taken in one period or not at all, for "both lights or neither" | `device-support-growth.md`: add-on U3, misfit 7. Split proposal: safety gap 1 in *Planned tests* | not built, no design |
| A kind for a server-held number (the offset) | the open child decision on kinds, `device-support-growth.md` *Related decisions* | open |
| Drivers for devices behind a terminal (IO-Link, serial) in this layer, with a byte channel in the port | `device-support-growth.md`: add-on A5 (the user's proposal, 2026-12-15); the byte ring and what happens when it is full are there and in its open question 15 | not judged |
| What a stalled non-realtime part triggers | `device-support-growth.md`: open question 15; proposal GA1 | open |

Without the set of writes, the layer can only stop the axis that accepted after the other's refusal arrives, as
`on_both_axes` in `server/src/light_lift_impl.rs` does today. Two commands are two queue entries: they can land in
different periods (`max_commands_per_period`), and one can be rejected after the other was admitted. The stop itself
is a command that goes through `admit`, so a rule can refuse it as well: stop-after-refusal is not guaranteed.
(Claude)

## Constraints on the layer

Collected from the other chats on 2026-12-15. None was put to the user.

- **Rules bind lower targets only.** A layer target is no rule's input and can't be forced by a rule or named by a
  held guard. (device-seam research; flipper interlock chat)
- **A set of writes has to be put to `admit` as a whole.** A held guard's `admit` can refuse one of a composite's two
  commands and admit the other. (flipper interlock chat)
- **Held-guard targets pass through one-to-one**, never merged or renamed: the gRPC part learns the holder from that
  one command's outcome. (flipper interlock chat)
- **The upper description and its fingerprint cover the layer's targets** (proposal R8). (flipper interlock chat)
- **What a rule binds must stay resolvable for a client.** A held guard that protects a composite names the real
  targets under it. The description lists each rule's bound target names (`RuleInfo::binds` in the prototype), a
  reading names the rule that forced it (`forced_by`), and a guard's apply condition is about the commanded state
  of real targets. With the real targets absent from the upper description, a client can resolve none of these.
  So either they stay visible, or the layer maps a rule's bound targets to the layer target. Bears on open
  question 3. (flipper interlock chat)
- **Period numbers and loss pass through unchanged.** `fresh_at` and event periods are the cycle's; the layer can
  skip periods and must not count its own wake-ups. `events_lost` is carried on: it counts dropped conditions in the
  proposal and the prototype, and dropped change events in the redraft, the only place those exist
  (`device-support-growth.redraft/`). The outcome of a composed command
  depends on two lower outcomes, each with a reserved slot. (device-seam research)
- **Periodic values go through `Watch`, edges through the event stream.** The user, 2026-12-15, in the debug panel
  chat: "Periodic information through gRPC is handled with the `Watch` structure, while change events or edges would
  go through the event stream, possibly with custom events provided by a user-specified guard." Recorded with the
  panel chat's proposals under open question 14 of `device-support-growth.md`. For the layer (the panel chat's
  proposal, not judged by the user): a rate or deadband per subscription belongs in the gRPC part, where per-client
  state lives; the layer runs once per process, so it would give every client the same rate. The layer coalesces
  only values it computes itself, such as the combined lift height. (debug panel chat, relayed by the device-seam
  research)
- **An edge on a value only the layer has is the layer's to detect, and late.** The cycle can't see such a value, so
  the event comes a period or more after the fact and an excursion of one period can be missed. An edge that must
  be seen in its period is a rule's condition on the real targets. (Claude, from the item above)
- **The layer never waits on the gRPC part or a client**, and it hides a stalled gRPC part from the cycle unless it
  passes the stall down, because the layer is what drains the lower port. (device-seam research, with its open
  question 15)
- **Layer targets need a group.** The debug panel places rows by a target's group, and no machine-file signal
  supplies one for a layer target. The prototype's `TargetInfo` has the field; the proposal's text doesn't. (debug
  panel chat)
- **A sensor decoded in the layer still needs a name the simulation can read.** The proposal's open question 14
  proposes to key the Gazebo bridge's table of signals to topics on the IO names in the machine file; that is not
  settled. The sensor's entry stays in the machine file in any
  case, because the master configures the port from the sensor's profile at start-up (`op_init` in
  `server/lib/src/drivers/el6224.rs`). (simulation chat; the answer is Claude's)
- **`SimBus` is not affected by the layer.** For a driver in the layer, "a simulated device per model, next to that
  model's driver" no longer holds: the simulated terminal includes what is behind its ports. (Claude, in the chat
  of this note; the simulation chat confirmed only that neither conflicts with the proposal's open question 14)

- **The layer's parameters stay in files that are edited on the machine and that a bus-less check covers.** The
  user, 2026-12-14, on `machine.toml`, `axis.toml` and `light-lift.toml`: "All three would potentially have to be
  edited on the machine, including wiring." In the release they are mounted read-only into the server, and the
  integration repo's `release.sh` runs the server's `--check-config` on them without a bus. So the curve, the lift
  values and which axes combine come from such a file, and a composite's binding has to run in that check. The
  quote is the user's; the conclusion for the layer is the release-integration chat's reading, not put to the user.
  (release-integration chat)
- **Ownership of the outputs under a layer target, if ownership returns.** 0.0.5 has sessions: an output abandoned
  by a lost session must be reclaimed by a write or an axis command before a health reset succeeds (SR-08 and SR-09
  in `docs/knowledge/session-recovery.md`; OI-X-028 in the driver library's `docs/OPEN_ITEMS.md`), and the light
  lift claims both axes as one unit (`command` in `server/src/light_lift_impl.rs`). The split proposal has no
  sessions (GA1, and its service list without `Session`), so as written the question doesn't arise. It does if
  supervision and fallback come back (*Lost function* and open question 15 in `device-support-growth.md`): a layer
  target hides the real outputs, so the layer then has to say which client owns them and what reclaims them.
  (release-integration chat; the link to GA1 is Claude's)

Facts from `client/debug_panel.py` (debug panel chat): the panel drives the light lift only as one unit, and it
never asks for the realtime part's description. It writes the vision lights through their analog targets with the
number unchanged (`set_analog`). The shipped machine file declares no curve for those lights and their scale is
inverted (`[analog.VisionLightTop]` and `[analog.VisionLightSide]` in `config/machine.toml`), so the panel writes
exactly the value a layer would put under a curve-applied target.

## Limits

- **Nothing in the layer is protective.** It reacts a period or more late and not at all when it stalls. "One light
  faults, the other stops" is a rule in the machine crate if it must hold within a period.
- **Rules read raw units** when a conversion sits above the port. Claude's recommendation: linear scale and sign in
  the device crate's config (J11 in `device-support-growth.md`), and only curves, settings and composition in the
  layer.
- **A value only the layer has** reaches a rule only through a device-less target that the layer writes and rules
  bind. No kind fits it today. The prototype's only device-less target is the held guard, a level a client writes.
  The redraft adds a condition, a read-only level owned by a rule. Neither holds a number and neither is written by
  a front end.

## The user's review items on the layer (2026-12-15)

Given to the device-seam research chat for the design review, word for word:

- "The possible composition layer"
- "Where units are converted (combines with composition layer section)"
- "The 0.0.5 stop record in the composition layer? Possibly the same for counters on events."
- "Could the composition layer pass through raw values as a client option?"
- "IO-Link or serial drivers in the composition layer?"

The options with their pros and cons are in section 6 of `split-design-discussion.md`, which the user edits. The
user says "machine protection" where the notes said "safety". What follows is only what each of the two new items
means for the layer, and it is Claude's, not judged.

**Stop record and counters in the layer**

- The layer sees the state of some periods, not of all. A record latched at an edge needs the values of the
  period in which the edge fell (`StopRecord` in `server/lib/src/drivers/ek1960.rs`); a later state can already
  differ. So the layer can build it only from change events, which exist only in the redraft, and it is exact only
  while none is lost.
- A time for the record needs `State::at` of that period, which the layer has only for the periods whose state it
  saw. A period number times the nominal period is the method `docs/knowledge/ilr-acquisition-timestamps.md`
  records as disproven.
- A counter of every reading can't be counted from change events, because an unchanged reading sends none. The
  ILR1040 quality tally is such a counter (`QualityStats::observe` in `server/lib/src/drivers/ilr1040.rs`). From
  events it can only be derived as spans of period numbers between changes.

**Raw values as a client option**

- The layer runs once per process and knows no client. A choice per client is therefore made in the front end: the
  layer shows the real targets and its own in one description, with a mark per target, and the front end filters.
- A writable real target is tolerable only if a layer target's reading is always computed from the real readings
  and never from what the layer last commanded. Then a write that goes around the layer can't make its target lie.
- A device-internal value (a statusword, a mapped entry of the EK1960) is not in the lower port, so the layer has
  nothing to pass through.

## On A5 from this chat

Claude's recommendation to the user, not judged: split by mechanism, not by "behind a terminal". Serial protocols and
IO-Link parameter access go into the layer. The decode of IO-Link process data stays in the master's crate, because
it is a pure function over one exchange and rules can then read the value.

## Guards as realtime functions (A6): not applied to the layer

The user stated a direction on guards on 2026-12-16 in the device-seam research chat, recorded there as option A6
of `device-support-growth.md`. On what it would mean for this layer, the user, 2026-12-16, in the chat of this
note: "This would not apply to the composition layer, disregard it for now". So nothing in this note follows
from A6.

## Alternatives

- **Client library:** fails R1 of `light-lift-offset.md` (the offset is server-held) and proposal Q7 (several
  clients): each client would hold its own offset and its own curve.
- **Machine-specific gRPC services, as in 0.0.5:** machine names in the protocol (S2 of `generic-polymx-split.md`),
  the per-device form of `capability-set-options.md`, and a second front end would not get the composites.
- **On the cycle thread:** the device interface has no place for a device without a ring position that commands other
  devices.

## Open questions for the user

1. Must "both lights or neither" hold in the output image, or is stop-after-refusal enough, as in 0.0.5?
2. Should rules and clients read the same units?
3. Are the real targets under a layer target read-only, absent or still writable in the upper description? Today's
   panel needs no access to a single light's axis, but it does write the vision lights' uncurved value. Whether a
   curve-applied target replaces that for the panel is part of this question. From held guards: read-only or
   writable, not absent, unless the layer maps a rule's bound targets (see *Constraints on the layer*).
4. Will a protection rule need a value from a sensor behind a terminal?

Questions 2 and 3 and the user's own two new items (the stop record and counters, raw values as a client option) are
laid out with options in section 6 of `split-design-discussion.md`.
