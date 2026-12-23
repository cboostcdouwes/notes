# Brief for an option generator

You generate options for a design problem from a fresh start. You get the problem, its requirements and a lens,
not the researcher's options or the chat, so nothing narrows where you look. Don't rank or judge the options; drop
only ones that plainly can't work.

## Context

A machine controller is one server process. Its realtime part is settled and not part of the problem: one thread
runs a loop with a fixed period (1 to 10 ms), exchanges with the machine's hardware (inputs, outputs, servo axes)
once per period, and runs a small amount of heavily reviewed machine code in that loop. That thread shares
nothing with the rest of the process but one narrow interface, called the port, which has exactly one owner on
the other side: a bounded queue of commands going in (one writer), the latest complete state coming out once per
period, and a bounded queue of events coming out (the outcome of each command; each change of a value), read by
one thread. Everything on the realtime thread's side of the port neither waits nor allocates.

The problem is everything on the other side of the port: the front end.

## Problem

Programs use a machine through the server: they give commands, learn what came of each, and get the values they
asked for. Each of them gets what it asked for and nothing else. Programs of different kinds are connected at the
same time: some run on the machine's own computer and need little delay, others reach it over a network. A machine
also has behaviour that must be faster than such a program can be, yet does not have to happen within a period of
the realtime loop: that behaviour has a place in the server, is written by the machine's own crate (the generic
server knows no machine), and adding it does not change the generic server. None of this can delay the realtime
loop.

Two examples of such behaviour, from the machine's owner:

- A plotter on a linkage. Client programs send batches of nodes of a Bézier path. The front end makes linear moves
  of them and submits those quickly enough. The realtime part interpolates the moves and does the linkage's
  inverse kinematics.
- A hand-over on a production machine: about ten steps, each "command an output, then wait for an input to
  change". Run from a client program each step costs tens of milliseconds; run in the server it could react
  within a period or two.

The front end also gives clients abstractions of the machine: two axes that lift one thing shown as one axis, a
light's calibration curve, an offset. Clients then do not deal with calibration or limits.

## Requirements

| # | Requirement | Reason (what breaks without it) | Source | Priority | Verified |
|---|---|---|---|---|---|
| R1 | A client gets what it asked for and nothing else: the outcomes of its own commands, the values and changes of the targets it named | Work is wasted, and latency may rise: "Clients don't care about signals they don't ask about" | user, 2026-12-23 | must | yes |
| R2 | Nothing above the port can delay the cycle | The split's reason: a client or handler that delays the cycle makes the machine miss periods | the settled design | must | yes |
| R3 | Every command a client gave is carried out, also when the client is gone by then | A client can be a script that gives one command and disconnects at once | user, 2026-12-23 | must | yes; for a command that still waits for room when its client is gone "either is fine" |
| R4 | No command goes ahead of another | The server is not a safety system; a privileged kind of message would make it look like one | user, 2026-12-23 | must | yes |
| R5 | While the command queue is full a client's command waits, up to a time the machine configures, before it fails | A client should get more latency, not a rejection | user, 2026-12-17 and 2026-12-22 | should | yes |
| R6 | The outcome of every command that was taken reaches the client that gave it, while that client is there | A client that does not learn the outcome cannot know whether the machine acted | the settled design | must | no |
| R7 | A client that reads slowly, or stops reading, costs no other client anything | | inferred | must | no |
| R8 | What a client did not get, though it asked for it, is visible to that client | "Loss is always visible" holds below the port  | inferred | should | no |
| R9 | Programs on the machine's own computer are served with little delay, at the same time as programs over a network | "It is only an example, if the single transport is fast enough that would be fine too" | user, 2026-12-23 | could | yes |
| R10 | A machine's behaviour that gains from a fast reaction, but is not critical, has a place in the server outside the realtime part, written in the machine's crate; adding it changes no generic crate | In a client each step costs tens of milliseconds (the flipper hand-over: about ten steps per plate). In the realtime part it does not belong: that part "needs to stay small so that it can handle the guards and cycle functions effectively, and because all code in the realtime system is heavily scrutinized" | user, 2026-12-23 | must | yes |
| R11 | Such behaviour reacts to a change, and has its next command taken, clearly faster than a client can: the fewer periods the better; no fixed number | Its gain is the time saved per step: "If each of these could be handled in the server instead and save 50ms ... The cycle would become 0.5s faster" | user, 2026-12-23 | must | yes |
| R12 | What the front end makes of the machine is what clients use: a client does not deal with the calibration of lights or the limits of axes | "clients do not have to worry about things like the exact calibration of lights or limits of axes after that's done" | user, 2026-12-23 | should | yes |
| R13 | A client can get values at an interval, and changes when they happen | Periodic values and edges are two needs (user, 2026-12-15) | user, 2026-12-15 | should | no |
| R14 | The generic parts stay small enough to review | The user reviews all code | user, 2026-12-21 | should | no |
| R15 | Another way of connecting is added without changing what exists | | inferred from R9 | could | no |
| R16 | A client that waits for a signal needs no more than following that target; a fast reaction to a condition is a virtual signal | | user, 2026-12-23 | won't (a condition checked above the port) | yes |
| R17 | A single signal of the machine can still be driven and read with the front end's abstractions in place | Debugging and calibration | user, 2026-12-23: "One other requirement might be" | should | no |
| R18 | It works soon | "Ideally ASAP" | user, 2026-12-23 | should | yes |


## Steps

1. **Find the problem before solving it.** Restate it in your lens's terms: within your lens, pick the fields that
   seem furthest from the problem but serve the same purpose, and name what they call this problem. Add two or
   three other formulations: wider, narrower, and inverted (what if the need went away?).
2. **Search under those names** on the web (load the search tool first if it isn't loaded): how those fields
   solve it, solutions that serve the same purpose by a different mechanism, existing tools, libraries and
   standards.
3. **Titles first.** Write at least fifteen short titles before working any out; the later ones tend to be the
   more original; include a few you think unlikely to be chosen. Then rewrite them to be more different from each
   other, and drop near duplicates.
4. **Work out the eight most different**: what it is, where it comes from (a source URL), what it would cost.

## Answer

Write your report to the file your prompt names: the reformulations, the worked-out options with their sources,
and the other titles, one line each. Start the line of each worked-out option with its ID: the letter the prompt
gives you and a number, then a full stop and a one-sentence summary (`F1. A switchboard that ...`), with the
working-out in the lines below it. Your final message: the file's path and the eight titles, nothing more.

Never put names of people, companies or this project in a web search.
