# Server architecture: the parts that are not settled

What `server-architecture.md` leaves out because it is not final. What is built is in the code and is reviewed
with the final design; how it came about is in `device-support-growth.rounds.md` (the records that stood here
until 2026-12-28 are there under "Moved from `server-architecture.unsettled.md`") and in `design-history.md`.
Versions of this file before 2026-12-22 are `old/server-architecture.unsettled.2026-12-22.md` and
`old/server-architecture.unsettled.2026-12-22b.md`.

Status words:

- **Open**: needs your decision.
- **For your review**: chosen while building, or a provisional name or value.
- **Decided, not built.**
- **Not verified**: taken from a manual or the simulated device, never seen on hardware.
- **Postponed**: by you, until something needs it.

Paths without a folder in front are relative to `split-architecture.draft/crates/`.

Proposals for the open points that need no hardware: `open-points.proposals.md` and
`first-step-call-map.proposal.md` (2026-12-28, not decided).

**Not yet in `server-architecture.md`**, though built in the trial: the debug panel, display groups, what an
abstraction is made of and PolyMX's light lift, the function block type `collision_protection`, an axis's
`features` in the machine file, a safety block's states as a list, the feature `simulated-ring`.

## 1. The machine file

- **For your review**: a number is rounded and a measurement is not, so an axis's position, speed and move end
  read as decimals. A reversed scale does not turn a homing method's sides, which stay the drive's.
- **For your review**: a fallback block's `axes` takes only `"stop"`, and one toggle of its heartbeat revives
  it at once. One heartbeat per fallback block "will be discussed when the design is presented" (you,
  2026-12-24).
- **For your review**: `move_profile`'s change signals start at 0, and a change whose speed is still 0 fits no
  move.
- **Open**: PolyMX's stretch for `SledFlipperProtection`, the sled partly under the flipper from 506 000 to
  1 204 000 um, is provisional (`polymx-machine/src/lib.rs`, `SLED_PARTLY_UNDER_FLIPPER_UM`).
- **Open**: 49 of PolyMX's 152 targets have no display group, since its file states none for them: `Sled`,
  the distance sensors, the safety blocks, the signals of function blocks.
- **Open**: the ECOMODUL's per-axis tables still hold the increments per revolution, the inputs and the rated
  current. They could be keys of the axis's signal, as the stop-detection keys are.
- **Open**: where in a machine's release its drawing lies. Decided (you, 2026-12-28): it is a file of the
  release, beside the machine file, and the gRPC interface gets no call for it. PolyMX's is
  `polymx-machine/polymx-schematic.svg`.
- **Not built**: a scale on a virtual signal; a conversion other than a scale, such as a calibration table.
- **Not verified**: all of it on a drive or the real bus, the lights under a reversed scale included;
  `--interface` is only compiled.
- **Idea, not worked out** (you, 2026-12-23): a description of the machine generated into a file, by a git
  hook, so that a client's author knows the whole machine without connecting to it; behaviour that the
  interface does not show would be in the same place, and so would the general hardware setup: "sometimes
  clients need to know about the hardware to know how to implement a function". Decided on 2026-12-24: such
  facts are not keys of the machine file, which ships to the customer; they go in a documentation file in the
  directory where the generated interface specification lands. Hardware facts you gave, to go into that file
  when it exists:
  - the laser scanner is wired to the sled drive's encoder output;
  - the flipper is at the end of the sled's travel;
  - the two light lifts are at the sides of the sled at the start of its travel and move the bar lights beside
    the plate up and down, to rake the light across the plate's face and to adjust for the plate's thickness;
  - the top lights are the same bar lights, about a metre above the lift and aimed at the middle of the plate;
  - the sled's carriage is about 70 cm long, and the lowered flipper lies straight on the middle of the
    carriage when the sled is at the end of its travel;
  - the barcode laser is slightly behind the flipper's joint;
  - the operator panel and the electrical cabinet are at one side of the sled's rail; the drawing is seen
    from that side, with the start of the travel at the right.

## 2. The device interface

- **Open**: whether a target's description should carry its driver's table of what a fault code means
  (`Binder::fault_codes`). It does today; 0.0.5's severity per row is not taken over.

## 3. Axes

### Open

- Nothing holds a followed axis within its travel, and a followed speed or torque is checked against no limit
  of the machine file. PolyMX's three axes offer moves only (`features`), so it has no such axis; the gap is
  there for a machine that offers the feature. The one backstop is the drive's software position limits, and
  whether a drive keeps to them in its torque mode is not known.
- An axis follows the last speed for good when nothing gives a next one. A fallback block stops it when the
  clients go quiet; nothing else supervises the giver.
- No torque limit is declared by the iX7NH driver, and none reaches the drive as a backstop.
- An axis whose travel is not stated gets no software limit written. Whether the drive's stored one has to
  be switched off is not looked up.
- A drive that picks the way round by an object of its own (CiA 402's positioning option code 0x60F2, from
  the standard, seen on no drive) needs the direction itself. Today the cycle makes the way round into the
  position the drive counts to, and no driver can ask for the direction.
- A move that replaces a move on a rotary axis has no direction.
- Turning at a speed on a rotary axis: the manual says the iX7NH's modulo holds in profile position mode
  only.
- A guard that limits positions has to know `MoveBy` too, or get the position a move ends at from the cycle.

### For your review

- An axis's move settings start at the highest the machine states, so a first move from the debug panel runs
  at the maximum (PolyMX's sled: 0.0.5's `speed_max_uu` and `accel_max_uu`). Proposal 14 of
  `open-points.proposals.md`.
- The names of an axis's parts, 0 for no fault code, and the torque's unit text.
- The names `MoveRates`, `Config::limit_as` and `move_profile`'s signal names.
- A function block that reads a part right after another gave a move still sees the old value; reading the
  axis itself shows the new one.
- A speed change the axis cannot follow leaves it idle with the block's `failed` raised, not in a fault.

### Where the two drivers differ through the interface

- Conditions one cannot tell: the ECOMODUL has no `safe_torque_off`. The iX7NH's own: `halt_unconfirmed`.
- A reason of one drive: the iX7NH's `modulo_inactive`.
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
  cycle, a move replacing a move (on the lights' drive 0.0.5 never used it), `features`.
- The sled drive's encoder output, to which the laser scanner is wired ("it is very important", you,
  2026-12-23): that the software reset makes a saved value active, and what the drive's side of the ring does
  meanwhile. A changed modulo setting goes the same way.
- ECOMODUL: the process data mapping with the speed and the ramps of a move; a new setpoint with Change Set
  Immediately during a move; the ramps in mode 3; the status bits and quick stop in mode 4; a change of mode
  at standstill; an unpowered axis given speed 0 in the process data.
- iX7NH: what it does on a disable in motion; the modulo function; a homing acceleration written to 0x609A;
  the simulated drive's behaviour in the cyclic velocity and torque modes.
- Which names belong to the home switch methods 8, 9, 12 and 13, and to 24, 25, 28 and 29 without the index
  pulse. Neither drive manual tells them apart; the draft places them by the pattern of 7, 10, 11 and 14. The
  start refuses them (`refuse_unverified` in `ethercat-devices-axis/src/cia402.rs`) until a drive has shown
  where its reference is.
- Failed homing: whether the drive clears its homing error when the next run starts. The iX7NH driver waits up
  to a second for that; the ECOMODUL driver takes an error left from the last run as a new one.
- iX7NH: that Fault Reaction Active is rightly counted as a fault. No test states it.
- Which iX7NH start-up write the drive refuses: the sync mode on 0x1C32:01 or on 0x1C33:01. The rig's log of
  0.0.5 (read 2026-12-22) has one abort per start, where only those two writes go unlogged, and no refusal of
  the homing speeds.

### Not built

- The PolyMX front end sending `Enable`.
- Move settings on PolyMX's light lift itself.

### Postponed

- Going on at the speed of the last change passed, with a count of the changes missed, in place of giving up the
  move, as an option of the machine (you, 2026-12-22). For a machine where one axis giving up a move stops the
  whole machine.
- An axis without a position reference, such as a conveyor. Today it is a linear axis with no stated travel
  that follows a speed; both drivers still want a homed axis first, and the drive's position counter runs
  full.
- A homing chosen per command, for an axis that homes in two stages. `Home` takes no argument today.
- A short process data mapping for a drive, until a machine runs into a limit.
- A unit for speeds that differs from the position's, until a machine needs it.

### Not in the draft

Listed for you on 2026-12-17, none asked for:

- In the port: a position given anew in every period (paths over several axes, gearing, cams, a gantry); a
  move queued while one runs; a torque limit during a move; a deceleration of its own and jerk; a position
  latched by the drive on an input's edge; setting the reference at runtime; more of the drive's readings
  (following error, warnings, limit switches, temperature).
- Beyond a command: an axis that is not one drive; two encoders on one axis; drive parameters changed at
  runtime; torque in physical units.

## 4. IO-Link and measurements

- **Open**: whether an out-of-range reading keeps its direction. Today it reads as no measurement.
- **Open**: which IO-Link devices are expected beyond the ILR1040.
- **Not verified**: anything but the six-octet input mapping on a master; that the ILR1040's process data has
  the shape of the smart sensor profile's 48-bit layout (its description file was not found).
- **Not built**: a device's parameters and events on the EL6224.
  - Parameters go by ADS over EtherCAT only, which is out for now (you, 2026-12-18).
  - Events: the master sets Device Diag (0xF101:0D) when a new message is in its diagnosis history (0x10F3).
    The bit is in a TxPDO the draft does not assign. A message is read by SDO and acknowledged by an SDO
    write to 0x10F3:03, which a driver can do.
  - What stops a decoder: three sources give three message lengths, and where the event code sits is not
    documented. One message read from the rig's terminal would settle it.
- **Postponed**: a serial device behind a terminal, until one needs a driver.

## 5. The port

- **Open**: what a full events queue triggers beyond a dropped change being counted. You, 2026-12-23: the
  fallback "will have to be designed later"; the front end's design assumes the realtime part handles a full
  events queue on its own.
- **Not tested**: the mailbox's SDO write below the gRPC crate.
- **Postponed** (2026-12-22): a virtual signal that holds a measurement. A measurement that clients write
  also needs a new kind of target.
- **Postponed with the distributed clocks**: terminals that stamp several edges per period (EL1258, EL1259,
  EL2258). `Event`'s values can take a field for an edge's time later. For when it is built: a driver must be
  able to report an edge itself (a pulse within one period leaves the compared value unchanged), and
  `RealtimeConfig::capacities` counts one change per target and period.

## 6. Front end and clients

The design run's log is `frontend.md`.

- **Decided, not built**: the two steps of the switch. The first stays minimal, as it is replaced later; no
  function block for a client that goes quiet is added there (you, 2026-12-23).
- **Open**: where each of 0.0.5's 47 gRPC calls goes in the first step: on the handle, in the PolyMX layer, or
  dropped. Its fault and stop histories have no counterpart below the port.
- **Open**: the Python client for the new gRPC interface.
- **Decided** (you, 2026-12-28): access to a production machine is settled by the address the server
  listens on, every address in development and the local one with SSH in production, set by the release
  process; the interface gets no login and the panel no watch-only mode.
- **Open**: how clients are supervised in the end (heartbeats). The fallback block and the settled document's
  section 6 work with what exists (you, 2026-12-23).
- **Open**: how a front end is stopped, and what `main` does when it ends.
- **Open**: an SDO read for a client that does not block a thread.
- **Open**: three things the port lacks for a layer with a port on both sides (the chat "Ethercat server
  higher-level abstractions", 2026-12-23). Not needed by what was decided; kept in case such a layer returns.
- **Decided, being built** (you, 2026-12-28): a function block's name is the display group of its signals and
  `group` is also a key of a device; a refusal carries its block's name over gRPC; a rejection says which
  command of a group it is for; a line in the log when the port dropped changes; `--describe` as a separate
  feature of the server; register reads and writes through the mailbox for debug access, without the
  EEPROM's registers; the generic Python client, without a heartbeat helper.
- **Decided** (you, 2026-12-28): the heartbeat system as a whole, and whether another one replaces it, is
  discussed with colleagues when the design is presented; little effort goes into it until then.
- **For your review**: the interface version's value (`ethercat-grpc/proto/INTERFACE_VERSION`), the gRPC
  crate's public names, the display group names "Light lift" and "Ring and cycle", and the proto's zero value
  for a safety block's state being the safety logic's own "undefined".
- **For your review**, `collision_protection`: a disabled axis counts as "position not known", so PolyMX's
  flipper cannot be lowered while the sled's power stage is off; the bypass is not in the fallback block, so
  it stays on when clients go quiet; a refusal names neither the confirming input nor the bypass.
- **Limits of `serve`'s end**: a peer that stopped answering keeps its connection until the keepalive closes
  it; a call that needs longer than two seconds gets no answer.
- **Not measured**: a follower that does not read is ended only after the connection's own buffer is full, a
  few thousand small readings with default window sizes, and gRPC's buffering hides it from the pump until
  then; a client over a network through a switch, also with the network congested.
- **Postponed** (you, 2026-12-23): behaviours in the front end, as an optional module, until a machine has
  behaviour that computes; a client giving data of a kind the port does not have; a machine's own calls beside
  the generic interface; a second front end such as ROS 2.

## 7. The debug interface

- **Open**: a watch-only lock. A click on a travel bar or on an output in the drawing acts at once, so a
  stray click on a real machine switches a valve or starts a move. Offered, not answered.
- **Open**: `Esc` both clears the filter and closes the widget beside the view; on a narrow screen that widget
  sits under the whole view.
- **Open**: the rest of your usability points ("some more I forgot right now", 2026-12-28).
- **Not built**: login or encryption, trends over time, several commands in one group from the page, a
  direction for a rotary move, telling a single stale reading (you: "a lot of code to write for little gain").
- **Not verified**: any browser but Chromium. The page's behaviour has no automated test.
- **To know**: someone at `polymx-server --sim` needs `SledFlipperProtection.bypass` on before the sled
  moves, since nothing in the simulated ring connects the flipper's valve to its sensor.

## 8. The realtime part

- **Open, found on the bench** (2026-12-28, by the session "Ethercat server higher-level abstractions", EK1100
  and EL2008): after a cable was out and back in, the ring never exchanges again until the server is
  restarted. The draft runs EtherCrab's io_uring loop, which waits for a frame without a time limit, so one
  lost frame is enough by the code. Its plain loop recovered within half a second in that session's copy;
  the two loops' timing is not compared. **For your decision with it**: after a recovery an output takes
  its last commanded level again without a new command.
- **Open, found on the bench** (same session): a device whose output watchdog expired, after the server was
  paused for 300 ms, stays in OP, so nothing but the overruns shows that its outputs were off for a while.
- **For your review**, the cycle's times (built 2026-12-28): the names `bus.cycle_time`, `bus.cycle_longest`,
  `bus.wake_late_longest` and `bus.exchange_longest`; the whole cycle's time is told one period late, since a
  period ends after its state is published; the log line for missed deadlines carries the last second's
  longest times, not the one period's own, and no timestamp.
- **To know**, the feature `simulated-ring`: it is not additive. With it on, every family and every sensor
  model must offer a simulated device or the build fails, and a machine's crate has to pass the feature on to
  its device crates. **Found, low**: `run` binds the address before it refuses `--sim`, so a taken address
  hides the real reason.
- **Planned for the Gazebo work**: a simulated device has a second face, for what is wired to it (pins, a
  measured distance, a drive's shaft). A model of the whole machine connects to those faces and replaces no
  device ("Could the simulated devices supply a hardware interface instead so that it wouldn't have to be
  replaced?"). Today's per-device methods that tests use to set inputs are its seed.
- **Not verified**: a start of the real ring with more devices than the default of 16, on the bench. The
  number is the machine's to state (`EthercrabBus::<64>::with_max_devices(..)`): the real ring reserves
  about 232 bytes per possible device and group, part of it on the stack of the thread that starts the ring.
- **Postponed**: timing below 1 ms, distributed clocks, and two gaps of the draft's thread setup (the TX/RX
  thread is not pinned to a core; nothing holds `/dev/cpu_dma_latency`). They are in `realtime-limits.md`.

**Postponed option, not built or measured** (2026-12-24): where the cycle waits, as a setting of the machine.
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

## 9. Larger questions

From the review sheet (`old/split-design-discussion.md`), not answered anywhere:

- A layer above the port for composition; you set it apart from function blocks on 2026-12-16
  (`composition-layer.md`).
- More, and more exotic, hardware. Other drives were checked against the interface from their manuals:
  `other-drives-against-the-interface.notes.md`.
- Simulation beyond the devices (parked 2026-12-15).
