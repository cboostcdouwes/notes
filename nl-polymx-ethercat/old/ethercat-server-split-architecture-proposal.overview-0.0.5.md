# The server split proposal, for readers of the 0.0.5 code

2026-12-15. An overview of `ethercat-server-split-architecture-proposal.md` in terms of the 0.0.5 server
(`nl-polymx-ethercat`). The proposal and the notes named below are the source; this page only says where to look
and what changes. Nothing in it is decided to be built, and nothing ran on the rig.

## In short

In 0.0.5 the gRPC handlers call driver methods directly, while the cycle thread calls `update()` on the same
drivers. Every driver therefore locks its own state, sessions are a second locked store, and a tokio task
coordinates sessions, faults and health between them.

The proposal cuts the server into two parts that run in one process and share nothing but one narrow interface:

- **The realtime part** is one cycle thread. It owns the bus, every driver and the machine's protection rules,
  and takes no lock.
- **The gRPC part** serves the clients. It never touches a driver.
- **The port** between them carries commands in, and the machine's state and a sequence of events out. The
  cycle thread's end of it never waits and never allocates.

```mermaid
flowchart TB
  clients["Clients: QC application, debug panel"]
  grpc["gRPC part: handlers, protocol check, command ids"]
  port[["Port: commands in, state and events out"]]
  cycle["Realtime part: one cycle thread with the drivers and the protection rules"]
  bus{{"Bus: EtherCrab on the ring, or a simulated ring"}}
  clients <--> grpc
  grpc --> port
  port --> cycle
  cycle --> port
  port --> grpc
  cycle <--> bus
```

The full picture is the diagram in the proposal's *Architecture*; the threads of 0.0.5 and of the proposal are
drawn side by side in `current-thread-communication.puml` and `proposal-thread-communication.puml`.

## Why

The proposal's *Context* names three problems of 0.0.5:

- A protection rule that reads inputs and forces outputs in the same cycle has no place: it would be one more
  party to the locking.
- A handler that holds a driver lock delays the cycle thread.
- Only TCP works, so a test needs a real port.

## One period

Each period the cycle thread does six things in a fixed order: exchange with the ring, decode the inputs into
the drivers, apply the commands that arrived, run the protection rules, encode the outputs, publish the state.
The rules run after the commands, so a rule has the last word, and they also run when the exchange failed.
Source: the proposal's *Realtime part*.

## Where each piece of 0.0.5 goes

| In 0.0.5 | In the proposal | Source |
|---|---|---|
| A handler calls a driver method and gets its answer at once | The handler puts a command with an id in a queue and waits for its outcome: applied, or rejected with a reason | *The port*, *gRPC part* |
| Drivers lock their state (spin mutexes, atomics, watch channels) | The cycle thread owns all driver state; the locks go | *Realtime part* |
| Handlers read driver state through watch channels | The cycle thread publishes one complete state per period; every read is answered from the latest one, with its age | *The port* |
| The cycle in `ethercat.rs` (`run_blocking`) plus the coordinating tokio task | The cycle thread with its six steps; no coordinating task | *Realtime part* |
| Interlocks in the machine file (`[[interlock]]`) | Protection rules on the cycle thread: a rule can refuse a command before it reaches a driver, force an output or stop an axis. A machine adds its own kinds of rule | *Realtime part*; *Prototype* |
| Sessions, leases, heartbeats, supervised outputs with a fallback, the health output | Not there: the server does nothing when a client goes quiet. A client can hold a guard instead, a rule that acts from the moment the client applies it until it releases it | requirement GA1; *Client-held guards* |
| Drivers written against EtherCrab's types | Drivers reach the ring through a `Bus` interface with two implementations: EtherCrab, and a simulated ring | *SimBus and simulated devices* |
| The `Simulated` driver and `machine-simulated.toml` | A simulated device per model below the real driver code, so the real driver is what runs in a test | requirement R9 |
| `Diagnostics` handlers hold the EtherCrab main device | A mailbox channel, served by its own thread in the realtime part, outside the cycle | *Mailbox channel* |
| One service per device (`Io`, `Sled`, `LightLift`, `DistanceSensor`, `Safety`, ...) | Named targets of a closed set of kinds. The prototype serves them through one service with describe, read, watch and write | *gRPC part*; *Prototype*, "Where it differs" |
| The gRPC server takes a TCP address | It takes any stream of connections: TCP, a Unix socket, or an in-memory pipe in a test | *The transport trait* |
| `server/lib` and `server/src` | Three library crates and a binary per machine. Neither part can name the other, so the compiler holds the boundary | *Crates* |

## What a client notices

- **A write answers later and says more.** "Applied" means an exchange carried it and the devices
  acknowledged, about a period after the call. A refusal names its reason, and the rule when a rule refused.
- **A command never takes effect twice.** Repeating a command id returns the recorded outcome. After a missed
  deadline the outcome is unknown until the client asks again with the same id.
- **Every reading has an age**, and a value that was never read is sent as absent.
- **No session to keep alive.** A client that stops talking changes no output.
- **Compatibility is checked once**, on the protocol version and a fingerprint of the machine description. Reads
  stay open to every client.

## What is not carried over yet

- **Machine logic that sits in the handlers today**: the light lift as one axis, its offset, the lights' curve.
  The proposal's text has no place for it. A layer between the port and the gRPC part is proposed in
  `composition-layer.md`; nothing is decided.
- **Fallback and safe stop.** With sessions gone, nothing drives the outputs to a fallback when a client
  disappears. The proposal lists this among its safety gaps (*Planned tests*, "Covering the safety gaps"), and
  whether a stalled gRPC part should trigger one is open (`device-support-growth.md`, open question 15).
- **Part of what the drivers offer**: the time a reading was taken, the safety controller's stop record,
  counters, raw values, fault texts and the fault history. The list is in `device-support-growth.md`, *The
  spike*, "Lost function".
- **Completion of a long operation.** "Applied" for a home or a move means started (*Known limits*, 5).
- **The Python client** for the new protocol.

## What exists

| What | Where | What it shows | What it doesn't |
|---|---|---|---|
| A prototype of the proposal, generic, with terminals only | `~/Cboost/nl-cboost-ethercat-lib`; the proposal's *Prototype* | The three crates, the port, rules, held guards and the gRPC part work together on a simulated ring | Axes, sensors, the safety controller; the EtherCrab bus never ran on a ring |
| A trial with every device of the PolyMX machine | `device-support-growth.spike/`; the log's *The spike* | The 0.0.5 driver logic of every device runs behind one device interface, in one simulated ring built from 0.0.5's machine files | Anything on hardware; the gRPC part |
| A second version of that trial | `device-support-growth.redraft/`; the log's *The redraft* | A tidier interface: drivers no longer see signal names, faults are readable targets, changes are sent as events | The same |

0.0.5 itself is unchanged. The proposal's *Steps* list how it would be converted, each step leaving a working
server.

## Still open

- How a new device is added, and how much shared code that touches: `device-support-growth.md` lays out the
  options and decides nothing; start with `device-support-growth.overview-ethercat.md`.
- What happens when a device can do something the closed set of kinds has no word for.
- The proposal's own *Open questions* and *Known limits and future snags*.

## Where to read on

| For | Read |
|---|---|
| The design itself | `ethercat-server-split-architecture-proposal.md`: *Summary*, *Architecture*, *The port* |
| What the prototype changed | the same file, *Prototype*, "Where it differs from this proposal" |
| Failures and who notices them | the same file, *Failure handling* |
| The threads, before and after | `current-thread-communication.puml`, `proposal-thread-communication.puml` |
| Device drivers after the split | `device-support-growth.overview-ethercat.md` |
| Machine logic above the port | `composition-layer.md` |
