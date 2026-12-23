# Front end: rounds

## Replaced requirements
| # | Requirement | Reason | Source | Replaced by (round) |
|---|---|---|---|---|
| R10 | A machine's behaviour that gains from a fast reaction, but is not critical, has a place in the server outside the realtime part; adding it changes no generic code and needs no review as realtime code | In a client each step costs tens of milliseconds; the realtime part has to stay small | user, 2026-12-23 | R10b (1): the server offers the place, a client stays allowed |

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
