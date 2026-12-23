# Front end: rounds

## Replaced requirements
| # | Requirement | Reason | Source | Replaced by (round) |
|---|---|---|---|---|
| R10 | A machine's behaviour that gains from a fast reaction, but is not critical, has a place in the server outside the realtime part; adding it changes no generic code and needs no review as realtime code | In a client each step costs tens of milliseconds; the realtime part has to stay small | user, 2026-12-23 | R10b (1): the server offers the place, a client stays allowed |
| R10b | A machine can put behaviour that gains from a fast reaction, and is not critical, in the server outside the realtime part, where it hides a sequence of steps from clients; adding it changes no generic code and needs no review as realtime code. Running such behaviour in a client instead stays possible (replaces R10) | In a client each step costs tens of milliseconds (the flipper hand-over: about ten steps per plate). In the realtime part it does not belong: that part "needs to stay small so that it can handle the guards and cycle functions effectively, and because all code in the realtime system is heavily scrutinized" | user, 2026-12-23; round 1: "One reason for keeping server behavior is that it abstracts away complex sequences or for example the combined axes for clients. I'd say offer both, but a client-only solution could also be evaluated and is not excluded." | R10c (after round 1): step sequences are function blocks |

## Dropped requirements
| # | Requirement | Why it isn't one (user's reason) | Source | Round |
|---|---|---|---|---|
| R7 | A client that reads slowly, or stops reading, costs no other client anything | Not chosen when asked which inferred requirements hold; no reason given | inferred | 1 |
| R8 | What a client did not get, though it asked for it, is visible to that client | As R7 | inferred | 1 |

## Round 0 (problem formulation, 2026-12-23)

The problem was written back with seven questions. The user's answers:

1. "That does seem to be the problem as I see it right now. One other requirement might be that individual signals
   of the machine could still be driven even with abstractions in place, for debugging or calibration purposes."
2. On what "only the messages a client needs" protects: "Wasted work, and potentially a higher latency. Clients
   don't care about signals they don't ask about."
3. On a command that still waits for room when its client is gone: "This is an edge case, I would say either is
   fine. A client that does not wait for an outcome apparently does want the command executed, but doesn't really
   care about the outcome."
4. On shared memory: "It is only an example, if the single transport is fast enough that would be fine too. Maybe
   run a test with two docker containers on the speed and latency of gRPC?"
5. On how fast "fast, but not realtime" is: "Anything that is nice to have a fast reaction time for (for example to
   reduce cycle time), but is not critical."
6. On abstractions such as the light lift as one axis: "Yes, I think this kind of abstraction would be good to put
   into the frontend, so that clients do not have to worry about things like the exact calibration of lights or
   limits of axes after that's done."
7. "Ideally ASAP."

The user's example: "right now on the PolyMX machine, the flipper goes down after the sled arrives under it, then
pulls the plate that is on it up." Its ten steps are in `flipper-handover-performance-test.md`. "If each of these
could be handled in the server instead and save 50ms (just an estimate), The cycle would become 0.5s faster at no
cost. At 1000 plates per day that would be nearly 10 minutes faster. Even with a lower estimate the gains for one
single part would still be significant. None of these signals are hard realtime, each can wait however long is
needed, but a faster reaction makes for a better machine, so such behavior would go into the frontend, but not the
realtime system as it needs to stay small so that it can handle the guards and cycle functions effectively, and
because all code in the realtime system is heavily scrutinized."

## Round 1 (2026-12-23)

Discovery: four generators with only the problem and the requirements (`frontend.discovery/brief.md`), lenses:
the own field, far fields, other software, the own field with the project. 32 options, in
`frontend.discovery/r1-*.md`. All four found a hub with interest per client, behaviour as a client in the
process, and steps as data; three found layers and sandboxes.

Measured: the reaction time in periods by where code runs (`frontend.spike/`), and gRPC between two containers
(`grpc-latency.spike/`, on the user's request).

First ranking: K2 leading, K1 runner-up, K3 trailing on a period per layer.

The rejection check found: the "period per layer" was a parameter of the test, not a measurement, and the same
hop was scored ✓ for K2 and ~ for K3; K1's ~ R14 rested on an executor of 85 lines; K2 carries K1's cost for the
machine's targets; K5's ✗ R12 and K4's ~ R11 were avoidable; K6's R14 was stretched; R18 was asserted; ~ R17 for
K3 and K4 had no reason. No problem with K7, K8, K9.

The bias check found: the same unmeasured period; R3, R10 and R16 worded with mechanisms or too strongly; R12
partly met below the port; changes undefined for values that report none; a hanging behaviour in K1 stops more
than messages; layers by interface (G1, F6, J3) folded away into K3 wrongly; three missing options: one executor
on a thread of its own (now K10), behaviour in a local process (K11), an existing bus or server (K12).

Changed: the hop measured on real threads (2 periods either way; 3 only where nothing wakes the thread). K10
added and leading; K1, K2, K10 tie in every cell and are ordered by costs no requirement covers. K3 trails on
R14 and R18, on R11 only with the port as it is. K4 trails on R14 and R18 only. K5 on R10 only. Requirements
reworded. The gRPC measurement weakens R10's reason, put to the user as open question 7.

Searches: by the generators only (their sources are in their reports); Claude searched nothing itself. K12
(OPC UA, Zenoh, DDS) is named but not researched.

The user, while round 1 was being written up: "Maybe also consider a machine that runs a client over ethernet
through a switch? I'm not sure the delays would be any different, but network congestion could play a role in the
extreme." Recorded as not measured, and as part of what is left of R10's reason.

The user on the round's report: "I'm not sure the skill has run correctly, normally the question tool should be
used. It's good that the socket alone seems to be sufficient, that would mean only one transport is needed and
the design can simplify." R9 is a won't from here; U3 (several transports at once) is no longer asked for. The
questions were asked again through the question tool.

Answers to round 1's questions, through the question tool:

- Behaviour in the server or a fast local client: "One reason for keeping server behavior is that it abstracts
  away complex sequences or for example the combined axes for clients. I'd say offer both, but a client-only
  solution could also be evaluated and is not excluded."
- gRPC fixed: "Other frontends could also work, like ROS nodes, so those are not excluded. You can search for
  them but it shouldn't fundamentally change the outcome of the design."
- Data of a machine's own kind: "Later, keep room".
- How a client reaches what the front end adds: "I would say as targets as would allow for a shared debug panel
  across all machines, but in the future there could theoretically be a machine that wants to add its own calls
  as an extra layer."
- A client driving a signal a behaviour uses: "Both go through".
- Behaviours testable by stepping: "Not needed".
- May a behaviour delay delivery: "Brief delays are fine".
- Inferred requirements that hold: "Outcome reaches its client, Small generic parts, Other front ends later".
  Not chosen: a slow client harms no one and is told what it missed.
- The draft of K10: "Not yet". Remark: "I'm leaning towards the behaviors in the pump thread or its equivalent as
  it seems the simplest design that covers all requirements, maybe try a spike of that?"

After the spike of K1 (`frontend.spike/src/lib.rs`), three more answers through the question tool:

- A behaviour that hangs stops the pump: "It's acceptable, the realtime part is designed so that a full event
  queue is marked as a fault, so it would trigger the machine protection fallback." Claude's check: that trigger
  is not built and not decided; it is the open point of the unsettled document's section 5. Told to the user.
- A client that stops reading: "Disconnect it".
- A command to a front-end target waiting for the pump's next wake: "I don't think there would be a port between
  the frontend and the pump thread, wouldn't the command go into the queue directly? Could the sending part of
  the behaviors run through the commanding clients directly, and the receiving part through the pump thread?"

The user, after those answers: "I think behaviors should definitely be an optional feature, so that any machine
that does not use it does not suffer the costs, and so the the code without it stays simple. Make sure behaviors
are in their own module. Maybe it would actually be better to put behaviors in function blocks, make an overview
of the pros and cons. The fallback will have to be designed later, but that is an implementation detail in the
realtime system, assume the realtime system will handle a full event queue on its own." R20 added. The overview
is in the log's *Evaluation*; the hand-over was measured as a function block too (7 periods against 10).

The user on the overview of function blocks against the front end, and on Claude's recommendation (step
sequences as function blocks; the first front end without behaviours; front-end behaviours later as an optional
module): "That sounds good, on to the next round then?"

## Round 2 (2026-12-23)

With R10c the behaviours question is settled for now, so the round is about delivery and abstractions.

Spike: `frontend.spike/src/delivery.rs` (191 lines) with the user's split: a command is turned into the
machine's commands on the caller's thread; values and outcomes come through the pump thread. A client that does
not read is disconnected by a bounded queue (not tested). Result in the log's *Evaluation*.

Searches (a subagent with web search, one pass; Claude searched nothing itself). Its report in short:

- Common to all: one thread of ours still reads the port, feeds the library and owns the command ids.
- OPC UA, `async-opcua` server 0.20.1, pre-1.0, MPL-2.0; Python `asyncua`, LGPL-3.0. Monitored items with
  sampling intervals, method calls answered to the caller. Still ours: node tree, feeding changes, holding a call
  until its outcome, the wait on a full queue. https://github.com/FreeOpcUa/async-opcua ,
  https://docs.rs/crate/async-opcua-server/latest , https://reference.opcfoundation.org/Core/Part4/v105/docs/5.13.1 ,
  https://github.com/FreeOpcUa/opcua-asyncio
- Zenoh 1.10.2, EPL-2.0 or Apache-2.0, 44 direct dependencies. Subscribe per key, queries answered to the asker;
  congestion control drops or blocks, it does not disconnect. https://docs.rs/crate/zenoh/latest ,
  https://docs.rs/zenoh/latest/zenoh/qos/enum.CongestionControl.html , https://github.com/eclipse-zenoh/zenoh-python
- ROS 2: `r2r` 0.9.7 (MIT, services and actions, built in a sourced ROS install), `rclrs` 0.8 (Apache-2.0, "no
  stability guarantees"). Clients need ROS 2 (the subagent's assumption). QoS mismatch gives no data silently.
  https://github.com/sequenceplanner/r2r , https://github.com/ros2-rust/ros2_rust
- Plain DDS: RustDDS (Apache-2.0, incomplete), Cyclone (EPL-2.0 or BSD-3, needs the C library); no
  request and reply seen. https://github.com/Atostek/RustDDS , https://docs.rs/crate/eclipse-cyclonedds/latest
- NATS: a broker of its own; disconnects slow consumers. https://docs.nats.io/learn/resilient-clients/slow-consumers
- Not verified by it: binary sizes, latency, slow-reader behaviour of the OPC UA server, whether a Python ROS
  client runs without a ROS install.

Round 1's matrix in short: K1, K2 and K10 had ✓ in every cell but ~ R18; K3 ✗ R14, R18 and ~ R11; K4 ✗ R14,
R18; K5 ~ R10, R14, R18; K6 ✗ R18, ~ R14, ? R11; K7 ✗ R1; K8 and K11 ✗ R10; K9 ✗ R10; K12 not judged.

Round 2's checks. Both: A1's command function gets no readings, so it cannot do the light lift; commands given
together can be rejected one by one; D1 had ✓ on cells its spike does not build (R5, R6, R13); D2 to D4 are
transports for D1's handle rather than rivals; A4's ✗ rested on a value, not a requirement, and on no estimate.
The bias check also: a function block cannot use a front target; missing options (A1 with readings and memory as
virtual numbers; an all-or-nothing group in the cycle; the offset in a conversion; a latest-value channel per
target); R12 and R10c name mechanisms; R13 unverified. The rejection check also: D3's "cannot disconnect" cited
an answer that was no requirement (now R21); A2's ~ R18 had no reason. Changed: the cells and verdicts above;
open questions 5 to 8.

Answers to round 2's questions, through the question tool:

- One part of a combined command rejected: "Stop the other after".
- Must a function block be able to use an abstraction: "No".
- May this design add to the realtime crate: "I don't think the realtime system is a good place for such
  abstractions as they can quickly become quite complex."
- Readings at an interval: "Yes, at an interval".
- The light lift spiked against front-end targets: "Build the spike".

## Round 3 (2026-12-23)

The light lift written against A1 (`frontend.spike/tests/light_lift.rs`), then both checks. No web search.

The rejection check: A3's verdict contradicted R22; A4's record was stale; "D1 has none of these cells" was
false for D2 to D4; R14 stretched to dependencies and maturity; no R21 and R22 columns; A1's ✓ R12 unearned
without a description; 0.0.5 refuses up front what the spike moves and stops; round 1's text read as current.
The bias check: do not fix the trait yet; the reaction to a rejection does not know what was applied; the full
queue is undesigned; R12 unproven; requirements R10c, R12, R21, R22 name means the user chose; two A1 variants
(the command function on the pump thread; ready-made combinations as data); a short spike round on those points
before deciding.

Round 1's evaluation of K1 to K12, moved here from the log:

The three leaders differ in no cell. What orders them are costs no requirement covers, which may only break a
tie: K10 has the fixed order and the stepping of K1 and the isolation of K2. Open questions 4 and 5 ask whether
either is a requirement.

Rejection records:

- **K2, runner-up on a tie-break.** No requirement fails. Against K10: the order between two behaviours is not
  fixed and a test cannot step them. Best variant: its handle can be polled by hand, which is K10.
- **K1, trailing on a tie-break.** No requirement fails. Against K10: a behaviour that computes long, hangs or
  panics stops the thread that delivers to every client; with the port's events unread the cycle stops taking
  commands (`ethercat-port/src/channels.rs`, `take_commands`). R7 names slow clients, not slow behaviours, so
  this is a cost, not a failed cell. Best variant: move the behaviours to a thread of their own, which is K10.
- **K3, trailing (R14, R18; R11 with the port as it is).** R11 "the fewer periods the better": measured 3
  periods against 2, because nothing wakes a layer's thread when a command is given to it; the hand-over's five
  reactions lose 5 periods per layer. An addition to the port removes that, at the cost of R14 "the generic parts
  stay small enough to review": that addition, one to pass on losses and one for commands given together, in the
  crate that was to stay fixed, and a translation of ids and outcomes per layer. R18. Best variant: layers
  composed by an interface and run by calls on one thread (G1, F6, J3), which is one way to make the machine's
  targets in K10, with K10's cells. Compared with the leader: K10 has none of these cells.
- **K4, trailing (R14, R18).** R14: the realtime crate's `Io` and `Config`, about 900 lines, would be made generic
  over what backs them, in the crate that is to stay small, or copied. R18: that rework comes first. Its best
  variant, J1, runs on every published state and so loses no period; it keeps both cells. A behaviour in K10
  can be given the same words (`set`, `until`) without sharing the code. Compared with the leader: K10 has only
  ~ R18.
- **K5, trailing (R10).** R10: the plotter makes linear moves of Bézier nodes, which a list of commands and waits
  cannot compute, and the plotter is the user's own example. Best variant: with expressions and loops it is a
  language to design and review. Compared with the leader: K10 has no such cell. A step list stays possible
  later as one behaviour written in K10.
- **K6, trailing (R18; R14 partly; R11 not known).** R18: an engine, a host interface and a build of modules
  before the first behaviour runs. R14 partly: the engine is a library, the host interface is new generic code.
  R11: what a call into a module costs was not measured. Best variant: a small embedded script engine, which
  adds a second language to review. Compared with the leader: K10 has only ~ R18.
- **K7, not applicable (R1, must, verified).** R1 "a client gets what it asked for and nothing else", for the
  reason the user gave: wasted work and latency. Scenario: a client follows one input; the machine has 150
  targets; every change of every target wakes that client's reader, which drops it. Checked against the others:
  no requirement asks for what K7 gains. Best variant: filter in the ring's writer, which is K10's delivery.
- **K8 and K11, not applicable (R10, must, verified).** R10: the behaviour "has a place in the server". As
  worded both fail. Its reason is weaker than it was: R10 says a step in a client costs tens of milliseconds,
  and the measurement shows that the connection costs about 0.1 ms of that; the rest is how today's client
  waits (polling, Python's scheduling, measured as 12 to 20 ms between replies in 0.0.5, `decisions.md`
  2026-11-03). A client that is told of a change and commands at once would mostly react within the same 2
  periods. What is left of R10's reason: a stalled client stalls the hand-over, R12's abstractions would
  live in a client, and a client on another computer depends on the network between them: through a switch
  the delay may be much the same, but congestion can add to it in the extreme (user, 2026-12-23; not measured,
  both containers were on one PC). Open question 7 puts this to the user.
- **K9, not applicable (R10, must, verified).** R10's reason in the user's words: the realtime part "needs to stay
  small ... all code in the realtime system is heavily scrutinized". It is one period faster than any other,
  which no requirement asks for.
- **K12, not judged.** Not researched this round. It replaces the delivering thread, not the behaviours or the
  machine's targets. Open question 8.

Harms of the leading K10, a few steps ahead:

- **The client handle becomes the interface everything is written against**: transports, behaviours, tests. A
  change to it touches them all. It has to be settled before the second transport and the first machine use it.
- **A behaviour that stops reading** is a slow client of the machine's own; its queue fills and it misses changes
  (R8 tells it). A behaviour that misses a change waits forever unless it also reads the present value. A pulse
  shorter than a period that the port dropped as a change is in no state either.
- **The machine's targets are a second description** above the port's. A client that knows both the light lift
  and its two axes can command both (open question 3).
- **A target of the machine's own kind**: the port's kinds are closed. A plotter's path nodes are none of them
  (open question 1). If machines add kinds, every transport has to carry them.
- **Two forms for the machine's targets**, one per target (G8, H6) or layers that each wrap the whole machine
  (G1, F6, J3): the draft has to choose, and the second is close to what the user doubted in C2.

Answers to round 3's questions, through the question tool:

- Next step: "One more spike round".
- A move only one light can reach: "Yes, check first".
- Remarks: "The client commanded offset does not have to be copied; it is a design that was needed for
  calibration, but if the two axes can be moved independently it is no longer needed. The refusal while moving
  could be changed to be accepted, it's not a hard requirement and it would probably be preferrable to have at
  accepted. The debug panel could have extensions to show abstracted parts of the machine or something like that,
  only showing the raw signals is in scope for now. If the current 0.0.5 code were to be moved to the new backend,
  could the gRPC interface be replicated as an intermediary?"

After Claude's answer on replicating 0.0.5's interface, through the question tool:

- Must today's clients keep working unchanged: "As a migration step".
- The form the spike round tries on the light lift: "Front-end target trait".
- Remark: "The new server would be implemented as two stacked PRs: one for the backend with the old interface,
  one with the new gRPC interface."

## Round 4 (2026-12-23)

The spike round the user asked for, then both checks. No web search. Findings and what changed are in the log's
*Evaluation*. The decision is drafted in the log.

On the decision's draft, through the question tool:

- 0.0.5's session calls in the first step: "Answer without effect".
- The draft: "Change something". Remark: "I'm not sure the one sender is required, what purpose does it serve?"

- Order between clients while the queue is full: "The clients don't know about each other either way, so it
  shouldn't matter. So: not needed. Can the writer be atomic, possibly with a wakeup on free slots?" The draft:
  "Change something", remark "See the first question". Claude's answer: an atomic writer means a multi-writer
  queue in the port, whose reader can spin on a paused writer (checked in `crossbeam-queue` 0.3.14); the wake-up
  is possible without a port change, by the pump at each published state.

The review (2026-12-23). The decision: "Confirmed", through the question tool. On the overview in open chat the
user: "Step 1 will stay minimal, as its plan is to be replaced later either way. Make sure the worked out design
is properly split into generic and gRPC, then add the design as it would be in its final form to the function
blocks draft, I need it to be complete so I can do a review on the code as a whole. Only after the whole final
design is settled the two separate PRs will be made. Next I'd like to work out how the machine writes and
receives the configuration, what exists currently and what would the configuration for the PolyMX machine look
like?"
