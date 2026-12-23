# Front end options, round 1, generator J (field with this project's code and docs)

## Reformulations

- Databases: one writer's table of latest values and a change log; many live queries; triggers next to the data.
- Online games: an authoritative server with per-client interest management, and server-side gameplay logic.
- Trading: a gateway that fans one sequenced stream out to consumers of different speeds, and feeds orders into a single-threaded core.
- Process and lab control: subscriptions, and server-side "programs" or sequencers beside the I/O.
- Wider: a host for a machine's soft-real-time layer, between a hard-real-time core and applications.
- Narrower: one thread that sees "input changed" and has the next command in the port before the next cycle starts.
- Inverted: no fast reaction is needed above the port if the client hands over what comes next before it is due.

## Facts of the draft port that bear on every option

- `Commands` has one writer (`&mut`). `Updates::wait` is bound to one thread and parks it; it is not a future. An async front end needs one port thread and a wake into its runtime.
- Events must be drained: with no room for outcomes, `take_commands` takes nothing.
- Changes can be dropped (`events_lost`) and states skipped, so behaviour that waits should test levels in the state, not only edges.
- Best case for one hand-over step: input published in period N, command taken in N+1, output leaves with the exchange of N+2.

## Options

J1. A second, soft cycle: the front end's machine layer is the realtime crate's programming model run again above the port, with the port in the place of the bus.

- One thread owns `Port`, and on every publish runs a pass: decode the state into targets, take client commands through `on_command`, run `on_cycle` and `sequence` functions, submit what they set.
- The machine writes the hand-over with `SequenceIo::until` and `set`, the light lift and the light curve as virtual targets and conversions, the plotter as a sequence with a queue. Transports sit beside this thread and reach it through channels.
- From: the draft's `functions/sequence.rs` (no-op waker, resumed per cycle); LinuxCNC's HAL, which hosts non-realtime components beside realtime ones: https://linuxcnc.org/docs/devel/html/en/hal/components.html
- Cost: `Io`, `Config` and the sequence executor made generic over what backs them, or copied (R14); `set` here is fallible and its outcome late, which the cycle's `Io` has no words for; a reviewer must see at a glance which layer a function is in. Tests can follow `Rig`.

J2. Machine behaviour is an in-process client: an async task holding the same Rust client interface that the transports translate to.

- The generic front end is a hub: a port thread, a router (command ids to their senders, subscriptions per client), and `Client { send(command).await -> Outcome, watch(targets), values_at(interval) }`. gRPC is an adapter over `Client`; the machine's `main` spawns `handover(client.clone())` on tokio.
- A composite (light lift) is a task that serves targets it registers with the hub.
- From: ROS 2 composition (nodes of different origin in one process, intra-process delivery) https://docs.ros.org/en/jazzy/p/composition/ ; EPICS sequencer running as threads in the I/O server.
- Cost: reaction goes through task wakes (tens of microseconds, small against a period); one API to design that serves both network and behaviour; registering composite targets is the part a plain client does not have. Reuses tonic and `signal.proto`'s by-name form.

J3. A stack of machines: the port is one implementation of a `Machine` interface (description, submit, updates), and each abstraction or behaviour is a layer that takes a `Machine` and returns a changed one.

- A layer adds, hides, renames or converts targets: `LightLift` hides two axes and shows one; `Curve` wraps a light; `Plotter` adds a path target and consumes node batches. The top of the stack is what transports serve (R12). R17: hidden targets stay reachable under a debug view of the bottom layer.
- From: ros2_control controller chaining, where one controller exports the reference interfaces the next one writes https://control.ros.org/jazzy/doc/ros2_control/controller_manager/doc/controller_chaining.html ; tower-style middleware.
- Cost: command ids and outcomes translated per layer (one command up top can become several below); a layer needs `Value`s of its own kinds (a path, a height) that the port's closed `Value` enum does not hold; a generic layer set to review.

J4. Procedures as targets: each piece of machine behaviour is a named server-side program that a client starts, watches and cancels, with its own states and result.

- `Flipper.TakePlate` and `Plotter.Path` appear in the description beside signals. The generic server knows only the lifecycle (start with arguments, running, step, succeeded or failed, cancel) and a trait the machine crate implements on the port thread.
- The client gets a fast chain by naming the procedure; R6's outcome becomes the procedure's result.
- From: OPC UA Programs https://reference.opcfoundation.org/specs/OPC-10000-10/4 ; ROS 2 actions (goal, feedback, result, cancel) https://docs.ros.org/en/jazzy/Tutorials/Beginner-CLI-Tools/Understanding-ROS2-Actions/Understanding-ROS2-Actions.html
- Cost: a second message family in protocol and Python client; a rule for two procedures or a plain command meeting on one target (R4 forbids priority, so refuse or interleave); arguments need a schema.

J5. A live table with rules: the port thread keeps one table of targets, clients hold queries on it, and machine behaviour is short non-waiting reducers that fire when a row they name changes.

- `on_change("FlipperDown", |table, out| ...)`; the hand-over is rules over table rows, its progress a row of its own that clients can watch. Outcomes are rows too, visible only to their sender.
- Each client has a dirty set (latest value per named target, overwritten when it is slow, with a skip count) and a bounded event list; R1, R7 and R8 fall out of the table.
- From: SpacetimeDB reducers and subscriptions https://spacetimedb.com/docs/llms.txt ; game interest management https://doc.photonengine.com/fusion/current/manual/interest-management
- Cost: a ten-step sequence written as a state machine by hand; no new dependency; small and easy to test as pure functions.

J6. No hub: the port thread only copies states and events into a broadcast ring, and every consumer (transport session, behaviour, local program) reads it with a cursor of its own and filters for itself.

- Commands from all consumers meet in one multi-producer queue drained by the port thread. A slow reader is overrun and sees the gap in its sequence numbers (R7, R8). Local programs can map the ring in shared memory; a behaviour can be a thread that spins or parks on it.
- From: LMAX Disruptor, single writer and independent consumers https://martinfowler.com/articles/lmax.html ; iceoryx2 for the shared-memory form https://docs.rs/iceoryx2
- Cost: an outcome overwritten by overrun must be kept elsewhere (R6); R1 holds only at the edge if local readers map everything; shared memory needs a fixed plain layout and a second client library. `tokio::sync::broadcast` gives the in-process form almost free.

J7. Behaviour as sandboxed modules: the machine crate ships scripts or WebAssembly components that the generic server loads against a small host interface (read, set, wait until, offer a target).

- The server binary is generic and the same for every machine; a behaviour changes without rebuilding it, and a fault in one is contained.
- From: Wasmtime component model with async support https://docs.wasmtime.dev/api/src/wasmtime/runtime/component/concurrent.rs.html ; Klipper's host-side extension of a small fixed firmware; SpacetimeDB modules.
- Cost: a large dependency and a host interface to keep stable (R14, R18); call overhead not measured here; "written in the machine's crate" holds only if that crate builds the module.

J8. Send what comes next ahead of time: a client submits a chain of commands, each with the condition under which the next one goes, and the generic front end runs the chain.

- `[set FlipperDown; when FlipperAtDown: set FlipperVacuum; when FlipperVacuumPresent: ...]` in one request, one outcome per step. The plotter's node batch is the same shape.
- From: Cap'n Proto promise pipelining, dependent calls in one round trip https://capnproto.org/rpc.html
- Cost: little code and no machine crate change at all (R10). In tension with R16, which rules out a condition checked above the port for waiting clients, and the chain's timeouts and failure handling tend to grow into a language. A machine crate can use the same executor to hold its own chains.

## Other titles

- Behaviour as a separate local program the server starts and watches, over a Unix socket (stretches "in the server").
- An OPC UA server as the front end, from an existing library, with its own subscriptions and methods.
- The front end as a ROS 2 node with ros2_control-style chained controllers and actions.
- An MQTT-style broker inside the server: a topic per target, retained values, behaviour as subscribers.
- Zenoh as transport and subscription layer, so local and network clients use one API.
- Behaviour as a statechart declared in a file, run by a generic interpreter.
- A behaviour tree per machine, ticked on each publish.
- Cap'n Proto object capabilities: a client gets a handle only to what it asked for.
- One gRPC stream per client that carries commands, outcomes and subscriptions in order.
- Two front-end processes, local and network, with a small relay holding the port.
- The hand-over moved into the client library, which runs as a plug-in in the server unchanged (the same Python on an embedded interpreter).
- Each client has its own thread that reads a shared latest state and queries it on a timer; no events fan-out.
