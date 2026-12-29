# What the machine does when control of it is lost for a while: rounds

## Problem formulation (2026-12-29)

The user's answers. The problem as first written: "Mostly, see remarks". Before outputs switch on or an axis moves
again: "A new command; an acklowledge moving an output (like the flipper) would probably be surprising to users
repairing the fault." A client that goes quiet: "No, keep it separate". Remark: "\"everyone must be able to tell what
happened\" is not a hard requirement, but nice to have."

Second call. The corrected problem: "Yes, confirmed". On PolyMX's vacuum valves when their output goes off: "Dropping
a plate needs an open release valve, but it may be nice to configure the watchdog fallback for terminals if that is
possible." On the reach of a lost terminal: "The builder chooses, but weigh complexity heavily and fall back to the
whole machine if it is too complex." Remark: "It may be nice to be able to command a fallback condition, such as from
the heartbeat function."

## Round 1 (2026-12-29, under way)

Discovery: reports in `failure-fallback.discovery/`. Checked in the code by the researcher:
- `Cycle::step` exchanges before it takes commands and runs functions, so the first exchange after a stall carries the
  outputs from before it. Any reaction to a stall has to come before that exchange (`cycle/mod.rs`, `step`).
- `missed` is worked out by `pacer.advance` before the sleep, `late` after it (`runtime/mod.rs:122-125`). A stall that
  falls in the sleep shows as `late` in the period that follows and as `missed` only one period later, after an
  exchange. The trigger has to be the time since the last whole exchange, not `missed`.

Three generators (machine control, distant fields, the project's code) and one search for facts on the devices. What
they read and what rests on search summaries only is at the end of each report. No library offers this for a server
of this kind; what others have is a practice, not a part to reuse. The documented route: devices let go by their own
watchdog, the application checks the working counter and switches its outputs to stated values itself; no normative
text of the EtherCAT group on it was found. Spike: `failure-fallback.spike/`. Checks: *Independent checks* in the log.

Round 1's answers. A function block that acts by itself: "Blocks may go on". An axis: "Undecided, consider the
options." An output that is not off: "It would be nice if the builder could choose." Remark: "Go through the review
findings and have an agent fix the ones that still apply."

Follow-up. What an axis does: "I believe a drive can state the fallback condition, it should probably be configurable."
Whether the server restarts itself: "Consider the possible options." A short disturbance changes nothing: "Yes, a must".
Remark: "I would like the pros and cons of the pareto frontier of the options."

## Round 2 (2026-12-29, under way)

The user, on the frontier. The direction (the fallback in the cycle now, the devices' own after a drive test): "Yes,
that seems right to me. For C, one of the options could be to write the options into the device table in the machine
file." On the way back: "Would it be possible for the server to recover itself with the clients still connected and
the fallback on? A client would then disable the fallback. I suppose that's option #2."

The bench session's answer on setting the ring up twice in one process: it works (log, open question 11). It names two
points from EtherCrab's code: finding no device is no error, and every device is reset.
