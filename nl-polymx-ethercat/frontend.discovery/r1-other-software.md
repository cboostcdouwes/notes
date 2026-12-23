# Lens H: other kinds of software

## Reformulations

- Trading: everything beside the matching core. A single writer in front of it, strategy engines that send orders through it, and market data fanned out so that a slow consumer hurts nobody.
- Game server: per-player interest management plus server-side scripted sequences on the tick loop.
- Audio engine: control-rate logic and plug-ins beside a realtime callback, feeding it ahead of time.
- Database: subscriptions to views over one source of truth, plus stored procedures to save round trips.
- Kernel and browser: an extension point next to a protected core.
- Wider: where does each reaction run, given how fast it must be and how much review its code gets?
- Narrower: who owns the port, and in what form is a ten-step sequence written?
- Inverted: what if no round trip cost anything (a co-located client over shared memory), or a whole sequence cost one round trip (sent as one request)? Then the server needs no machine behaviour for this reason.

## Options

H1. Machine behaviour is written as ordinary `async fn` sequences, run by a single-threaded executor on the thread that owns the port.
- What: the owner thread drains events, wakes the tasks waiting on them, polls all of them once, and pushes their commands before reading again. A hand-over is `out.set(true).await?; sensor.becomes(true).await;` ten times. Client connections reach this thread through channels.
- From: the single-writer business logic processor in trading (https://www.martinfowler.com/articles/lmax.html); game coroutine executors (https://docs.rs/crate/koryto/latest, https://docs.rs/simple-async-local-executor). tokio `current_thread` with `LocalSet` also serves.
- Costs: a small generic executor or a library, awaitable handles for targets, and a trait through which the machine crate registers tasks. A task that does not yield stalls all routing, though not the cycle. Reaction is about one period if the thread is woken promptly; how the port's reader is woken without the realtime thread waiting or allocating needs checking.

H2. Machine behaviour is just another client, linked into the server and using the same client interface as remote ones over an in-memory transport.
- What: the generic server defines one client trait; gRPC, a local transport and the machine's tasks are all users of it. A new transport is a new user too.
- From: strategy engines entering orders through the same gateway path as outside participants (background knowledge, not searched). For a separate-process variant, iceoryx2 gives shared-memory publish-subscribe and request-response (https://docs.rs/crate/iceoryx2/latest).
- Costs: little generic code beyond what clients need anyway. Each step crosses at least one channel and task wake-up each way. Behaviour and clients interleave their commands freely, so exclusive use of a target needs its own rule if wanted.

H3. A client or the machine crate submits a whole chain of "command" and "wait for this change" steps as data, and the server runs it, cancelling the rest when a step fails.
- What: one request carries the steps; the outcome reports the step reached. Timeouts per wait.
- From: linked submissions in io_uring, where a failed link cancels the followers (https://man7.org/linux/man-pages/man7/io_uring_linked_requests.7.html); promise pipelining (https://capnproto.org/rpc.html, `capnp-rpc` https://docs.rs/capnp-rpc/); server-side conditional orders in trading.
- Costs: a step format in the protocol and an interpreter. No rebuild for a new sequence. Branches, loops and parallel steps turn the format into a language. The wait on a value is a condition checked above the port: check it against R16. R3 means a chain outlives its client unless decided otherwise.

H4. Machine behaviour is a sandboxed script or WebAssembly module that the machine crate ships and the generic server runs.
- What: host functions are "command", "await change", "read". A running-time limit stops a script that loops.
- From: database stored functions (https://redis.io/docs/latest/develop/programmability/functions-intro/; they block all clients while running, so keep the script a coroutine); game server scripting. Rust: `mlua` with Luau, async and interrupt (https://docs.rs/crate/mlua/latest, https://luau.org/sandbox); Wasmtime components with async (https://docs.wasmtime.dev/api/wasmtime/component/).
- Costs: a large dependency, a binding layer, a second language or build target to review, weaker type checking of target names. Behaviour can change without rebuilding the server.

H5. Machine behaviour is level-triggered: on every new state a pure function compares what is with what is wanted and returns the commands to give now.
- What: each behaviour is an explicit state machine, `step(&mut self, state, events) -> commands`, called once per state or event batch. No async, no executor. A test feeds states and checks commands.
- From: tick-loop game logic; reconciliation controllers (background knowledge); PostgreSQL's merging of repeated notifications, which forces consumers to re-read state (https://www.postgresql.org/docs/current/interactive/sql-notify.html).
- Costs: almost no generic code (one trait). Ten sequential steps become ten enum variants. Must remember commands already given but not yet visible in state.

H6. The front end is a tree of virtual targets, each a materialised view over lower ones, and clients and behaviour see only that tree.
- What: a node defines how its value derives from the nodes below (lift axis from two axes, calibrated light from raw output) and how a command maps down to them. Nodes are recomputed only when an input changed and someone is interested. Raw signals stay reachable under a separate debug branch (R17).
- From: incremental view maintenance and SUBSCRIBE (https://materialize.com/docs/sql/subscribe/, https://materialize.com/blog/architecture); the layered device and parameter models of kernels and audio plug-in hosts (https://docs.rs/clack-host). Rust: `salsa` for incremental derivation (not searched), or a hand-written ordered list of nodes.
- Costs: a node trait in the generic server. A command that fans out to two axes needs one combined outcome, and a rule for one half failing, since the other half is already queued. Debug driving of a raw signal beside its abstraction needs a rule.

H7. Each client has its own mailbox that keeps outcomes and changes in order up to a bound, merges periodic values to the latest, and tells the client what was dropped.
- What: an index from target to interested clients, so work is done per asked target (R1). Publishing never blocks: a full mailbox records a gap with a count, or closes the connection. Outcomes have reserved room, so R6 holds.
- From: per-client conflation on detected backpressure, with notice to the client (https://www.ice.com/insights/market-pulse/securing-streaming-data-access-in-all-market-conditions); interest management and accumulated priority in game replication (https://dev.epicgames.com/documentation/unreal-engine/replication-graph-in-unreal-engine, https://dev.epicgames.com/documentation/unreal-engine/iris-prioritization-in-unreal-engine); tokio's `broadcast` reports `Lagged(n)` but sends everything to everyone, so it does not give R1 by itself (https://docs.rs/tokio/latest/tokio/sync/broadcast/index.html).
- Costs: a registry and a mailbox type, both generic and small. Reserving room for outcomes means limiting a client's commands in flight.

H8. Streaming work such as the plotter is fed like audio: the behaviour keeps the command queue filled to a chosen lookahead and computes more when a low-water mark is passed.
- What: a producer turns node batches into linear moves lazily; the owner asks it for the next move when fewer than N are outstanding (counted from outcomes). Clients get credits for node batches, so backpressure reaches them.
- From: audio clients sending timestamped events ahead of the realtime thread (https://docs.supercollider.online/Guides/ServerTiming.html, https://clausters.readthedocs.io/en/latest/sample-clock.html).
- Costs: a "producer" hook beside reactive behaviour. A deep lookahead delays every other client's command behind it, since nothing may go ahead (R4); a shallow one risks the motion starving.

## Other titles

- The port owner is a plain synchronous thread with a ring buffer per client, disruptor style (`disruptor` crate).
- Sequences as durable workflows with replay and a history (`duroxide`), giving a trace of every hand-over.
- A verifier-checked bytecode, eBPF style, loaded into the server.
- The machine crate builds its own server binary and owns `main`; the generic server is only a library.
- Behaviour as a separate co-located process over shared memory.
- Triggers: "on change of X, give command Y" declared as a table.
- Zenoh or another existing pub/sub middleware as the whole client side, targets as keys.
- A clients-pull model: clients long-poll "what changed since version V" from a versioned state.
- Behaviour trees as used for game characters.
- One actor per physical unit (flipper, sled) with a message inbox.
- A client-side library that runs the same sequence code, moved into the server only when measured too slow.

## Deviation from the brief

Some search queries contained product or company names of public software (the brief forbids company names). No name of a person, of this project or of its owner was searched.
