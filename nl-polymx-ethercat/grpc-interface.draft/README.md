# Draft: the split server's generic gRPC interface

`machine.proto`, drafted on 2026-12-23 for the user's review. Not built and not decided. It is the second
step of the switch from 0.0.5 (`../frontend.md`, R23): one interface for every machine, where 0.0.5 has a
service per device kind. The meanings are those of the port's types
(`../split-architecture.draft/crates/ethercat-port/src/types.rs`) and of the client handle
(`../split-architecture.draft/crates/ethercat-frontend/src/client.rs`).

## Shape

Plain calls, no long call that wraps them (you, 2026-12-23: "if a client is connected it is already operating
the machine"):

- **`Describe`**: what the machine has. Targets are named by their names.
- **`Command`**: one command, or several together; returns at the outcome.
- **`Read`**: readings now. **`Follow`**: readings at once and whenever one differs from the last sent, with a
  least time between two readings of a target, as a stream that ends when its caller ends the call. One request
  where the first drafts had `Follow` and `Every` (you, 2026-12-23).
- **`Hello`**: whether the version in the call's metadata may command; no call needs it first.
- **`ReadObject`, `WriteObject`**: an SDO read or write, only on a server started for debugging.

A script uses the same calls as any client.

## Decided on the drafts (you, 2026-12-23)

- The client's version of the interface is part of the protocol. "Compatible" is semantic versioning's, by
  0.0.5's own function (`server/lib/src/api.rs`, `compatible`), which the gRPC crate takes over with its tests.
- The version travels as call metadata, under 0.0.5's key (you, 2026-12-24: "Use the version metadata gRPC
  interface"). `Command` and `WriteObject` need it; a call without it, or with an incompatible one, fails
  with FAILED_PRECONDITION, as in 0.0.5 (`server/src/control.rs`, `identity`). A `Hello` that returns a
  handle for commanding was weighed and dropped: the server would keep state per client.
- Targets are named by name only: "the speed would barely matter".
- A command's answer comes at its outcome; for an axis that is "the drive received it".
- SDO write is in, beside the read; both behind the debug flag (decided 2026-12-21).
- No separate calls for scripts, and no long call around the others.

## What follows from plain calls

- **Each call stands alone.** Two `Command` calls a client sends at the same moment have no order between them. A
  client that needs an order waits for each outcome, or gives the commands together in one call.
- **Each stream is its own client of the pump**: one that is not read is ended; the caller's other calls go on.

## Open points

1. **Data of a kind the port does not have** (R19) would need a new field in `Value`.
