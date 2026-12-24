# The split server's generic gRPC interface

Accepted by you on 2026-12-24 ("I'll do a more thorough review during the final design review") and built in
the trial as the crate `../split-architecture.draft/crates/ethercat-grpc`. The interface itself is that
crate's `proto/machine.proto`, with its version beside it in `proto/INTERFACE_VERSION`; this file keeps how
it came to be. It is the second step of the switch from 0.0.5 (`../frontend.md`, R23): one interface for
every machine, where 0.0.5 has a service per device kind. The meanings are those of the port's types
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

## Settled while building (2026-12-24, by Claude; for the final review)

The proto's comments did not say these; each is tested in the crate's `tests/calls.rs`.

- **A name the machine lacks** fails the call as NOT_FOUND, in `Command`, `Read` and `Follow` alike, and
  nothing of the call is given. The other way was a rejection with "unknown target" inside `Outcomes`, which
  `Read` and `Follow` have no place for.
- **A call that says nothing to do** (no command, a command without a value, a follow of no target) is
  INVALID_ARGUMENT.
- **A reading sent as a command's value** is answered as not given, with "wrong kind of value".
- **A follow the server ends** (its caller did not read, or the realtime part ended) ends with ABORTED, not
  as a stream that just stops: a caller can tell it from its own ending.
- **Object access on a server not started for debugging** is PERMISSION_DENIED. What goes wrong with a
  transfer other than the device's abort (no such device, a full mailbox) is `ObjectReply.failure`.
- **`Outcomes.period`** is 0 where the commands were not given.
- **`Description.interface_version`** is the whole version, "major.minor.patch", as `Welcome` has it.
- **The version's value**, 0.1.0, is provisional.

## Changed after it was built (2026-12-24)

- A move carries no speed or acceleration; `MoveProfile` is gone. Both are settings and a function block now
  (`../server-architecture.md`, section 14).
- An axis's reading is its state. Position, speed, torque and the rest are targets of their own, parts of the
  axis, read and followed by name like any target.
- A group of commands in one `Command` call is taken by one cycle and stops at its first rejection; a client
  that wants neither sends the commands in calls of their own.

