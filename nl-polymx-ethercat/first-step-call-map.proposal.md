# First step of the switch: where each of 0.0.5's gRPC calls goes

A proposal for the open point in `server-architecture.unsettled.md`, section 6: "where each of 0.0.5's 47 gRPC
calls goes in the first step". Nothing here is built. Written 2026-12-28. The session "EtherCAT architecture
explanation" checked it the same day against 0.0.5's handlers, its Python client and the two application
repositories; its findings are worked in, each after a check against the code it cites.

Paths starting with `server/`, `client/` or `config/` are in the 0.0.5 repository; `flip_controller/`,
`slide_controller/` and `robot_controller/` are in `nl-polymx-aqc-application` under
`source/polymx_qc_app/polymx_qc_app/`; paths starting with a crate name are in
`split-architecture.draft/crates/`.

## 1. The first step, and the three places

**The first step** is the new back end behind 0.0.5's gRPC interface, so that today's clients keep working
(`server-architecture.md`, "The switch from 0.0.5 in two steps"; `frontend.md`, R23 and *Decision*). Your words
for it: "As a migration step"; "one for the backend with the old interface, one with the new gRPC interface";
it "will stay minimal, as its plan is to be replaced later either way". Decided with it (2026-12-23): 0.0.5's
session calls are answered without effect and every client may command.

All of 0.0.5's services are code of PolyMX's crate that holds the client handle
(`ethercat-frontend/src/client.rs`: `command`, `command_all` for a group, `read`, `readings`, `follow`,
`description`). That code is removed again in the second step, so the table sorts each call by how much of
it there is:

- **Handle**: a fixed mapping. Each command of the request is one command or one group on the handle. The
  answer is made from the readings of one state, the description and constants. Names, units and the
  message's shape change. No wait, no state, and no command that depends on a reading.
- **Layer**: more than that: a wait between two commands, a command that depends on a reading, state the
  code keeps, or a value nothing below the handle has.
- **Dropped**: the call stays in the interface so that clients still link. It is either *answered without
  effect* (a normal answer, nothing done) or *refused* as not there.

## 2. What changes for today's application

As the map stands, without the answers of section 6. Each point is worked out in section 4.

- **A speed above the maximum is rejected** where 0.0.5 lowers it, and production asks for one: the slide's
  move to the load position would fail (G13). The layer has to lower it.
- **Light 2 goes to another height.** The trial's lift moves both lights to one height; 0.0.5 puts light 2
  the configured offset higher (G5).
- **A node is no longer told that it lost its outputs.** With a receipt that credits a session with no
  outputs, a server restart or a dead connection does not reach the callback on which the flip, slide and
  vacuum nodes go to a fault (G1, question 3).
- **A quiet client.** Without the fallback block nothing happens when every client is gone. With it, the
  last client that closes its session makes the outputs fall back and the axes stop, and one living client
  keeps the outputs of a dead one (G2, question 1).
- **The two function blocks the trial adds.** With `SledFlipperProtection`, the sled's `Home` and `Move` are
  refused unless `FlipperAtUp` is on. With `SledVacuumInterlock`, switching `SledVacuum` on also switches
  `SledRelease` off, and the other way round (G6, G12, question 2).
- **`Home` answers later**, by the time the power stage takes (G3).
- **A move given during a move replaces it**, and `Hold` during a move with speed changes is taken; 0.0.5
  refuses both (G12).
- **The fault history and the diagnostics' registers are gone** (G7, G11, question 4).

## 3. The calls

Counted from `server/proto/*.proto`: nine services, 47 calls, the number the open point names.

"Checked": **code** = 0.0.5's handler and the trial's code were read for this row; **proto** = 0.0.5's proto
file and its comments only; a note where one part is assumed. G-numbers refer to section 4.

| # | Call | What it does in 0.0.5 | Goes to | Served with, or why dropped | Checked |
|---|---|---|---|---|---|
| 1 | `Bus.GetStatus` | cycle count, period, exchange failures, overruns | Handle | the period of `readings`, `Description.period_us`, `bus.failed_exchanges`, `bus.overruns`; the tick is a constant of 0.0.5; "consecutive failures" exists only as the level `bus.exchange_failed` (G9) | code |
| 2 | `Bus.WatchStatus` | the same, once every tick while the cycle advances | Layer | a timer that sends row 1's answer when the period has advanced (G9) | code |
| 3 | `Bus.GetSessions` | lists sessions and what each owns | Dropped, without effect | an empty list (G1) | code |
| 4 | `Bus.Heartbeat` | renews the session's lease | Dropped, without effect; or Layer | a fixed receipt (G1); or it toggles `Supervision.heartbeat` (G2) | code |
| 5 | `Bus.Release` | ends the session, outputs stay | Dropped, without effect | a fixed receipt (G1) | code |
| 6 | `Bus.Hello` | says whether the client's version fits | Handle | 0.0.5's version rule, which `ethercat-grpc` already has; `Description.machine`, `Description.boot_id` | code |
| 7 | `Bus.OpenSession` | registers a session | Dropped, without effect | a fixed receipt (G1) | code |
| 8 | `Bus.Close` | as `Release` | Dropped, without effect | a fixed receipt (G1) | code |
| 9 | `Bus.ResetHealth` | clears the latch of the health output | Dropped, without effect | PolyMX's file declares no health output, and the fallback block has no latch | code |
| 10 | `Diagnostics.ListDevices` | the devices on the ring and what can be read of each | Handle | `Description.devices`; sections, capabilities and collectors empty (G11) | proto |
| 11 | `Diagnostics.Read` | register values of one device, by section | Dropped, without effect | a normal answer: each named section `STATUS_UNSUPPORTED`; no sections for a request that names none (G11) | proto |
| 12 | `DistanceSensor.GetDistance` | one sensor's distance, quality and age | Handle | `Distance<n>` and `Distance<n>.quality`; the age from periods (G9) | code |
| 13 | `DistanceSensor.GetDistanceChange` | the same on every change | Handle | `follow` on the two (G9) | code |
| 14 | `Faults.GetFaults` | the fault history as one snapshot | Dropped, refused | nothing below the port keeps a history (G7) | proto; conditions read from `server/lib/src/faults.rs` |
| 15 | `Io.GetInput` | an input's level | Handle | `read` of the target with the enum's name | code |
| 16 | `Io.GetInputChange` | the same on every change | Handle | `follow` | code |
| 17 | `Io.SetOutput` | sets an output; an interlock lowers its partner | Handle | one group: each partner off, then the output on (G6) | code |
| 18 | `Io.GetOutput` | an output's commanded level | Handle | `read` | code |
| 19 | `Io.SetAnalogOutput` | a light's brightness in per-mille | Handle | `command` of `VisionLightTop` / `VisionLightSide`, once the file states their scale (G10) | code; the terminal's range assumed |
| 20 | `Io.GetAnalogOutput` | the per-mille read back, with the curve | Handle | `read`; the curve is a constant, since 0.0.5's file declares none | code |
| 21 | `LightLift.Home` | powers both lights and homes them | Layer | enable, wait for the power stages, home (G3) | code |
| 22 | `LightLift.Move` | both lights to a height at the file's speed, light 2 the offset higher | Handle, once the lift has the offset | `command` of `LightLift` (G5); as the trial stands: Layer. The move takes the lights' speed and acceleration settings as they start (G5) | code |
| 23 | `LightLift.SetOffset` | sets that offset | Handle, once the lift has the offset | `command` of a part of the lift (G5); as the trial stands: Layer | code |
| 24 | `LightLift.Enable` | both power stages on | Handle | `command` of `LightLift` | code |
| 25 | `LightLift.Disable` | both off; refused while homing or moving | Handle, once the lift refuses it in motion | `command` of `LightLift`. Neither of the trial's drivers refuses a disable in motion; as the trial stands: Layer, which reads the state first (G5) | code |
| 26 | `LightLift.Stop` | stops both | Handle | `command` of `LightLift` | code |
| 27 | `LightLift.ResetFault` | resets the faulted light | Handle | `command` of `LightLift`, which resets only a faulted light, as 0.0.5 does | code |
| 28 | `LightLift.GetState` | state, height, fault, offset | Handle | `LightLift`, `LightLift.position`, the lights' `fault_code` with its text from the description; states differ (G4) | code |
| 29 | `LightLift.GetStateChange` | the same on every change | Handle | `follow` (G9) | code |
| 30 | `Safety.Get` | every block's state and diagnosis; all undefined and undated while exchanges fail | Handle | `readings` of the safety blocks; a reading that is not of the latest period becomes undefined (G8) | code |
| 31 | `Safety.Watch` | the same on every change, and when the blocks go undefined or come back | Handle | `follow` on the blocks and on `bus.exchange_failed` (G8, G9) | code |
| 32 | `Safety.GetStop` | the latest stop record; before any stop, count 0 and no blocks | Layer | blocks from `<block>.at_stop`, only once a stop was counted; the count kept by the layer; the inputs at the stop are not there (G8) | code for the rule, proto for the rest |
| 33 | `Safety.WatchStops` | every new stop record | Layer | as row 32 (G8) | proto |
| 34 | `Signal.Get` | a signal by name | Handle | `read` | code |
| 35 | `Signal.Watch` | an input by name on every change | Handle | `follow` | code |
| 36 | `Signal.Set` | sets an output by name | Handle | as rows 17 and 19 | code |
| 37 | `Signal.Describe` | every signal with its kind, group and interlocks | Handle | the description; the interlocks from the machine file (G10) | proto |
| 38 | `Sled.Home` | homes the sled | Layer | enable when off, wait, home (G3) | code |
| 39 | `Sled.Move` | a move with its speed and acceleration, each lowered to the maximum | Handle | one group: `Sled.move_speed`, `Sled.move_acceleration`, the move; both lowered to the limits the description has (G13) | code |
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

Each with the simplest way to serve it, what that costs, and one alternative.

**G1. Sessions and ownership.** The split design has no ownership of outputs. "Answered without effect" still
needs an answer the Python client accepts: it reads a receipt from the metadata of every answer to a command
(`client/ethercat_client/client.py`, `_mutation_completed`) and treats a missing one as an unconfirmed
outcome. Two ways, question 3:

- **A receipt that credits no outputs.** One fixed receipt: the server's boot id, one generation, no owned
  outputs. Cost: one function. What it takes away: the client reports a loss only for outputs it was credited
  with (`client/ethercat_client/supervision.py`, `_invalidate` and `_refresh_state`), so neither a server
  restart nor a dead connection reaches `on_supervision_lost`, unless a command is under way. The flip, slide
  and vacuum nodes go to a fault on exactly that callback, and a restart resets every output, a held plate's
  vacuum included. Two nodes also read the owned outputs to judge a write whose answer was lost
  (`flip_controller/node.py`, `slide_controller/node.py`); it would always read "not claimed".
- **A receipt that credits each session with what it commanded.** The restart and the dead connection are
  then reported as today. Cost: a set of outputs per session, kept by the layer, so `OpenSession`,
  `Heartbeat`, `Release`, `Close` and `GetSessions` are layer code and no longer without effect. Nothing
  below the handle stands behind the credit: no client is refused for an output another one commanded.

In both, 0.0.5's version check on every command (`server/src/control.rs`, `identity`) stays, as the one
rule the new interface has too; its checks of the session's id and generation go.

**G2. A client that goes quiet.** The documents and the trial disagree. Decided on 2026-12-23: no function
block for it is added in the first step. That decision is older than the `fallback` block, which was built
the day after, and the translation now writes it into PolyMX's file as `Supervision`. With that block in the
file and nothing toggling its heartbeat, every command to its outputs and axes is refused. Two ways,
question 1:

- **Without the block.** `Heartbeat` is answered without effect. A client that goes quiet leaves everything
  as it is. It needs a change to `polymx-translate`, or a first step's file of its own: the translation
  writes the block today.
- **With the block.** `Heartbeat` and `OpenSession` toggle `Supervision.heartbeat`, at most once per period
  so that two clients cannot cancel each other. `OpenSession` has to, because the block counts from the
  server's start and would refuse a first command that comes before a heartbeat. Cost: the last level kept,
  about ten lines. What changes against 0.0.5:
  - Closing changes outputs. 0.0.5's `Release` and `Close` leave the outputs as they are (`server/proto/bus.proto`).
    With the block, the last client that closes ends the heartbeat, and after the block's quiet time the
    outputs go to their fallback and the axes stop.
  - Any registered client keeps the heartbeat going, one that commands nothing included. The application has
    several clients, so the block does not notice one dead node; 0.0.5 dropped the outputs of the client
    that died.
  - How many heartbeats may be missed depends on G1. A client that is credited with outputs sends them far
    more often than one that is credited with none, which sends one per third of the lease
    (`client/ethercat_client/supervision.py`, `_run`); with none credited about three may be missed.

**G3. The power stage.** 0.0.5's sled driver powers its drive by itself in every cycle, and its
`LightLift.Home` powers the lights before homing. In the trial an axis is off until `Enable`, and both
drivers refuse `Home` while the power stage is still coming on. Simplest: `Home` of either service gives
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

**G4. States.** 0.0.5's sled has no "disabled" state. Simplest: a disabled sled reads as not homed; a client
then calls `Home`, which enables it (G3), and 0.0.5 also wants a new homing after the power stage was lost.
For the lift, 0.0.5 reads "not homed" for an unhomed pair even when it is off; the trial's lift reads
"disabled" then, and a disabled axis does not say whether it is homed. Simplest: pass the trial's state on.
A client that enables such a pair then sees "not homed".

**G5. The lift.** Three things 0.0.5's lift does and the trial's does not; each is simplest in the lift
itself, `polymx-machine/src/light_lift.rs`, which the second step keeps (question 6):

- **The offset.** 0.0.5 moves light 2 an offset higher than light 1 and lets a client set it. The trial's
  lift moves both to one height, and the translation does not carry the configured offset over
  (`config/light-lift.toml`, `offset_um`, which is not zero). Simplest: the lift gets the offset as a part a
  client writes, starting at the file's value, and its move uses it; rows 22, 23 and 28 are then renames.
  Alternative: the layer keeps the offset and commands the two lights itself, with its own stop after a
  rejection, which the lift already has.
- **A disable in motion.** 0.0.5 refuses it, because a light that is switched off unbraked loses its
  position; the trial's drivers switch off at once. Simplest: the lift refuses a disable while a light homes
  or moves. Alternative: the layer reads the state before it gives the command, which leaves a period in
  which a move can start between the two.
- **The speed of a move.** `Move` carries none; 0.0.5 takes it from `config/light-lift.toml`. In the trial
  the lights' two move settings start at the highest the file states, which the translation takes from that
  file, so the row works as the trial stands. `open-points.proposals.md`, proposal 14, would let the
  settings start not set unless the file states them; if that is accepted, the translation has to state both
  lights' settings or `Move` is refused.

**G6. Interlocks.** 0.0.5 lowers the partner when an interlocked output is set. The trial's
`mutually_exclusive` refuses the command while the partner is on, and takes both in one group (its test
`an_interlock_never_lets_both_members_on_and_allows_switching_in_one_period`). Simplest: setting an output
on gives one group, each partner off and then the output on. The layer reads the partners from the machine
file's function blocks, which `main` has loaded. No alternative that keeps 0.0.5's behaviour. One pair
behaves differently from 0.0.5 under this rule: `SledVacuum` and `SledRelease`, which the trial's file
interlocks and 0.0.5's cannot. Nothing is refused, and an output changes that the client did not name
(question 2).

**G7. The fault history.** 0.0.5 keeps counts, first and last times and cleared records per condition. Below
the port there are only the present values: `bus.exchange_failed`, the two counts, each axis's conditions,
`safe_torque_off`, and `Supervision.alive`. Simplest: `GetFaults` is refused with `UNIMPLEMENTED`, the code
0.0.5's own proto names for a call an older server lacks. No code. A grep of the two application
repositories finds no use of the call; 0.0.5's own panel uses it. Alternative: a snapshot of what is
raised now, without history, which needs a hand-kept list of which targets are conditions and how severe
each is, since the description does not mark a condition. A recorder in the layer that follows the
conditions and keeps a history is the largest form and is what the second step removes again.

**G8. The safety blocks and the stop record.**

- **Undefined while exchanges fail.** 0.0.5 gives every block as undefined and undated while the last
  exchange failed, and `Watch` sends a message when that begins and ends (`server/src/safety_impl.rs`). The
  trial keeps a block's last value with the period it is of, and `follow` does not tell that a reading went
  stale. So `Get` turns a reading that is not of the latest period into undefined, and `Watch` also follows
  `bus.exchange_failed`. Without it a client shows "run" from a ring that no longer answers.
- **The stop record.** The blocks as they were at the stop are there, as each block's `at_stop` part. Two
  fields are not: the count of stops since the start, and the safety controller's inputs in that cycle.
  Simplest: the layer counts the rises of the safety controller's stop condition from its start, gives no
  blocks while the count is zero, as 0.0.5 does, and leaves the inputs empty. Cost: one follower and a
  counter. Alternative for the inputs: the EK1960's driver latches its inputs at the stop as it latches the
  blocks; that is a change of the generic driver, worth it only if a client reads them (question 5).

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
- Per-mille for the two lights: the trial's file gives them no scale, so they read in the terminal's counts.
  Simplest: the translation writes a scale from counts to per-mille on both signals, and rows 19, 20, 34 and
  36 need no arithmetic. Alternative: the layer converts.
- Which targets `Describe` lists: the trial describes far more than 0.0.5's signals (axes, parts, virtual
  signals, safety blocks). Simplest: the levels and numbers that a terminal backs, which are 0.0.5's signals
  exactly.

**G11. Diagnostics.** `Read` returns register values of a device; the port's mailbox reads dictionary objects
only, and only on a server started for debugging. Simplest: each named section is answered with the proto's
own `STATUS_UNSUPPORTED`, a request that names none gets none, and `ListDevices` offers no sections. Whether
a device is simulated is not in the description; the field stays false. One reader of a section exists: the
Python client's `read_startup_notices` (`client/ethercat_client/startup_notices.py`) looks for the sled
drive's start-up section, and with no sections it returns an empty text, which reads as "no drive needs a
restart". No use of it was found in the two application repositories. The handler was not read: which
sections 0.0.5 has is taken from the proto.

**G12. Behaviour that differs and that the layer does not hide.**

- A move given during a move replaces it; 0.0.5 refuses it as busy.
- `Hold` during a move with speed changes is taken; 0.0.5 refuses it.
- The trial's file adds `SledFlipperProtection`, which 0.0.5 does not have: the sled's `Home` and `Move` are
  refused unless `FlipperAtUp` reads true, and no call of 0.0.5 reaches the bypass (question 2).
- **Status codes are behaviour.** Refusals come back as the status codes of 0.0.5 through one mapping from
  the port's reasons, taken from `server/src/sled_impl.rs` (`sled_error_to_status`) and its counterpart for
  the lift. Six codes on a command make the Python client mark it uncertain and give no further command
  until it has released its session (`_mutation_completed` in `client.py`, `begin_mutation` in
  `supervision.py`, which name them). A refusal by a function block, a full command queue and "not
  exchanging" have no 0.0.5 code and must get none of those six; `FAILED_PRECONDITION` fits a refusal and
  only makes the client send a heartbeat. The texts differ.

**G13. A speed above the maximum.** 0.0.5 lowers a speed or an acceleration above the axis's maximum to it
(`server/lib/src/drivers/ix7nh.rs`, `accept_move`). The trial rejects a setting outside its limits.
Production asks for a speed above the maximum (`nl-polymx-automated-qc/flexcompose.release.yaml`,
`slide_speed_mm_s`, against `config/axis.toml`, `speed_max_uu`), and the slide node passes its speed to
`move` for the move to the load position (`slide_controller/node.py`), so RESETTING would fail. Simplest: the
layer lowers both to the limits the description gives for the sled's two settings; a fixed mapping, so rows
39 and 40 stay on the handle. Alternative: lower the value in the release file, which leaves every other
client of 0.0.5 with a rejection it never got.

**G14. Where the services are served.** `ethercat_server::run` and `ethercat_grpc::serve` take no further
gRPC service. Simplest: `serve` takes further services, and `run` passes a machine's own on; the listening,
the keepalive and the ending of streams stay in one place. Alternative: the first step's `main` has serving
code of its own around 0.0.5's services, which repeats what `serve` does. Whether the new interface is
served beside 0.0.5's on the same address is question 7: `frontend.md` (R23, harms) expects both on one
handle during the switch. With both, clients can move one at a time and the debug panel works in the first
step; it is also a second way to command that knows nothing of 0.0.5's sessions.

## 5. What this means for the size of the layer

Under the simplest way of each gap:

| Goes to | Calls |
|---|---|
| Handle: a rename onto the generic calls | 34 |
| Layer: code with a wait or state | 5 (`WatchStatus`, the two `Home`, the two stop record calls) |
| Dropped: six session calls and `Diagnostics.Read` without effect, `Faults.GetFaults` refused | 8 |

- As the trial's lift stands (G5), `LightLift.Move`, `SetOffset` and `Disable` are layer code: 31, 8, 8.
- With the fallback block kept (G2), `Heartbeat` and `OpenSession` move from dropped to the layer: 34, 7, 6.
- With sessions credited with their outputs (G1), five session calls are layer code: 34, 10, 3.

Besides the calls, the layer has four pieces shared by many of them: the receipt (G1), the stream piece
(G9), the mapping of refusals to status codes (G12), and the reading of interlock partners (G6). Three of
the simplest ways change code that stays after the first step: the lift (G5), the lights' scale in the
translation (G10), and further services in `serve` (G14).

Which calls today's clients use, by a grep for the Python client's method names in
`nl-polymx-aqc-application` and `nl-polymx-automated-qc`, tests left out, the code not read beyond the places
named above: opening and closing a session, heartbeats and their timings, `reset_health`, `get_input`,
`get_signal`, `set_signal`, `get_distance`, and of the sled `home`, `move`, `move_profile`, `stop` and
`get_sled_state`. No use was found of the lift, the safety calls, the faults or the diagnostics.

## 6. Questions

Only those whose answer changes the table or the layer.

1. **A quiet client in the first step** (G2): without the `Supervision` block, or with it and the session
   calls feeding it? The recorded decision, without, is older than the block. Without, a quiet client leaves
   everything as it is and the translation has to leave the block out. With, closing the last session makes
   the outputs fall back, and one living client covers a dead one.
2. **The two added function blocks** (G6, G12): are `SledFlipperProtection` and `SledVacuumInterlock` in the
   first step's machine file? With the first, the sled's `Home` and `Move` are refused unless `FlipperAtUp`
   is on, so the application's reset fails with the flipper not up. With the second, a vacuum valve is
   switched off that the client did not name.
3. **The receipt** (G1): one that credits no outputs, as "answered without effect" reads, or one that credits
   each session with what it commanded? With the first, the application's nodes are not told of a server
   restart or a dead connection.
4. **The fault history and the diagnostics** (G7, G11): may `GetFaults` be refused and `Read` answer
   "unsupported" in the first step? It decides whether a recorder is written that the second step removes.
5. **The stop record** (G8): does a client read its count of stops or the inputs at the stop?
6. **The lift** (G5): the offset as a part a client writes, and the refusal of a disable in motion, in the
   lift itself?
7. **The new interface beside 0.0.5's** (G14): served on the same address in the first step?
