# Problems of 0.0.5 that the split design fixes

| Severity | Likely | Occasional | Unlikely |
|---|---|---|---|
| **High** | <ul><li>No collision protection between sled and flipper</li><li>Sled powers up by itself after a start or fault reset</li></ul> |  | <ul><li>Old sled target resumes</li><li>Some outputs come on again by themselves after a stall</li><li>Light moves after its `Stop`</li><li>Light that does not stop reads "moving" without end</li><li>Light reads idle while its drive brakes</li><li>Stop during sled homing brakes too gently</li><li>Light counts as homed after losing power in a move</li></ul> |
| **Medium** | <ul><li>Ring silent for 100 ms ends the server</li><li>Sled does not take the first move after about one homing in eight</li><li>Failed sled homing not reported</li><li>No interlock between sled vacuum and release</li><li>Distance sensor reads 2147483644</li><li>"Ok" before the device has acted</li></ul> | <ul><li>Start fails on the EEPROM timeout</li><li>Handler's lock delays the cycle</li></ul> | <ul><li>Out of file descriptors ends the server</li><li>Drive that never answers leaves the axis waiting</li><li>Changed encoder output setting only logged</li><li>Light settings swapped at the start</li></ul> |
| **Low** | <ul><li>A write takes effect at any moment of the cycle</li></ul> | <ul><li>Light's second `Home` fails after a failed homing</li><li>Too fast a move silently made slower</li><li>The two drives answer the same situation differently</li></ul> | <ul><li>Travel with its limits reversed accepted</li></ul> |

Chance: how likely the problem is to be hit in production. Estimated by Claude on 2026-12-30 from the notes and the
code, not from failure counts. Problems that only limit what can be built or tested are left out.

Kept on the user's request of 2026-12-23, to show what the redesign is worth. One row per problem, grouped by
whether it was known before the redesign started. Each row names where the problem and its fix are recorded;
the details are there. "Fixed" means: in the design and the trial (`split-architecture.draft/`), not on the machine.

Within a group the rows are sorted by what the problem does at the machine if it happens, however likely it is; a row
says where that was not seen:

- **High**: an axis moves, goes on moving or goes to the wrong place when it should not, or can hit something.
- **Medium**: the machine stops or cannot be used, or someone gets a wrong value or no word of a failure.
- **Low**: extra work, surprise, or a limit for whoever develops it.

The levels were given by Claude on 2026-12-29, not by you.

Started on 2026-12-23 from the notes; earlier findings may be missing. Add a row when the design or the trial
fixes something 0.0.5 has.

## Known before the redesign

These are the reasons the redesign was started.

### Medium

| Problem in 0.0.5 | In the split design | Recorded in |
|---|---|---|
| A gRPC handler that holds a driver's lock delays the cycle thread | The cycle thread owns the drivers and takes no lock; clients reach it only through the port | `server-architecture.md` §1, §2 |
| Machine logic that must react within a cycle has no place: a client is too slow, and a rule in the server would be one more party to the drivers' locks | Function blocks run in the cycle | `server-architecture.md` §2, §9; `decisions.md` 2026-11-03 |

### Low

| Problem in 0.0.5 | In the split design | Recorded in |
|---|---|---|
| A test without hardware runs the `Simulated` driver, not the real drivers | The real drivers run against simulated devices | `server-architecture.md` §2, §17 |
| PolyMX knowledge is spread through the server, so another machine cannot reuse it | A generic server, and one crate per machine | `server-architecture.md` §1, §8 |
| Adding a device model means editing code every machine's cycle runs through | A device family is a crate behind the device interface | `device-support-growth.md`; `server-architecture.md` §13 |
| The server listens on a TCP address only; a test needs a real port | Not fixed yet: a test of the front end holds a client handle and needs no port; what the gRPC transport listens on is decided with it | `old/ethercat-server-split-architecture-proposal.md`, *Context*; `frontend.md` |

## Found during the redesign

Not known when it started; found while the drivers were carried over and compared.

### High

| Problem in 0.0.5 | In the split design | Recorded in |
|---|---|---|
| After a power dip or a drive fault in the middle of a move, the sled's old target is not cancelled in the drive: no halt is kept (`ix7nh.rs`, `lose_operation_enable`), and a home after a stop lifts the halt (`HomingArm`). The power stage comes on by itself, so if the drive kept its target the sled finishes the old move without a command. Whether the drive keeps it is not known; to test on the machine. Not after a safety stop: 0.0.5 latches a halt when the circuit opens, and with the fix of #114 the sled stayed still on the machine when the circuit closed again (2026-12-29) | A halt is held whenever the power stage is off and when a homing ends; the stage waits for `Enable` | `split-architecture.review.md`, finding 7; `sled-halt-enable.pr.md` |
| After a stall of more than 100 ms, outputs that had dropped by the terminals' own watchdog can come on again by themselves: missed cycles are only counted, and the next exchange sends the old levels (`ethercat.rs`, `pacer.rs`). An output whose client's lease ran out in the stall is not among them: it goes to its fallback before that exchange (`sessions.rs`, `prepare_if_ready`). Left are a stall shorter than the rest of the lease, a stall of the cycle thread alone while heartbeats come in, and outputs without supervision or with the fallback "hold", which the three vacuums have. By reading; seen on the bench with the draft only (2026-12-28) | The first exchange after a stall carries every output off, and each waits for a new command | `server-architecture.md`, *When control is lost*; `polymx-demos/RESULTS.md` |
| A light can start to move, or go on, after its `Stop` was acknowledged, when the exchange before it failed: the outputs are only made anew after a good exchange, so the old start bit goes out once more (`ecomodul.rs`, `exchange`; `ethercat.rs`) | A stop or a disable replaces the outputs at once | `split-architecture.review.md`, finding 6 |
| Nothing keeps the flipper from being lowered onto a sled that is partly under it, or the sled from moving while the flipper is down; 0.0.5's one sort of interlock cannot state it. Named by you on 2026-12-28 | A function block type, `collision_protection`, named in PolyMX's file for the sled and the flipper; its stretch is provisional | `polymx-machine/src/lib.rs`, `SLED_PARTLY_UNDER_FLIPPER_UM`; `server-architecture.unsettled.md` §6 |
| The sled's power stage comes on by itself after the start and after a fault reset | It waits for `Enable` | `server-architecture.md` §14 |
| A light whose drive does not carry out a stop reads "moving" without end, and a disable is refused meanwhile (`ecomodul.rs`, `Phase::Stopping`) | After 1 s the condition `drive_ignored_command` tells it, the stop goes on being asked, and a disable is taken | `split-architecture.review.md`, section 2, ECOMODUL |
| When the lights' drive brakes by its own quick stop, the light reads idle while it still moves, and after a homing broken off that way it keeps its old reference, so its heights can be wrong (`ecomodul.rs`, `leave_quick_stop`) | It reads moving until it stands; a homing that is broken off leaves the axis without a reference | `split-architecture.review.md`, section 2, ECOMODUL |
| A stop while the sled is homing may brake as gently as the last move did, since the last move's ramp stays set (`ix7nh.rs`, `HomingArm` sets none). Whether the drive uses that ramp while homing is not known | A homing sets the axis's highest acceleration | `split-architecture.review.md`, finding 5 |

### Medium

| Problem in 0.0.5 | In the split design | Recorded in |
|---|---|---|
| When the process runs out of file descriptors, the next connection ends the whole server, with "shutting down cleanly" and exit code 0 (`grpc_server.rs`, `serve`; `main.rs`). Docker starts it again; the log shows no error | A failed connection is logged and the server goes on; an end nobody asked for is an error | `split-architecture.review.md`, finding 2 |
| When the ring goes silent for 100 ms the whole server ends and starts anew; clients lose their connection and get no reason | Outputs go off, axes stop and are switched off, and clients stay connected and are told why their commands are refused. Where a device lost its supply the server sets the ring up again by itself | `server-architecture.md`, *When control is lost*; `failure-fallback.md` |
| On a busy PC a start can fail because a device's EEPROM gets 10 ms to answer (`ethercat.rs`, `Timeouts`, the library's default). Measured with the draft: 10 of 189 starts under load | 200 ms: 0 of 181 | `split-architecture.review.md`, finding 11 |
| After some homings the sled does not take its next move: its drive keeps "homing attained" high, and the driver waits for it to go low without a deadline, showing "moving" (`ix7nh.rs`, `Phase::PpWaitAckLow`). Measured on the machine with 0.0.5's order of commands: 8 of 64 homings. Probably the reset move of 2026-09-15 that ended in a 59 s timeout (DSH-15) | The driver sees it at the end of the homing and goes by way of homing mode, where the bit goes low; on the machine 143 of 143 moves were taken | `device-support-growth.rounds.md`, 2026-12-30; 0.0.5: `docs/knowledge/drive-sto-and-homing.md`, DSH-13 |
| A failed homing of the sled is not reported: the drive's homing error is not read, and the axis stays "Homing" until a stop. A likely cause of the debug panel hanging on a sled homing; not confirmed on the rig | The condition `homing_failed` on every axis | `device-support-growth.rounds.md`, 2026-12-22 |
| A drive that never answers a homing, a plain move or an enable leaves the axis waiting without end; only a speed change of the sled had a deadline | Every command has a deadline; the axis gives it up with `drive_ignored_command` | `device-support-growth.rounds.md`, 2026-12-22 and 2026-12-23; `server-architecture.md` §14 |
| A changed encoder output setting of the sled drive is saved and only logged as needing a power cycle; the server runs on, and the laser scanner wired to that output gets the old pulse count | The driver tells the drive to restart itself and stops the start; the next start finds the value in place. The restart is from the manual, not yet tried on the drive | `device-support-growth.rounds.md`, 2026-12-23; 0.0.5: `server/lib/src/drivers/ix7nh.rs`, the "DRIVE POWER CYCLE REQUIRED" warning |
| With nothing in front of a distance sensor a client reads 2147483644 as its distance (`el6224.rs`), and with something too near or too far another such number | The distance reads as none, and a condition tells too near and too far | `split-architecture.review.md`, section 2; Micro-Epsilon manual p. 5 |
| A write is answered before the cycle has acted on it, so "ok" says nothing about the device | The answer is the command's outcome: applied means the device received it | `server-architecture.md` §4 |
| An interlock holds only between outputs of one terminal, so the sled's vacuum and release valves, which sit on two, have none (`config/machine.toml`: "server interlocks cannot enforce this"). Named by you on 2026-12-28 | A function block works on any signals; PolyMX's file has `SledVacuumInterlock` for the two valves | `polymx-machine/src/lib.rs`, `SLED_VACUUM_INTERLOCK`; `polymx-machine/tests/machine.rs` |
| If the lights' drive was left with axis 2 selected, light 2 gets light 1's settings at the start and light 1 keeps its old ones (`ecomodul.rs`, `configure_axis` runs before the axis is selected in 0x3001). From the manual, not seen | The axis is selected before its settings are written | `split-architecture.review.md`, finding 10 |

### Low

| Problem in 0.0.5 | In the split design | Recorded in |
|---|---|---|
| A light that loses its power stage in the middle of a move still counts as homed (`ecomodul.rs`, `drop_enable`). It has no encoder, so the next moves can go to a wrong height | An axis that had not stopped when its power went homes again, on every drive | `device-support-growth.rounds.md`, 2026-12-31 |
| After a failed homing the next `Home` of a light can fail at once, on the error bit left from the first, so it has to be given twice (`ecomodul.rs`, `HomingRun`) | An error bit left over is ignored for up to 1 s | `split-architecture.review.md`, section 2, ECOMODUL |
| A move faster than the axis's highest speed or acceleration is silently made slower | It is rejected as out of range | `server-architecture.md` §5 |
| A write takes effect whenever its handler runs: it changes the driver's commanded image at any moment of the cycle (`server/lib/src/drivers/el2008.rs`, the atomic `levels`), so which exchange carries it is not fixed, and two writes of one client can land in different cycles. Group to confirm: you named it on 2026-12-24 | A cycle takes every queued command at one step of the period; commands given together are taken by one cycle together; each outcome names its period | `server-architecture.md` §4, §5 (the port's queues) |
| The two drives answer the same situation differently: a hold on the sled needs a reference, a fault reset during the fault reaction is dropped on the light lift, a fault with code 0 reads as a fault code, what a command is refused with | One set of commands, refusals and conditions for every axis, in code both drivers share | `server-architecture.md` §14; `device-support-growth.rounds.md`, 2026-12-22 |
| A travel whose upper limit is not above its lower is accepted | The start refuses it | `device-support-growth.rounds.md`, 2026-12-22 |
| A move with speed changes is a command of its own inside the sled's driver, which keeps the list of changes because the drive has no queue for them; only the sled has it | A function block, `move_profile`, on two settings every axis has; a driver's one rule is that a move during a move replaces it | `server-architecture.md` §14; `speed-settings.spike/RESULTS.md` |

Checked in 0.0.5's code on 2026-12-23 (`server/lib/src/drivers/ix7nh.rs`): the hold that needs a reference, the
missing read of the homing error, the deadline for speed changes only, the encoder output's warning. The other rows of this section rest on the
records named, and were not looked up again in 0.0.5.

The rows that name `split-architecture.review.md` were read in 0.0.5's code on 2026-12-29 (branch
`deploy/test-machine`, commit 6af956d, files under `server/`).

## What in 0.0.5 is not generic

Kept on your request of 2026-12-24. One row per thing in 0.0.5 that holds for PolyMX or for one of its devices
only, so that another machine could not use it as it is. Started from `generic-polymx-split.md` (*Current
state*, 2026-11-03) and from what the redesign found; earlier findings may be missing. Add a row when one more
is found. "Open" means the split design has no answer yet.

| In 0.0.5 | Why another machine cannot use it | In the split design | Recorded in |
|---|---|---|---|
| The protocol lists PolyMX's signals as enum values (`io.proto`: `Green`, `FlipperUp`, ...) | A change of wiring or a second machine needs a new protocol | Targets are named by the machine's description; the protocol holds kinds only | `generic-polymx-split.md`; `server-architecture.md` §16 |
| One gRPC service per device of this machine: `Sled`, `LightLift`, `DistanceSensor`, `Safety` | A machine with other devices needs other services | One service, `Machine`, the same for every machine | `grpc-interface.draft/README.md` |
| The typed services assume one axis and one IO-Link master (`Devices::axis()`, `distance_sensor_master()`) | A second axis of that kind or a second master has no place | Any number of each; each is a named target | `generic-polymx-split.md` |
| The same sensor model is fitted to every port of the IO-Link master, in code | Another sensor, or two models on one master, needs a code change | The file says which model is on which port; `main` gives the models the file may name | `server-architecture.md` §13; `polymx-machine/src/lib.rs`, `translate` |
| A configuration file per axis of this machine: `axis.toml` for the sled, `light-lift.toml` for the lights | A machine with other axes needs other files and the code that reads them | One machine file; an axis's setup, limits and scale on its signal | `machine-configuration.proposal.md` |
| The sled's driver works in millimetres with `uu_per_mm` | The driver holds a fact of this machine's mechanics | A driver works in its drive's values; the machine attaches a scale to the signal | `server-architecture.md` §11, §16 |
| The sled drive's encoder output pulse count sits in the drive model's profile | It is a fact of this machine (the laser scanner is wired to that output), stored as a fact of the model | A key of the drive's table in the machine file | `server-architecture.unsettled.md` §3 |
| The light lift as one axis, with its offset, is logic in the gRPC handlers | Two drives moving as one is this machine's | An abstraction above the port, in PolyMX's crate | `frontend.md`, *Decision* |
| A move with speed changes is a command inside the sled's driver, for one caller | Only that drive model has it | The function block `move_profile` on settings every axis has | `server-architecture.md` §14; `speed-settings.spike/RESULTS.md` |
| The bus period is fixed in code at 10 ms | Another machine cannot choose its period | `period_us` in the machine file | `server-architecture.md` §12 |
| Machine logic in the server is one fixed sort: `[[interlock]]` with `mutually_exclusive` | Any other rule needs a change to the server | Function blocks: code that runs in the cycle, a machine's own or of a type its machine file names | `server-architecture.md` §9, §12 |
| Sessions, leases, fallback levels and the health output are built into the server | One policy for a client that goes quiet, for every machine | A function block type, `fallback`, that a machine names in its file with its outputs, fallback levels and axes; a machine that wants none names none. One heartbeat per block for now | `server-architecture.md` §6; `machine-configuration.proposal.md` §7 |
| Fault namespaces named after the machine: `polymx.cycle`, `polymx.drive`, `polymx.supervision` | The names are this machine's | Conditions are targets named after their device or signal | `generic-polymx-split.md`; `server-architecture.md` §13 |
| Tests of generic rules run through PolyMX's machine file | Generic code cannot be tested without this machine | Tests on small test machines beside each crate | `server-architecture.md` §17 |
| The Python client holds PolyMX's names and helpers (`LightColor`, `set_light`, the slide cycle with the axis limits copied from the server) | Another machine's client would carry them | Open: the Python client for the new interface is not designed | `generic-polymx-split.md`; `server-architecture.unsettled.md` §6 |
