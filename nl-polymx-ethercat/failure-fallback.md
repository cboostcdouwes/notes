# What the machine does when control of it is lost for a while

## Problem

While the server runs, control of the machine can be lost for longer than a moment: the ring stops answering, a
terminal drops off it, or the server or its PC stalls. The machine must then end in a state its builder chose, the
same way whatever the cause, and nothing may move or switch on when control returns until it is commanded anew. It
is a gain, not a condition, when everyone can tell what happened and what is needed to go on. How that state is
reached and left has to fit machines other than PolyMX. A client that goes quiet is a separate matter.

## Situation

- **0.0.5** ends its process after 100 ms of failed exchanges; Docker restarts it, so outputs begin at their start
  level and the sled is not homed (`server/lib/src/ethercat.rs`, `SM_WATCHDOG_TOLERANCE`; seen on the machine,
  `docs/knowledge/hardware-qualification.md` HQ-04: about 31 s until the ring ran again). Missed periods are counted
  only.
- **0.0.5, quiet client**: a lease of 200 ms; outputs marked `supervised` go to their `fallback`, motion stops,
  `SafetyEthercatSafe` drops. The three vacuums fall back to "hold" because "an abandoned vacuum holds a plate";
  releases and valves fall back to off (`config/machine.toml`).
- **The draft, ring failing**: counts, rejects commands, keeps running function blocks on the last inputs, and after
  a recovery of any length sends every output its last commanded level (`ethercat-realtime/src/cycle/mod.rs`). In
  the review's test the simulated sled finished its move through 2000 failed periods
  (`split-architecture.review.md`, finding 1, "Fix before the machine").
- **The draft, missed periods**: counted only.
- **The draft, quiet client**: the function block type `fallback` (outputs to a level, a value or hold; axes
  stopped; revives at the first toggle of its heartbeat; outputs then stay where they are until commanded).
- **The devices act on their own**: the EL2008 switched its output off 100 ms after the server was killed or paused,
  stayed in OP, and switched it on again by itself when exchanges resumed (`polymx-demos/RESULTS.md`, 2026-12-28).
  So "hold" cannot be kept by the server once the ring is silent for longer than that. The physical reaction of the
  machine's own outputs and drives to a silent ring is not measured (`hardware-qualification.md`, open questions).
- **A lost terminal** did not come back by itself on the bench; a new start found it.
- **At a 1 ms period** a missing link makes each exchange wait about 30 ms, so it also misses about 30 periods in a
  row (bench, 2026-12-29).
- **What waits on it**: the review names the lasting outage as to be fixed before the draft runs on the machine. The
  user sees it "as the biggest unknown" (2026-12-29).
- **If nothing is done**: a move goes on through an outage, and a cable plugged in after ten minutes switches a
  dropped-out output on without a command.

## Related decisions

- Decided by the user: a lost terminal waits for a restart of the server and its loss is reported clearly
  (2026-12-29). The cycle raises an error after more than a certain number of missed periods in a row (2026-12-29).
  After a recovery an output takes its last commanded level again (2026-12-29); replaced the same day for a
  lasting failure: a new command is needed (R3).
- The heartbeat system as a whole is discussed with colleagues when the design is presented; little effort until
  then (2026-12-28).
- `device-support-growth.md`, open question 15: a stalled non-realtime part and the fallback, open.
- `server-architecture.md` has TODO headings that this fills: failures and who notices them; a stop path from
  machine protection to the hardware.

## Requirements

| # | Requirement | Reason (what breaks without it) | Source | Priority | Verified |
|---|---|---|---|---|---|
| R1 | Whatever the cause, a lasting loss of control ends in the same behaviour | Someone at the machine or writing a client cannot predict it otherwise ("principle of least surprise") | user, 2026-12-29 | must | no |
| R2 | An axis does not go on moving through a lasting loss of control | The sled finished a move with the flipper unconfirmed (review, finding 1) | review / 0.0.5 | must | no |
| R3 | When control returns, no output switches on and no axis moves until a new command for it | Someone repairing the fault would be surprised by, say, the flipper moving: "an acklowledge moving an output (like the flipper) would probably be surprising to users repairing the fault" | user, 2026-12-29 | must | yes |
| R4 | A held plate is not dropped by the reaction itself where that can be avoided | "an abandoned vacuum holds a plate" | 0.0.5, `machine.toml` (agent-assisted comment) | should | no |
| R5 | A client and a person can tell what was lost and what has to be done to go on | The user saw an active link and asked whether the rejections were expected; "not a hard requirement, but nice to have" | user, 2026-12-29 | could | yes |
| R6 | What each output and axis does is the machine's to state | Machines differ; a vacuum holds, a valve closes | 0.0.5 / draft | should | no |
| R7 | A short disturbance the devices ride out by themselves changes nothing | One lost frame would stop production | inferred, 0.0.5's 100 ms | must | no |
| R8 | Other failures can be added later without a new mechanism | "a more general fallback mechanism" | user, 2026-12-29 | should | no |

## Options

| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| O1 | The user's: one general fallback mechanism that the deadlines (failing exchanges, a lost terminal, missed periods) feed together | | | | not judged yet |

## Open questions

1. Answered 2026-12-29: a new command per output or axis; an acknowledge alone may switch nothing.
2. Answered 2026-12-29: a client that goes quiet is kept separate.
3. What may happen to a held plate? Decides R4 and whether the devices' own watchdogs are part of the design.
4. Is the machine's reaction one for the whole machine, or per output? Decides R6.
