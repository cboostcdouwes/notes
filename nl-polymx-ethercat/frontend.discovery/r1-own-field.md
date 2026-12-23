# F: options from machine control, automation, robotics middleware and realtime systems

## Reformulations

Far fields that serve the same purpose, and their names for the problem:

- **Telephony media gateways**: a remote controller is too slow to react to each event, so it arms the device in
  advance ("embedded signals and events").
- **Spacecraft operations**: the ground is too slow and the flight software too scrutinised to change, so there is a
  middle layer: "on-board control procedures" and "event-action".
- **Accelerator and lab controls**: "sequencer" beside the control server; "observable properties and commands".
- **OS and RPC design**: "avoid round trips" by linked requests or promise pipelining.

Other formulations:

- Wider: where does each reaction time live, and who owns an output while it lives there?
- Narrower: one reader of the port's two outputs serves many parties with different interests, and several parties
  feed its one command writer.
- Inverted: if a client were as fast as the server (co-located, shared memory, pipelined requests), there would be no
  server-side behaviour, and only the abstractions and the fan-out would remain.

## Worked-out options

Costs are estimates from the design's shape, not measurements. "Bridge" below means the single code that owns the
far side of the port.

F1. An armed-reaction table: whoever commands registers, ahead of time, "when event E is seen, send commands C and arm the next entry", and the bridge fires it on the thread that reads the events.

- From: H.248 gateways. An event descriptor can carry embedded signals and events that replace the current ones when
  the event is recognised, without the controller. https://www.rfc-editor.org/rfc/rfc3525.html (7.1.9). Spacecraft
  event-action service: https://ecss.nl/wp-content/uploads/2024/12/ECSS-E-ST-70-41C-Rev.1-DIR1(11December2024).pdf
- Shape: the machine crate builds the table as data (wait condition, commands, next, failure, timeout). The generic
  server only interprets it. A hand-over is a ten-row chain.
- Reaction: no task wake-up between event and command submission.
- Cost: small interpreter. Branches, loops and computed values (the plotter) do not fit and need another mechanism or
  a growing table language. H.248 limits itself to one level of embedding. Rows that test conditions on values come
  close to R16's excluded case.

F2. Sequences written as ordinary `async fn` in the machine crate, all polled by one executor on the bridge thread once per published state, so that each sees a consistent snapshot and runs in a fixed order.

- From: synchronous reactive languages (Céu, Esterel), where the program advances in discrete reactions and `await`
  is the only suspension point. https://www.inf.puc-rio.br/~noemi/sr-19/ceu_tecs17_pre.pdf . In Rust a waker-less
  executor already exists: https://docs.rs/crate/cassette/0.2.3 . The idea of a core with no I/O:
  https://firezone.dev/blog/sans-io
- Shape: `command(x).await; input(y).becomes(true).await;`. The executor has no timers or sockets of its own, so it
  is testable by feeding states one at a time.
- Cost: a small custom executor and awaitable types; a blocking or looping behaviour stalls the fan-out too unless it
  has its own thread. Async cancellation rules need review.

F3. A second, slower, non-critical cyclic task ("soft PLC") that runs the machine crate's code every period on its own thread, against its own process image, as a second instance of the port's shape.

- From: IEC 61131 multi-task PLCs and soft PLCs; LinuxCNC splits realtime HAL components from userspace ones and runs
  a ladder PLC beside motion. https://linuxcnc.org/docs/html/code/code-notes.html ,
  https://linuxcnc.org/docs/2.8/html/hal/components.html
- Shape: the task's code is a step function `(state, events) -> commands`, written like the realtime machine code but
  free to allocate and without the heavy review rules. Abstractions (combined axis, calibration curve) are computed
  here and published as a derived state that clients see.
- Cost: state machines written by hand; a period or two of added latency; the fan-out either sits behind this task or
  the bridge must offer the port to two parties (the port has one owner, so the bridge merges).

F4. Machine behaviour as an in-process client: it uses exactly the session interface that network clients use (subscribe, command, outcome), only linked into the server and passing values by channel.

- From: the EPICS sequencer, a state-machine program beside the I/O server that is driven by monitor updates
  (https://epics.anl.gov/epics/docs/USPAS2014/2-Tuesday/SNL_2_Sequencer.pdf), and LinuxCNC's `halui`, which observes
  pins and commands through the same message channel as other user interfaces.
- Shape: the generic server takes a list of "resident clients" from the machine binary. The same behaviour source
  could run remotely for comparison, which is also the planned flipper performance test.
- Cost: little new concept. Latency is one hop into the bridge and one out, plus scheduling. A resident client that
  lags needs the same loss rules as any client, and a missed edge matters more here (EPICS offers a queued variant,
  `syncQ`, for that).

F5. The machine is cut into equipment modules, each an actor that alone owns its raw signals and offers named commands and states, and that can be claimed into a manual mode which exposes the raw signals.

- From: ISA-88 / PackML (equipment module, control module, manual and maintenance modes):
  https://reference.opcfoundation.org/specs/OPC-30050/4 ; ownership of command interfaces in ros2_control; long
  operations as objects with progress, as in SiLA 2 observable commands
  (https://docs.unitelabs.io/connector-development/concepts/sila/) and OPC UA Programs
  (https://reference.opcfoundation.org/Core/Part10/v105/docs/4-License).
- Shape: clients command "flipper.pick", not outputs; the module sequences the steps and reports one outcome. Manual
  mode answers R17: a module in it stops its own behaviour and passes raw commands through. This is an ownership
  rule, not a priority lane (R4).
- Cost: the generic server needs a registry for module-defined targets and commands, and a claim concept. Sequences
  spanning several modules need a coordinator module.

F6. A stack of layers that each present the same port-shaped interface (commands in, state and events out): raw port, then calibration and offsets, then combined axes, then behaviour, then clients, composed by the machine binary.

- From: ros2_control controller chaining, where one controller exports reference interfaces that a preceding one
  writes, switching into chained mode when used.
  https://control.ros.org/jazzy/doc/ros2_control/controller_manager/doc/controller_chaining.html
- Shape: a layer translates downward commands, upward values and outcomes (one abstract command may become two, and
  their outcomes are joined into one). A client may name a target of any layer, which gives R17; whether a raw write
  is refused while a layer above uses that signal is a choice to make (ros2_control does this by mode).
- Cost: a shared trait, id mapping and outcome joining per layer; static composition keeps overhead low. Designing
  the trait so it stays small is the hard part.

F7. A subscription hub in which every client has its own monitored items: each with a sampling interval or on-change mode, a bounded queue, a discard rule and an overflow flag that the client receives.

- From: OPC UA monitored items (queue size, `discardOldest`, overflow bit:
  https://reference.opcfoundation.org/specs/OPC-10000-4/5.13.1.5), DDS per-reader history depth and time-based filter
  (https://opendds.readthedocs.io/en/latest/devguide/quality_of_service.html), EPICS servers dropping monitor updates
  for slow clients while keeping the newest.
- Shape: the hub keeps an index target -> interested clients and never blocks on a client. Queue size one is "latest
  value"; larger keeps edges. Outcomes go in a separate queue that is never discarded, bounded by limiting the
  commands a client may have open (credit), which gives R6 and R7. Commands from all clients go FIFO into the port,
  waiting up to the configured time (R5), and stay queued when their client leaves (R3).
- Cost: covers R1, R7, R8, R13 but says nothing about behaviour, so it pairs with one of the others. Work per event
  grows with the number of interested clients. Transport is a separate adapter per connection kind (R15).

F8. Behaviour as separately loadable procedures run by a sandboxed engine in the server (WebAssembly components built from the machine's crate), replaceable and stoppable without rebuilding or restarting the server.

- From: spacecraft on-board control procedures, programs with their own development lifecycle that are loaded,
  run and replaced independently of the flight software
  (https://ecss.nl/wp-content/uploads/standards/ecss-e/ECSS-E-ST-70-01C16April2010.doc); Wasm on PLCs:
  https://arxiv.org/html/2503.07553v1
- Shape: the host exports a small interface (await change, send command); CPU limits by epochs or fuel keep a bad
  procedure from starving the server. Host calls are not interrupted by epochs and need their own bounds.
- Cost: a large dependency, a second build target, an interface definition to keep, harder debugging. More than R10
  asks, but it makes iterating on a sequence cheap on a running machine.

## Other titles

- F9. Linked command chains: a client submits "do A, then on its success B" in one request, as with io_uring linked
  requests (https://man7.org/linux/man-pages/man7/io_uring_linked_requests.7.html) or Cap'n Proto pipelining
  (https://capnproto.org/rpc.html); chains that wait on inputs run into R16.
- F10. Shared-memory publication for local programs, with the network gateway as one more local subscriber (iceoryx2
  with Zenoh, https://github.com/eclipse-iceoryx/iceoryx2).
- F11. A look-ahead feeder with credit-based flow for streamed motion: the server keeps the port's queue filled to a
  time horizon and grants clients room for more nodes (as 3D-printer hosts queue moves ahead,
  https://www.klipper3d.org/Code_Overview.html).
- F12. Behaviour as behaviour trees ticked on each state, with preemption by the tree's structure.
- F13. Grafcet / sequential function chart as data, with a live view of the active step for debugging.
- F14. An off-the-shelf OPC UA server as the whole front end, behaviour as Programs and methods.
- F15. A DDS (or ROS 2) bus as the front end, with QoS settings replacing hand-written delivery rules.
- F16. Server-side behaviour in a second process on the same computer, over the fastest local transport, so a crash
  in it cannot take the server down.
- F17. A virtual-signal layer: derived values declared by the machine crate, published like any signal.
- F18. A flight recorder on the bridge that logs every state, event and command, so sequences can be replayed and
  tested offline.
- F19. Push the hand-over into the realtime part as a generated, restricted step table, so that only the interpreter
  needs heavy review (changes the settled split; unlikely).
- F20. No server-side behaviour: a client library co-located on the machine with pipelined gRPC or a Unix socket
  (inverts R10; unlikely).

## Note on evidence

Sources were mostly read as search summaries; only the H.248 section was fetched. The Céu, ISA-88 and spacecraft
descriptions should be checked against the documents before a decision rests on them.
