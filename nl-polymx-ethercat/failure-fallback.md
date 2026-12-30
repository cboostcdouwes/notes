# What the machine does when control of it is lost for a while

## Problem

Confirmed by the user: 2026-12-29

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
| R3 | When control returns, no output switches on and no axis moves on account of an old command. A function block that acts by itself may go on ("Blocks may go on", round 1) | Someone repairing the fault would be surprised by, say, the flipper moving: "an acklowledge moving an output (like the flipper) would probably be surprising to users repairing the fault" | user, 2026-12-29 | must | yes |
| R4 | The reaction does not drop a held plate | A dropped plate breaks and is in the way. On PolyMX a plate drops only when a release valve opens: "Dropping a plate needs an open release valve" | user, 2026-12-29 | should | no |
| R5 | A client and a person can tell what was lost and what has to be done to go on | The user saw an active link and asked whether the rejections were expected; "not a hard requirement, but nice to have" | user, 2026-12-29 | could | yes |
| R6 | What each output and axis does is the machine's to state | PolyMX's vision lights are darkest at full voltage; "It would be nice if the builder could choose" | user, round 1 | could | yes |
| R7 | A disturbance shorter than the devices ride out by themselves (at most 100 ms on the EL2008) changes nothing | One lost frame would stop production | user, round 1 | must | yes |
| R8 | Other failures can be added later without a new mechanism | "a more general fallback mechanism" | user, 2026-12-29 | should | no |
| R9 | Something else in the server can bring the machine into the same state on purpose | "It may be nice to be able to command a fallback condition, such as from the heartbeat function." | user, 2026-12-29 | could | yes |
| R10 | What a device does while it hears nothing, a drive included, agrees with what the builder chose for it | The server cannot act on a silent ring; "it may be nice to configure the watchdog fallback for terminals if that is possible"; "I believe a drive can state the fallback condition, it should probably be configurable" | user, 2026-12-29 | could | yes |
| R11 | The builder can say that a loss touches only part of the machine | A large machine could keep the rest running; "weigh complexity heavily and fall back to the whole machine if it is too complex" | user, 2026-12-29 | could | yes |
| R12 | The mechanism stays small enough to predict and review | "weigh complexity heavily"; "keep the draft core small" (2026-12-28) | user | should | no |
| R13 | After a repair the machine can be made ready without a terminal or a shell | Someone repairing a cable is no software person | inferred | should | no |
| R14 | Clients stay connected through a loss and its repair | "Would it be possible for the server to recover itself with the clients still connected and the fallback on?" | user, round 2 | could | no |

## Options

| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| C1 | A loss step in the cycle: one limit on the time since the last whole exchange, checked before the exchange. Past it every output is set to the fallback its signal states and every axis is stopped, in every period until an exchange is whole again; commands are refused meanwhile. The fallback replaces the commanded value, so nothing has to be remembered or acknowledged: an output changes at its next command. Joins F6 (detector), F1 and H2 (stated per signal, in the core) and F5 (old commands are gone). Spiked | one number and one rule for all three failures; a level and a reason for clients; anything in the server may raise the same state | about 100 lines in the core plus a key per signal; function blocks that set in every period act again at once | costly (machine files) | dominated by C3 (R13) |
| C2 | C1, but a signal's fallback stays applied after the outage until a client commands that signal; function blocks cannot set it before | also stops a function block from switching something on by itself | an output that only function blocks set never comes back without some other release, a client's reset for instance | costly (machine files) | trailing (R12) |
| C3 | C1, and the server ends itself when frames come back but the ring stays incomplete, so that its supervisor starts it anew. A silent ring it rides out | after a repair the ring comes back without a person at the server; everything is off then and waits for a command, except what function blocks do | clients are disconnected and the ring starts anew; with a terminal still missing it has to wait at the start instead of starting over and over; changes the user's "a lost terminal waits for a restart" | cheap | runner-up: far less to build |
| C4 | C3 with G4: the builder's fallback is also written into each device that can keep one (EL4002, EL2014, the ECOMODUL's 0x6007), and the start refuses one the device cannot do | the only one that says what happens while the ring is silent, drives included | a description per device model and a test per drive on the machine | costly | runner-up: C3 first, this added to it |
| C5 | C3 with F4: signals are grouped, and only the group of a lost device falls back | a large machine goes on | a group map; function blocks that span groups; a drive that left OP still needs the restart of all | costly | trailing (R12); can be added to C3 |
| C6 | The user's (round 2): C1, and the server sets the ring up again itself, in the same process, with clients connected and the fallback on. When the ring is whole a client releases the fallback; only then are commands taken and function blocks heard again. The release switches nothing by itself, since the old commands are gone | nothing lost for a client; one state with a clear way in and out, the same for all three failures; function blocks cannot surprise either | the start's steps have to run beside a cycle that goes on; every driver has to begin anew (reference, held moves); about 250 lines more than C3, a guess | costly | dominated by C7 (R12) |
| C7 | C6 without a state to leave (from the user's question whether a fallback could be stateless): in every period the fallback applies when the last whole exchange is longer ago than the limit, or when a function block asks for it in that period. Nothing is latched in the core. A machine that wants a release names a function block that goes on asking until it is reset | the core keeps one time and nothing else; a heartbeat, a reset button and a release are all "a function block that asks"; no step for a machine that wants none | without the release block, function blocks go on at once and a command already on its way is taken | costly | leading |
| O1 | The user's: one general fallback that the deadlines (failing exchanges, a lost terminal, missed periods) feed together. Best form: C1, which joins it with F6, F1, F5 and H2; judged there | as C1 | as C1 | costly | leading (as C1) |
| F1 | Declared fallback value per output and axis: the server applies it. | the usual choice per channel in I/O systems | detector and return rule are still to choose | costly | part of C1 |
| F2 | Reaction resident in the devices: the builder's choice is written into terminals and drives at startup. | works with the PC dead and the cable out | EL2008: only off, or hold for the whole terminal; no reaction to a loss of another device | costly | not applicable alone (R3, must); add-on for R10 |
| F3 | One machine-wide state with abort, clear and reset (PackML / PLCopen ErrorStop). | clients see a state they know from packaging machines | a reset step that switches nothing yet has to be given; every client learns a state machine | one-way (interface) | trailing (R12) |
| F4 | Passivation and reintegration per group. | only the group of the lost device falls back | a group map, and a rule for function blocks that span groups | costly | trailing (R12); adds R11 to C1 later |
| F5 | Commands expire: no latched machine state, only invalidated commands. | no state to leave; the next command is enough | says nothing about when or to which value | costly | part of C1 |
| F6 | One freshness deadline as the only detector, with a ride-through stage. | one number for all three failures, also right at any period length | a detector only | cheap | part of C1 |
| F7 | Fallback as builder code or a fallback controller. | a builder can keep a sequence going, such as a controlled stop | code instead of a table: harder to predict and review | costly | trailing (R12); a function block can do it beside C1 by reading its level |
| F8 | Make the process hold itself and let everything else drop to zero. | harmless whatever fails | hardware per machine | costly | trailing (R2, R8) |
| G1 | Safe mode as a running builder function, not a table of values: any monitor (ring, device, stall, commander code) requests one mode. | as F7 | as F7 | costly | merged with F7 (same cells: builder code that runs while lost) |
| G2 | Control epoch (fencing): the server keeps a number that rises on every lasting loss. | "nothing returns by itself" follows from one check | a stamp in every command, move and output; clients see it in the interface | one-way (interface) | trailing (R12) |
| G3 | Per-resource "unproven" state, restored one at a time (axle counter reset): there is no global fallback to leave. | only what is on the lost device is marked | mixed states for clients; dependencies between signals are not covered | costly | trailing (R1, R12) |
| G4 | Per-channel substitute value, pushed to the device where the hardware allows: each output declares off, on or keep on loss. | server and device follow the same table | a description per device model of what it can do | costly | trailing (R12); later add-on to C1 for R10 |
| G5 | Severity ladder: a few ordered reactions (for example warn, stop motion, fallback, ring off). | more than one reaction for later failures | a level per output; with one reaction for all (R1) the ladder has one rung | costly | trailing (R1, R12) |
| G6 | Sealed-in latch with first-out record: any cause sets one latch and records the first cause, the later ones and a time. | the first cause is kept | an acknowledge before the command, which switches nothing (allowed by R3) | one-way (interface) | trailing (R12); keeping the first cause is taken into C1 |
| G7 | Crash-only: there is no separate in-process recovery path. | as H4 | as H4 | cheap | merged with H4 (same: the process ends and starts anew) |
| G8 | Recloser with lockout: communication (never outputs or motion) is re-established automatically a limited number of times. | a loose connector does not cycle the machine | a counter and a window to choose; no reaction of its own | cheap | not applicable alone (R3, must); possible add-on |
| H1 | Give the existing fallback block more triggers | no new part; reach by several blocks | a block runs after the exchange, so after a stall the old levels go out once; blocks added later can override it | costly (machine files) | not applicable (R3, must) as it stands; runner-up with a hook before the exchange |
| H2 | A built-in "control lost" step in the cycle, with fallbacks stated on signals | stated where the signal is; always has the last word | a new part in the core | costly (machine files) | part of C1 |
| H3 | Push the fallback into the devices | as F2 | as F2 | costly | merged with F2 (same cells) |
| H4 | Treat any lasting loss as the end of the process | the same path as a crash and as 0.0.5; nothing old can survive | the state is always the start levels; clients are disconnected and the ring starts anew (31 s on the machine once); with the ring still broken it starts over and over or waits | cheap | runner-up (R6) |
| H5 | Commands and outputs carry a lease (fencing) | as G2 | as G2 | one-way (interface) | merged with G2 (same: a number that rises at a loss) |
| H6 | A machine-wide state (safe mode, or PackML's Aborted) that machine code takes part in | the builder's sequences start over instead of going on | a hook, and sequences that can start over | costly | trailing (R12); would close C1's ~ on R3 |
| H7 | Make the fallback a property of the wiring and actuators, outside the server | independent of software | hardware per machine | costly | merged with F8 (hardware that makes a loss harmless) |
| H8 | Ride through on the device side and decide on return | no number to choose: the terminal tells whether it let go | a register read per device before outputs go out; drives without that watchdog are not covered | costly | trailing (R1, R12) |
| S1 | From the bias check: the machine's own safety controller stops the cell when a signal from the server stays away. On PolyMX the server already writes one, `SafetyEthercatSafe`, and "the safety logic stops the cell when it reads false" (0.0.5, `config/machine.toml:498`) | may act on the drives with the ring silent or the PC dead | PolyMX's own; whether the safety controller reads the signal as false when the ring is silent is not known | cheap | add-on to C1: the signal is one more output with a fallback |
| S2 | From the bias check: motion that needs a fresh setpoint every period, so that an axis stops by itself when none comes | would stop a drive on a silent ring | every move would have to be interpolated in the server; both drivers use the drive's own positioning | one-way (drivers) | trailing (R12) |
| S3 | From the bias check: the watchdog times of terminals and drives set to the server's limit, so both let go at the same moment | closes the gap in which an output drops and returns within the limit | a register per device at the start; whether the drives take it is not known | cheap | add-on to C1; the simpler form is a limit no longer than the shortest watchdog |
| N0 | Do nothing: leave it as the draft is, and state it | nothing to build | a move goes on, an output returns by itself | cheap | not applicable (R3, must) |

## Matrix

| Option | R1 | R2 | R3 | R4 | R5 | R6 | R7 | R8 | R9 | R10 | R11 | R12 | R13 | ✗ or ~ |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| *priority, verified* | must, no | must, no | must, yes | should, no | could, yes | could, yes | must, no | should, no | could, yes | could, yes | could, yes | should, no | should, no | |
| C1 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| C2 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| C3 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ✓ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12 |
| C4 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ✓ | ~ R1, ~ R2, ✗ R11, ✗ R12 |
| C5 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ | ✗ | ✓ | ~ R1, ~ R2, ✗ R10, ✗ R12 |
| C6 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ✗ | ✓ | ✗ R10, ✗ R11, ✗ R12, ~ R1, ~ R2 |
| C7 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ✓ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12 |
| O1 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| F1 | ~ | ~ | ✓ | ✓ | ~ | ✓ | ? | ✓ | ✓ | ✗ | ✗ | ✓ | ~ | ~ R1, ~ R2, ~ R5, ✗ R10, ✗ R11, ~ R13 |
| F2 | ✗ | ~ | ✗ | ✓ | ✗ | ~ | ✓ | ✗ | ✗ | ✓ | ✗ | ~ | ~ | ✗ R1, ~ R2, ✗ R3, ✗ R5, ~ R6, ✗ R8, ✗ R9, ✗ R11, ~ R12, ~ R13 |
| F3 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| F4 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ | ✗ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R12, ~ R13 |
| F5 | ~ | ~ | ✓ | ✓ | ~ | ~ | ? | ✓ | ✓ | ✗ | ✗ | ✓ | ~ | ~ R1, ~ R2, ~ R5, ~ R6, ✗ R10, ✗ R11, ~ R13 |
| F6 | ✓ | ? | ? | ? | ~ | ? | ✓ | ✓ | ? | ✗ | ✗ | ✓ | ~ | ~ R5, ✗ R10, ✗ R11, ~ R13 |
| F7 | ~ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ~ | ~ | ~ | ~ R1, ~ R2, ~ R4, ✗ R10, ~ R11, ~ R12, ~ R13 |
| F8 | ✓ | ✗ | ~ | ✓ | ✗ | ✗ | ✓ | ✗ | ✗ | ✓ | ✗ | ✓ | ~ | ✗ R2, ~ R3, ✗ R5, ✗ R6, ✗ R8, ✗ R9, ✗ R11, ~ R13 |
| G1 | ~ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ~ | ~ | ~ | ~ R1, ~ R2, ~ R4, ✗ R10, ~ R11, ~ R12, ~ R13 |
| G2 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| G3 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✗ | ✓ | ✗ | ~ | ~ R1, ~ R2, ~ R9, ✗ R10, ✗ R12, ~ R13 |
| G4 | ~ | ~ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ R1, ~ R2, ~ R5, ✗ R11, ✗ R12, ~ R13 |
| G5 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ✗ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ✗ R12, ~ R13 |
| G6 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| G7 | ~ | ~ | ✓ | ✓ | ~ | ✗ | ✓ | ✓ | ~ | ✗ | ✗ | ✓ | ✓ | ~ R1, ~ R2, ~ R5, ✗ R6, ~ R9, ✗ R10, ✗ R11 |
| G8 | ? | ✗ | ✗ | ? | ~ | ✗ | ✓ | ~ | ✗ | ✗ | ✗ | ~ | ~ | ✗ R2, ✗ R3, ~ R5, ✗ R6, ~ R8, ✗ R9, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| H1 | ~ | ~ | ✗ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ~ | ~ | ~ | ~ R1, ~ R2, ✗ R3, ✗ R10, ~ R11, ~ R12, ~ R13 |
| H2 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| H3 | ✗ | ~ | ✗ | ✓ | ✗ | ~ | ✓ | ✗ | ✗ | ✓ | ✗ | ~ | ~ | ✗ R1, ~ R2, ✗ R3, ✗ R5, ~ R6, ✗ R8, ✗ R9, ✗ R11, ~ R12, ~ R13 |
| H4 | ~ | ~ | ✓ | ✓ | ~ | ✗ | ✓ | ✓ | ~ | ✗ | ✗ | ✓ | ✓ | ~ R1, ~ R2, ~ R5, ✗ R6, ~ R9, ✗ R10, ✗ R11 |
| H5 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ✗ R11, ~ R12, ~ R13 |
| H6 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ~ | ~ | ~ | ~ R1, ~ R2, ✗ R10, ~ R11, ~ R12, ~ R13 |
| H7 | ✓ | ✗ | ~ | ✓ | ✗ | ✗ | ✓ | ✗ | ✗ | ✓ | ✗ | ✓ | ~ | ✗ R2, ~ R3, ✗ R5, ✗ R6, ✗ R8, ✗ R9, ✗ R11, ~ R13 |
| H8 | ✗ | ? | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ | ✓ | ~ | ✗ | ~ | ✗ R1, ✗ R8, ✗ R9, ~ R11, ✗ R12, ~ R13 |
| S1 | ? | ? | ✗ | ? | ~ | ✗ | ✓ | ✗ | ✓ | ~ | ✗ | ✓ | ~ | ✗ R3, ~ R5, ✗ R6, ✗ R8, ~ R10, ✗ R11, ~ R13 |
| S2 | ✗ | ✓ | ✓ | ✓ | ✗ | ✗ | ~ | ✗ | ✗ | ~ | ✗ | ✗ | ~ | ✗ R1, ✗ R5, ✗ R6, ~ R7, ✗ R8, ✗ R9, ~ R10, ✗ R11, ✗ R12, ~ R13 |
| S3 | ~ | ? | ✗ | ✓ | ✗ | ✗ | ✓ | ✗ | ✗ | ~ | ✗ | ✓ | ~ | ~ R1, ✗ R3, ✗ R5, ✗ R6, ✗ R8, ✗ R9, ~ R10, ✗ R11, ~ R13 |
| N0 | ✗ | ✗ | ✗ | ✓ | ✗ | ✗ | ✓ | ✗ | ✗ | ✗ | ✗ | ✓ | ~ | ✗ R1, ✗ R2, ✗ R3, ✗ R5, ✗ R6, ✗ R8, ✗ R9, ✗ R10, ✗ R11, ~ R13 |

R12 is scored in three steps, so that the cost shows: ✓ for a few lines (H4), ~ for one step and one key per signal
(C1, C3), ✗ for a description per device or per group (C4, C5).

Every option in the server scores ~ on R1 and R2 for the same reason: while the ring is silent no software reaches the
devices. The EL2008 then lets go by itself after 100 ms, and what the two drives do is not stated in their manuals.
A function block may go on by itself (round 1), so that no longer counts against R3; the other rows' ~ on R3 that rested
on it are ✓ as well. C2 has lost its reason and is trailing (R12).

## Evaluation

### What the spike showed

`failure-fallback.spike/loss-step.diff`, C1 in a copy of the draft, about 30 lines in `cycle/mod.rs`, a fixed limit of
100 ms, run on the simulated ring; the 233 tests of the two crates it was run with still pass.

- An outage of 200 ms: the lamp stays off afterwards until it is commanded. One of 50 ms changes nothing.
- A stall of 300 ms: the first exchange after it already carries the fallback, and a command queued before is refused.
- PolyMX's sled, moving when a 300 ms outage starts, brakes to a stop afterwards and does not finish its move.
- A function block that sets an output from an input in every period switches it on again by itself in the second
  period after the outage. Open question 6.
- Not shown: a real ring, and what the drives do while it is silent.

### Rejection records

- **H4, G7 (end the process)**, runner-up. R6, as worded: what each output and axis does is the machine's to state.
  Scenario: a terminal is lost while the rest of the ring still hears the server; an output there that should be at
  a stated value (PolyMX's lights are darkest at full voltage) goes to its start level, and the whole ring is taken
  down and started anew. Best variant: start levels stated per signal; one value then serves a cold start and a loss.
  Its other ~ against C1: R5 (clients only see a broken connection), R9.
- **H1 (more causes for the `fallback` block)**. Not applicable as it stands: after a stall the old levels go out
  once, since a block runs after the exchange (R3, a verified must). Best variant, a runner-up: with a hook before the
  exchange. It then costs about what C1 costs, a core step and a table; a block added after it can switch an output on
  again, which C1 does not allow while the ring is lost.
- **F3, G6 (a state to acknowledge)**. R12: an acknowledge that may switch nothing (R3) is one more step for a client
  and one more state to explain, with no requirement that asks for it. G6's first cause is taken into C1.
- **F4, G3 (per group or per signal)**. R12, and R11 is a could that says to fall back to the whole machine when it
  gets complex. Best variant: C1 first; a group map can be added to it without changing what is there.
- **G2, H5 (a number that rises at a loss)**. R12: it reaches every command, driver and client to get what C1 gets by
  overwriting the commanded value. It also catches what C1 lets through: a command given before the client knew that
  is still on its way when a stall of the whole process ends.
- **G1, F7 (builder code while lost)**. R12. A function block can do this beside C1 by reading its level.
- **H6 (builder's functions are told and start over)**. R12. It closes the ~ on R3 only as far as the
  builder's code does it; C2 closes it without the builder.
- **G5 (levels of severity)**. R12: a level per output for failures nobody has named yet; the lasting ones share one
  reaction (R1).
- **F2, H3 (settings in the devices)**. Alone not applicable: an output returns with the next frame (R3, a verified
  must).
- **G4 (the same table in server and devices)**. R12: a description per device model. It is C1 plus the only answer to
  R10, so it can be added to C1 later. EL2008: off, or hold for the whole terminal by turning
  its watchdog off, which Beckhoff warns against. EL4002: default value, ramp or hold per channel. EL2014: per channel.
- **H8 (ask the terminal whether it let go)**. R1: it knows nothing of an axis or a lost terminal. R12: a register
  read per device in the cycle.
- **G8 (lock out after repeated losses)**. No reaction of its own, so not applicable alone (R3). An add-on nobody asked for.
- **F8, H7 (hardware)**. R2 and R8: an axis still moves, and each machine needs its own.
- **N0 (nothing)**. R3, a verified must: outputs return by themselves.

- **S1 (the safety controller)**. Alone it leaves the outputs to return by themselves (R3) and is one machine's
  wiring. As one more output with a fallback it comes free with C1.
- **S2 (setpoints every period)**. R12: every move would be interpolated here instead of by the drive.
- **S3 (matching watchdog times)**. Alone it leaves R3 open. With C1, a limit no longer than the shortest watchdog does
  the same without writing to devices.

### Independent checks

**Bias check.** It read the options before listing its own. Taken over: S1 to S3 as options; that no requirement covers
what a drive does while the ring is silent (R10 speaks of outputs only); that R1 can only hold as "the same end state
once control returns"; that C1's limit must stay below the devices' watchdog or an output returns within it; that
function blocks with a state of their own break R3 (already open question 6); that it is not said whether R3 covers a
restart of the server. Not taken over: C1 hiding the limits of a silent ring; they stand under the matrix for every
option alike.

**Rejection check.** Taken over: H4's record rested on a scenario C1 loses too, now a lost terminal; H1 is not
applicable as it stood; C2 as an option; G2's gain on commands still on their way; G4 and G5 were rejected on
requirements they do not fail; F2, H3 and G8 fail a verified must alone. C1's ✓ on R5 and R9 are design, not in the
spike.

### Harms a few steps ahead, for C1

- A fallback of "on" or "hold" on a terminal that let go: the next exchange switches the output on again without a
  command, against R3. Such a fallback only works while the terminal still hears the server. The start can refuse
  "on" and "hold" for a terminal that lets go by itself, or the value after a silent ring is always the start level.
- The limit is longer than a terminal's own watchdog: outputs drop and come back within it. The limit has to be at
  most the shortest watchdog of the ring's devices (100 ms), or the start refuses it.
- A builder leaves a fallback out. Something has to be the default: the start level is the one that needs no thought.
- A fallback switches on both members of an interlock (the review found this for the `fallback` block). The start has
  to refuse such a file.
- Two tables: a signal's fallback here and the `fallback` block's list for a quiet client. If the block only raises
  the same state (R9), its table can go, and `Supervision` shrinks to a heartbeat and a time.

### The frontier (after round 1's answers)

`frontier.py` on the matrix. Complete designs on it: H4, C3, C4, C5, H6. The other rows it leaves on the frontier are
parts of a design (F1, F5, F6), hardware (F8, H7) or cover only part of the devices (H8, S2). C3, C4 and C5 build on
one another: C4 and C5 add to C3 without changing it.

What an end of the process needs in C3 and H4: a start on a ring with a terminal missing stays in PRE-OP, lists what
is missing and does not look again (`server-architecture.md`, *A ring that does not match the configuration*). So
either the start looks again now and then, or the process ends and starts over until the ring is whole, as in 0.0.5.

### Reversibility

C1's key in the machine file and its level are cheap to change while nothing is in use. H4 is cheap at any time.

## Open questions

15. A clean end of the server during a move: in the draft decision it asks for the start state first and waits for the axes, a stated time at most.
11. Answered on the bench (2026-12-29, EK1100 and EL2008, a small program, not the draft): yes. 50 of 50 rounds undisturbed and four of four after the cable or the 24 V was out; about 0.7 s for a set-up. Not tried: drives, a device with a mailbox, one terminal lost alone.
16. A machine's extra gRPC services (0.0.5's interface among them) hold a clone of the front end's `Clients` since 2026-12-29. C6 keeps that handle through a loss; a design that starts the front end anew would have to hand them a new one.
17. A new reason for a refused command has to be added to the 0.0.5 layer too: `refusal_status` in `polymx-machine/src/interface_of_0_0_5/commands.rs` gives every reason a status code, and six codes make the old client block all later commands (`first-step-call-map.proposal.md`).
14. A set-up resets every device: drives lose their power stage and every output drops for about 0.7 s, also on devices that were never lost. So it may only run when it is needed (the ring is not whole again by itself) and when every device is there again. The server can count the devices without resetting them; whether the count alone is enough on a real ring is not tried (built this way in step 2).
12. Answered in round 2: a release after every loss, "I would say yes"; through a function block, "would be a good utility". Then: "Could a fallback be stateless, so it does not have to be acknowledged? That may not work for some drivers." C7 gives both.
13. Answered in round 2: the server does not start in that state, "that would complicate startup".

1. Answered 2026-12-29: a new command per output or axis; an acknowledge alone may switch nothing.
2. Answered 2026-12-29: a client that goes quiet is kept separate.
3. Answered 2026-12-29: a plate drops only when a release valve opens; setting the terminals' own reaction is nice to have (R10).
4. Answered 2026-12-29: the builder may choose the reach (R11), but the whole machine if that is too complex.
6. Answered in round 1: "Blocks may go on".
7. Answered in round 1: a builder's choice is nice to have, so R6 is a could. C1 and H4 come closer.
8. Does an axis only stop, or is its power stage switched off as well? The user: "Undecided, consider the options."
   - On PolyMX the safety controller may decide it: with `SafetyEthercatSafe` falling back to off, as in 0.0.5, the
     safety logic stops the cell. Opening that signal opened the sled's safety circuit in the test for issue 114.
   - *Stop, stay powered*: the axis holds its place and its reference; an unbraked axis does not coast.
   - *Stop, then off*: as after a restart of 0.0.5; the sled homes again.
10. Inferred, not seen: a drive with a processor leaves OP when its watchdog expires (System Manual p. 313). The draft
    then never sees a whole exchange again, so on a machine with drives an outage past 100 ms would end in a restart
    whatever the design does. To test on the machine; it moves H4 up.
9. Not known: what the iX7NH and the ECOMODUL do while the ring is silent. The ECOMODUL's option for a lost connection (0x6007) reads 0 on the machine, by which its manual lets a move go on; it does not say whether that option covers this case.
5. Unverified and still to ask: R1, R2, R4, R6, R7, R8, R12.

## Sources

| Claim | Source (URL or `file:line`) | Date | Reliability |
|---|---|---|---|
| The EL2008 switches off 100 ms after the last frame, stays in OP and switches on again with the next one | bench, `polymx-demos/RESULTS.md`; EL20xx manual 5.2, section 3.3 | 2026-12-28 | seen and stated |
| Holding outputs on an EL2008 needs its watchdog off, for the whole terminal, from revision -0016 | EL20xx manual; EtherCAT System Manual 6.1.0 p. 299-300 | 2026-12-29 | stated; the installed revision not checked |
| EL4002 per channel: default value, ramp or hold | EL40xx manual 3.5, 0x80n0:05 and :13 | 2026-12-29 | stated (older copy) |
| What the iX7NH does when the ring goes silent | not in its manual | 2026-12-29 | unknown |
| The ECOMODUL's 0x6007 and its value 0 on the machine | object manual p. 226; `ecomodul/HANDOFF.md:50` | 2026-12-29 | stated; whether it covers a silent ring is not |
| A stall in the cycle's sleep is counted as missed only one period later | `ethercat-realtime/src/runtime/mod.rs:122-125` | 2026-12-29 | read |
| Common practice: a value per output, off, hold or substitute; the application switches to it on a wrong working counter | `failure-fallback.discovery/r1-machine-control.md` | 2026-12-29 | partly from search summaries |

| A ring can be set up again in the same process | bench, `polymx-demos/RESULTS.md`; `tx-rx-loop.spike/ring_restart_in_one_process.rs` | 2026-12-29 | seen, without drives |
| Settings for a loss and for a start are kept apart elsewhere: PX4 has a "disarmed" and a "failsafe" value per output, the failsafe default for a parachute being its highest; KNX actuators have one setting for the bus failing and one for its return | docs.px4.io (parameter reference), manualslib.com/manual/1640450, gewiss.com 70194204.pdf | 2026-12-29 | from search summaries, pages not opened |
| Cooling valves are normally chosen to fail open, heating valves closed | control.com/textbook, instrumentationtools.com, cncontrolvalve.com | 2026-12-29 | from search summaries |
| A set-up resets every device, and finding no device is no error | EtherCrab 0.7.1, `src/maindevice.rs`, `init`, `reset_subdevices` | 2026-12-29 | read |

## Round checklist

Round 1 (2026-12-29).

Checklist:
- [x] Log (first round): its path in the report; new or resumed, and what was outdated — new
- [x] Problem (first round): confirmed by the user (the line in *Problem*)
- [x] Scope: split, widened or unchanged — narrowed by the user: a quiet client is separate
- [x] Requirements: new or changed ones, each a need (no mechanism) with reason, source, priority and verified — R9 to R12 added
- [x] Replaced requirements: new IDs, old rows moved; options re-checked from the old matrix column — n/a: none after the options existed
- [x] Written requirements: evidence found for each (commit, decision log) — in the rows' sources
- [x] Deciding unverified requirements: asked this round, or assumptions after "can't answer" — R2, R3's reach, R6, R7, R1; R4, R8, R12 in the follow-up
- [x] Options: added, by the categories of Phase 3
- [x] Searches: recorded in the round's entry; or "no web search", said in the report
- [x] Deciding claims: cross-checked against a second source, or marked unverified
- [x] Matrix: updated
- [x] Rejection records: one per trailing or not applicable option (scenario, best variant, leader's cells compared)
- [x] Harms: scenarios for the leading option
- [x] Reversibility: every option rated; one-way means extra stress-testing, said in the report
- [x] Draft and stress test: of the leading option; the draft's path in the report — `failure-fallback.spike/loss-step.diff`
- [x] Bias check: findings in the log and the report; or "not independent" — *Independent checks*
- [x] Rejection check: findings in the log and the report; verdicts corrected — *Independent checks*
- [x] Ranking change: recorded — C2 added as runner-up; H1 not applicable as it stood
- [x] Report: what changed, recommendation, runner-up, must rejections, the checks' findings
- [x] Questions: deciding unverified ones first, ordered by ranking impact, through the question tool, remarks last
- [x] Pushback: if the user picked a worse option, asked what makes it better — n/a: nothing picked yet

## Rounds

- Round 1 (2026-12-29): 24 options from three searches, 5 more from the checks and the researcher; C1 leads, C2 and H4
  runners-up. C3 (C1 with an end of the process when the ring stays incomplete) then dominates C1. The answers: function blocks may go on, so C2 falls back to trailing; R6 is a could, so H4 comes closer.
- Round 2 (2026-12-29): C6 from the user, proven on the bench to be possible; C7 from the user's question replaces it as
  the leader. No new independent checks were run on C6 and C7.

## Decision

Reviewed by the user on 2026-12-29 ("The decision is accepted, go ahead."). The time is configurable, on their word.
Not done from the research's own checklist: a second independent check, on C7 and what followed it.

**Step 1 is built** (2026-12-30). Settled while building: the limit has to be longer than a period and a lost frame's
wait together (`ethercat-realtime`), so at 10 ms it lies above 40 ms, the default works for periods below 40 ms, and
no period of 50 ms or more starts. Commands in the very first period are refused. On the bench (EK1100, EL2008, 1 and
10 ms) the pauses, the cable and the server's end pass.

**Step 2 is built** (2026-12-30), on the simulated ring only; how it behaves is in `server-architecture.md`, *When
control is lost*. Settled while building: it runs on the mailbox thread; two looks half a second apart have to find
as many devices as at the start; an axis whose drive answers brakes first; what a function block set during the
outage is put back; each device that does not answer has a condition. A drive that was alone off the ring and still
moves when it returns is braked first now, also where no set-up is needed. On the bench (EK1100, EL2008, 1 ms) it passes: the
whole bench off and on, the cable, and the EL2008 lost alone, back in control 1.4 to 1.8 s later. The bench showed one fault: a frame
that came back late ended EtherCrab's loop, and the ring stayed silent for good. The process ends then now, and is started again
(tried on the bench: 50 ms pauses of the server, the 40th caused it).

**A loss of control puts the machine back where it is after a start: nobody has commanded anything yet.**

**In the cycle**, on every machine, without configuration. At the start of a period the core looks how long ago the
last whole exchange was. In the period in which that passes a stated time, 80 ms unless the machine file says otherwise, it does three things once, before the exchange:
every output goes to the value it starts with, every axis is stopped and then switched off, and commands still waiting
for their exchange are answered as refused. Until an exchange is whole again, commands to devices are refused with a reason of
their own; virtual signals take commands as always, or a client's heartbeat would stop with the ring. The order within a period never changes, and the function blocks go on.

**The value an output starts with** is what its device does by itself: off, unless the device table states another for
a model that can store one (a valve centred at 5 V on an EL4002). The driver then writes it into the device and starts
with it. Stated once, so the server and the silent device cannot disagree. That key comes with step 3 of the plan;
until then every output starts off.

**For function blocks**: a level among the cycle's own targets, `bus.in_control` (provisional), on while the last whole
exchange is recent enough. It is off before the first one too, so a start and a return look the same to a block.
Blocks run in every period anyway, so nothing new starts or stops them. What a machine wants beyond the rule is theirs:

- another value on a loss than at a start, where a process goes on by itself (cooling water open while the process is
  hot; closed at a cold start);
- a sequence that begins anew instead of going on halfway;
- telling another controller that the server is not ready;
- holding everything back until someone gives a release.

A block reaches only devices that still hear the server. While the ring is silent only the devices' own settings act.

**Asked for on purpose** (the user: "It would probably be good to have this facility, it seems simpler and more general
for the future"). A function block can ask for the start state with one call in every period it wants it. The core
does the same as after a loss, from the next period on, and it ends when no block asks any more. `bus.in_control` is off
meanwhile, and a refused command names the block that asked. A block must not ask because `bus.in_control` is off: it
would keep itself asking; it reads the ring's own level for that. The server's own end uses the same action: it asks,
waits until the axes stand, a stated time at most, and then stops the cycle, where the draft now ends in the middle of
a move (review of 2026-12-29).

**Choices in it**

- **80 ms, configurable** (`control_lost_after_ms` in `[realtime]`; the start refuses 100 or more): a terminal lets go 100 ms after the
  last frame. The server has to be earlier, or an output drops and comes back within the limit without a command.
- **An axis is switched off**, as after a start, and waits for `Enable`. It keeps its reference only where its signal
  states `keeps_reference`. The cost: after a stall of 80 ms PolyMX's sled is homed again.
- **No release in the core.** Nothing old returns. PolyMX's Reset button has another purpose (the user, 2026-12-29).
- **The `fallback` block type** stays as it is, for a client that goes quiet. The ring works then, so the block reaches
  every output and can do what the core cannot after a loss: hold a vacuum, only stop an axis.

**The ring is set up again in the same process**, on a thread of its own, when frames come back, every declared device
answers and the exchange still is not whole. The cycle goes on meanwhile and serves clients. The drivers begin anew, so
an axis needs its enable, and a home where it lost its reference. This replaces "a lost terminal waits for a restart".

**What clients see**: `bus.in_control`, the reason on every refused command, and log lines when control is lost and
back, with the cause: no frame back, devices missing, or the server late.

**Why**: one behaviour for every cause, a start included (R1); no old command returns (R3); clients stay connected
(R14); a builder's exceptions have a place that exists already (R6, R8, R9); the core gets one time and one level (R12).

**Rejected**: a fallback key on every signal, and a trigger key on the `fallback` block (a second statement of what the
device does by itself; no machine in view needs one); running the blocks before the exchange while control is lost
("This seems error prone"); a latched state with a release; the whole realtime part started anew (C8: every device is
reset for a short stall too, and what clients wrote to virtual signals is lost); ending the process; per group or per
device model (complexity; can be added).

**Known gaps**: while the ring is silent only the devices act, and what the two drives do then is not known; a set-up
with drives was never tried; a function block that acts by itself goes on at once, and a client's next command is taken as soon as the
ring is back.

**Plan**: 1. the core's rule, its level, a block's asking and the server's end, on the simulated ring and the bench. 2. The set-up in the same
process. 3. After a test on the machine: the devices' own settings, in the device table (C4).

