# First step of the switch: where each of 0.0.5's gRPC calls goes

For the open point in `server-architecture.unsettled.md`, section 6: "where each of 0.0.5's 47 gRPC calls goes
in the first step". Written 2026-12-28. The session "EtherCAT architecture explanation" checked it the same
day against 0.0.5's handlers, its Python client and the two application repositories; its findings are worked
in. You answered its questions on 2026-12-28, in a dialog and then in the chat; section 6 has your words, and
the table, the gaps and the counts follow them. **The layer is built** (2026-12-29, not yet reviewed):
the crate `polymx-interface-0-0-5` (provisional name), its tests in `polymx-interface-0-0-5/tests/calls.rs`. Section 8
has what the build settled where this map proposed or left something open.

Paths starting with `server/`, `client/` or `config/` are in the 0.0.5 repository; `flip_controller/`,
`slide_controller/` and `robot_controller/` are in `nl-polymx-aqc-application` under
`source/polymx_qc_app/polymx_qc_app/`; paths starting with a crate name are in
`split-architecture.draft/crates/`.

## 1. The first step, and the three places

**The first step** is the new back end behind 0.0.5's gRPC interface, so that today's clients keep working
(`server-architecture.md`, "The switch from 0.0.5 in two steps"; `frontend.md`, R23 and *Decision*). Your words
for it: "As a migration step"; "one for the backend with the old interface, one with the new gRPC interface";
it "will stay minimal, as its plan is to be replaced later either way".

All of 0.0.5's services are code of PolyMX's crate that holds the client handle
(`ethercat-frontend/src/client.rs`: `command`, `command_all` for a group, `read`, `readings`, `follow`,
`description`). That code is removed again in the second step, so the table sorts each call by how much of
it there is:

- **Handle**: a fixed mapping. Each command of the request is one command or one group on the handle. The
  answer is made from the readings of one state, the description, the machine file and constants. Names,
  units and the message's shape change. No wait, no state, and no command that depends on a reading.
- **Layer**: more than that: a wait between two commands, a command that depends on a reading, state the
  code keeps, a read outside the cycle, or a value nothing below the handle has.
- **Dropped**: the call stays in the interface so that clients still link. It is either *answered without
  effect* (a normal answer, nothing done) or *refused* as not there.

## 2. What changes for today's application

With your answers of section 6. Each point is worked out in section 4.

- **A speed above the maximum is rejected**; 0.0.5 lowers it. `nl-polymx-automated-qc/flexcompose.release.yaml`
  asks for one (`slide_speed_mm_s`) and has to be corrected before the switch, or the slide's move to the
  load position fails (G13).
- **A client that goes quiet leaves everything as it is.** The first step's file has no fallback block (G2).
  The nodes are still told of a server restart or a dead connection, since a session is credited with what
  it commanded (G1).
- **`SledVacuumInterlock` is new**: switching `SledVacuum` on also switches `SledRelease` off, and the other
  way round (G6). `SledFlipperProtection` is not in the first step.
- **The lift's offset can no longer be set by a client.** It is the machine file's; `LightLift.SetOffset` is
  refused (G5).
- **`Home` answers later**, by the time the power stage takes (G3).
- **A move given during a move replaces it**, and `Hold` during a move with speed changes is taken; 0.0.5
  refuses both (G12).
- **The fault history is gone** (G7). The diagnostics stay (G11).

## 3. The calls

Counted from `server/proto/*.proto`: nine services, 47 calls, the number the open point names.

"Checked": **code** = 0.0.5's handler and the trial's code were read for this row; **proto** = 0.0.5's proto
file and its comments only; a note where one part is assumed. G-numbers refer to section 4.

| # | Call | What it does in 0.0.5 | Goes to | Served with, or why dropped | Checked |
|---|---|---|---|---|---|
| 1 | `Bus.GetStatus` | cycle count, period, exchange failures, overruns | Handle | the period of `readings`, `Description.period_us`, `bus.failed_exchanges`, `bus.overruns`; the tick is a constant of 0.0.5; "consecutive failures" exists only as the level `bus.exchange_failed` (G9) | code |
| 2 | `Bus.WatchStatus` | the same, once every tick while the cycle advances | Layer | a timer that sends row 1's answer when the period has advanced (G9) | code |
| 3 | `Bus.GetSessions` | lists sessions and what each owns | Layer | the sessions the layer keeps, each with what it is credited with (G1) | code |
| 4 | `Bus.Heartbeat` | renews the session's lease | Layer | the session's credit as its answer (G1); nothing below the handle is told (G2) | code |
| 5 | `Bus.Release` | ends the session, outputs stay | Layer | ends the session's credit; outputs stay (G1) | code |
| 6 | `Bus.Hello` | says whether the client's version fits | Handle | 0.0.5's version rule, which `ethercat-grpc` already has; `Description.machine`, `Description.boot_id` | code |
| 7 | `Bus.OpenSession` | registers a session | Layer | a session the layer keeps (G1) | code |
| 8 | `Bus.Close` | as `Release` | Layer | as row 5 | code |
| 9 | `Bus.ResetHealth` | clears the latch of the health output | Dropped, without effect | PolyMX's file declares no health output, and nothing below the handle latches | code |
| 10 | `Diagnostics.ListDevices` | the devices on the ring and what can be read of each | Handle | `Description.devices`, with the sections the layer's table has for each model (G11) | proto |
| 11 | `Diagnostics.Read` | values of one device, by section | Layer | reads through the port's mailbox, outside the cycle, by the layer's table of sections (G11) | proto; sections from `server/lib/src/diagnostic_request.rs` |
| 12 | `DistanceSensor.GetDistance` | one sensor's distance, quality and age | Handle | `Distance<n>` and `Distance<n>.quality`; the age from periods (G9) | code |
| 13 | `DistanceSensor.GetDistanceChange` | the same on every change | Handle | `follow` on the two (G9) | code |
| 14 | `Faults.GetFaults` | the fault history as one snapshot | Dropped, refused | nothing below the port keeps a history (G7) | proto; conditions read from `server/lib/src/faults.rs` |
| 15 | `Io.GetInput` | an input's level | Handle | `read` of the target with the enum's name | code |
| 16 | `Io.GetInputChange` | the same on every change | Handle | `follow` | code |
| 17 | `Io.SetOutput` | sets an output; an interlock lowers its partner | Handle | one group: each partner off, then the output on (G6) | code |
| 18 | `Io.GetOutput` | an output's commanded level | Handle | `read` | code |
| 19 | `Io.SetAnalogOutput` | a light's brightness in per-mille | Handle | `command` of `VisionLightTop` / `VisionLightSide`, whose scale the machine file states (G10) | code; the terminal's range assumed |
| 20 | `Io.GetAnalogOutput` | the per-mille read back, with the curve | Handle | `read`; the curve is a constant, since 0.0.5's file declares none | code |
| 21 | `LightLift.Home` | powers both lights and homes them | Layer | enable, wait for the power stages, home (G3) | code |
| 22 | `LightLift.Move` | both lights to a height at the file's speed, light 2 the offset higher | Handle | `command` of `LightLift`, which applies the file's offset (G5, being built) | code |
| 23 | `LightLift.SetOffset` | sets that offset | Dropped, refused | the offset is the machine file's and no client writes it (G5) | code |
| 24 | `LightLift.Enable` | both power stages on | Handle | `command` of `LightLift` | code |
| 25 | `LightLift.Disable` | both off; refused while homing or moving | Handle | `command` of `LightLift`; the lights' signals state that a disable in motion is refused (G5, being built) | code |
| 26 | `LightLift.Stop` | stops both | Handle | `command` of `LightLift` | code |
| 27 | `LightLift.ResetFault` | resets the faulted light | Handle | `command` of `LightLift`, which resets only a faulted light, as 0.0.5 does | code |
| 28 | `LightLift.GetState` | state, height, fault, offset | Handle | `LightLift`, `LightLift.position`, the lights' `fault_code` with its text from the description, the file's offset; states differ (G4) | code |
| 29 | `LightLift.GetStateChange` | the same on every change | Handle | `follow` (G9) | code |
| 30 | `Safety.Get` | every block's state and diagnosis; all undefined and undated while exchanges fail | Handle | `readings` of the safety blocks; a reading that is not of the latest period becomes undefined (G8) | code |
| 31 | `Safety.Watch` | the same on every change, and when the blocks go undefined or come back | Handle | `follow` on the blocks and on `bus.exchange_failed` (G8, G9) | code |
| 32 | `Safety.GetStop` | the latest stop record; before any stop, count 0 and no blocks | Layer | blocks from `<block>.at_stop`, only once a stop was counted; the count kept by the layer; the inputs at the stop are not there yet (G8) | code for the rule, proto for the rest |
| 33 | `Safety.WatchStops` | every new stop record | Layer | as row 32 (G8) | proto |
| 34 | `Signal.Get` | a signal by name | Handle | `read` | code |
| 35 | `Signal.Watch` | an input by name on every change | Handle | `follow` | code |
| 36 | `Signal.Set` | sets an output by name | Handle | as rows 17 and 19 | code |
| 37 | `Signal.Describe` | every signal with its kind, group and interlocks | Handle | the description; the interlocks from the machine file (G10) | proto |
| 38 | `Sled.Home` | homes the sled | Layer | enable when off, wait, home (G3) | code |
| 39 | `Sled.Move` | a move with its speed and acceleration, each lowered to the maximum | Handle | one group: `Sled.move_speed`, `Sled.move_acceleration`, the move; a value above the maximum is rejected (G13) | code |
| 40 | `Sled.MoveProfile` | a move with up to two speed changes | Handle | one group: the two settings as row 39, `SledProfile`'s changes and count, the move | code |
| 41 | `Sled.GetProfileCapabilities` | how many speed changes a move takes | Handle | constants, of the `move_profile` block | code |
| 42 | `Sled.Stop` | stops the sled | Handle | `command` | code |
| 43 | `Sled.Hold` | pauses a move | Handle | `command` | code |
| 44 | `Sled.Resume` | goes on with it | Handle | `command` | code |
| 45 | `Sled.ResetFault` | one fault reset | Handle | `command` | code |
| 46 | `Sled.GetState` | state, position, speed, torque, held, fault, safe torque off | Handle | `Sled` and its parts; the fault's text from the description; states differ (G4) | code |
| 47 | `Sled.GetStateChange` | the same on every change | Handle | `follow` (G9) | code |

Every name 0.0.5's `Io` enums have is a signal of the trial's machine file under the same name
(`polymx-machine.translated.toml`, compared by a script).

## 4. What has no counterpart

**G1. Sessions and ownership. Decided: a session is credited with what it commanded, in the 0.0.5 layer
only.** The split design has no ownership of outputs, and nothing below the handle learns of a session. The
layer keeps the sessions, and every answer to a command carries the receipt the Python client reads
(`client/ethercat_client/client.py`, `_mutation_completed`), with the outputs and axes that session has
commanded. Why: the client reports a loss only for outputs it was credited with
(`client/ethercat_client/supervision.py`, `_invalidate` and `_refresh_state`), the flip, slide and vacuum
nodes go to a fault on that report, and a server restart resets every output, a held plate's vacuum
included. What the credit is not: no client is refused for an output another one commanded, and a command
over the new interface (G14) is credited to nobody.

- 0.0.5's version check on every command (`server/src/control.rs`, `identity`) stays, as the one rule the
  new interface has too.
- Simplest, **not checked in full**: the layer uses 0.0.5's own `server/lib/src/sessions.rs` as it is, with
  no fallback behind it. A session that stops sending heartbeats then expires and is told so, as today,
  while its outputs stay as they are.
- **Decided: a temporary stub stands in for `Supervision`.** 0.0.5 credits the outputs its file marks
  `supervised`, and the axes. In the trial that list lives in the `Supervision` block, which the first step
  leaves out (G2). "I think making a dummy stub for `Supervision` would be fine for the 0.0.5 translation
  layer, it should be temporary." The stub is the layer's and holds what the layer needs of the block and
  nothing else: the names of the outputs 0.0.5 marks `supervised`, the axes, and the lease the sessions
  report. It commands nothing and nothing below the handle knows it. It goes with the first step.
- An output's device and channel, which a receipt names, come from the machine file's signal tables.

**G2. A client that goes quiet. Decided: without the fallback block**, as on 2026-12-23. The first step's
machine file has no `Supervision` block; a client that goes quiet leaves everything as it is; `Heartbeat`
renews the session in the layer and tells nothing below. **Decided: the first step's machine file is kept by
hand** ("The machine file can be kept by hand."), without `Supervision` and `SledFlipperProtection`;
`polymx-translate`, which writes both into every file (`polymx-machine/src/lib.rs`, `translate`), is not
changed for it. The heartbeat system as a whole "will be
discussed with colleagues when the design is presented to them".

**G3. The power stage.** 0.0.5's sled driver powers its drive by itself in every cycle, and its
`LightLift.Home` powers the lights before homing. In the trial an axis is off until `Enable`, and both
drivers refuse `Home` while the power stage is still coming on. Proposed: `Home` of either service gives
`Enable` when the axis reads disabled, follows the axis until it no longer does, and then gives `Home`. Two
rules come with the wait:

- A `Stop` that comes through the layer during the wait, or a `Disable` of the lift, drops the waiting
  `Home`. Without that the homing starts after the stop; in 0.0.5 the homing is taken at once and a later
  `Stop` ends it. It needs a test.
- The wait is bounded well under the client's call timeout (`client/ethercat_client/client.py`,
  `DEFAULT_RPC_TIMEOUT_S`). A client whose call times out marks the command uncertain and gives no further
  command until it has released its session.

Alternative: the layer enables the sled at the start and after every loss by itself, as 0.0.5 does; that is
behaviour above the port that acts without a command.

**G4. States.** 0.0.5's sled has no "disabled" state. Proposed: a disabled sled reads as not homed; a client
then calls `Home`, which enables it (G3), and 0.0.5 also wants a new homing after the power stage was lost.
For the lift, 0.0.5 reads "not homed" for an unhomed pair even when it is off; the trial's lift reads
"disabled" then, and a disabled axis does not say whether it is homed. Proposed: pass the trial's state on.
A client that enables such a pair then sees "not homed".

**G5. The lift. Decided, built.**

- **The offset** is a setting of the machine: a table of the lift's own in PolyMX's machine file states it,
  and the lift's move puts light 2 that much higher. No client writes it; a calibration moves the two lights
  on their own, which stay reachable. So `SetOffset` has no counterpart and is refused, with a status code
  that does not make the client uncertain (G12). `GetState` gives the file's offset.
- **A disable given while an axis moves** is a key on the axis's signal, carried out by the generic axis
  code: refuse, stop first, or at once, with stop first where the file says nothing. PolyMX's lights state
  "refuse", as 0.0.5 does. One difference stays and is accepted: 0.0.5 refuses the lift's disable before it
  touches either light; the lift gives it to the lights one after the other, so with only the second light
  moving the first is switched off before the second refuses. "Lift disable: I think that's fine, it won't
  cause any issues."
- **The speed of a move.** `Move` carries none; the lights' two move settings start at the highest the file
  states, which the translation takes from `config/light-lift.toml`. Decided: that start stays
  (`open-points.proposals.md`, proposal 14, is not adopted).

**G6. Interlocks.** 0.0.5 lowers the partner when an interlocked output is set. The trial's
`mutually_exclusive` refuses the command while the partner is on, and takes both in one group (its test
`an_interlock_never_lets_both_members_on_and_allows_switching_in_one_period`). So setting an output on
gives one group, each partner off and then the output on. The layer reads the partners from the machine
file's function blocks, which `main` has loaded. Decided: `SledVacuumInterlock`, which 0.0.5 cannot state,
is in the first step's file; under this rule switching one of `SledVacuum` and `SledRelease` on switches
the other off, which no client of 0.0.5 has seen.

**G7. The fault history. Left out of the first step**, on your "it could potintially be left out as the
server debug log also has the information". `GetFaults` is refused with `UNIMPLEMENTED`, the code 0.0.5's
own proto names for a call an older server lacks. The trial's log does not have the information yet: it
prints missed deadlines (`ethercat-server/src/falling_behind.rs`) and warnings of the device mailbox, and
no condition, where 0.0.5 logs a drive fault, a failed exchange and a lost power stage. "Proper logging will
have to be added to the refactor": logging conditions is an open item of the refactor, not of this layer.
0.0.5 logs through the `log` crate, the new server through `tracing`; both take `RUST_LOG`.

**G8. The safety blocks and the stop record.**

- **Undefined while exchanges fail.** 0.0.5 gives every block as undefined and undated while the last
  exchange failed, and `Watch` sends a message when that begins and ends (`server/src/safety_impl.rs`). The
  trial keeps a block's last value with the period it is of, and `follow` does not tell that a reading went
  stale. So `Get` turns a reading that is not of the latest period into undefined, and `Watch` also follows
  `bus.exchange_failed`. Without it a client shows "run" from a ring that no longer answers.
- **The stop record. Decided: its count and its inputs stay**; "It's used for debugging, to see what
  triggered a stop." The blocks as they were at the stop are there, as each block's `at_stop` part. The new
  server lacks two things:
  - The count of stops since the start. The layer counts the rises of the safety controller's stop condition
    from its start, and gives no blocks while the count is zero, as 0.0.5 does. One follower and a counter.
  - The safety controller's inputs in the cycle of the stop. Nothing latches them. **Open** (section 7): the
    EK1960's driver latches them at the stop as it latches the blocks, which is exact and a change of the
    generic driver; or the layer reads them when it sees the stop, which is a period or more late and can
    show an input that has changed since.

**G9. Streams and time.** Nine calls stream. Seven use one shared piece of code: follow the targets of the
message, and on a change of any read them all from one state and send; `Safety.WatchStops` adds its counter
(G8). `Faults.GetFaults` is a finite stream and is refused (G7). `Bus.WatchStatus` is the exception: nothing
among the targets is the period count, so it needs a timer. Two values differ:

- A reading's age and its time since the server's start come from period numbers times the period, since the
  handle hands on the period and not the port's clock (`ethercat-port/src/types.rs`, `State::at`). Whether
  the count stays in step with time across missed deadlines was not checked.
- "Consecutive exchange failures" can only be zero or not zero, from `bus.exchange_failed`. The Python
  client uses it only as that (`faulting`).

**G10. Calls that return configuration.** `Signal.Describe`, `Sled.GetProfileCapabilities`,
`Io.GetAnalogOutput`'s curve, `Bus.Hello` and the period in `Bus.GetStatus` are served from the description
and constants. Three things come from elsewhere:

- A signal's interlock partners: from the machine file's function blocks (as G6).
- Per-mille for the two lights. **Decided: a scale in the machine file**, from the terminal's counts to
  per-mille on both signals; rows 19, 20, 34 and 36 then need no arithmetic. The first step's file, kept by
  hand, states it.
- Which targets `Describe` lists: the trial describes far more than 0.0.5's signals (axes, parts, virtual
  signals, safety blocks). Proposed: the levels and numbers that a terminal backs, which are 0.0.5's signals
  exactly.

**G11. Diagnostics. Decided: they stay.** 0.0.5's sections are of three sorts
(`server/lib/src/diagnostic_request.rs`):

- Two read registers of a device's EtherCAT chip (`ethercat.al`, `ethercat.link`). The port's mailbox reads
  dictionary objects only. Decided: it gets register reads and writes, without the registers of the EEPROM
  interface ("Writes, but not the EEPROM"); built. 0.0.5's diagnostics only read.
- A list of dictionary objects of the sled's drive (`AXIS_STOP_SDOS`), one section each. The mailbox reads
  those today; a server needs no debug option for it, which gates the new interface's calls only.
- The drive's start-up notice (`ix7nh.startup-configuration`), which 0.0.5's driver keeps from its start.
  The trial's driver keeps none: when a setting has to be saved it restarts the drive itself and stops the
  start. Proposed: the section is answered `STATUS_UNSUPPORTED`; the Python client's `read_startup_notices`
  then returns an empty text, which is right for a server that started.

What `Diagnostics.Read` needs in the layer: 0.0.5's table of sections (a name, and the register or the
object it reads) per device model; its texts for a register's value (`server/lib/src/diagnostics.rs`); the
request's bounds as the proto states them (a time for the whole request, a limit on sections, one request
on the ring at a time); and the reads themselves, which block a thread
(`server-architecture.unsettled.md`, section 6, has that as an open point). `ListDevices` gives each device
the sections of that table. Whether a device is simulated is not in the description; the field stays false.
The handler was not read in full.

**G12. Behaviour that differs and that the layer does not hide.**

- A move given during a move replaces it; 0.0.5 refuses it as busy.
- `Hold` during a move with speed changes is taken; 0.0.5 refuses it.
- **Status codes are behaviour.** Refusals come back as the status codes of 0.0.5 through one mapping from
  the port's reasons, taken from `server/src/sled_impl.rs` (`sled_error_to_status`) and its counterpart for
  the lift. Six codes on a command make the Python client mark it uncertain and give no further command
  until it has released its session (`_mutation_completed` in `client.py`, `begin_mutation` in
  `supervision.py`, which name them). A refusal by a function block, a full command queue, "not exchanging"
  and the refused `SetOffset` have no 0.0.5 code and must get none of those six; `FAILED_PRECONDITION` fits
  a refusal and only makes the client send a heartbeat. The texts differ.
- Which command of a group was rejected decides the code: in a move's group, a setting out of range is
  another answer than a refused move. Decided for the new interface: a rejection says which command of the
  group it is for ("Only which command"). The handle's outcome does not say it today.

**G13. A speed above the maximum. Decided: rejected.** 0.0.5 lowers a speed or an acceleration above the
axis's maximum to it (`server/lib/src/drivers/ix7nh.rs`, `accept_move`); the trial rejects a setting outside
its limits, and the layer does not lower it. "Reject, the release file may be outdated, check the toml in
nl-polymx-aqc." Checked by the main session: the application repository's copy of `config/axis.toml` states
the same maximum as the server's, and its launch file's default for `slide_speed_mm_s` is below it. Only
`nl-polymx-automated-qc/flexcompose.release.yaml` asks for more. **To do before the switch**: correct that
value, or the slide node's move to the load position (`slide_controller/node.py`) is rejected.

**G14. Where the services are served. Decided: both interfaces on one address**, "if that works without a
lot of effort". What it takes, from the code:

- `ethercat_grpc::serve` builds its server from the new interface's service and reflection, and takes no
  further service. It gets one more argument: a machine's further services, with their descriptors for the
  reflection. The listening, the keepalive and the ending stay in one place.
- `ethercat_server::run` makes the client handle itself and hands it to `serve`. 0.0.5's services need that
  handle, so `run` takes a function that makes a machine's services from the handle.
- Both interfaces read the client's version from the same metadata key and each checks it against its own
  version, so a client commands through the one it was built for.

Two signatures change; nothing in the port or the front end. A machine without services of its own passes
none. **Built 2026-12-29**, not yet reviewed: `ethercat-grpc/src/extra_services.rs`. A streaming call
of an extra service is not told that the server is ending; it is cut off after the time `serve` gives the
calls under way.

## 5. What this means for the size of the layer

With your answers:

| Goes to | Calls |
|---|---|
| Handle: a rename onto the generic calls | 33 |
| Layer: code with a wait, state or a read outside the cycle | 11: five session calls, `WatchStatus`, the two `Home`, the two stop record calls, `Diagnostics.Read` |
| Dropped | 3: `ResetHealth` without effect; `Faults.GetFaults` and `LightLift.SetOffset` refused |

Besides the calls, the layer has five pieces shared by many of them: the sessions and their receipts (G1),
the stream piece (G9), the mapping of refusals to status codes (G12), the reading of interlock partners
(G6), and the table of diagnostic sections (G11). The largest are the sessions with their stub, which
0.0.5's own code may serve, and the diagnostics.

What the map needs outside the layer:

| Where | What | State |
|---|---|---|
| `polymx-machine`, the lift and the file | the offset from a table of the lift's own | built |
| generic axis code | a disable in motion as a key of the axis's signal | built |
| the port's mailbox | register reads and writes, without the EEPROM's | built |
| the first step's machine file | kept by hand: without `Supervision` and `SledFlipperProtection`; the lift's table | built: `polymx-machine/first-step/machine.toml` |
| the server's log | conditions, as 0.0.5 logs them | an open item of the refactor |
| `ethercat-grpc`, `ethercat-server` | extra services in `serve` and `run` | built, to review |
| the EK1960's driver | its inputs as they were at the stop (G8) | built, to review |
| the handle's outcome | which command of a group was rejected | not built |
| `nl-polymx-automated-qc` | the release file's slide speed | to correct before the switch |

Which calls today's clients use, by a grep for the Python client's method names in
`nl-polymx-aqc-application` and `nl-polymx-automated-qc`, tests left out, the code not read beyond the places
named above: opening and closing a session, heartbeats and their timings, `reset_health`, `get_input`,
`get_signal`, `set_signal`, `get_distance`, and of the sled `home`, `move`, `move_profile`, `stop` and
`get_sled_state`. No use was found of the lift, the safety calls, the faults or the diagnostics.

## 6. Your answers (2026-12-28)

1. **A quiet client in the first step, without the `Supervision` block or with it?** "Without, as decided".
   (G2)
2. **Are the two blocks 0.0.5 lacks in the first step's file?** "Only the vacuum interlock". (G2, G6)
3. **The receipt: crediting each session with the outputs it commanded?** "Keep it for the 0.0.5 layer
   only." (G1)
4. **May `GetFaults` be refused and `Diagnostics.Read` answer "unsupported"?** "The diagnostics should stay."
   On the fault history: "It's somewhat useful, but it could potintially be left out as the server debug log
   also has the information." On what debug access covers, since the diagnostics read registers: "I'm
   thinking also register writes, could the writes permanently damage the modules?" and then: "Writes, but
   not the EEPROM". (G7, G11)
5. **Does a client read the stop record's count or its inputs?** "It's used for debugging, to see what
   triggered a stop." (G8)
6. **The lift's offset and a disable in motion, in the lift itself?** "The offset would become a machine
   setting, the calibration is done through the raw light axis access. The braking behavior should be fixed
   in general, how could it be solved?" Then: the offset in "A table of the lift's own" in PolyMX's machine
   file, and a disable in motion as a key of the axis's signal with refuse, stop first or at once: "Yes,
   default 'stop first'". (G5)
7. **The new interface beside 0.0.5's on the same address?** "Both if that works without a lot of effort."
   (G14)

Decided in the same dialog, where this map touches it:

- A speed above the maximum: "Reject, the release file may be outdated, check the toml in nl-polymx-aqc."
  (G13)
- Per-mille for the two analog lights: "A scale in the machine file". (G10)
- What an axis's move settings start at: "Keep the maximum". (G5)
- A command to an unknown name over the new interface keeps failing the call; a rejection says which command
  of a group it is for: "Only which command". (G12)
- The heartbeat system as a whole "will be discussed with colleagues when the design is presented to them;
  do not waste too much effort on the heartbeat system." (G2)

Answered afterwards in the chat, on what this document then listed as open:

- Which outputs a session is credited with, the list being in the block the first step leaves out: "I think
  making a dummy stub for `Supervision` would be fine for the 0.0.5 translation layer, it should be
  temporary." (G1)
- How the first step's machine file is made: "The machine file can be kept by hand." (G2)
- The lift's disable switching the standing light off before the moving one refuses: "Lift disable: I think
  that's fine, it won't cause any issues." (G5)
- The fault history resting on a log that does not have the information: "Proper logging will have to be
  added to the refactor". (G7)

## 7. What was open before the build

Section 8 answers each point as built.

1. **The inputs at a stop** (G8): latched by the EK1960's driver, or read late by the layer?
2. **Whether the layer uses 0.0.5's `sessions.rs` as it is** (G1), with the stub in place of the file's
   list. That file was not read in full.
3. Proposed and not answered, each small: `Home` with its wait and the two rules (G3); a disabled sled read
   as not homed (G4); which targets `Describe` lists (G10); the start-up notice's section answered as
   unsupported (G11); `FAILED_PRECONDITION` for a refusal that has no 0.0.5 code (G12).

Not of this layer, and open in the refactor: a log of conditions (G7).

## 8. As built (2026-12-29)

You approved the inputs kept at a stop, `Home`'s wait, the refused calls and the copies from 0.0.5 (2026-12-29).
The code is reviewed with the draft.

Checked with the tests, and with 0.0.5's Python client and its debug panel, both unchanged, against
`polymx-server --sim`. Not run on a
real ring.

What the build settled:

- **The inputs at a stop** (G8): the EK1960's driver latches them, in the period of the stop. On a controller
  with a stop trigger every standard input has a part `<input>.at_stop`. This changes the generic driver.
- **The sessions** (G1) are code of the layer's own (`sessions.rs`), not 0.0.5's file.
- **Every session ends when the server loses control of the machine** (`bus.control_loss`; built 2026-12-30, you:
  "Probably yes, that would match the previous behavior."). Its client's next heartbeat is refused, so it reports
  its outputs as lost, as after a restart of 0.0.5. A stalled server ends them too, where 0.0.5 does nothing.
- **`Home`** (G3) waits for the power stage at most as long as `homing.rs` states, then refuses with
  `FAILED_PRECONDITION`. A `Stop`, or a `Disable` of the lift, through this interface ends the wait with
  `ABORTED`. A stop given through the new interface does not.
- **A disabled sled reads as not homed** (G4), **`Describe` lists what a terminal carries** (G10), the start-up
  notice's section is unsupported (G11), and a refusal without a 0.0.5 code is `FAILED_PRECONDITION` (G12), as
  proposed. A full command queue is `RESOURCE_EXHAUSTED`.
- **The lights' per-mille** (G10): the draft's scale is in percent now, so the layer multiplies by ten.

Differences from 0.0.5 that section 4 does not have:

- An input or output number the interface does not know is `INVALID_ARGUMENT`; 0.0.5 reads number 0 for it.
- Positions and speeds are rounded to the nearest millimetre; 0.0.5 cuts them off.
- A change of the sled's torque alone sends no message on its stream.
- `ResetHealth` answers and renews the session.
- A stop condition that already stands when the server starts is not recorded as a stop.
- A stream of these services that is open when the server is told to end is cut off after the time `serve`
  gives the calls under way.

Copied from 0.0.5, and removed with the layer: the protos (`interface-0.0.5/`), the texts of the AL status codes
(`al_status_texts.rs`), and the names of the supervised outputs (`supervision_stub.rs`).

**Two different `io.proto` files call themselves 0.0.5.** The layer serves the one of commit `6af956d` (branch
`deploy/test-machine`), so that it can be tested on the machine (you, 2026-12-29). The one of `f12429e` (branch `fix/lift-fault-reset`) gives other numbers to
some inputs and outputs under the same API version, so a client built from it is accepted and switches or reads
another signal than it names. The application's pinned client uses only numbers on which both agree.
