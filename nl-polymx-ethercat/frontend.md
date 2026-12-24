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
- **The split server's trial** (`split-architecture.draft/`): everything below the port is built. The port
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
| R12 | What the front end makes of the machine is what clients use: a client does not deal with the calibration of lights or the limits of axes. One debug panel serves every machine by showing the machine's own signals; showing abstracted parts is not in scope for now | "clients do not have to worry about things like the exact calibration of lights or limits of axes after that's done" | user, 2026-12-23 | should | yes. Conversions and limits below the port already do part of it; what remains is what spans targets: two axes as one, an offset, a curve |
| R13 | A client can get values at an interval, and changes when they happen; a value that moves all the time (an analog input, a position) reports no changes and is read at an interval | Periodic values and edges are two needs (user, 2026-12-15) | user, 2026-12-15, relayed in `composition-layer.md`; round 2: "Yes, at an interval" | should | yes |
| R14 | The generic parts stay small enough to review | The user reviews all code | user, 2026-12-21; round 1 | should | yes |
| R15 | Another way of connecting, such as ROS nodes, can be added later without changing what exists | "Other frontends could also work, like ROS nodes, so those are not excluded" | user, round 1 | should | yes |
| R16 | Clients get no way to state a condition for the server to check: a client that waits for a signal follows that target; a fast reaction is the machine's own code | | user, 2026-12-23 | won't (a condition checked above the port) | yes |
| R17 | A single signal of the machine can still be driven and read with the front end's abstractions in place; a command to it and a behaviour's commands both go through, in arrival order | Debugging and calibration | user, 2026-12-23; round 1: "Both go through" | should | yes |
| R20 | Behaviours are optional: a machine that uses none pays nothing for them, and the code without them stays simple; they are a module of their own | "so that any machine that does not use it does not suffer the costs, and so the the code without it stays simple. Make sure behaviors are in their own module" | user, 2026-12-23 | must | yes |
| R21 | A client that stops reading its messages is disconnected; that ends what it was owed (R6) | The user's choice over an unbounded queue and over keeping only the latest value | user, 2026-12-23 | should | yes |
| R22 | Abstractions are not realtime code: they live above the port. A command to one that becomes several is not "all or none": when a part is rejected the others are stopped afterwards, as 0.0.5 does. A function block does not use them | "I don't think the realtime system is a good place for such abstractions as they can quickly become quite complex" | user, round 2 | must | yes |
| R23 | Today's clients keep working through the switch to the new back end: first the back end with 0.0.5's gRPC interface, then the new gRPC interface, to which clients move | "As a migration step"; "The new server would be implemented as two stacked PRs: one for the backend with the old interface, one with the new gRPC interface." | user, after round 3 | must | yes |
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
| D2 | Delivery by an OPC UA server in the process (`async-opcua`), fed by a reader thread of our own | Description, subscriptions with intervals and method calls exist in the standard; Python client exists | Node tree, feeding of changes, holding a call until its outcome, the wait on a full queue; server pre-1.0, MPL-2.0, Python client LGPL-3.0; drops gRPC | one-way: the protocol clients speak | trailing (R23): the user names gRPC for the new interface; possible later as a second front end on the handle (R15) |
| D3 | Delivery by Zenoh, fed by a reader thread of our own | Publish and subscribe per target, queries for commands, shared memory and TCP; EPL-2.0 or Apache-2.0 | Key scheme, encoding, command handling, readings at an interval, the wait on a full queue; it cannot disconnect a client that stops reading; 44 direct dependencies; drops gRPC | one-way: the protocol clients speak | trailing (R23), as D2; whether it disconnects a client that stops reading is not known |
| D4 | The front end as a ROS 2 node (`r2r`), fed by a reader thread of our own | Services or actions for commands, a topic per target; the QC application is built of ROS 2 nodes | Every client has to be a ROS 2 participant; a message package; QoS mismatches give no data without an error; drops gRPC | one-way: the protocol clients speak | trailing (R23): the user names gRPC for the new interface; possible later as a second front end on the handle (R15) |
| A1 | Abstractions as targets of the front end's own: a trait the machine's crate implements per target. A command is turned into the machine's commands on the caller's thread and goes into the queue as one; its value is made of readings on the pump thread while a client follows it (the user's split; round 2; U2, G8, H6) | R12, R17; spiked: one command to a target of two outputs has its outcome as fast as one to a single output | The description clients get has to include these targets; a target that needs memory of its own does not fit | costly: the trait is what machines are written against | leading as the direction for the new interface; its three functions are shown on the light lift, its exact signature stays open until that step |
| A2 | Abstractions as layers that each wrap the whole machine behind one interface, run by calls (G1, F6, J3) | R12, R17; a layer can hide or rename targets | Every layer passes on everything it does not change; ids and outcomes translated per layer | costly | trailing (R14) |
| A3 | Abstractions as function blocks with virtual signals of the kinds there are, a boolean and a number (what the project has) | Nothing to build; fastest | A combined lift is then two numbers and a boolean, not an axis; limits on a virtual signal are postponed; every abstraction is realtime code | cheap | not applicable (R22, must) as the place for abstractions; a machine can still write a function block for a small case |
| A4 | A virtual target of any kind in the realtime part, backed by a function block: a virtual axis | R12 in full, in the cycle | A change to the realtime crate, which is to stay fixed; every abstraction is realtime code | costly | not applicable (R22, must) |
| A5 | Abstractions in the client library | No server code | Per client language; a debug panel shows none of them | cheap | not applicable (R22, must): with the pairing in a client, nobody stops the other light when that client is gone |
| A6 | Abstractions as a machine's own services on the client handle, the way 0.0.5's handlers sit on the drivers (from the user's question after round 3) | R23's first step needs exactly this for 0.0.5's `LightLift` service; no generic trait | The abstraction is then reachable only through that machine's calls, not as a target; each service repeats the joining of outcomes that the trait does once | cheap | the form for R23's first step, where 0.0.5's services are the interface; A1 follows with the new interface. A sequence, not rivals |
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

| Option | R1 | R2 | R3 | R4 | R5 | R6 | R12 | R13 | R14 | R15 | R17 | R18 | R20 | R21 | R22 | R23 | ✗ or ~ |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| *priority, verified* | must, yes | must, yes | must, yes | must, yes | should, yes | must, yes | should, yes | should, yes | should, yes | should, yes | should, yes | should, yes | must, yes | should, yes | must, yes | must, yes | |
| D1 | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | – | ✓ | ~ | ✓ | ✓ | ~ | ✓ | ~ | – | ✓ | ~ R5, R21: spiked with defects; ~ R14, R18: no transport yet |
| D2 | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | – | ✓ | ~ | ✓ | ✓ | ~ | ✓ | ? | – | ~ | ~ R5, R14, R18, R23; ? R21 |
| D3 | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | – | ~ | ~ | ✓ | ✓ | ~ | ✓ | ? | – | ~ | ~ R5, R13, R14, R18, R23; ? R21 |
| D4 | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | – | ~ | ~ | ✓ | ✓ | ~ | ✓ | ? | – | ~ | ~ R5, R13, R14, R18, R23; ? R21 |
| A1 | – | ✓ | – | ✓ | – | ✓ | ✓ | – | ✓ | ✓ | ✓ | ✓ | ✓ | – | ✓ | – | |
| A2 | – | ✓ | – | ✓ | – | ✓ | ✓ | – | ~ | ✓ | ✓ | ~ | ✓ | – | ✓ | – | ~ R14, R18 |
| A3 | – | ✓ | – | ✓ | – | ✓ | ~ | – | ✓ | ✓ | ✓ | ✓ | ✓ | – | ✗ | – | ✗ R22; ~ R12 |
| A4 | – | ✓ | – | ✓ | – | ✓ | ✓ | – | ? | ✓ | ✓ | ? | ✓ | – | ✗ | – | ✗ R22; ? R14, R18 |
| A5 | – | ✓ | – | ✓ | – | ✓ | ✗ | – | ✓ | ✓ | ✓ | ✓ | ✓ | – | ✗ | – | ✗ R12, R22 |
| A6 | – | ✓ | – | ✓ | – | ✓ | ~ | – | ✓ | ✓ | ✓ | ✓ | ✓ | – | ✓ | ✓ | ~ R12: per machine, not through the new interface |

D2 to D4 would sit on the same handle as D1, so R5 and R6 are scored alike; R23 is ~ for them because the user
names gRPC for the new interface too.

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

After those findings the trait got the latest readings for its command function and a third function, what to
send when one part was rejected and another applied. With that the light lift was written as one target
(`frontend.spike/tests/light_lift.rs`, the target itself 65 lines; `src/delivery.rs` is 230 lines with these two
additions) on the simulated two-axis drive, and passes in each of five runs: enable and home as one; a move with an offset kept as a virtual number below the port ends
at 20 000 and 25 000; a disable while moving is refused from the readings; with the second light's position
beyond its travel the command is rejected as out of range, the second light does not move and the first is
stopped after 40 increments; a fault reset goes to the faulted light only, and is refused when none is faulted.
Found while writing it: before the first published state the caller's thread needs the readings the cycle
started with, which the port gives (`Updates::last`). Not shown: readings at an interval, the lift in the
description clients get, two commands to the lift racing each other on readings a period old.

- **A4, not applicable (R22, must, verified)**, after the user's answer: abstractions "can quickly become quite
  complex" and do not belong in the realtime part. Its gains, both or neither within a cycle and use by a
  function block, were put to the user, who needs neither.

Rejection records, after round 3's checks:

- **D2 and D4, level with D1 in the cells.** Each still needs a reader thread, the command ids, the wait on a
  full queue and the routing of outcomes from us, as D1 does, and each one's protocol is as unwritten as D1's
  gRPC one. D2 has readings at an interval built in (✓ R13), which D1 has to build. What puts them behind D1 are
  costs no requirement covers, so tie-breaks: gRPC's cost is measured here, 0.0.5's clients and the prototype
  speak it, and the user plans a crate for it; an OPC UA server that is pre-1.0 with MPL-2.0 and LGPL-3.0
  licences to check; with ROS 2 every client, a script included, has to be a ROS participant. Best variant of
  both: a second front end later on D1's handle (R15), likely for ROS 2 because the QC application is built on
  it.
- **D3, trailing (R21).** R21 "a client that stops reading its messages is disconnected": Zenoh's congestion
  control drops or blocks, it does not disconnect (the subagent's reading of its documentation, not verified by
  a run). Otherwise as D2. Best variant: as D2.
- **A2, trailing (R14, R18).** R14: each layer passes on the whole machine and translates ids and outcomes,
  where A1 touches only the targets it adds; R18 follows from that. Scenario: the light lift, the curve and the
  offset as three layers: a command to any other target crosses all three. Best variant: one layer that holds a
  table of targets, which is A1.
- **A3, not applicable (R22, must, verified).** R22: abstractions are not realtime code. A function block with
  virtual signals is realtime code. A machine can still write one for a small case; it is not where the design
  puts abstractions. Its missing limits on virtual signals are A1's cost too, for the lift's offset.
- **A4, not applicable (R22, must, verified).** As A3; its gains, both or neither within a cycle and use by a
  function block, were put to the user, who needs neither. Its size was never estimated.
- **A5, trailing (R12).** R12: "as targets in the one description ... one debug panel serves every machine".
  Scenario: the panel shows two axes where the Python client shows a lift. Best variant: none that keeps one
  description.

The spike round after round 3 (`frontend.spike/src/delivery.rs`, now 360 lines; `tests/delivery_rules.rs`,
`tests/light_lift.rs`, `tests/combined_target.rs`; every test passed in each of ten runs). What round 3's checks
found missing, and what the spike does about it now:

- **The reaction to a rejected part** gets the parts with the outcome of each. The lift stops only the light
  that took its move: with the second light on a move of its own, given to it directly, a move of the lift is
  rejected as busy, the first light is stopped after 40 increments, and the second finishes its own move at
  60 000.
- **A check before sending**: the lift refuses a position beyond its travel itself; nothing is sent.
- **A full command queue** (R5): the caller waits, holding its place, so commands keep their order: ten commands
  into a queue of two were all carried out in the order given, and giving them took 40 ms at a period of 10 ms.
  With no waiting time the ones without room are refused at once as "queue full". The pump's own commands, the
  stops, never wait: what finds no room is sent first at its next wake.
- **Disconnecting** (R21): a client's mail belongs to the pump alone. A client that did not read was
  disconnected after its four unread messages; its messages end, and the client beside it got every value.
- **Readings at an interval and ending a follow** (R13): a reading every five periods; after the end of a follow
  the outcome still comes and the change does not.
- **Changes lost below the port**: every follower is sent the present value. Not tested.
- **The lift as the user wants it** (after round 3): no offset, a disable while moving is taken, the pair's
  state ranks moving above disabled, a fault shows the faulted light's code.

Still not shown:

- **The front end's targets in a description.** Out of scope for now for the panel (R12 as reworded); clients of
  the new interface will need at least their names and kinds, with the second step (R23).
- **Readings a period old**: a check on them can miss a command queued just before.
- **The stop after a rejection can meet a newer command** of another client for the same light: both go through
  in arrival order (R17), so the stop can end that newer move.
- **Fairness of the wait**: callers that wait for room take the lock in the order the system gives it, which is
  not strictly the order they came.
- **No transport**, and 0.0.5's services on the handle (R23's first step) were not tried.

Round 4's checks (both read the spike, neither ran it). No verdict changes the leading choice. Found:

- **The send path of the spike has defects.** A caller that waits for room holds the lock on the queue, so the
  pump's stop after a rejection can be late by up to the waiting time; the order between callers that wait is
  the lock's, which is not fair, and the waiting time is counted from the lock, so the whole wait is not
  bounded; `command` blocks its thread, which an async gRPC handler cannot do; a disconnected client can still
  give commands; a command of more parts than the queue holds is only refused after the wait. The option both
  named: **one sender in front of the port**, a thread of its own that takes callers' commands from a queue in
  the order they came, submits them, keeps what finds no room and drops what waited too long, and through which
  the pump's stops go like any command. A hop to a thread costs no period (measured in round 1). Not spiked.
- **A6 needs more of the handle than one command at a time**: several commands taken together, the latest
  readings, and the outcome of each. A1's trait is then a small layer over the same calls.
- **R23's first step is not verified**: 0.0.5 was read by its service and handler names. Its sessions that own
  outputs, leases and the health latch, and its fault and stop histories, have no counterpart below the port.
  Each of its 47 calls has to be placed: on the handle, in the PolyMX layer, or dropped.
- **D3's rejection was wrong**: Zenoh closes a session whose reader blocks too long (its default configuration),
  so R21 is not known, not failed.
- **A fault of one light during a move of both** stops nothing else: R22 covers a rejection only.
- **A front target's value function runs on the pump thread**: a hang there stops delivery for all, as the user
  accepted for behaviours.

Harms of the leading choice, a few steps ahead:

- **The handle is what everything is written against**: 0.0.5's services in the first step, the new gRPC
  interface and front targets in the second, a ROS front end and the behaviours module later. It has to carry
  grouped commands and readings from the start, or the first step works around it.
- **Two interfaces at once** during the switch: 0.0.5's and the new one, on one handle. What one allows and the
  other does not (0.0.5 refuses a client that does not own an output) differs per client until the old one goes.
- **Checks on readings a period old**, in a front target or a service: a command queued just before is missed.
- **A stop after a rejection can end a newer move** of another client for the same axis: both go through in
  arrival order.

## Open questions

1. Assumed on the user's word (2026-12-23): "assume the realtime system will handle a full event queue on its
   own."
2. The project's licence, for any library beyond those in use: not looked up.
3. Answered (user, 2026-12-23): in the first step 0.0.5's session calls are answered without effect; every
   client may command.
5. Answered (user, 2026-12-23): strict order between clients while the queue is full is "not needed"; no sender
   thread. The user's question whether the writer can be atomic, with a wake-up on free slots: answered in the
   decision's *Rejected* and item 3.
4. Whether one light's fault during a move of both has to stop the other, and where (a function block can).

## Sources

| Claim | Source (URL or `file:line`) | Date | Reliability |
|---|---|---|---|
| A reaction above the port takes 2 periods to its outcome, from the reading thread or from a woken thread of its own; 3 through a thread only the next state wakes; a function block is one period faster | `frontend.spike/tests/reaction_threads.rs` and `reaction_periods.rs` (run); the cycle's order in `server-architecture.md` §4 | 2026-12-23 | measured on real threads with a simulated ring, on a PC without realtime settings; second source agrees |
| A layer with the port's shape needs three additions to the port | message of the chat "Ethercat server higher-level abstractions", from reading `ethercat-port/src/channels.rs`; recorded in `server-architecture.unsettled.md` §6 | 2026-12-23 | one reader, not cross-checked |
| Channels of `tokio::sync` work without a runtime | `split-architecture.draft/crates/ethercat-frontend/src/shared_port.rs` (a std thread sends on them; its tests pass) | 2026-12-22 | verified by run |
| A wake-up of a thread in the process costs no period | `frontend.spike/tests/reaction_threads.rs` (run) | 2026-12-23 | measured; under full load at 1 ms 2 of 500 took longer |
| gRPC between two containers: about 0.1 ms per round trip (median), below 0.3 ms at the 99th percentile | `grpc-latency.spike/RESULTS.md`, `runs.txt` | 2026-12-23 | measured by a subagent, three runs, one PC, not idle; not re-run by Claude |
| With OPC UA, Zenoh, ROS 2 or DDS a reader thread of our own stays; licences, maturity and what remains to write per library | subagent report of 2026-12-23, with URLs, in `frontend.rounds.md` | 2026-12-23 | one search pass, not cross-checked; latency, binary size and slow-reader behaviour not verified |
| A command to a target made of two outputs is as fast as one to a single output | `frontend.spike/tests/combined_target.rs` (three runs) | 2026-12-23 | measured on real threads with a simulated ring |
| The light lift fits a front target of three functions | `frontend.spike/tests/light_lift.rs` (five runs); what the lift does today: `server/src/light_lift_impl.rs` of 0.0.5, read by the two checks | 2026-12-23 | run on the simulated drive; the real lift has more (a curve, homing details) that was not ported |
| What a switch and a congested network add to a connection | user, 2026-12-23: "I'm not sure the delays would be any different, but network congestion could play a role in the extreme" | 2026-12-23 | not measured: needs two computers |
| A client's replies in 0.0.5 come 12 to 20 ms apart, worst gap 560 ms | `decisions.md`, 2026-11-03 | 2026-11-03 | recorded measurement, not repeated |

## Round checklist

Round 4:

- [x] Scope: split, widened or unchanged — unchanged
- [x] Requirements: new or changed ones, each a need (no mechanism) with reason, source, priority and verified — R23 new; R12 reworded by the user's remark
- [x] Replaced requirements: new IDs, old rows moved; options re-checked from the old matrix column — n/a
- [x] Written requirements: evidence found for each (commit, decision log)
- [x] Deciding unverified requirements: asked this round, or assumptions after "can't answer" — none unverified
- [x] Options: added, by the categories of Phase 3 — one from the user's question: abstractions as a machine's own services on the handle (R23's first step); none other
- [x] Searches: recorded in the round's entry; or "no web search", said in the report — no web search
- [x] Deciding claims: cross-checked against a second source, or marked unverified
- [x] Matrix: updated
- [x] Rejection records: one per trailing or not applicable option (scenario, best variant, leader's cells compared)
- [x] Harms: scenarios for the leading option
- [x] Reversibility: every option rated; one-way means extra stress-testing, said in the report
- [x] Draft and stress test: of the leading option; the draft's path in the report — `frontend.spike/src/delivery.rs` and its three test files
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
- After round 2's answers (2026-12-23): A4 is out (R22); A1 leads alone; R13 verified. The light lift is being spiked against A1.
- 2026-12-23: the light lift runs as one front target on the simulated drive. No option changed place.
- Round 3 (2026-12-23): no option changed place. A3 and A4 are out on R22; D2 and D4 are level with D1 in the cells and behind on tie-breaks; D3 trails on R21. The checks listed what the spike does not show; the trait is not ready to be fixed.
- After round 3 (2026-12-23): the user wants one more spike round; the lift needs no offset and accepts a disable while moving; the panel shows raw signals only for now (R12 reworded); the user asks whether 0.0.5's gRPC interface can be replicated on the new back end.
- 2026-12-23: R23 added: two steps, the back end with 0.0.5's interface, then the new one. The spike round continues with the front-target trait, as the user chose.
- Spike round after round 3 (2026-12-23): the points round 3's checks found are built and tested in the spike; no option changed place.
- Round 4 (2026-12-23): no ranking change. D2 to D4 trail on R23 (the user names gRPC); A5 is out on R22; A6 and A1 are a sequence. The checks found defects in the spike's send path and named one sender in front of the port.

## Decision

Reviewed (2026-12-23): the user went over the overview in open chat and went on from it. Changes from the
review: step 1 "will stay minimal, as its plan is to be replaced later either way", so no function block for a
quiet client is added there; and the design is built in its final form in the trial first, split into a
generic crate and a gRPC crate, for one review of the whole code: "Only after the whole final design is settled
the two separate PRs will be made."

Changes after the review (2026-12-23), each on the user's word and cheap to reverse:

- Following and readings at an interval are one request: a target's reading comes when it differs from the last
  one sent, no more often than the client asks ("Could `Follow` and `Every` be unified into one request with a
  rate limit throughout the entire design?"). It meets R13 with one rule.
- The gRPC interface is plain calls, without a long call around them, and names targets by name
  (`grpc-interface.draft/`).

**The choice.**

1. **Step sequences are function blocks.** A machine's behaviour of the kind "command, wait for a signal" is a
   sequence in the cycle, started by a client through a virtual signal. Nothing is built for it.
2. **The front end is one pump thread and a client handle.** The pump is the port's one reader. It gives each
   client the outcomes of its own commands, the changes of the targets it follows and the readings it asked for
   at an interval, and nothing else. A client that stops reading is disconnected. The handle is what a
   transport, a machine's own services and a test hold.
3. **A command is submitted by its caller**, behind a lock that only threads above the port take and that is
   held for the submit alone; several commands given together are taken by one cycle together. When the port's
   queue is full the caller waits outside the lock, woken by the pump at each published state (the cycle empties
   the queue once per period), up to a time the machine configures. Each client's own commands keep their order;
   between different clients that wait at the same moment the order is not kept. No kind of command goes ahead
   of another.
4. **Abstractions live above the port**, in code of the machine's crate that turns one command into the
   machine's commands, checks what it can from limits and readings before sending, and stops what started when
   a part was rejected.
5. **Two steps** (R23). First the new back end with 0.0.5's gRPC interface: PolyMX's services on the handle,
   the light lift among them. Then the new gRPC interface, with abstractions as targets of the front end's own.
6. **Behaviours in the front end** are an optional module of their own, for behaviour that computes; not built
   now.

**Why.**

- R1 (must): a client gets what it asked for and nothing else. The pump keeps who asked for what.
- R2 (must): nothing above the port can delay the cycle. Everything here is above it.
- R10c (must) with R11: the hand-over took 7 periods as a function block and 10 above the port, and a function
  block needs nothing built.
- R22 (must): abstractions "can quickly become quite complex" and are not realtime code.
- R23 (must): today's clients keep working; the handle carries both interfaces.
- R20 (must): a machine that uses no behaviours pays nothing; they are a module of their own.
- R14, R18 (should): the least generic code that meets the musts, and the soonest.
- R15 (should): another front end later is another user of the handle.

**Rejected.**

- Everything to every client (`SharedPort`, a broadcast): fails R1.
- Abstractions in the realtime part, as function blocks or a virtual axis: fail R22.
- Abstractions in a client library: fail R22, as nobody stops the other light when that client is gone.
- Layers with the port's shape, or layers that wrap the whole machine: more generic code (R14) and, with the
  port as it is, a period more per layer.
- The realtime crate's model run again above the port: a rework of that crate (R14, R18).
- Steps as data, sandboxed modules: cannot compute, or too much to build first (R10c, R18).
- OPC UA, Zenoh, ROS 2 in place of gRPC: the user names gRPC for the new interface (R23); each stays possible
  later on the handle (R15).
- The spike's send path, where the caller waits for room while holding the lock: late stops from the pump, an
  unbounded wait, and a blocked thread.
- A sender thread in front of the port: its gain is strict order between clients while the queue is full, which
  is not needed ("The clients don't know about each other either way, so it shouldn't matter", user).
- A command queue in the port that several threads write without a lock (the user's question): its reader, the
  cycle thread, would spin while a writing thread is paused in the middle of a write (`crossbeam-queue` 0.3.14,
  `ArrayQueue::pop` loops with a back-off), which breaks R2; commands given together could no longer be taken
  together; and the port would change. The lock it would replace is never taken by the cycle thread.

**Known gaps.**

- The wait for room woken by the pump is not spiked; the spike polls while holding the lock.
- 0.0.5's 47 calls are not placed one by one; its sessions and histories have no counterpart below the port.
- No transport is written; whether gRPC's own buffering hides a client that stopped reading is not known.
- Front targets are in no description yet; their trait's signature is open until the second step.
- Checks on readings are a period old; a stop after a rejection can end another client's newer move.
- What the realtime part does on a full events queue is assumed, not designed.
- A client over a network through a switch was not measured.

**Open child decisions.** The new gRPC interface and the Python client. The behaviours module, when a machine
needs it. A second front end (ROS 2).

Decision checklist:

- [x] Stop condition: no new requirements, no ranking change, nothing deciding left unverified — round 4 brought no ranking change; R23 came before it; nothing deciding is unverified
- [x] Why and Rejected: each on a requirement the user confirmed; confirmed by the user — "Confirmed", through the question tool, 2026-12-23, after item 3 was changed on the user's question
- [x] Known gaps and open child decisions: listed in *Decision*
- [x] Documentation: updated where the rule takes effect; overstated requirements corrected; commit message proposed — `server-architecture.md` (*What belongs where*, *The front end*), `server-architecture.unsettled.md` section 6, `TODO.md`, `design-history.md`; the notes vault commits by itself
- [x] Out of scope: noted where open work is kept — `server-architecture.unsettled.md` section 6, `TODO.md`
- [x] Overview: choice, pros and cons, rejected, gaps, plan, files
- [x] Review: in open chat; nothing implemented before it — 2026-12-23
