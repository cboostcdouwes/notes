# Server architecture: the parts that are not settled

What `server-architecture.md` leaves out because it is not final. What is built is in the code and is reviewed
with the final design; how it came about, and every answer you gave, is in `device-support-growth.rounds.md`
(the records that stood here until 2026-12-28 are there under "Moved from `server-architecture.unsettled.md`",
your answers of the question walk-through under "The walk-through's answers") and in `design-history.md`.
Versions of this file before 2026-12-22 are `old/server-architecture.unsettled.2026-12-22.md` and
`old/server-architecture.unsettled.2026-12-22b.md`.

Status words:

- **Open**: needs your decision.
- **Decided, not built.**
- **Not verified**: taken from a manual or the simulated device, never seen on hardware.
- **Postponed**: by you, until something needs it. All of it is in section 9.

Paths without a folder in front are relative to `split-architecture.draft/crates/`.

**Names** stay provisional until the final review (you, 2026-12-28: "Yes, all names at the end"): an axis's
parts, the move settings, the cycle's time targets, the display groups, the gRPC crate's public names, the
keys added on 2026-12-28 (`disable_while_moving`, `second_light_higher_by`, `[abstraction.<name>]`), and the
interface version's value.

## 1. The machine file

- **Decided** (you, 2026-12-29): PolyMX's sled is left without `keeps_reference` for now, so it homes again
  after every time its power stage was off, as in 0.0.5. Torque gets no rated-torque key: reading it in mNm
  would be a scale.
- **Open**: PolyMX's stretch for `SledFlipperProtection` (506 to 1204 mm) stays provisional until
  it is measured on the machine ("Good enough for now"). At the end of the sled's limits, 1206 mm, the flipper
  may be lowered.
- **To review**: the sled's limits are those of 0.0.5's panel, 5 to 1206 mm, in place of the stoppers themselves (you, 2026-12-30:
  "The limits of the sled are at the end stops, so commanding either end makes a large torque, the old debug panel has
  an offset for this"). They hold for every client, 0.0.5's among them, which may go to the stoppers today. The application
  loads at 1206 mm and scans from 5 to 1206 mm.
- **Open**: where in a machine's release its drawing lies. It is a file of the release, beside the machine
  file (you, 2026-12-28); PolyMX's is `polymx-machine/polymx-schematic.svg`.
- **Decided** (you, 2026-12-28): PolyMX's machine file is kept by hand. The first step's is built
  (`polymx-machine/first-step/machine.toml`), without `Supervision` and `SledFlipperProtection`; the full
  machine's is still translated.
- **Not built**: a conversion on a virtual signal.
- **Not verified**: all of it on a drive or the real bus, the lights under a reversed scale included;
  `--interface` is only compiled.

## 2. The device interface

Nothing open.

## 3. Axes

### Open

- Nothing holds a followed axis within its travel, and a followed speed or torque is checked against no limit
  of the machine file. PolyMX's three axes offer moves only. You kept the rule that `features` left out means
  all the driver has ("otherwise it would add special cases"), so a machine with a stated travel has to
  leave following out itself.
- An axis follows the last speed for good when nothing gives a next one. A fallback block stops it when the
  clients go quiet; nothing else supervises the giver.
- The iX7NH's declared torque limit is written to 0x6072, which the manual states as the limit where the
  drive's torque limit select (0x2110) is 0 or 1. The drive's default is 2, for which the manual does not
  say that 0x6072 applies; the driver leaves the select as stored. Read on the machine, 2026-12-30: the select is 2,
  and the limits it then uses (0x2111, 0x2112) are 300 %, as 0x6072 is. So nothing is wrong today, but a lower limit
  in the machine file would do nothing. Proposed: the driver writes 1 to the select, by which 0x6072 alone counts.
- A test helper in `ethercat-frontend/tests/abstraction.rs` waits without a bound, so a drive that never
  leaves a state hangs the suite where it should fail.
- The ECOMODUL declares no torque limit and writes no maximum current.
- The iX7NH's limit switches are keys of the drive's table where the ECOMODUL's are on the axis's signal.

### Decided, not built

- A move by a distance is such a feature already (`RelativePositioning`, 2026-12-29), stated by no driver.
- **To know**: hold is a stated feature since 2026-12-30, which the lights leave out ("they're not a hardware feature
  for the ECOMODUL"). You had said to wait for the rig test of the ECOMODUL's Quick Stop. That test is still needed
  for its stop, and its result does not change the hold.

### Where the two drivers differ through the interface

- Conditions one cannot tell: the ECOMODUL has no `safe_torque_off`.
- Readings: the ECOMODUL gives no torque and no safe-torque-off state.
- The iX7NH needs a position window and a zero search speed; the ECOMODUL needs a homing acceleration and
  has no position window.
- Of the drives' own homing methods only the stops and the present position have a shared name. The
  iX7NH's two on the home switch alone and the ECOMODUL's others are stated by the drive's number
  (`HomingMethod::DriveSpecific`).
- Torque is in parts of the motor's rated torque on both, so the same number is a different force on another
  motor.

Expected to differ and not a gap: the drive's table in the machine file, its fault codes, the limits it
declares.

### Not verified

- Everything about axes built since 2026-12-23, on any drive: an axis's parts, the move settings kept by the
  cycle, a move replacing a move (on the lights' drive 0.0.5 never used it), `features`, the stop before a
  disable, torque in percent.
- The rule for the iX7NH's safety circuit (GitHub issue #114): Shutdown and no motion bits while its
  safe-torque-off input is open. It follows a measurement on the machine with 0.0.5 on 2026-12-29; the
  test of 2026-12-30 opened the circuit twice under the draft's driver, with the sled at rest. An `Enable` with the
  circuit open was refused, and one after it closed brought the drive up. The Disable Voltage the
  draft sends once the stage is off was as harmless as Shutdown the one time it was seen (2026-12-30, third test): sent for 46 s
  with the circuit open, then a safety reset, and the drive came up on the first `Enable`.
- That the sled's drive keeps counting through a disable and through safe torque off (`keeps_reference`). The lights
  kept theirs through a safety stop (2026-12-30: `Idle` after the `Enable`); that their height was still right was not measured.
- The held fault reset with the draft's driver. Verified on the machine with 0.0.5: the lights' drive cleared 50 of 50
  resets held until it left its fault, the sled's drive 81 of 81 of one period, for one alarm (2026-12-30).
- **Open, from the library's source**: an emergency message of a device that arrives in place of the answer to an
  object read or write breaks EtherCrab 0.7.1 (`src/mailbox/coe/mod.rs`, `mailbox_write_read`). Three bits of the
  message's error code decide how: with 1 to 4 there it panics (`assert_ne!(.., CoeService::Emergency)`), else the read
  fails with a decoding error, which is what was seen on the sled's drive after an alarm (0.0.5, 2026-12-30). The lights'
  drive's code for an opened safety circuit, 0x5442, has a 2 there. In the draft such a panic ends the mailbox thread,
  and with it every later object access, or the start. The sled's
  drive cannot cause the panic: its manual (4.6) gives every such message the code 0xFF00. Whether the lights' drive
  sends such messages at all is not known.
- The sled drive's encoder output, to which the laser scanner is wired ("it is very important", you,
  2026-12-23): that the software reset makes a saved value active, and what the drive's side of the ring does
  meanwhile. A changed modulo setting goes the same way.
- ECOMODUL: the process data mapping with the speed and the ramps of a move; a new setpoint with Change Set
  Immediately during a move; the ramps in mode 3; the status bits and quick stop in mode 4; a change of mode
  at standstill; an unpowered axis given speed 0 in the process data; its software limits act in
  positioning mode only, by its manual.
- iX7NH: a homing acceleration written to 0x609A; the simulated drive's behaviour in
  the cyclic velocity and torque modes.
- Which names belong to the home switch methods 8, 9, 12 and 13, and to 24, 25, 28 and 29 without the index
  pulse. Neither drive manual tells them apart; the draft places them by the pattern of 7, 10, 11 and 14. The
  start refuses them (`refuse_unverified` in `ethercat-devices-axis/src/cia402.rs`) until a drive has shown
  where its reference is.
- Failed homing: whether the drive clears its homing error when the next run starts. The axis waits up to a second for
  that.
- A followed speed or torque, and a drive's supply off and on: no recording holds them, and 0.0.5 was not tried with them either. The
  supply cannot be switched on this machine without unplugging cables (you, 2026-12-30).
- iX7NH: that Fault Reaction Active is rightly counted as a fault. No test states it.

### From the review's fixes (2026-12-29), for your decision

- **Decided** (you, 2026-12-29): `Applied` for a command that a later one replaced stays.
- `position_window` on a light stops the start. The alternative is to write it to the drive, which needs a test there.
- A safety stop that already stands when the server starts raises the condition `stop`; 0.0.5 records none.
- **To test on the machine**: whether the sled's drive keeps its old target through a power loss, which ramp its halt
  uses while homing, and whether the ECOMODUL starts on the axis it was left on.

## 4. IO-Link and measurements

- **Not run on the machine**: the ILR1040's driver on the generic profile driver (2026-12-30). It decodes the 4841 samples recorded
  there as the sensor's manual lays them out.
- **Seen on the machine**: at an object's edge the ILR1040 gives, for 34 to 71 ms, distances beyond anything under it, mostly but
  not always with quality 0.
- **Not verified**: the value the ILR1040 sends when something is too far, and its two switching signals, which were off in every sample; any input mapping on a master but the six-octet one.
- **Not built**: a device's events on the EL6224.
  - The master sets Device Diag (0xF101:0D) when a new message is in its diagnosis history (0x10F3).
    The bit is in a TxPDO the draft does not assign. A message is read by SDO and acknowledged by an SDO
    write to 0x10F3:03, which a driver can do.
  - What stops a decoder: three sources give three message lengths, and where the event code sits is not
    documented. One message read from the rig's terminal would settle it.

## 5. The port

- **To know**: the description does not say which target takes whole numbers only, so a client learns it from
  the refusal. The refusal's sentence, "the target does not take this kind of value", does not tell it either.
- **To know**: a number is exact up to 53 bits. Some devices send 64: a time stamp of the distributed clocks, as
  the EL1252's, would be off by up to 64 ns today, and an encoder terminal such as the EL5042 gives positions
  of up to 64 bits. No device of PolyMX's file has a value of that size in use. A driver for one can give the time since
  the start, exact for 104 days in ns; a value that needs all 64 bits would need a kind of its own.
- **To know**: a light bar is set as its brightness: 100 % is 0 V and 35 %, its lowest, is 10 V, by the two figures
  you gave (2026-12-30); a value below 35 is refused, and between the two the brightness is taken as straight, which nobody
  measured. A value written for 0.0.5's per-mille, a share of the voltage, is not caught from 35 to 100.

## 6. Front end and clients

The design run's log is `frontend.md`.

- **Decided**: the two steps of the switch. The first step's layer is built and not reviewed
  (`first-step-call-map.proposal.md`, section 8). Before the switch `nl-polymx-automated-qc/flexcompose.release.yaml` has to ask for a slide speed
  within the sled's maximum, since the new server rejects what 0.0.5 lowers.
- **Not verified**: the generic Python client (`python-client/`) on a real ring and on any Python but 3.14.
- **Decided** (you, 2026-12-28): access to a production machine is settled by the address the server
  listens on, every address in development and the local one with SSH in production, set by the release
  process; the interface gets no login and the panel no watch-only mode.
- **To know**, about the log: not in it are reads and writes of a device's objects and registers, calls through 0.0.5's
  interface that are refused before their commands are given (an expired session, a value the signal does not take), and the
  outputs and axes that go to their start state at the server's own end. A fault code the drive reports later than its fault is missing in the line of the fault. Clients share the
  number of lines for commands to one target, so one that floods hides another's.
- **Not verified on a device**: that a device's refusal of an object reaches a client with the device's own code
  (`abort`). On the real ring it was a text of the bus until 2026-12-30.
- **Open**: nothing takes the ring out of OP at a clean stop of the server. The exchange stops and the
  devices' watchdogs take their outputs to the safe state.
- **Open**: a client built on tonic that stops reading a follow while the machine is at rest has its whole
  connection closed by its own HTTP/2 library after about 150 s. The debug panel's pages share one
  connection, so by the code one page that stops reading would take the others with it; not tested.
- **Open**: the interface version's value. A refusal's block went from a number to a name on the same field,
  which breaks that message, and on 2026-12-30 the kinds, the values and the refusal while the devices are not
  reached changed too; the value is still 0.1.0.
- **Limits of `serve`'s end**: a peer that stopped answering keeps its connection until the keepalive closes
  it; a call that needs longer than two seconds gets no answer.
- **Not measured**: a client over a network through a switch, also with the network congested.

## 7. The debug interface

- **Open**: the rest of your usability points ("some more I forgot right now", 2026-12-28).
- **Open, small**: a letter typed in the Schematic view switches to the list and `Esc` does not go back; in a
  real browser the browser's own `Esc` leaves fullscreen before the page sees the key.
- **Not built**: login or encryption, trends over time, a direction for a rotary move, registers in the Objects view.
- **To know**, the laptop's lost heartbeat on the machine (2026-12-30): the panel program toggles a level for a page only while
  it hears from the page. It heard nothing for 3 s. A network cut for 3 s does that every time, one of 2.2 s does
  not (tried in containers). The page itself was at most 0.1 s late in Chromium and Firefox on that laptop, whose log has
  missed beacons of its wifi (13:20:58 and 13:21:55), not at the moments themselves. So the wifi is likely and not shown. It is
  10 s now, and both logs tell for how long nothing was heard.
- **Not verified**: the page's behaviour has no automated test; Firefox was checked before the last page
  changes (fullscreen, `Esc`, flags) and not after.
- **To know**: someone at `polymx-server --sim` needs `SledFlipperProtection.bypass` on before the sled
  moves, since nothing in the simulated ring connects the flipper's valve to its sensor.

## 8. The realtime part

- **Not verified beyond the bench**: the ring's loop. The draft runs EtherCrab's plain loop with its helper
  thread at the cycle's priority, checked at start; on the bench (EK1100 and EL2008, 1 ms, every core busy)
  it ran about 105 000 cycles without a failed exchange or an overrun, and its copy in the bench session
  recovered within 0.1 s after each of three cable pulls. Not tried on the bench: the start's refusal when
  the helper's library was used earlier. Not run on the rig.
- **Open, small**: a cycle that takes longer than its period without missing a whole period is not counted
  as an overrun (seen on the bench: one cycle of 1090 us at 1 ms); `bus.cycle_longest` shows it.
- **Not verified on the rig**: the EEPROM time limit of 200 ms at the ring's start, taken from a review
  session's measurement under load (10 of 189 starts failed with EtherCrab's default of 10 ms, 0 of 181
  with 200 ms).
- **Not verified on a ring**: what happens when control is lost (`server-architecture.md`, *When control is lost*;
  built 2026-12-30). Names are provisional. The first part passed on the bench without drives. Not built: the
  devices' own stored settings (step 3 of `failure-fallback.md`).
- **Not verified with drives**: the ring set up again in the same process, built 2026-12-30. It works on the bench
  (EK1100, EL2008). Only the machine shows whether the drives take a second set-up while powered or just booted, and
  what it does to a drive that kept its supply.
- **Open, small**, from the bench (2026-12-30): a device that answers from another state than OP leads to a set-up,
  but neither a condition nor the log names it. One start of about ten failed with "discovering the ring: timeout:
  PDU"; the next one worked.
- **To know**, about a set-up: a device without process data, such as a coupler alone, is not missed when it goes. Where
  undeclared devices are allowed they have to be back too. After an exchange by the same model the description
  still shows the identities of the start. An iX7NH replaced by one with other stored settings fails its first
  set-up, restarts and succeeds at a later one, by the code.
- **To know**: a panic in a driver's start-up during a set-up ends the server's process once the cycle notices, so
  that Docker starts it again. Before, the server would have gone on without ever having its ring back.
- **Not verified on the rig**: the working-counter check. On the bench (EK1100, EL9410, EL2008, 2026-12-29)
  the draft counted every exchange as failed from the moment the EL2008 dropped off, rejected all 79
  commands after it. A coupler without process data that goes silent adds nothing to the counter; the
  terminals behind it show it.
- **Open, small**: `what_proc_tells_of_a_thread_...` (`ethercat-realtime/src/runtime/priority.rs`) fails in 2 to 5
  of 60 runs: it looks through `/proc` once, where the start's own check looks again.
- **Open, small**: three tests still depend on real time or on a thread's speed and can fail on a loaded PC:
  `ethercat-frontend/tests/abstraction.rs` (`when_one_part_is_rejected_...`) and two in
  `ethercat-machine-file/tests/runtime.rs` with upper bounds on real time. The tests of the cycle's times no
  longer do. At a load of 77, on 2026-12-30, four tests of the light lift (`polymx-machine/tests/machine.rs`) and
  `a_client_s_hello_...` (`ethercat-grpc/tests/serve.rs`) failed too, the lift's on commands refused with `ServerLate`.
- **To know**, the feature `simulated-ring`: it is not additive. With it on, every family and every sensor
  model must offer a simulated device or the build fails, and a machine's crate has to pass the feature on to
  its device crates.
- **Not verified**: a start of the real ring with more devices than the default of 16, on the bench. The
  number is the machine's to state (`EthercrabBus::<64>::with_max_devices(..)`): the real ring reserves
  about 232 bytes per possible device and group, part of it on the stack of the thread that starts the ring.
  Register access on the real bus is compiled only.

## 9. Parked questions

For after the final review, or until something needs them.

### Axes

- Could an extra driver layer on the axes give them functionality their drives lack, as the drivers did
  themselves before (you, 2026-12-30)? The two cases so far: a move by a distance, which the drivers emulated
  until 2026-12-29, and hold, which the lights' driver emulated until 2026-12-30.
- Going on at the speed of the last change passed, with a count of the changes missed, in place of giving up the
  move, as an option of the machine (you, 2026-12-22). For a machine where one axis giving up a move stops the
  whole machine.
- An axis without a position reference, such as a conveyor. Today it is a linear axis with no stated travel
  that follows a speed; both drivers still want a homed axis first, and the drive's position counter runs
  full.
- A homing chosen per command, for an axis that homes in two stages. `Home` takes no argument today.
- A short process data mapping for a drive, until a machine runs into a limit.
- A unit for speeds that differs from the position's, until a machine needs it.
- A rotary axis (you, 2026-12-30: "Make the rotary code a todo stub"). The interface has it and the start of a
  machine that states one panics. What has to be settled stands at the `todo!()` in
  `ethercat-realtime/src/start/mod.rs`; what was built, for the iX7NH's Modulo function and never run on a drive,
  is `old/rotary-axis.removed.patch`. A drive may also pick the way round by an object of its own (CiA 402's
  positioning option code 0x60F2, seen on no drive).

Not in the draft; listed for you on 2026-12-17, none asked for:

- In the port: a position given anew in every period (paths over several axes, gearing, cams, a gantry); a
  move queued while one runs; a torque limit during a move; a deceleration of its own and jerk; a position
  latched by the drive on an input's edge; setting the reference at runtime; more of the drive's readings
  (following error, warnings, limit switches, temperature).
- Beyond a command: an axis that is not one drive; two encoders on one axis; drive parameters changed at
  runtime; torque in physical units.

### IO-Link and terminals

- IO-Link devices beyond the ILR1040 (you, 2026-12-30).
- A serial device behind a terminal, until one needs a driver.
- The parameters of an IO-Link device on the EL6224. They go by ADS over EtherCAT only, which is out for now
  (you, 2026-12-18).
- With the distributed clocks: terminals that stamp several edges per period (EL1258, EL1259, EL2258).
  `Event`'s values can take a field for an edge's time later. For when it is built: a driver must be able
  to report an edge itself (a pulse within one period leaves the compared value unchanged), and
  `RealtimeConfig::capacities` counts one change per target and period.

### Front end and clients

- The heartbeat system as a whole, and whether another one replaces it, is discussed with colleagues when the
  design is presented; little effort goes into it until then (you, 2026-12-28).
- Behaviours in the front end, as an optional module, until a machine has behaviour that computes; a client
  giving data of a kind the port does not have; a second front end such as ROS 2 (you, 2026-12-23).
- A layer above the port for composition; you set it apart from function blocks on 2026-12-16
  (`composition-layer.md`). Not answered anywhere.
- Three things the port lacks for a layer with a port on both sides (the chat "Ethercat server higher-level
  abstractions", 2026-12-23). Not needed by what was decided; kept in case such a layer returns.

### The realtime part

- Timing below 1 ms, distributed clocks, and two gaps of the draft's thread setup (the TX/RX thread is not
  pinned to a core; nothing holds `/dev/cpu_dma_latency`). They are in `realtime-limits.md`.

**Where the cycle waits, as a setting of the machine** (2026-12-24, not built or measured).
You, as the session "Ethercat server higher-level abstractions" passed it on: "I mostly meant the wait
location as a machine configuration option, some machines may find that potentially useful." The analysis is
that session's, from `cycle/mod.rs`; its numbers are estimates.

- The steps keep their order; only the wait moves. Now: wait, exchange, decode, commands, functions, encode;
  the exchange starts right after the wake-up, so its timing is the most even. With the exchange at the end:
  wait, commands, functions, encode, exchange, decode.
- With the exchange at the end a client's command goes out after 0.5 cycle on average, not 1.5. A function
  block's input to output stays 1 cycle. The exchange's moment then varies with how long commands and
  functions take.
- One setting for the machine, not per client: every client shares the cycle.
- To settle if it is built: a command's outcome would come from the same period's exchange (today
  `Cycle::exchange` reports `Applied` only for a command of an earlier period, checked in the trial); the
  state has to be published after decoding, or clients get the inputs a cycle later than now; commands and
  functions would work with the inputs and the exchange result of the period before, the check that rejects
  commands while the bus is not exchanging included; in the first period the functions run without inputs.
- That session sees nothing that has to change now to keep it possible.

**A separate, later idea of that session, not yours** (2026-12-24): a second exchange in the same cycle, right
after the outputs are encoded. Not built or measured; exchange times on the bench were 30 to 90 µs with the
coupler only.

- Why: almost all of the latency is the wait between encoding and the next exchange, not the exchange.
- Its estimate, without the terminals' own delays, input to output through a function block / client command
  to output on average: now 1 cycle / 1.5 cycles; with a second exchange about 0.1 to 0.2 ms / 0.5 cycle.
- A shorter cycle needs no design change and keeps the output timing even: the first thing to try.
- Weighed and found to give less: send and receive as separate functions (no latency gain); several cycles
  in flight (only where an exchange takes longer than the cycle, and EtherCrab's `tx_rx` holds the group's
  lock for the whole exchange).
- To settle if it is built: a command's outcome would come from the second exchange; what a failure of only
  the second exchange means; whether the inputs it brings back are decoded; output timing that varies with
  how long commands and functions take; with distributed clocks, a drive that acts on SYNC gains only when
  the second exchange arrives before the pulse. Function blocks would not change.

### Hardware and simulation

- More, and more exotic, hardware. Other drives were checked against the interface from their manuals:
  `other-drives-against-the-interface.notes.md`. Not answered anywhere.
- Simulation beyond the devices (parked 2026-12-15).
- Planned for the Gazebo work: a simulated device has a second face, for what is wired to it (pins, a
  measured distance, a drive's shaft). A model of the whole machine connects to those faces and replaces no
  device ("Could the simulated devices supply a hardware interface instead so that it wouldn't have to be
  replaced?"). Today's per-device methods that tests use to set inputs are its seed.
