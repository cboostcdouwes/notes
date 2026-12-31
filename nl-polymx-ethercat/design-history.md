# The split server's design, in the order it was made

Kept on the user's request of 2026-12-23. One row per solution in the design, under the day it was designed or
changed. A row says in a few words how it came to be; the reasons and the user's words are in the record it names.
An index, made from the records' own entries: where a row and its record differ, the record is right.

Records: `decisions.md`; `device-support-growth.rounds.md` (below: *rounds*, with the entry's date);
`frontend.md`. Add a row when a solution is designed, changed or dropped.

## 2026-11-03 to 2026-12-03: the split is decided

| Solution | How it came to be | Record |
|---|---|---|
| A generic part and a PolyMX part | Decided by the user | `decisions.md`, 2026-11-03 |
| Machine guards run in the server and react within one cycle; the mechanism is generic | Decided; a client was measured as too slow | `decisions.md`, 2026-11-03 |
| The server is a process of its own; the QC application imports the client | Decided: that is how the QC application is built | `decisions.md`, 2026-11-03 |
| Versions: client and server in step per part, the protocol on its own; its version decides who may write | Decided | `decisions.md`, 2026-11-03 |
| One cycle thread owns the bus; the rest reaches it through a queue and a published state | Six independent designs agreed on it | `old/generic-api-proposals.md`, 2026-11-11 |
| A closed set of kinds of target in the port | Chosen from the options written out | `old/capability-set-options.md`, decision of 2026-11-11 |

## 2026-12-14 and 2026-12-15: the driver extension point and the split proposal

| Solution | How it came to be | Record |
|---|---|---|
| Device support is added without editing the code every machine's cycle runs through | A design run: problem confirmed, options, a spike | `device-support-growth.md`; *rounds*, rounds 0 to 2 and the spike |
| Realtime part, port and gRPC part as crates; a pump thread and a ledger in the gRPC part | The split proposal and its prototype | `old/ethercat-server-split-architecture-proposal.md`; `~/Cboost/nl-cboost-ethercat-lib` |
| A full events queue is an error, with a queue sized so that it means something went wrong | The user's proposal | *rounds*, 2026-12-15 |
| A layer above the port for machine behaviour, with a port on both sides | Proposed, never decided | `composition-layer.md`, 2026-12-15 |
| SDO access for clients behind a debug switch | Asked by the user; decided on 2026-12-21, not built | *rounds*, 2026-12-15; `server-architecture.unsettled.md` §5 |

## 2026-12-16: function blocks

| Solution | How it came to be | Record |
|---|---|---|
| Function blocks: guards widened to any code of the machine that runs in the cycle | The user's direction; the name adopted the same day | *rounds*, 2026-12-16 |
| A machine's `main` constructs everything; the realtime part knows no machine file | The user rejected a `main_with` pattern | *rounds*, 2026-12-16 |
| No function block trait: the configuration has `on_cycle` and `on_command` | The user's choice | *rounds*, 2026-12-16 |
| Virtual signals, one kind, `client_writable` or not; they replace tracking who holds a guard | Settled over several questions | *rounds*, 2026-12-16 |
| Sequences: a cycle function written as an `async` function, with `wait_cycles` | From the user's question on a state machine example | *rounds*, 2026-12-16 |
| A device family's configuration read from the machine file by a derive behind a feature | Tried in the trial on the user's word | *rounds*, 2026-12-16 |
| Tests on real hardware; a recording of the bus to compare the simulated ring with | A loopback spike on the rig's PC; the bus recorder | *rounds*, 2026-12-16 |

## 2026-12-17 and 2026-12-18: the machine's facts, limits, conversions, devices

| Solution | How it came to be | Record |
|---|---|---|
| Who owns what of the machine file | The user's questions on `kind` and `group` | *rounds*, 2026-12-17 |
| A client that goes quiet is a function block's concern | Settled | *rounds*, 2026-12-17 |
| One limits type for every value; limits in the description; a value outside is rejected, not lowered | From travel limits to a generic type; "overridden" dropped | *rounds*, 2026-12-17 |
| Conversions: attached by the machine to a device's signal | From comparing `active_low` with units and ranges | *rounds*, 2026-12-17 |
| A full command queue gives a client latency, not a rejection | The user's direction | *rounds*, 2026-12-17 |
| Any kind of axis: without a travel, without an end; a command a driver lacks; following a speed or a torque | Checked against other drives too | *rounds*, 2026-12-17 |
| No profile files; named startup options; machine-specific code out of the drivers | The user's direction | *rounds*, 2026-12-17 |
| IO-Link devices in one crate, with the Smart Sensor Profile | The user's direction | *rounds*, 2026-12-17 |
| SDO access for a driver, through a queue to the mailbox thread; no ADS over EtherCAT | Asked and decided | *rounds*, 2026-12-18 |
| An axis's kept reference is the machine's to state | Asked and decided | *rounds*, 2026-12-18 |

## 2026-12-21: the axis interface and the size of the core

| Solution | How it came to be | Record |
|---|---|---|
| The axis interface is opaque: no CiA 402 in it | From the user's question on full CiA 402 | *rounds*, 2026-12-21 |
| The power stage waits for `Enable`; one configuration per axis; shared reasons and conditions | Asked and decided | *rounds*, 2026-12-21 |
| Commands stay a closed enum; a machine adds no new kind of target | A trait was approved in principle, then weighed against type erasure and dropped | *rounds*, 2026-12-21 |
| The axis's logic stays in the realtime crate | Moving it out was proposed and objected to | *rounds*, 2026-12-21 |
| The realtime crate made smaller; the endless axis as a drive's capability | The user on the draft's size | *rounds*, 2026-12-21 |

## 2026-12-22: the realtime crate's shape, drives made alike, the port

| Solution | How it came to be | Record |
|---|---|---|
| Modules in place of more crates, in folder style; `functions` as the one public module | The user's choices | *rounds*, 2026-12-22 |
| A direction per move on a rotary axis | The user's request | *rounds*, 2026-12-22 |
| Undeclared devices allowed by the machine; a ring that does not match is `main`'s choice | Asked and decided | *rounds*, 2026-12-22 |
| Commands submitted together are taken together; a cycle takes the whole queue | From an earlier concept the user recalled | *rounds*, 2026-12-22 |
| One crate for the drives with shared code; libraries where they fit | The user's direction | *rounds*, 2026-12-22 |
| The device count and the process data length are the machine's and the bus's | The user: a fixed 256 is not safe | *rounds*, 2026-12-22 |
| Homing methods with names that are the same on every drive | Drafted over several rounds of wording | *rounds*, 2026-12-22 |
| Both drives behave alike; axis features; "applied" means the device received it | The differences listed and decided one by one | *rounds*, 2026-12-22 |
| A move whose speed changes come too fast is given up | Stop now, catching up postponed | *rounds*, 2026-12-22 |
| A deadline for every axis command | The user asked to generalize the speed changes' deadline | *rounds*, 2026-12-22 |
| The port made ready for a front end: an axis's features, the ring's devices, enums that can grow | Compared with what 0.0.5's services give clients | *rounds*, 2026-12-22 |
| `SharedPort`: one port for many clients | Built by Claude; not accepted on 2026-12-23 | *rounds*, 2026-12-22 and 2026-12-23 |

## 2026-12-23: above the port

| Solution | How it came to be | Record |
|---|---|---|
| An axis setup is built by setters, or stated in the signal's own table of the machine file | The user: defaults enforced in code; no separate `setup` table | *rounds*, 2026-12-22 and 2026-12-23 |
| `Hold` and `Resume` need no feature | The user's view of what a hold is | *rounds*, 2026-12-23 |
| No command goes ahead of another | The user: the server is not a safety system | *rounds*, 2026-12-23 |
| The module `functions` with `sequence` and `utility` | The user's layout | *rounds*, 2026-12-23 |
| What belongs where: clients, front end, realtime part | The user's split, with a plotter as the example | `server-architecture.md` §2; *rounds*, 2026-12-23 |
| Where a behaviour runs, measured: 2 periods from any thread above the port that is woken, 3 where nothing wakes it; gRPC on one PC about 0.1 ms | Two throwaway measurements in the design run | `frontend.spike/`; `grpc-latency.spike/RESULTS.md` |
| Behaviours on the pump thread: a spike of the leading front-end design | The user's lean after round 1 of the design run; 240 lines, a four-step hand-over in 10 periods | `frontend.spike/src/lib.rs`; `frontend.md` |
| Step sequences such as the flipper hand-over are function blocks; front-end behaviours are an optional module for later | Measured both ways (7 against 10 periods) and compared; the user agreed | `frontend.md`, *Behaviours as function blocks or in the front end* |
| The switch in two steps: the new back end with 0.0.5's gRPC interface first, the new generic interface second | The user's plan, after asking whether the old interface can be replicated on the new back end | `frontend.md`, R23 |
| The front end: one pump thread and a client handle; the caller submits; abstractions above the port in the machine's code | A design run of four rounds with spikes and independent checks; confirmed by the user | `frontend.md`, *Decision*; `server-architecture.md`, *The front end* |
| The generic front-end crate in the trial: pump, client handle, abstractions as a module of their own | Built from the decision and the spike, for one review of the whole code before the two PRs | `split-architecture.draft/crates/ethercat-frontend/` |
| The generic gRPC interface: one service of plain calls (give, read, follow, every), targets by name | Drafted from the client handle and the port's types, revised twice on the user's review; not decided | `grpc-interface.draft/machine.proto` |
| A drive setting that needs a restart: the driver restarts the drive and stops the start | The user: the laser scanner is wired to the sled drive's encoder output; a failing test first | `ethercat-devices-axis/src/ix7nh/mod.rs`, `restarted` |
| Following a target with a least time between readings, in place of following changes and readings at an interval | The user's question; one rule in the pump, the handle and the gRPC draft | `ethercat-frontend/src/pump.rs`, `tell`; `frontend.md`, *Decision* |
| An axis as a declared group of plain targets | The user's idea, spiked on one driver in a throwaway copy; not decided | `target-groups.spike/RESULTS.md` |
| A performance test for the final design: the flipper hand-over under 0.0.5 and the split server | The user's example of fast behaviour, written down to run later | `flipper-handover-performance-test.md` |
| An axis as a declared group of plain targets: dropped | The user, after the spike showed the kinds do not get fewer | rounds, 2026-12-24 |
| The two values of `Event` marked `#[non_exhaustive]`; several changes of one target in one period allowed | Proposed by a peer session for terminals that stamp several edges per period; accepted by the user | `ethercat-port/src/types.rs`, `Event`; `ethercat-frontend/tests/port_events.rs` |
| Analog counts are numbers: the two analog kinds and the analog value are gone; "moves every period" is stated per target | The user: "I don't think there is a special reason they need to be their own type"; the one reason found, no change events for a noisy input, kept as a statement of the device | `ethercat-port/src/types.rs`, `TargetInfo`; `ethercat-testkit/tests/analog_input.rs` |
| The client's version of the gRPC interface travels as call metadata | The user, after weighing a `Hello` that returns a handle: it would add state | `grpc-interface.draft/README.md` |
| The trial folder renamed from `function-blocks.draft` to `split-architecture.draft` | The user: it "has taken over the main role of being the new design" | `split-architecture.draft/README.md` |
| "Moves every period" per target: removed a few hours after it was added; every change of a number is an event | The user: a device could now report more than once per period, and nothing but a test device used it | rounds, 2026-12-24 |
| A target as a part of another: stated in the description and shown in the name; a machine names an IO-Link sensor once | The user chose it from three ways to tie a sensor's signals and an axis's conditions to what they belong to | `ethercat-realtime/src/start/bind.rs`, `part_of`; `ethercat-devices-beckhoff/src/el6224.rs` |
| A safety block's latched copy is a part of the block, declared by the driver; the block is written once in the machine file | The user asked for a cleaner way to express the safety blocks; the part rule of the same day gave it | `ethercat-devices-beckhoff/src/ek1960.rs`, `AT_STOP` |
| The generic gRPC interface accepted and built as the crate `ethercat-grpc`; SDO write added to the port's mailbox | The user: "The gRPC interface is accepted, I'll do a more thorough review during the final design review. Add it to the draft." | `split-architecture.draft/crates/ethercat-grpc` |
| A utility that serves the gRPC interface on a bound TCP address, with reflection | The user: starting the server "is mostly specific to gRPC" | `ethercat-grpc/src/serve.rs` |
| Where each part of a machine's configuration comes from: proposed, not decided | The user: "Work out how the configuration would get all of the missing parts"; from an inventory of the trial and 0.0.5's files | `machine-configuration.proposal.md` |
| Speed and acceleration as parts of an axis kept by the cycle; a move during a move replaces it; `MoveProfile` as a function block with client-writable signals: spiked, not decided | The user: the drive has no queue for `MoveProfile`, so the driver "is more complex than it has to be" | `speed-settings.spike/RESULTS.md` |
| The complete split of an axis into targets: reopened, not decided | The user, once `MoveProfile` could leave the port; parts and the axis reading as its state remove most earlier objections | `server-architecture.unsettled.md`, section 1 |
| An axis's conversion is a scale only; a machine's own conversion for an axis (the linkage case) is given up | The user: a linkage with several axes "would need special handling either way" | rounds, 2026-12-24 |
| Built: moves without a speed of their own, the settings as parts, `move_profile`, limits on virtual numbers, the replacement rule held by a property test | The user's decisions on the spike; the property test on the user's remark | `split-architecture.draft/crates/ethercat-realtime/src/functions/utility.rs`; `ethercat-testkit/src/lib.rs`, `axis_rules` |
| A function block's sets pass no guard, for every kind of target | The user: "the writer will have to know their own rules"; a check for axes alone was rejected as a hidden condition, and a checked second call as not worth its size | rounds, 2026-12-24 |
| Built: an axis is a target with parts; the target reads as its state; an axis's conversion is a scale only | The user: "Spike it, if it seems to work then build it"; the spike converted every crate and lost no rule but the given-up conversion | `axis-split.spike/RESULTS.md`; `ethercat-port/src/types.rs`, `axis_part` |
| A group of commands is taken by one cycle and stops at its first rejection; nothing is rolled back | Found by the build of moves without their own speed: a rejected setting did not stop its move. The user: a rollback would need driver code; a client that wants neither sends commands one by one | `ethercat-port/src/channels.rs`, `submit_all`; `ethercat-grpc/proto/machine.proto`, `Command` |
| The bus's counts are number targets of the cycle's own: failed exchanges, overruns, the functions' longest time | A peer session found that clients got no bus state; the user chose number targets | `ethercat-port/src/types.rs`, `bus_target` |
| No notes and no virtual signals of their own in the machine file | The user: the configuration ships to the customer, so hardware facts go in a documentation file; a signal no function uses has no use | `machine-configuration.proposal.md` |
| The configuration decided: limits and scale on the signal, function block types as an open list, the command line with `clap` and a `main` that shows the steps, `group` as the front end's display group, a direction in the scale | The user's answers to the proposal's questions | `machine-configuration.proposal.md`, section 6 |
| The fallback function block worked out: one heartbeat per block, fallback levels and axes in the file; four points open | The user chose a function block for supervision and asked for more detail | `machine-configuration.proposal.md`, section 7 |
| Built: the scale as one conversion for a number, a measurement and each amount of an axis, with a direction, in a module of its own; `unit`, `scale` and `limits` in the machine file | The user: "I want conversion on axes to use the exact same code as the other targets", and conversion as an optional addon in its own module | `ethercat-realtime/src/conversion/`; `ethercat-machine-file/tests/mechanics.rs` |
| Built: function block types named in the machine file, with a `fallback` type; `[realtime]` and `[clients]`; the display group; a generic start (`ethercat-server`, `clap`, `run`) and PolyMX's `main` | The user's answers to the configuration proposal | `ethercat-machine-file/tests/function_blocks.rs`; `polymx-machine/src/main.rs` |
| A scale's direction is the sign of its device count; the key `reversed` and the method went | The user: "Couldn't it just use a negative number?" | `ethercat-realtime/src/conversion/scale.rs` |
| A function block states a number it will set later, and the start checks it against the output's limits | A fallback value outside the machine's limits was refused every cycle without a sign; the user: test it at the setup | `ethercat-realtime/src/start/config.rs`, `will_set` |
| `serve` ends its follows and bounds the wait when told to end | It could hang while a client followed | `ethercat-grpc/src/serve.rs` |
| `move_profile` has no start values: its changes are a client's to give, and start at 0 | The user: they are communicated over gRPC, so the server's file should not fix them | `ethercat-realtime/src/functions/utility.rs`, `move_profile` |
| PolyMX's file gets an interlock of the sled's vacuum and release valves, which 0.0.5 could not state | The user: 0.0.5 can only put an interlock on one terminal | `polymx-machine/src/lib.rs`, `SLED_VACUUM_INTERLOCK` |
| The configuration proposal accepted; the machine file's format written into the architecture document | The user: "This proposal is accepted, add it to the draft" | `server-architecture.md`, section 12 |
| A drive's stop-detection keys are keys of the axis's signal, read by the driver | The user asked whether the stopper table is the axis's; it sat in the drive's table | `ethercat-devices-axis/src/ix7nh/mod.rs`, `AxisWiring` |
| A debug interface for every machine: a program of its own on the gRPC interface that serves one page built from the description, with a ring view and a schematic from the machine's SVG file | The user: "Try making a really nice debug interface that would feel good to use"; then the schematic and the ring view on their question | `split-architecture.draft/crates/ethercat-debug-panel`; `debug-panel.screenshots/` |
| The port's lists are held complete by a derive, and a test fails when a value reaches the gRPC interface as "unspecified"; homing methods come from the CiA 402 list with a driver's overrides | The audit of the trial for hand-copied facts; the user ordered the fixes | `ethercat-port/src/types.rs`, `ALL`, `ONE_OF_EACH`; `ethercat-devices-axis/src/cia402.rs` |
| The functions' time is two measurements: the last period, and the longest within the last second | The user: the longest since the start "becomes increasingly useless over time" | `ethercat-port/src/types.rs`, `bus_target` |
| Simulated devices behind one feature and in files of their own; `--sim` builds its ring from the file for every machine, beside the device interface | The user: "I want to keep the draft core small"; a machine may still give its own ring, for a later model of the whole machine | `ethercat-realtime/src/device_sim.rs`; `ethercat-machine-file/src/simulated_ring.rs` |
| An abstraction states what it is made of, and its targets are described as its parts; PolyMX's light lift is in its server | The user wanted the lift shown in the debug interface with its axes under it, by a generic mechanism | `ethercat-frontend/src/targets.rs`, `made_of`; `polymx-machine/src/light_lift.rs` |
| A function block type that keeps an axis and an actuator from colliding, with a client-held bypass shown as a condition of the axis | The user's rule for the flipper and the sled; the bypass because the rule makes testing harder | `ethercat-realtime/src/functions/utility.rs`, `collision_protection` |
| A display group reaches every part through its whole, the cycle's own targets have one, and an abstraction can state its own; a safety block's states are one list in the port and the gRPC interface | The debug interface fell back to device names for over half of PolyMX's targets and kept its own list of state words | `ethercat-frontend/src/client.rs`, `display_group`; `ethercat-port/src/types.rs`, `BlockState` |
| Debug interface: the program states the page's views in order (drawing first where there is one); targets pinned in every view; a written level switched and an axis moved straight from the drawing and the travel bar | The user's trial on the simulated machine: several clicks per switch, the heartbeat hard to find, no way to move the sled from the drawing | `ethercat-debug-panel/src/json.rs`, `views`; `page/panel.js` |
| Dropped: the server handing a machine's drawing to the panel through a call of the gRPC interface. The drawing is a file of the machine's release, beside the machine file | The user: the interface would get a file and a call that production does not use | `device-support-growth.rounds.md`, 2026-12-28 |
| The machine file states which of its driver's features an axis offers (`features`); left out, all | A followed speed or torque is held to no limit of the file, and PolyMX's sled could be run into the end of its rail | `ethercat-realtime/src/start/config.rs`, `AxisSetup.features`; `ethercat-realtime/src/cycle/io.rs`, `to_device` |
| The cycle's own targets also tell the whole cycle's time, how late it woke and the exchange's time, each as the longest of the last second; missed deadlines are logged at most once a second by a task outside the cycle thread | The user: the functions' time was told and the whole cycle's was not; the log must not flood | `ethercat-port/src/types.rs`, `bus_target`; `ethercat-server/src/missed_deadlines.rs` |
| PolyMX's drawing lies with the PolyMX machine, with a test that it names only targets the machine describes | The panel is generic and not shipped; the drawing belongs to the machine's release | `polymx-machine/polymx-schematic.svg`; `polymx-machine/tests/machine.rs` |

## 2026-12-29

| Solution | How it came to be | Record |
|---|---|---|
| A terminal that drops off the ring and returns is not set up again while the server runs: the loss is reported and a restart brings the terminal back | The user, after a bench test in which a lost terminal went unnoticed and did not come back with its power; the alternative was setting it up again while running | `polymx-demos/RESULTS.md`, "a terminal that drops off the ring" |
| The cycle raises an error when it missed more than a certain number of periods in a row; the number and the handling are open | The user, on the bench result that a stalled server lets a terminal's outputs switch off and only the count of overruns tells | `server-architecture.unsettled.md`, section 8 |
| The EL9410 is a row of the terminal table whose bits are conditions of the terminal; it has no channel and takes no signal | The user asked for a driver after the bench tests; its two undervoltage bits are diagnoses, so a machine file need not name them. The alternative was an input terminal with two channels | `ethercat-devices-beckhoff/src/terminal.rs`, `Shape::Conditions` |
| A machine may serve gRPC services of its own beside the interface, on the same address; its `main` passes a function that makes them from the client handle | The user wanted 0.0.5's interface and the new one on one address, and extra services for any machine. The alternative was a second server on its own address | `first-step-call-map.proposal.md`, G14; `ethercat-grpc/src/extra_services.rs` |
| Values are whole or with decimals, each read or written; a device's number with a scale has decimals, and so has every amount of an axis | The user: percentages in decimal percent, and either sort for input and output; no reason for an exception for axes | `ethercat-port/src/types.rs`, `TargetKind::DecimalOut`; `ethercat-realtime/src/start/config.rs`, `scale` |
| 0.0.5's nine services run on the client handle, beside the new interface, as a module of PolyMX's crate with its own sessions | The user asked for the whole layer in one go, reviewed with the draft. It credits outputs to sessions and commands nothing by itself | `first-step-call-map.proposal.md`, section 8; `polymx-machine/src/interface_of_0_0_5/` |
| A safety controller with a stop trigger also keeps its standard inputs as they were at the stop, each as a part `at_stop` | 0.0.5's stop record has them ("to see what triggered a stop"). The alternative, the layer reading them when it sees the stop, is a period or more late | `first-step-call-map.proposal.md`, G8; `ethercat-devices-beckhoff/src/ek1960.rs` |
| A loss of control (a silent ring, a lost terminal, a stall) puts the machine back where it is after a start; function blocks read a level for anything else and can ask for that state | The user: all failures behave the same, nothing returns without a new command; no example was found that needs a fallback value per signal | `failure-fallback.md`, *Decision* |

## 2026-12-30

| Solution | How it came to be | Record |
|---|---|---|
| The sessions of 0.0.5's interface end when the server loses control of the machine | The outputs go to their start values then, and 0.0.5's clients learn of that only by a session that is gone. The user: "that would match the previous behavior" | `first-step-call-map.proposal.md`, section 8; `polymx-machine/src/interface_of_0_0_5/sessions.rs` |
| The ring is set up again in the same process, by the mailbox thread, with every driver begun anew from a copy; replaces "a terminal that returns waits for a restart" | The user: "Would it be possible for the server to recover itself with the clients still connected and the fallback on?" It resets every device, so it waits until all are there and the axes have braked | `failure-fallback.md`, step 2; `ethercat-realtime/src/cycle/ring_restore.rs` |
| Each declared device has a condition for not answering | A lost terminal was only a count of failed exchanges; which one it was nobody was told | `server-architecture.md`, *When control is lost* |
| What an axis was told to do is kept once for all drives, and a driver makes only its drive's steps | Both drivers held the same rules, and refused the same command for different reasons | `ethercat-devices-axis/src/commanded.rs` |
| Five kinds of target with "writable" beside them, in place of eight; one kind of value with decimals | Reading and writing had doubled the kinds and the handles | `ethercat-port/src/types.rs`, `TargetKind` |
| The start no longer checks a function block against its axis or outputs (`will_set` and the others) | The user: "I didn't know about the start checks, can they be removed entirely?" Replaces the test at the setup they had asked for | `ethercat-realtime/src/functions/utility.rs` |
| Hold and resume are a feature a driver states; the lights' does not | The user: "they're not a hardware feature for the ECOMODUL" | `ethercat-port/src/types.rs`, `AxisFeature` |
| One list of causes for a refusal and for a loss of control (`NotReached`) | Two lists said the same | `ethercat-port/src/types.rs` |
| The log goes through `tracing`, in place of `log` | The user: "it has more granular control over the log output"; a device's start-up lines can be asked for by its position | `ethercat-server/src/written_log.rs` |
| After a set-up of the ring every axis needs a home, also one that states `keeps_reference` | The user: "Leave it as it is, same as after a restart" | `server-architecture.md`, *When control is lost* |
| The process ends once it cannot send frames any more | The bench: a late frame ended EtherCrab's loop, and the server went on without its ring for good | `ethercat-realtime/src/bus/ethercrab.rs` |
| A rotary axis is in the interface and not built; its start panics at a `todo!()` that lists what has to be settled | The user: "so that it's properly tested when it would be implemented"; no machine has one, and moves around zero could end up to a turn off | `ethercat-realtime/src/start/mod.rs`; `old/rotary-axis.removed.patch` |
| What a reader has to know of the hardware is in a file people write, beside `--describe` | Built; decided 2026-12-28. The machine file ships to the customer and holds no notes | `polymx-machine/hardware.md` |
| The first test on the machine is the final server: the full machine file, the new interface, the panel | The user: "I want to test the final version with the new gRPC interface and debug panel." Replaces the first step's file with 0.0.5's layer as the first test | `polymx-machine/deploy/README.md` |
| The log tells conditions, states of axes, switched outputs, what function blocks state, and every command with its outcome | The user, 2026-12-28: "Proper logging will have to be added"; 2026-12-30: "Build them". A task that follows the machine as a client does, so the cycle logs nothing; what repeats without end is held back and counted | `ethercat-server/src/machine_changes.rs`, `ethercat-grpc/src/call_log.rs` |
| A device's refusal of an object keeps the device's own code on the real ring too | The simulated ring had it, the real one gave a text | `ethercat-realtime/src/bus/ethercrab.rs`, `mailbox_error` |
| The sled's limits keep it off its stoppers, 5 to 1206 mm in place of 0 to 1207 | The user: "commanding either end makes a large torque, the old debug panel has an offset for this". In the machine file, not in the panel: a generic page cannot know it, and it then holds for every client | `polymx-machine/src/lib.rs`, `SLED_CLEAR_OF_THE_STOPPERS_MM` |
| The page's log has what the machine did by itself, beside the page's commands | The user: "When the safety went off because of it, no log was printed" | `ethercat-debug-panel/page/panel.js`, `happening` |
| A page may be silent for 10 s before a level stops toggling for it, was 3 s | The user's laptop lost the heartbeat; a network cut of 3 s was enough | `ethercat-debug-panel/src/routes.rs`, `THERE_FOR_EVENTS` |
| The page draws only the view that is shown, and after a long frame waits as long again | The user: "The debug panel hung after a while on my phone" | `ethercat-debug-panel/page/panel.js`, `draw` |
| The lights move at a lower acceleration than they home with | The user: "The light lift accelleration could probably be lowered to 5000, but that would increase homing time significantly"; homing has an acceleration of its own, so it does not. A stop has the lower ramp too: 1 s and 2.5 mm from full speed | `polymx-machine/src/lib.rs`, `LIGHTS_MOVE_ACCELERATION_UM_S2` |
| The description says that the devices are simulated, and the panel shows it beside the machine's name and in the tab's title | The user gave commands to the machine in a panel they took for the simulated one: "maybe add a simulated text at the top to differentiate them". The bus says it, so no program can forget to; 0.0.5's list of devices says it again too | `Bus::simulated`, `machine.proto`, `Description.simulated` |
| The sled is in millimetres again, and a homing's speeds and the position window have decimals | The user: "The sled should probably go back to mm now that it's a floating point value." It was in micrometres because its slower homing speed and its window are below 1 mm and were whole numbers. What a drive is told stays whole, in its own units: `Homing<u32>` | `ethercat-realtime/src/device.rs`, `Homing`; `polymx-machine/src/lib.rs`, `SLED_UNIT` |
| The panel marks `Home` as the way out of a command the drive did not take | The user, at the machine: "Home was greyed out" | `ethercat-debug-panel/page/panel.js` |
| The sled's homing ends only once the drive's "homing attained" is low, by way of homing mode where it stays high | Measured: 14 of 256 homings leave it high, whatever the order of Halt, bit 4 and the mode. The first guess, that Halt with the mode causes it, was wrong | `ethercat-devices-axis/src/ix7nh/mod.rs`, `ClearHomingAttained`; *rounds*, 2026-12-30 |
| The panel collects commands and gives them as one group, **Together** | A speed profile holds only for the move it is given with. First left out to keep the panel small; the user: "it shouldn't matter too much if the panel has some more code, as its code will come under less scrutiny" | `ethercat-debug-panel/page/panel.js`, `collect` |
| The recording of the drives and its replay stay, as a third pull request; the recording of the ring goes once it is no longer needed | The user: it "could be useful in the future for implementing new simulated devices for new hardware on future machines". The ring's recording only compares the simulated ring with the real one | [report](split-architecture.simplifications.md) |
| One axis driver for both drives; a model is a table of values. It replaces the rules kept once with a driver's own steps beside them | Two state machines did the same work in 2950 lines, now 1780. It answers the machine's recordings as the old ones did; that speed, torque, a lost supply and an opened safety circuit are in no recording is "not a blocking issue" (the user) | `ethercat-devices-axis/src/axis.rs`; *rounds*, 2026-12-30 |
| A call to the front end has an answer and a follow has readings, each its own. They replace a client's one mailbox, whose messages every user sorted by id | Accepted from the simplifications (the user, 2026-12-30). The front end times the wait for room in the queue, so the port loses `wait_at_most`, which the user had not been asked about | `ethercat-frontend/src/client.rs` |
| One record per target, from the configuration to the last period, in place of about 15 lists by target number | Accepted from the simplifications (the user, 2026-12-30), with `TargetInfo::new` in the port "if the TargetInfo definition would get smeared out otherwise": it was written out in nine places | `ethercat-realtime/src/cycle/target.rs` |
| One model `ILR1040` on the generic profile driver, in millimeters, with the sensor's `quality` added. It replaces the decoder carried over from 0.0.5 and the profile's model beside it | The machine's three sensors send the profile's layout (2026-12-30). The user: "make one ILR1040 driver in millimeters". The profile driver takes the unit as a power of ten of the sensor's own and applies it with the sensor's scale at once, since two powers one after the other round twice | `ethercat-devices-iolink/src/ilr1040.rs` |
| A `Command` call has one `Outcome`: the cycle, and the first rejection if there was one, with its reason as a value, a sentence for a person and the command's place. The sentences are in the port, one per reason | Accepted from the simplifications (the user, 2026-12-30). It replaces two messages, one inside the other, and three tables of sentences: in the panel, in 0.0.5's layer and in the server's log | `ethercat-grpc/proto/machine.proto`; `ethercat-port/src/types.rs` |
| `move_profile` is a sequence: it waits for a count, makes the changes of that move, and puts the speed setting back | It replaces a function that kept its place in a struct from period to period, 51 lines more. Decided by the user on 2026-12-30, before the review. After a hold several changes braked past are one, the last | `ethercat-realtime/src/functions/utility.rs` |
| `limit` holds a signal to numbers or to the limits of an axis (`axis.limits_of(quantity)`), in place of a second method `limit_as` | The second method ignored a signal of a device without a word. One list and one check (the user, 2026-12-30: "it will save complexity, which is the bigger gain than lines"). `Limits` is no standard range: intersecting those is not in stable Rust and needs a total order | `ethercat-realtime/src/start/config.rs` |
| Whole numbers and decimals are one kind, `Number`. A target of whole numbers refuses one with decimals; a scale is what makes decimals possible. `TargetInfo::measured` tells which number moves in every cycle | Accepted from the simplifications (the user, 2026-12-30: "accepted, as long as the integer precision is respected for device counts in all cases"). It replaces two kinds, two sorts of handles and a scale attached by name | `ethercat-port/src/types.rs`; `ethercat-testkit/tests/whole_numbers.rs` |
| One `Conversion<T>` for levels and numbers: `Inverted`, `Scale`, `Points`, or one the machine writes. An axis takes a `Scale` only | The user wanted custom conversions kept, as "one unified generic conversion" with "a template type", for the calibration of the light bars (0 V is full brightness, 10 V is 35 %). 0.0.5 keeps its per-mille as a share of the voltage | `ethercat-realtime/src/conversion/` |
| The front end writes the line of every call that gives commands; the interface tells who asked through a `tracing` span | Commands through 0.0.5's interface were not in the log. The user asked of a line for those alone "Is that generic?", and said "yes" to the front end logging every command. A parameter in place of the span would make every caller pass one | `ethercat-frontend/src/command_log.rs` |
| Conditions and codes are numbers whose meanings the description lists: `TargetInfo.codes`, made at the start. `bus.control_loss` is 0 or the code of the cause; a safety block is its state and `<block>.diag` | The user accepted it on 2026-12-30 (N7, "Accepted."). It replaces a level without a cause, a struct in the port that only the log read, and a kind of value for safety blocks alone. The log no longer says how long a loss lasted: without the struct it counted 10 ms for a server that was held up for 400 | `ethercat-realtime/src/start/control_loss.rs`; `ethercat-server/src/control_losses.rs` |

## 2026-12-31

| Solution | How it came to be | Record |
|---|---|---|
| The code is laid out by `cargo fmt`, 120 wide, small heuristics at `Max` | The user, 2026-12-31: "Format it 120 wide with small heuristics." It was laid out by hand until then | `split-architecture.draft/rustfmt.toml` |
| Three kinds of values, booleans, integers of 64 bits and floats, in place of one kind of number. A conversion makes a device's integer a float; a measurement is a float no client writes | The user, 2026-12-30: "I would have three kinds of numbers, integers, floats, and booleans", after asking about devices with 64 bits. One kind of number, merged the same day, was exact to 53 bits, and a client learned only from a refusal that a target takes whole numbers. The mark `measured` is gone: the kind tells it | `ethercat-port/src/types.rs`; `ethercat-grpc/proto/machine.proto` |
| A handle's kind is checked at the start, after every conversion is attached | A conversion changes the kind, so a check when the handle is taken would make the order of the two matter | `ethercat-realtime/src/start/mod.rs`, `handles_of_another_kind` |
| No enum of the port is `#[non_exhaustive]` but `Event`: a new value is a breaking release | The user asked whether it would break older machines on updates of the port, and decided on 2026-12-31. A running machine and a client notice nothing; the compiler names every place in a machine's repository that lacks the value, where a `_ =>` would have hidden it | `ethercat-port/src/lib.rs` |
| The recorder sits on the bus, not at the drives' drivers | The user, 2026-12-31: it is meant to improve the simulated devices. The bus shows every device; the drivers' commands are not on it, so changed drivers can no longer be replayed. Built, as `--record-in` of every server | `ethercat-bus-recorder/README.md` |
| One task logs both missed deadlines and changes the front end was too late for | Approved by the user on 2026-12-30: the two did the same in two places. The line about changes comes up to 1 s later than before | `ethercat-server/src/falling_behind.rs` |
| 0.0.5's gRPC interface is a crate of its own | Approved by the user on 2026-12-30: it can be reviewed by itself and deleted whole. It holds the names the machine file gives what 0.0.5 has a service for, which PolyMX's crate takes from it; the lift's offset it is given | `polymx-interface-0-0-5/src/lib.rs` |
| A stock server runs any machine file, without code of the machine's | The user, 2026-12-30: "a good quick way to start with a machine and a good example of the generic nature of the design". It refuses a file with an abstraction, which takes a server of the machine's own. PolyMX keeps its own list of device models, and does not take the stock server's as the prototype did: a machine with its own `main` carries only its own drivers | `ethercat-stock-server/README.md` |
| A recording of the ring is compressed with gzip while it is written, by `flate2`, and flushed every 100 ms | The user, 2026-12-31: "I'd like to have a small stream compression adapter so I can leave it running for longer amounts of time with more happening." On the drives' recording of the machine: 4.3 % of the text, 2.8 % with `zstd` as a whole file; `zstd` needs a C library, and `zcat`, `zgrep` and `zdiff` read gzip on any PC. Without the flush a killed server would lose its last seconds, which are the ones to look at | `ethercat-bus-recorder/README.md` |
| The rules of an axis are tested by one table and random sequences, the same for every drive | The user, 2026-12-31, on the condition that a shared test assumes little about the drivers. A new drive gets one file | `ethercat-devices-axis/tests/every_drive.rs` |
| One word per step of a command: a client sends, a command is queued, the server accepts or refuses, the drive acts or ignores | Approved by the user on 2026-12-31. "Given" and "taken" each stood for several of these | `ethercat-port/src/channels.rs`; `interface-changes.md`, P14 |
| Only an axis's driver tells that a move ended without a command | Approved by the user on 2026-12-31. The cycle also forgot the end of a move by the axis's state, which had no effect beside what both drivers tell. A new driver that does not tell it leaves an old end, from which a move by a distance would start; the shared axis tests find that | `ethercat-realtime/src/device.rs`, `drop_move_end` |
| A homing on a switch is refused when the switches it needs are not wired, by one check for every drive | Found on 2026-12-31 by a test that makes random homings: the iX7NH accepted them, and the axis would drive to the end of its travel | `split-architecture.simplifications.md`, "The axis tests rebuilt in two versions" |
| Control and its loss, the queues, IO-Link ports, the EK1960, clients that follow, and the names on the wire are each tested as one described system | Accepted by the user on 2026-12-31: some behaviors are best described as a system with its properties | `split-architecture.simplifications.md`, "Tests combined into described systems" |
| The machine file is read directly into the types the loader gives out. A `scale` holds its unit; a fallback block lists what it sets, holds and stops | Accepted by the user on 2026-12-30: a second set of private types repeated every key. An output both set and held can now be written, and is refused | `ethercat-machine-file/src/lib.rs` |
