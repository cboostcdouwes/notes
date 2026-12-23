# Front end: how programs use the machine through the split server, and where a machine's fast behaviour lives

## Problem

Not confirmed yet (written back to the user on 2026-12-23).

Programs use a machine through the split server: they give commands, learn what came of each, and get the
values they asked for. Each of them gets what it asked for and nothing else. Programs of different kinds are
connected at the same time: some run on the machine's own computer and need little delay, others reach it over a
network. A machine also has behaviour that must be faster than such a program can be, yet does not have to happen
within a cycle: that behaviour has a place in the server, is written by the machine's own crate, and adding it
does not change the generic server. None of this can delay the cycle.

Out of scope: the cycle and everything below the port; the gRPC interface's own definition and the Python client
(user, 2026-12-22: "the gRPC server will come later, after the generic frontend crate").

## Situation

What exists now:

- **0.0.5** (`/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat`): gRPC handlers on tokio tasks call the drivers
  directly (`server/src/*_impl.rs`, about 6 000 lines). One service per device kind (`server/proto/`). The
  handlers also hold machine behaviour: the light lift's two axes as one, its offset, the lights' curve
  (`light_lift_impl.rs`, 1 456 lines), the stop record (`safety_impl.rs`), the fault history (`faults_impl.rs`),
  sessions and heartbeats (`bus_impl.rs`, `io_impl.rs`). Read: file names, sizes and imports only.
- **Its clients**: the Python package `client/ethercat_client`, which the QC application imports while the server
  is a process of its own (`decisions.md`, 2026-11-03); the debug panel (`client/debug_panel.py`,
  `serve_panel.py`); test scripts. A client's replies come 12 to 20 ms apart with a worst gap of 560 ms measured,
  against a 10 ms cycle (`decisions.md`, 2026-11-03).
- **The split server's trial** (`function-blocks.draft/`): everything below the port is built. The port
  (`crates/ethercat-port`) has one owner per end: one writer of commands, one thread that reads updates. It
  carries a fixed description, commands in, the latest state, and events (a command's outcome; a target's
  change). `server-architecture.md`, section 5.
- **Above the port** the trial has `crates/ethercat-frontend` with `SharedPort` (Claude, 2026-12-22): one thread
  reads the port, every client gets the whole state and every change.
- **The split proposal's concept** (`old/ethercat-server-split-architecture-proposal.md`, "Inside";
  `old/proposal-thread-structure.svg`; prototype `~/Cboost/nl-cboost-ethercat-lib/crates/ethercat-grpc`): a pump
  thread as the port's one reader, which republished the whole state to every handler, a ledger of command ids
  and outcomes per client, and a server that takes any stream of connections.
- **A layer for machine behaviour above the port** was proposed on 2026-12-15 and never decided
  (`composition-layer.md`): it takes the realtime part's port and gives a port of the same shape.

What is wrong with it:

- `SharedPort` is not accepted (user, 2026-12-23): "it exposes all information to all clients, while the system
  is designed to only provide messages to those clients that need it, for instance to clients waiting for a
  signal."
- The layer as a port on both sides (user, 2026-12-23): "sounds like it would be too restrictive, but that is my
  gut feeling. It would probably also cause delays because of the extra queues, I'm thinking of maybe something
  like a trait instead." The chat that keeps `composition-layer.md` found that such a layer needs three additions
  to the port and makes a command wait up to one period longer (`server-architecture.unsettled.md`, section 6).
- Nothing in the trial serves a client, so the split server cannot replace 0.0.5.

What it is part of:

- The split server, "the basis for the next version" (user, 2026-12-22). Below the port the design is settled and
  built (`server-architecture.md`).
- It blocks: the generic crate for a gRPC server, the client protocol, the Python client, converting 0.0.5.
- It waits on nothing.

How the user sees the parts (user, 2026-12-23; `server-architecture.md`, *What belongs where*), with a plotter on
a linkage:

- Clients: general behaviour, latency can be large; batches of nodes on a Bézier path.
- Front end: fast, but not realtime; takes the nodes, makes linear moves of them, submits them to the port "with
  enough speed".
- Realtime part: hard realtime; interpolates the linear moves and does the linkage's inverse kinematics.

What the user values (from this project's earlier decisions):

- A core that does not have to change beyond a certain point; machines add to it (user, 2026-12-21).
- Little code to review: the user reviews all of it (user, 2026-12-21).
- Existing libraries where they fit (user, 2026-12-22).
- No safety claims: "This smells like a safety system, which is explicitly not something that this library is
  designed to do" (user, 2026-12-23).

Not known (asked on 2026-12-23):

- Whether "only the messages a client needs" protects against wasted work, or against a client seeing what is not
  meant for it. assumed: wasted work.
- Which program on the machine's own computer would use shared memory, and what it needs of it. assumed: none
  exists yet.
- How fast "fast, but not realtime" is: how many periods late such behaviour may see the state or have its
  command taken. assumed: unknown.
- Which of PolyMX's behaviours belong in that place. assumed: the light lift as one axis, its offset, the lights'
  curve.
- When this has to work. assumed: no date.

## Related decisions

- Parent: none. Sibling: `device-support-growth.md` (the driver extension point, below the port), decided.
- Later decisions that build on this one, not opened: the gRPC interface and the Python client; converting
  0.0.5.

## Requirements

| # | Requirement | Reason (what breaks without it) | Source | Priority | Verified |
|---|---|---|---|---|---|
| R1 | A client gets what it asked for and nothing else: the outcomes of its own commands, the values and changes of the targets it named | | user, 2026-12-23 (on `SharedPort`) | must | no: reason not known |
| R2 | Nothing above the port can delay the cycle | The split's reason: a client or handler that delays the cycle makes the machine miss periods | `server-architecture.md` §2, §5 (user-reviewed design) | must | yes |
| R3 | Every command a client gave is carried out, also when the client is gone by then | A client can be a script that gives one command and disconnects at once | user, 2026-12-23 | must | yes; open: also a command that still waits for room |
| R4 | No command goes ahead of another | The server is not a safety system; a privileged kind of message would make it look like one | user, 2026-12-23 | must | yes |
| R5 | While the command queue is full a client's command waits, up to a time the machine configures, before it fails | A client should get more latency, not a rejection | user, 2026-12-17 and 2026-12-22 | should | yes |
| R6 | The outcome of every command that was taken reaches the client that gave it, while that client is there | A client that does not learn the outcome cannot know whether the machine acted | `server-architecture.md` §4 | must | no |
| R7 | A client that reads slowly, or stops reading, costs no other client anything | | inferred | must | no |
| R8 | What a client did not get, though it asked for it, is visible to that client | "Loss is always visible" holds below the port (`server-architecture.md` §5) | inferred from §5 | should | no |
| R9 | Programs connected in different ways are served at the same time: on the machine's own computer with little delay, and over a network | | user, 2026-12-23: "it would be nice" | could | no |
| R10 | A machine's behaviour that is fast but not realtime has a place in the server, written in the machine's crate; adding it changes no generic crate | Another machine must not need a changed generic server (`server-architecture.md` §1) | user, 2026-12-23 | must | no |
| R11 | That behaviour is fast enough for its job: it sees the state and has its commands taken with a delay the machine can bear | The plotter's moves must reach the port "with enough speed"; the user fears delays of extra queues | user, 2026-12-23 | must | no: no number |
| R12 | To a client, what such behaviour offers looks like what the realtime part offers: it is described, commanded and followed the same way | Client code for a combined axis is the same as for one axis | `composition-layer.md` (Claude, not judged by the user) | should | no |
| R13 | A client can get values at an interval, and changes when they happen | Periodic values and edges are two needs (user, 2026-12-15) | user, 2026-12-15, relayed in `composition-layer.md` | should | no |
| R14 | The generic parts stay small enough to review | The user reviews all code | user, 2026-12-21 | should | no |
| R15 | Another way of connecting is added without changing what exists | | inferred from R9 | could | no |
| R16 | A client that waits for a signal needs no more than following that target; a fast reaction to a condition is a virtual signal | | user, 2026-12-23 | won't (a condition checked above the port) | yes |

## Options

Proposals already on the table, none judged:

| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| U1 | The user's: a pump thread as in the split proposal's concept, with a possible abstraction layer | | | | not judged yet |
| U2 | The user's: the layer for machine behaviour as "something like a trait" in place of a port on both sides | | | | not judged yet |
| U3 | The user's: several transports at once, such as shared memory and a network socket | | | | not judged yet |
| C1 | Claude's, 2026-12-23: a pump with requests per client and a bounded queue of messages per client; transports as crates (`server-architecture.unsettled.md`, section 6) | | | | not judged yet |
| C2 | Claude's, 2026-12-15: the layer takes a port and gives a port (`composition-layer.md`) | | | | not judged yet; the user doubts it |
| C3 | Claude's, 2026-12-22: `SharedPort`, everything to every client | | | | not accepted by the user |

## Open questions

1. What R1 protects: wasted work, or a client seeing what is not meant for it. Decides whether filtering may
   happen at the edge.
2. Whether R3 covers a command that still waits for room when its client is gone, and what then becomes of R5's
   time limit.
3. R9: which program uses the near connection and what it needs. Decides its priority, and what the generic part
   may assume of a transport.
4. R11: the delay fast behaviour can bear, in periods. Decides whether queues between it and the cycle are
   acceptable.
5. R10: which behaviours of PolyMX go there, and whether such behaviour may keep state.
6. R12: whether clients must see composed things as targets.
7. When it has to work.
