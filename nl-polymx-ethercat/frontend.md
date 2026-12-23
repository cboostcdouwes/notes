# Front end: how programs use the machine through the split server, and where a machine's fast behaviour lives

## Problem

Confirmed by the user: 2026-12-23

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

Answered by the user on 2026-12-23:

- "Only the messages a client needs" is about wasted work and latency, not about hiding anything.
- Shared memory is an example. One way of connecting is enough if it is fast enough; the user asked for a test of
  gRPC between two Docker containers.
- "Fast, but not realtime" is anything that gains from a fast reaction without being critical. The user's case:
  the flipper taking a plate from the sled, about ten steps of a command and a wait for a signal, each of which
  could save about 50 ms (the user's estimate) when run in the server. In the QC application the steps are
  handlers of a ROS 2 node (`nl-polymx-aqc-application/source/polymx_qc_app/polymx_qc_app/flip_controller/node.py`,
  read by its function names only); its `vacuum_on` polls `FlipperVacuumPresent` with a debounce and then waits a
  fixed settle time.
- When: "Ideally ASAP".

## Related decisions

- Parent: none. Sibling: `device-support-growth.md` (the driver extension point, below the port), decided.
- Later decisions that build on this one, not opened: the gRPC interface and the Python client; converting
  0.0.5.

## Requirements

| # | Requirement | Reason (what breaks without it) | Source | Priority | Verified |
|---|---|---|---|---|---|
| R1 | A client gets what it asked for and nothing else: the outcomes of its own commands, the values and changes of the targets it named | Work is wasted, and latency may rise: "Clients don't care about signals they don't ask about" | user, 2026-12-23 | must | yes |
| R2 | Nothing above the port can delay the cycle | The split's reason: a client or handler that delays the cycle makes the machine miss periods | `server-architecture.md` §2, §5 (user-reviewed design) | must | yes |
| R3 | A client's leaving cancels no command it gave: the command meets the guards and the queue as any other | A client can be a script that gives one command and disconnects at once | user, 2026-12-23 | must | yes; for a command that still waits for room when its client is gone "either is fine" |
| R4 | No command goes ahead of another | The server is not a safety system; a privileged kind of message would make it look like one | user, 2026-12-23 | must | yes |
| R5 | While the command queue is full a client's command waits, up to a time the machine configures, before it fails | A client should get more latency, not a rejection | user, 2026-12-17 and 2026-12-22 | should | yes |
| R6 | The outcome of every command that was taken reaches the client that gave it, while that client is there | A client that does not learn the outcome cannot know whether the machine acted | `server-architecture.md` §4; user, round 1 | must | yes |
| R9 | Programs on the machine's own computer are served with little delay, at the same time as programs over a network | "It is only an example, if the single transport is fast enough that would be fine too" | user, 2026-12-23 | won't | yes: "It's good that the socket alone seems to be sufficient, that would mean only one transport is needed and the design can simplify" (user, 2026-12-23, on the measured 0.1 ms per round trip, `grpc-latency.spike/RESULTS.md`). Comes back when a program needs less delay than a socket gives, or when a network proves too slow for a remote client |
| R10c | A machine's behaviour of the kind "command, wait for a signal" is written as a function block. Behaviour that computes or allocates, which a function block may not, gets a place in the front end later, as an optional module (replaces R10b) | Measured: 7 periods as a function block against 10 in the front end, and nothing has to be built; the plotter's making of moves does not fit a function block | user, 2026-12-23: "That sounds good" to Claude's recommendation | must for function blocks; won't for now for the front-end module (keep room, R20) | yes |
| R11 | Such behaviour reacts to a change, and has its next command taken, clearly faster than a client can: the fewer periods the better; no fixed number | Its gain is the time saved per step: "If each of these could be handled in the server instead and save 50ms ... The cycle would become 0.5s faster" | user, 2026-12-23 | must | yes; measured later by `flipper-handover-performance-test.md`. Fixed waits in a step (debounce, settle time) are not reaction time and are not saved |
| R12 | What the front end makes of the machine is what clients use, as targets in the one description: a client does not deal with the calibration of lights or the limits of axes, and one debug panel serves every machine | "clients do not have to worry about things like the exact calibration of lights or limits of axes after that's done" | user, 2026-12-23 | should | yes. Conversions and limits below the port already do part of it; what remains is what spans targets: two axes as one, an offset, a curve |
| R13 | A client can get values at an interval, and changes when they happen; a value that moves all the time (an analog input, a position) reports no changes and is read at an interval | Periodic values and edges are two needs (user, 2026-12-15) | user, 2026-12-15, relayed in `composition-layer.md` | should | no |
| R14 | The generic parts stay small enough to review | The user reviews all code | user, 2026-12-21; round 1 | should | yes |
| R15 | Another way of connecting, such as ROS nodes, can be added later without changing what exists | "Other frontends could also work, like ROS nodes, so those are not excluded" | user, round 1 | should | yes |
| R16 | Clients get no way to state a condition for the server to check: a client that waits for a signal follows that target; a fast reaction is the machine's own code | | user, 2026-12-23 | won't (a condition checked above the port) | yes |
| R17 | A single signal of the machine can still be driven and read with the front end's abstractions in place; a command to it and a behaviour's commands both go through, in arrival order | Debugging and calibration | user, 2026-12-23; round 1: "Both go through" | should | yes |
| R20 | Behaviours are optional: a machine that uses none pays nothing for them, and the code without them stays simple; they are a module of their own | "so that any machine that does not use it does not suffer the costs, and so the the code without it stays simple. Make sure behaviors are in their own module" | user, 2026-12-23 | must | yes |
| R21 | A client that stops reading its messages is disconnected; that ends what it was owed (R6) | The user's choice over an unbounded queue and over keeping only the latest value | user, 2026-12-23 | should | yes |
| R19 | A client gives a behaviour data of a kind the port does not have, such as path nodes; a machine adds calls of its own as an extra layer | The plotter; "in the future there could theoretically be a machine that wants to add its own calls" | user, round 1 | won't (keep room) | yes |
| R18 | It works soon | "Ideally ASAP" | user, 2026-12-23 | should | yes |

## Options

Three questions are in every option: how a client gets what it asked for (delivery), where and how a machine's
fast behaviour runs (behaviour), and how the machine's targets become what clients use (abstraction). K1 to K9
are whole designs; the rows under them are the proposals and the generators' options, each naming in its summary
the design it joins and why.

The design-space map, by where behaviour runs and what form it has:

| | Straight-line code | Step function | Data | Outside the process's own code |
|---|---|---|---|---|
| In the cycle | K9 | (the cycle functions of today) | | |
| On the thread that reads the port | K1 (H1, F2) | K1 (H5, G2, J5) | K5 | K6 |
| On a thread or task of its own in the server | K2 | K4 | | K6 |
| Behind queues of its own | K3 | K4 (F3) | | |
| In a client | K8 | K8 | K5 (J8, given by a client) | |

The bias check named three options the map lacked: K10, K11 and K12.

| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| K1 | (after round 1's answers: leading) One thread above the port. It reads the port, keeps what each client asked for and gives each only that, calls the machine's own targets (a trait the machine's crate implements), and runs the machine's behaviours on that same thread, polled after every published state | R1, R6 to R8, R10 to R13, R17; a fixed order between behaviours, one whole state per poll, tested by stepping | A behaviour that computes long, hangs or panics stops delivery to every client, and with the events unread the cycle stops taking commands | costly: the client handle and the target trait are what machines and transports are written against | leading on a tie-break: the user's lean, the fewest parts; its spike runs |
| K2 | As K1 for delivery and for the machine's targets. Behaviours are resident clients: code of the machine's crate that holds the same client handle a transport holds, each on a thread or task of its own | As K1 without its cost; the same behaviour can run outside the server for comparison | Behaviours run beside each other: the order between two is not fixed, and a test waits for a resident instead of stepping it. The machine's targets still run on the delivering thread, so a slow one delays clients | costly, as K1 | no design of its own any more: the spike shows that K1's client handle already allows it |
| K3 | A stack of layers, each with the port's shape on both sides and queues and a thread of its own, under the delivering thread | R12; each layer is a part of its own | With the port as it is, one more period per layer (measured: 3 against 2); additions to the port to remove that and to pass on losses; ids and outcomes translated per layer | costly | trailing (R14, R18; R11 with the port as it is) |
| K4 | The realtime crate's model run again above the port: sequences, guards, conversions, virtual signals, on the thread that reads the port (J1) or on a cycle of its own (F3) | One way of writing machine code in both places | `Io` (509 lines) and `Config` (383 lines) of the realtime crate made generic over what backs them, or copied; a `set` that can fail, and late | costly | trailing (R14, R18) |
| K5 | Behaviour as data: a list of steps "command, wait for this change, else", run by the delivering thread; given by the machine's crate (G4, F1). Given by a client (H3, J8) it is what R16 leaves out | The hand-over fits; no executor for code | The plotter's computing does not fit; the step format grows into a language | costly: a format | trailing (R10) |
| K6 | Behaviour as sandboxed modules (scripts or WebAssembly) the generic server loads | A fault is contained; no rebuild of the server | A host interface to design and keep stable, an engine as a dependency, a second build target | one-way: the host interface | trailing (R18; R14 partly; R11 not known) |
| K7 | Everything to every reader: a broadcast ring or `SharedPort`, each reader filters for itself | Least code | Work per reader for every change, asked for or not | cheap | not applicable (R1, must) |
| K8 | Nothing in the server: behaviour stays in clients, which are made faster (a local client in Rust) | No design | Every step still crosses a connection and a client's scheduling | cheap | not applicable (R10, must) |
| K9 | Behaviour as sequences in the realtime part, which has them today | Fastest: one period less | The realtime part grows with every machine's behaviour | cheap | reopened by the user on 2026-12-23 ("Maybe it would actually be better to put behaviors in function blocks"); see *Behaviours as function blocks or in the front end* |
| K10 | As K2, with one difference: the machine's behaviours are polled by one executor on a behaviours thread, in the order added, once for every published state. A behaviour that computes long gets a thread of its own, as in K2. Proposed by the bias check | As K2; a fixed order and stepping as in K1; a behaviour cannot stop delivery | An executor in the generic crate (the realtime crate's, for sequences, is 85 lines) | costly, as K1 | runner-up on a tie-break: its thread and fixed order answer no requirement since round 1's answers |
| K11 | Behaviour in a process of its own on the same PC, as a fast client. From the bias check (a title of generator F) | A crash of a behaviour is contained; measured: about 0.1 ms per round trip | The machine's abstractions are then in a client too, or in every client | cheap | not applicable (R10, must); its reason is questioned by the measurement, open question 7 |
| K12 | Delivery by an existing bus or server (OPC UA, Zenoh, DDS) in place of a thread of our own. From the bias check | Interest per client, several ways of connecting and loss reporting exist there | Not researched this round: how R3, R5 and R6 map onto it; whether gRPC is fixed (open question 8) | costly | not judged: open question 8 |
| D1 | Delivery by a pump thread of our own, a client handle, and one transport crate that carries the handle's requests and messages over gRPC (round 2; the delivery part of K1) | R1, R3 to R6, R13, R15; spiked in 191 lines with A1 | The transport and its protocol are still to write | costly: the handle; one-way: the protocol clients speak | leading for the handle; as the first transport, gRPC against D2 to D4 is the fair comparison, see *Evaluation* |
| D2 | Delivery by an OPC UA server in the process (`async-opcua`), fed by a reader thread of our own | Description, subscriptions with intervals and method calls exist in the standard; Python client exists | Node tree, feeding of changes, holding a call until its outcome, the wait on a full queue; server pre-1.0, MPL-2.0, Python client LGPL-3.0; drops gRPC | one-way: the protocol clients speak | trailing (R14, R18) |
| D3 | Delivery by Zenoh, fed by a reader thread of our own | Publish and subscribe per target, queries for commands, shared memory and TCP; EPL-2.0 or Apache-2.0 | Key scheme, encoding, command handling, readings at an interval, the wait on a full queue; it cannot disconnect a client that stops reading; 44 direct dependencies; drops gRPC | one-way: the protocol clients speak | trailing (R14, R18) |
| D4 | The front end as a ROS 2 node (`r2r`), fed by a reader thread of our own | Services or actions for commands, a topic per target; the QC application is built of ROS 2 nodes | Every client has to be a ROS 2 participant; a message package; QoS mismatches give no data without an error; drops gRPC | one-way: the protocol clients speak | trailing (R14, R18); stays possible later as a second front end on D1's handle (R15) |
| A1 | Abstractions as targets of the front end's own: a trait the machine's crate implements per target. A command is turned into the machine's commands on the caller's thread and goes into the queue as one; its value is made of readings on the pump thread while a client follows it (the user's split; round 2; U2, G8, H6) | R12, R17; spiked: one command to a target of two outputs has its outcome as fast as one to a single output | The description clients get has to include these targets; a target that needs memory of its own does not fit | costly: the trait is what machines are written against | leading, not yet shown on the light lift; A4 is close and waits on open questions 5 to 7 |
| A2 | Abstractions as layers that each wrap the whole machine behind one interface, run by calls (G1, F6, J3) | R12, R17; a layer can hide or rename targets | Every layer passes on everything it does not change; ids and outcomes translated per layer | costly | trailing (R14) |
| A3 | Abstractions as function blocks with virtual signals of the kinds there are, a boolean and a number (what the project has) | Nothing to build; fastest | A combined lift is then two numbers and a boolean, not an axis; limits on a virtual signal are postponed; every abstraction is realtime code | cheap | runner-up: fits small cases today, and is a machine's own choice per case |
| A4 | A virtual target of any kind in the realtime part, backed by a function block: a virtual axis | R12 in full, in the cycle | A change to the realtime crate, which is to stay fixed; every abstraction is realtime code | costly | runner-up with A3: the only one that meets R12 in full in the cycle; its size is not estimated |
| A5 | Abstractions in the client library | No server code | Per client language; a debug panel shows none of them | cheap | trailing (R12) |
| U1 | (joins K1, K2: the pump is the one thread that reads the port in both) The user's: a pump thread as in the split proposal's concept, with a possible abstraction layer | | | | see its row |
| U2 | (joins K1, K2: the trait is how the machine adds its targets there, called on the thread that reads the port) The user's: the layer for machine behaviour as "something like a trait" in place of a port on both sides | | | | see its row |
| U3 | (joins K1, K2: a transport is a crate that carries a client's requests and messages; every design with one delivering thread has room for several) The user's: several transports at once, such as shared memory and a network socket | | | | see its row |
| C1 | (joins K1, K2: their delivery part) Claude's, 2026-12-23: a pump with requests per client and a bounded queue of messages per client; transports as crates (`server-architecture.unsettled.md`, section 6) | | | | see its row |
| C2 | (joins K3: it is K3) Claude's, 2026-12-15: the layer takes a port and gives a port (`composition-layer.md`) | | | | see its row |
| C3 | (joins K7: everything to every reader) Claude's, 2026-12-22: `SharedPort`, everything to every client | | | | see its row |
| H1 | (joins K1: behaviour polled on the thread that reads the port) Machine behaviour is written as ordinary `async fn` sequences, run by a single-threaded executor on the thread that owns the port. | | | | see its row; from r1-other-software.md |
| H2 | (joins K2: behaviour as a resident client) Machine behaviour is just another client, linked into the server and using the same client interface as remote ones over an in-memory transport. | | | | see its row; from r1-other-software.md |
| H3 | (joins K5: steps as data) A client or the machine crate submits a whole chain of "command" and "wait for this change" steps as data, and the server runs it, cancelling the rest when a st | | | | see its row; from r1-other-software.md |
| H4 | (joins K6: a sandbox) Machine behaviour is a sandboxed script or WebAssembly module that the machine crate ships and the generic server runs. | | | | see its row; from r1-other-software.md |
| H5 | (joins K1: the same place as K1, with a step function where K1 has a sequence; kept as the question of how a behaviour is written) Machine behaviour is level-triggered: on every new state a pure function compares what is with what is wanted and returns the commands to give now. | | | | see its row; from r1-other-software.md |
| H6 | (joins K1, K2: their abstraction part: targets made of lower targets) The front end is a tree of virtual targets, each a materialised view over lower ones, and clients and behaviour see only that tree. | | | | see its row; from r1-other-software.md |
| H7 | (joins K1, K2: their delivery part) Each client has its own mailbox that keeps outcomes and changes in order up to a bound, merges periodic values to the latest, and tells the client what was drop | | | | see its row; from r1-other-software.md |
| H8 | (joins K1, K2: a way to write one behaviour, the plotter's feeder, in either; no design of its own) Streaming work such as the plotter is fed like audio: the behaviour keeps the command queue filled to a chosen lookahead and computes more when a low-water mark | | | | see its row; from r1-other-software.md |
| G1 | (joins K10, K2, K1: layers composed by an interface and run by calls are one way to make the machine's targets there; with a queue and a thread per layer it is K3) A stack of layers, each offering upward the same port-shaped interface it consumes downward (from subsumption and layered motor control). | | | | see its row; from r1-far-fields.md |
| G2 | (joins K1: as H5, with one loop for requests and states) A common-control exchange: one run-to-completion loop that owns the port and steps a small state record for every live client command and every behaviour (the r | | | | see its row; from r1-far-fields.md |
| G3 | (joins K2: as H2) The expediter: a machine behaviour is an ordinary client that happens to live in the server process, using the same client API over an in-memory connection. | | | | see its row; from r1-far-fields.md |
| G4 | (joins K5: as H3) Conditional clearances: a behaviour is data, a list of steps "when condition, command, expect within time, else", which the port owner executes. | | | | see its row; from r1-far-fields.md |
| G5 | (joins K1, K2: as H8) A pattern generator per behaviour: a free-running producer with its own rhythm that clients only modulate, fed back by events. | | | | see its row; from r1-far-fields.md |
| G6 | (joins K1, K2: their delivery part) Reporting contracts with a loss flag: a client's connection is a set of contracts (periodic "how often", event "what changed", demand "what now"), and each has  | | | | see its row; from r1-far-fields.md |
| G7 | (joins K1, K2: an addition to either: who may command a target that a behaviour uses; open question 3) Route setting: before acting, a behaviour or client sets a route, a named claim on the outputs and axes it will use, granted whole and released step by step, wi | | | | see its row; from r1-far-fields.md |
| G8 | (joins K1, K2: as H6, declared as mappings both ways) Motor synergies: the machine is described to clients as a table of virtual targets, each a declared mapping onto real ones, applied in both directions. | | | | see its row; from r1-far-fields.md |
| J1 | (joins K4: a second cycle with the realtime crate's model) A second, soft cycle: the front end's machine layer is the realtime crate's programming model run again above the port, with the port in the place of the bus. | | | | see its row; from r1-project.md |
| J2 | (joins K2: as H2; its composite targets are the trait of U2) Machine behaviour is an in-process client: an async task holding the same Rust client interface that the transports translate to. | | | | see its row; from r1-project.md |
| J3 | (joins K10, K2, K1: layers composed by an interface and run by calls are one way to make the machine's targets there; with a queue and a thread per layer it is K3) A stack of machines: the port is one implementation of a `Machine` interface (description, submit, updates), and each abstraction or behaviour is a layer that t | | | | see its row; from r1-project.md |
| J4 | (joins K1, K2: how a behaviour shows itself to clients, in either: open question 2) Procedures as targets: each piece of machine behaviour is a named server-side program that a client starts, watches and cancels, with its own states and result. | | | | see its row; from r1-project.md |
| J5 | (joins K1: as H5; its table per client is the delivery part) A live table with rules: the port thread keeps one table of targets, clients hold queries on it, and machine behaviour is short non-waiting reducers that fire w | | | | see its row; from r1-project.md |
| J6 | (joins K7: no hub: every reader filters for itself) No hub: the port thread only copies states and events into a broadcast ring, and every consumer (transport session, behaviour, local program) reads it with a cu | | | | see its row; from r1-project.md |
| J7 | (joins K6: as H4) Behaviour as sandboxed modules: the machine crate ships scripts or WebAssembly components that the generic server loads against a small host interface (read, se | | | | see its row; from r1-project.md |
| J8 | (joins K5: as H3, given by a client) Send what comes next ahead of time: a client submits a chain of commands, each with the condition under which the next one goes, and the generic front end runs  | | | | see its row; from r1-project.md |
| F1 | (joins K5: as H3) An armed-reaction table: whoever commands registers, ahead of time, "when event E is seen, send commands C and arm the next entry", and the bridge fires it on t | | | | see its row; from r1-own-field.md |
| F2 | (joins K1: as H1, with a consistent state per poll) Sequences written as ordinary `async fn` in the machine crate, all polled by one executor on the bridge thread once per published state, so that each sees a con | | | | see its row; from r1-own-field.md |
| F3 | (joins K4: as J1, on a thread and period of its own) A second, slower, non-critical cyclic task ("soft PLC") that runs the machine crate's code every period on its own thread, against its own process image, as a s | | | | see its row; from r1-own-field.md |
| F4 | (joins K2: as H2) Machine behaviour as an in-process client: it uses exactly the session interface that network clients use (subscribe, command, outcome), only linked into the se | | | | see its row; from r1-own-field.md |
| F5 | (joins K1, K2, K10: as J4; its exclusive ownership of signals is one answer to open question 3) The machine is cut into equipment modules, each an actor that alone owns its raw signals and offers named commands and states, and that can be claimed into a ma | | | | see its row; from r1-own-field.md |
| F6 | (joins K10, K2, K1: layers composed by an interface and run by calls are one way to make the machine's targets there; with a queue and a thread per layer it is K3) A stack of layers that each present the same port-shaped interface (commands in, state and events out): raw port, then calibration and offsets, then combined ax | | | | see its row; from r1-own-field.md |
| F7 | (joins K1, K2: their delivery part) A subscription hub in which every client has its own monitored items: each with a sampling interval or on-change mode, a bounded queue, a discard rule and an ov | | | | see its row; from r1-own-field.md |
| F8 | (joins K6: as H4) Behaviour as separately loadable procedures run by a sandboxed engine in the server (WebAssembly components built from the machine's crate), replaceable and sto | | | | see its row; from r1-own-field.md |

## Matrix

Round 2. With R10c the question of where behaviours run is settled for now (function blocks; K1's behaviours
module later and optional), so the rows are what is left above the port: delivery (D) and abstractions (A). Round
1's matrix of K1 to K12 is summarised in the rounds file.

| Option | R1 | R2 | R3 | R4 | R5 | R6 | R12 | R13 | R14 | R15 | R17 | R18 | R20 | ✗ or ~ |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| *priority, verified* | must, yes | must, yes | must, yes | must, yes | should, yes | must, yes | should, yes | should, no | should, yes | should, yes | should, yes | should, yes | must, yes | |
| D1 | ✓ | ✓ | ✓ | ✓ | ~ | ~ | – | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ~ R5, R6, R13, R18: to build |
| D2 | ✓ | ✓ | ✓ | ✓ | ~ | ~ | – | ✓ | ~ | ✓ | ✓ | ~ | ✓ | ~ R5, R6, R14, R18 |
| D3 | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | – | ~ | ~ | ✓ | ✓ | ~ | ✓ | ~ R5, R13, R14, R18 |
| D4 | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | – | ~ | ~ | ✓ | ✓ | ~ | ✓ | ~ R5, R13, R14, R18 |
| A1 | – | ✓ | – | ✓ | – | ✓ | ~ | – | ✓ | ✓ | ✓ | ✓ | ✓ | ~ R12: shown for two outputs, not for the light lift |
| A2 | – | ✓ | – | ✓ | – | ✓ | ✓ | – | ~ | ✓ | ✓ | ~ | ✓ | ~ R14, R18 |
| A3 | – | ✓ | – | ✓ | – | ✓ | ~ | – | ✓ | ✓ | ✓ | ✓ | ✓ | ~ R12 |
| A4 | – | ✓ | – | ✓ | – | ✓ | ✓ | – | ~ | ✓ | ✓ | ~ | ✓ | ~ R14, R18: no size estimate yet |
| A5 | – | ✓ | – | ✓ | – | ✓ | ✗ | – | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ R12 |

"–": the requirement is about the other part. R9, R16 and R19 are won'ts; R11 is met by function blocks (R10c).

## Evaluation

Measured, 2026-12-23:

- **Where the code runs** (`frontend.spike/tests/reaction_threads.rs`: the real cycle thread on a simulated ring,
  periods of 10 ms and 1 ms, 100 to 500 reactions per case). Periods from the state that first shows an input's
  change to the outcome of the command reacting to it: 2 from the thread that reads the port; 2 from a thread of
  its own that is woken through a channel and submits behind a lock (with every core busy at 1 ms: 2 in 498 of
  500, then 3 and 4); 3 through a thread that is woken only by the next published state, which is what a layer
  with the port's shape is with the port as it is. A function block in the cycle is one period faster than all
  of them (`frontend.spike/tests/reaction_periods.rs`, stepped). So a hop to another thread costs no period; a
  thread that nothing wakes costs one.
- **gRPC between two containers** (`grpc-latency.spike/RESULTS.md`; run by a subagent, three runs, PC not idle): a
  round trip has a median of about 0.1 ms from Rust and 0.12 to 0.14 ms from Python, a 99th percentile below
  0.3 ms and single calls of several milliseconds; a stream's message arrives after about 0.1 ms. A Unix socket
  is about a quarter faster than TCP.

- **A spike of K1** (`frontend.spike/src/lib.rs`, 240 lines, made on the user's suggestion after round 1; run by
  `tests/handover.rs`): one pump thread that reads the port, gives each client only the outcomes of its own
  commands and the values it follows, keeps targets of the front end's own, and polls the machine's behaviours.
  A hand-over of four steps, written as straight-line code in 20 lines and started by a client through one
  target, took 10 periods from its first command's outcome to its last input, in each of 10 runs at 10 ms and
  200 runs at 1 ms. The same steps given one by one by a client in the process, through the handle a transport
  would hold, took the same 10 periods in every run. Not in the spike: a target made of two axes, a transport,
  a bound on a client's queue. Found while writing it: a command to a target of the front end's own waits for
  the next published state, up to one period, because the port's reader can be woken by nothing else; and the
  handle for clients is all a resident client needs, so K2 costs no code beyond K1.

### Behaviours as function blocks or in the front end

Asked by the user on 2026-12-23. Measured in `frontend.spike/tests/handover.rs`, the same four-step hand-over
with a simulated machine that answers at once, 10 runs at 10 ms and 200 at 1 ms, the same in every run: 7 periods
as a sequence in the cycle (a function block, started by a client through a virtual signal), 10 periods on the
pump thread, 10 periods from a client in the process.

| | As a function block (K9) | In the front end (K1) |
|---|---|---|
| What has to be built | Nothing: sequences, virtual signals and their tests exist | A behaviours module (the spike: about 100 of its 240 lines) and its tests |
| Speed | One period less per reaction: 7 against 10 periods | 10 periods; a start through a front-end target can wait one more |
| A machine that uses none (R20) | Pays nothing: a sequence is only there when a machine adds it | Pays nothing if the module is optional, which has to be kept so |
| What the code may do | Nothing that blocks or allocates, and a bounded amount per cycle | Anything: allocate, compute for long |
| The plotter's making of moves | Does not fit: it computes and allocates | Fits |
| Review | As realtime code, per behaviour: what the user wanted to keep small | As ordinary code |
| A fault in it | A panic ends the process; a loop without a wait stops the cycle | A panic or hang stops the pump: clients get nothing, and the full events queue is the realtime part's to handle |
| Its commands | A `set` passes no guard and has no outcome to wait for | Commands pass the guards and can be rejected; the behaviour has to handle that |
| A stalled front end or client | Does not touch it | Stops it |
| How a client starts and follows it | A virtual signal: a target in the one description, of the kinds bool and number | A target of the front end's own, of any kind the front end defines |
| Testing | Stepped on the simulated ring, as every function block | Against a running pump, or stepped if that is built |

Not decided by this: two axes as one, an offset, a curve (R12). A function block cannot offer a target of the
kind axis today, so those need targets of the front end's own either way; they are not behaviours.

### Round 2: delivery and abstractions

Measured in `frontend.spike` (`src/delivery.rs`, 191 lines; `tests/combined_target.rs`, three runs of 40
commands each at 10 ms): a command to a target made of two outputs has its outcome after 15.3 ms on average and
20.2 ms at most; a command to a single output after 15.3 ms and 20.2 ms. Both outputs are on the ring from the
same exchange, a wrong kind of value is rejected by the target's own code, and the follower gets each change of
the combined value once and nothing else.

Looked up by a subagent (sources in the rounds file): with OPC UA, Zenoh, ROS 2 or plain DDS a thread of our
own still reads the port, owns the command ids and feeds the library; what a library replaces is gRPC and the
fan-out to clients.

Corrected after round 2's checks. Both found:

- **A1 as spiked cannot do the light lift.** Its command function gets no readings, and 0.0.5's lift needs them
  (`server/src/light_lift_impl.rs`): a disable is refused while busy, a fault reset goes only to the faulted
  axis, a move adds an offset that is kept somewhere. A1's best form gives that function the latest readings
  and keeps memory as virtual numbers below the port. Readings are then up to a period old when a command is
  judged by them.
- **Commands given together are not "both or neither".** One cycle takes them together, but each can be rejected
  alone. One light can then move while the client reads "rejected". 0.0.5 stops the axis that accepted, a moment
  later. Only a check within the cycle (A4, or a group the cycle admits as a whole) prevents the start.
- **A function block cannot use a target of the front end's.** With R10c a sequence that moves the lift would
  repeat the pairing and the offset below the port. No requirement covers that yet (open question 6).
- **D1's spike leaves out what the others were marked down for**: it panics on a full queue (R5), drops an
  outcome when a client's mail is full and takes that client off one target only (R6, R21), ignores the port's
  count of lost changes, and has no readings at an interval (R13) and no description of the front end's targets.
  Its cells are now ~ "to build", like theirs.
- **D2 to D4 are transports for D1's handle more than rivals to it**: a reader thread, the command ids and the
  handle are ours in every one. What they compete on is the first protocol clients speak. For gRPC speak: its
  cost is measured, the prototype and 0.0.5 use it, the user plans a crate for it. Against it: the transport and
  its protocol are as unwritten as theirs. "Dependencies" and "pre-1.0" are not R14, which is about the size of
  the generic parts; they are costs that break a tie.
- **A4's rejection was the weakest**: "the realtime crate is to stay fixed" is something the user values, not a
  requirement, and there is no estimate of its size. It is the only option that meets R12 in full within the
  cycle and that a function block could use.

Rejection records:

- **D2, trailing (R14, R18).** R14 "the generic parts stay small enough to review": the node tree, the feeding
  of changes, the holding of a call until its outcome and the wait on a full queue are still ours to write,
  beside a server that is pre-1.0. R18: more to learn and build before a first client connects than with gRPC,
  which the user planned for and whose cost is measured. R5 and R6 partly: both need code against the library's
  call model, not verified. Licences: MPL-2.0 and LGPL-3.0, to be checked against the project's before use. Best
  variant: an OPC UA front end added later on D1's handle. Compared with the leader: D1 has none of these cells.
- **D3, trailing (R14, R18).** R14: 44 direct dependencies and a key scheme, encoding and command handling of our
  own. It cannot disconnect a client that stops reading, which the user chose. R13 partly: readings at an
  interval are ours to build. Best variant: a Zenoh front end later on D1's handle. Compared with the leader: as
  D2.
- **D4, trailing (R14, R18).** Every client becomes a ROS 2 participant, the debug panel and a script included;
  a message package and QoS choices are ours. Best variant, and a likely one because the QC application is ROS 2:
  a ROS node later as a second front end on D1's handle (R15). Compared with the leader: as D2.
- **A2, trailing (R14).** R14: each layer passes on the whole machine and translates ids and outcomes, where A1
  touches only the targets it adds. Scenario: the light lift, the curve and the offset as three layers: a
  command to any other target crosses all three. Best variant: one layer that holds a table of targets, which is
  A1. Compared with the leader: A1 has no such cell.
- **A3, runner-up.** R12 partly: "a client does not deal with ... the limits of axes", and one panel for every
  machine: a lift made of two numbers and a boolean is not an axis to a client or the panel, and has no limits
  (postponed below the port). It needs nothing built and is a machine's own choice for a small case. Compared
  with the leader: A1 has ✓ R12.
- **A4, trailing (R14, R18).** R14 and R18: a new kind of virtual target in the realtime crate, which is to stay
  fixed, before the first abstraction. Best variant: only an axis, which is still that change. Compared with the
  leader: A1 changes nothing below the port.
- **A5, trailing (R12).** R12: "as targets in the one description ... one debug panel serves every machine".
  Scenario: the panel shows two axes where the Python client shows a lift. Best variant: none that keeps one
  description.

Harms of the leading D1 with A1, a few steps ahead:

- **A target that needs memory.** The trait as spiked is two functions without state. The light lift's offset
  can be a virtual number below the port; "one axis refused, stop the other" needs a third function, what to
  send when a part was rejected. A target that needs more than that is behaviour, and waits for that module.
- **Two descriptions.** Clients must get the machine's targets and the front end's as one list, with kinds,
  limits and units for both. The spike has no such list yet.
- **The handle as the fixed point.** A second front end later (R15) and the behaviours module (R20) are both
  written against it; a change to it touches all of them.
- **A full command queue.** The spike panics on it; R5's wait has to be built where the caller's thread submits.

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

## Open questions

1. R13: not verified.
2. Assumed on the user's word (2026-12-23): "assume the realtime system will handle a full event queue on its
   own."
3. The project's licence, for any library beyond those in use: not looked up.
4. Whether a front target hides the targets it is made of from clients, or both stay visible (R17 says both can
   be driven).
5. Whether a command to a combined target must be carried out by all its parts or by none. Decides A1 against A4.
6. Whether a function block must be able to use an abstraction. Decides A1 against A3 and A4.
7. Whether "the realtime crate stays as it is" is a requirement for this design. Decides whether A4 is open.
8. Not done: the light lift written against A1 with readings (move, offset, disable, fault reset, one axis
   refusing), and an estimate of A4 in lines.

## Sources

| Claim | Source (URL or `file:line`) | Date | Reliability |
|---|---|---|---|
| A reaction above the port takes 2 periods to its outcome, from the reading thread or from a woken thread of its own; 3 through a thread only the next state wakes; a function block is one period faster | `frontend.spike/tests/reaction_threads.rs` and `reaction_periods.rs` (run); the cycle's order in `server-architecture.md` §4 | 2026-12-23 | measured on real threads with a simulated ring, on a PC without realtime settings; second source agrees |
| A layer with the port's shape needs three additions to the port | message of the chat "Ethercat server higher-level abstractions", from reading `ethercat-port/src/channels.rs`; recorded in `server-architecture.unsettled.md` §6 | 2026-12-23 | one reader, not cross-checked |
| Channels of `tokio::sync` work without a runtime | `function-blocks.draft/crates/ethercat-frontend/src/shared_port.rs` (a std thread sends on them; its tests pass) | 2026-12-22 | verified by run |
| A wake-up of a thread in the process costs no period | `frontend.spike/tests/reaction_threads.rs` (run) | 2026-12-23 | measured; under full load at 1 ms 2 of 500 took longer |
| gRPC between two containers: about 0.1 ms per round trip (median), below 0.3 ms at the 99th percentile | `grpc-latency.spike/RESULTS.md`, `runs.txt` | 2026-12-23 | measured by a subagent, three runs, one PC, not idle; not re-run by Claude |
| With OPC UA, Zenoh, ROS 2 or DDS a reader thread of our own stays; licences, maturity and what remains to write per library | subagent report of 2026-12-23, with URLs, in `frontend.rounds.md` | 2026-12-23 | one search pass, not cross-checked; latency, binary size and slow-reader behaviour not verified |
| A command to a target made of two outputs is as fast as one to a single output | `frontend.spike/tests/combined_target.rs` (three runs) | 2026-12-23 | measured on real threads with a simulated ring |
| What a switch and a congested network add to a connection | user, 2026-12-23: "I'm not sure the delays would be any different, but network congestion could play a role in the extreme" | 2026-12-23 | not measured: needs two computers |
| A client's replies in 0.0.5 come 12 to 20 ms apart, worst gap 560 ms | `decisions.md`, 2026-11-03 | 2026-11-03 | recorded measurement, not repeated |

## Round checklist

Round 2:

- [x] Scope: split, widened or unchanged — narrowed by R10c to delivery and abstractions
- [x] Requirements: new or changed ones, each a need (no mechanism) with reason, source, priority and verified — R10c, R20, R21 new; R12 and R10c name mechanisms the user chose, noted by the bias check
- [x] Replaced requirements: new IDs, old rows moved; options re-checked from the old matrix column — R10 to R10b to R10c; K rows re-read: K9 chosen for step sequences, K1 kept as the later module
- [x] Written requirements: evidence found for each (commit, decision log)
- [x] Deciding unverified requirements: asked this round, or assumptions after "can't answer" — R13 asked; open questions 5 to 7 asked
- [x] Options: added, by the categories of Phase 3 — D1 to D4 (existing libraries), A1 to A5 (the user's split, what the project has, do nothing in the server)
- [x] Searches: recorded in the round's entry; or "no web search", said in the report — one subagent pass
- [x] Deciding claims: cross-checked against a second source, or marked unverified
- [x] Matrix: updated
- [x] Rejection records: one per trailing or not applicable option (scenario, best variant, leader's cells compared)
- [x] Harms: scenarios for the leading option
- [x] Reversibility: every option rated; one-way means extra stress-testing, said in the report
- [x] Draft and stress test: of the leading option; the draft's path in the report — `frontend.spike/src/delivery.rs`; shown on two outputs only, the light lift is proposed
- [x] Bias check: findings in the log and the report; or "not independent"
- [x] Rejection check: findings in the log and the report; verdicts corrected
- [x] Ranking change: recorded
- [x] Report: what changed, recommendation, runner-up, must rejections, the checks' findings
- [x] Questions: deciding unverified ones first, ordered by ranking impact, through the question tool, remarks last
- [x] Pushback: if the user picked a worse option, asked what makes it better — n/a

## Rounds

- Round 0 (2026-12-23): the problem confirmed; R1, R3, R9 to R12 and R18 answered; R17 added.
- Round 1 (2026-12-23): 32 options from four generators, sorted into whole designs. First ranking K2, K1; after the two checks and a measurement on real threads: K10 leads, K2 and K1 behind it on tie-breaks only.
- After round 1's answers (2026-12-23): stepping is not needed, brief delays are fine, R7 and R8 dropped, R9 a won't, R10 replaced by R10b. K1 leads on the user's lean and its spike; K10 is runner-up; K2 is K1 used another way. K8 and K11 are to be evaluated in round 2.
- Answers after the spike (2026-12-23): a hanging behaviour on the pump thread is acceptable; a client that stops reading is disconnected; the user asks whether commands to front-end targets can be handled on the caller's thread.
- 2026-12-23: R20 added (behaviours optional, a module of their own). K9 reopened by the user; measured 7 periods as a function block against 10 in the front end. The choice is the user's.
- 2026-12-23: the user agreed: step sequences as function blocks, front-end behaviours postponed as an optional module (R10c). Round 2 is about what is left above the port: delivery, one transport, and the machine's abstractions.
- Round 2 (2026-12-23): D1's handle leads for delivery, with gRPC as the first transport still to compare fairly; A1 leads for abstractions but is not shown on the light lift, and A4 is close. Three questions decide between A1 and A4.
