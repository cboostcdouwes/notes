# Server architecture: the parts that are not settled

What `server-architecture.md` leaves out because it is not final: what needs your decision, what is decided
and not built, and what was never seen on hardware. What is built counts as settled and is reviewed with the
final design (you, 2026-12-22); it is in `server-architecture.md` and the code. Earlier versions of this file,
with those points, are `old/server-architecture.unsettled.2026-12-22.md` and
`old/server-architecture.unsettled.2026-12-22b.md`. What you decided, in your words, is in
`device-support-growth.rounds.md`.

Status words:

- **Open**: needs your decision.
- **Decided, not built.**
- **Not verified**: taken from a manual or the simulated device, never seen on hardware.
- **Carried over**: from the split proposal or its prototype, not looked at since.
- **Postponed**: by you, until something needs it.

Paths without a folder in front are relative to `split-architecture.draft/crates/`.

## 1. The machine file

- **To work out next** (you, 2026-12-23, after the gRPC draft): an axis's limits and conversions "should come
  from the file", as its setup can; "The function blocks could also come from configuration if the predefined
  ones have a way to create them." The start parameters (realtime settings, the bus's interface, the front
  end's limits) have no file either. PolyMX's file as the trial translates it from 0.0.5's three:
  `polymx-machine.translated.toml`. **Proposed, not decided** (2026-12-24, on "Work out how the configuration
  would get all of the missing parts"): `machine-configuration.proposal.md`; revised after the explanation
  session's check, which found fifteen points. **Accepted on 2026-12-28** ("This proposal is accepted, add it
  to the draft"); `server-architecture.md`, section 12, has the machine file's format. **Decided, not built** (2026-12-24, your answers in its section
  6): limits, unit and scale on the signal; function block types as a list a machine adds to; the command
  line with `clap`, and a `main` that shows the loading steps and the machine's function blocks; `group` to
  the front end as a display group; a direction in the scale; no notes and no virtual signals of their own in
  the file. The fallback function block's four points are answered (its section 7): one heartbeat
  per block for now, to be discussed when the design is presented; it waits for the new interface. A
  calibration table was an example and is not built. **Built in the trial** (2026-12-24, on "Yes, build it with the scale as one conversion";
  by a fork, the workspace run again by Claude: 717 passed, 0 failed, 1 ignored; real-bus check clean): the
  first step of the configuration. The scale is one conversion for every numeric target, in a module of its
  own (`ethercat-realtime/src/conversion/`); `unit`, `scale` and `limits` are keys of a signal, the scale's direction being the sign of its `device`
  (you, 2026-12-24: "Couldn't it just use a negative number?");
  PolyMX's translation writes them and the axis setup, and its lights read in micrometres upwards. **It saved
  no lines**: the conversion code went from 444 to 590 lines without tests, because numbers and measurements
  take a scale now, a scale has a direction, and each part of an axis has a conversion of its own. **Chosen
  while building, for your review**: a number is rounded and a measurement is not, so an axis's position,
  speed and move end read as decimals; a reversed scale does not turn a homing method's sides, which stay the
  drive's. **Not built**: a scale on a virtual signal. **Not verified on a drive**, the lights under a reversed
  scale included.
- **Built in the trial** (2026-12-24, steps 2 to 4 of the configuration, by a fork; the workspace run again by
  Claude: 771 passed, 0 failed, 1 ignored; real-bus check clean):
  - Function block types in the machine file: `[function.<name>]` with `type`; a list `main` builds
    (`FunctionBlockTypes`), with `mutually_exclusive`, `held_guard`, `move_profile` and the new `fallback` from
    the generic code. PolyMX's file names its three interlocks, its sled's move profile and one fallback block
    for twelve outputs and three axes; its code adds no block.
  - Optional tables `[realtime]` and `[clients]`; a signal's `group` as the display group, kept by the front
    end and passed on by the gRPC interface (`display_group`).
  - A crate `ethercat-server` with the arguments (`clap`) and `run`; PolyMX's `main` (`polymx-server`) and a
    tool that writes its machine file from 0.0.5's three (`polymx-translate`). Only `light-lift.offset_um` is
    not carried over.
  - **Changed on 2026-12-28** (you: "These are currently communicated over gRPC, so it should probably not be
    fixed in the ethercat server"): `move_profile` takes only its axis from the file. Its change signals start
    at 0 and are held to the axis's limits when written; a change whose speed is still 0 fits no move.
  - **Built on 2026-12-28** (you: "Yes, move the stop-detection keys onto the axis's signal"; 790 passed, 0
    failed, 1 ignored): how a drive notices the mechanical stop while homing is a key of the axis's signal
    that the driver reads, `stopper` on the iX7NH and `end_stop` on the ECOMODUL; in the drive's table it is
    refused as unknown. Left in the ECOMODUL's per-axis tables, though they could move the same way: the
    increments per revolution, the inputs and the rated current.
  - **Chosen while building, for your review**: a
    fallback's `axes` takes only `"stop"`; a heartbeat toggle revives at once; PolyMX's tests run with a test
    function that toggles the heartbeat, or the fallback would stop them after 200 ms.
  - **Not built**: the machine's own table; nothing needs it. **Fixed the same day** (780 passed, 0 failed, 1 ignored): a fallback
    value is checked at the start against the limits the machine states for its output, in the signal's unit;
    `ethercat_grpc::serve` ends the follows it serves when it is told to end and gives calls under way two
    seconds. **Limits of that fix**: a peer that stopped answering keeps its connection until the keepalive
    closes it; a call that needs longer than the two seconds gets no answer. **Not verified** on a drive or the
    real bus; `--interface` is only compiled.
- **Idea, not worked out** (you, 2026-12-23): a description of the machine generated into a file, by a git hook,
  so that a client's author knows the whole machine without connecting to it; behaviour that the interface does
  not show would be in the same place, and so would the general hardware setup: "sometimes clients need to know
  about the hardware to know how to implement a function". The laser scanner on the sled drive's encoder output
  is such a fact. Decided on 2026-12-24: such facts are not keys of the machine file, which ships to
  the customer; they go in a documentation file in the directory where the generated interface specification
  lands. Hardware facts you gave, to go into that file when it exists: the laser scanner is wired to the sled
  drive's encoder output; the flipper is at the end of the sled's travel; the two light lifts are at the sides
  of the sled at the start of its travel and move the bar lights beside the plate up and down, to rake the
  light across the plate's face and to adjust for the plate's thickness; the top lights are the same bar
  lights, about a metre above the lift and aimed at the middle of the plate; the sled's carriage is about
  70 cm long, and the lowered flipper lies straight on the middle of the carriage when the sled is at the end
  of its travel; the barcode laser is slightly behind the flipper's joint (2026-12-28).
- **Built in the trial** (2026-12-24, on "Spike it, if it seems to work then build it"; spiked in a copy by a
  fork, `axis-split.spike/RESULTS.md`, then carried over by Claude, who ran the trial again: 675 passed, 0
  failed, 1 ignored; real-bus check clean): an axis is a target with parts. The target reads as its state;
  `position`, `speed`, `torque`, `move_end`, `held`, `fault_code` and `safe_torque_off` are read-only parts the
  cycle makes. An axis's conversion is a scale only; the conversion a machine wrote itself is gone, and three
  tests of it. `AxisReading` belongs to the realtime crate. A published reading is 32 bytes where it was 56;
  PolyMX's whole state is 142 targets in 4544 bytes where it was 122 in 6832. **Changed against the first
  idea**: `safe_torque_off` is a part on every axis and not a condition, so that "unknown" is not lost.
  **Provisional**: the parts' names, 0 for no fault code, the torque's unit text. **To know**: a function
  block that reads a part right after another gave a move still sees the old value; reading the axis itself
  shows the new one. **Not verified on a drive.**
- **Reopened** (you, 2026-12-24, the same evening): the complete split of an axis into targets, with one
  target that takes the commands. What changed since it was dropped: a target can be a part of another
  (`part_of`), so no grouping concept is needed; the axis's own target can read as its state, so the command
  target has a reading; `MoveProfile` may leave the port (`speed-settings.spike/`, running). Still true: the
  kinds do not get fewer, and the cycle keeps the whole reading inside. Claude's re-weighing is in the chat
  of that evening.
- **Decided, not built** (you, 2026-12-24): an axis's conversion is a scale only. "I tink I'm willing to give
  up the linkage case entirely, a linkage with multiple axes would need special handling either way." The
  conversion a machine writes itself for an axis (`AxisConversion`, the linkage example of
  `server-architecture.md`, section 11) goes with the complete split; a rotary axis keeps its mode.
- **Built in the trial** (2026-12-24, on your decisions; by a fork, the workspace run again by Claude: 670
  passed, 0 failed, 1 ignored; real-bus check clean): speed and acceleration as the parts `<axis>.move_speed`
  and `<axis>.move_acceleration`, kept by the cycle; moves without a speed of their own; a move during a move
  replacing it in both drivers, held by a property test both run; `MoveProfile` gone from the port, both
  drivers and the gRPC interface; the function block `move_profile`, added for PolyMX's sled; limits on a
  virtual signal that holds a number. **Found and closed** (2026-12-24): when the write of a setting in a "settings and move" group was rejected,
  the move still ran at the old setting. A group now stops at its first rejection (you: "Build the group that
  stops at its first rejection"); nothing is rolled back.
  **Decided** (you, 2026-12-24): a function block's sets are not checked by the guards, "the writer will have to
  know their own rules"; no second, checked call either. **Provisional**: the new names (`MoveRates`, `Config::limit_as`, the block's signal
  names). **Not verified on a drive**: all of it, including the replacement on the lights' drive, which
  0.0.5 never used there.
- **Spiked first** (2026-12-24, `speed-settings.spike/RESULTS.md`, by a fork; its tests run again by
  Claude: 432 passed, 0 failed, 1 ignored): speed and acceleration as two parts of an axis that the cycle
  keeps (`<axis>.move_speed`, `<axis>.move_acceleration`), a move given during a move replacing it in the
  iX7NH driver, and `MoveProfile` gone from the port and that driver in favour of a function block
  `speed_changes` with client-writable signals (you: "The move profile parameters would probably be client
  writable signals"). It works on the simulated drive, in the same period as today. Of 115 iX7NH tests, 109
  pass unchanged. Server code: about 384 lines added, 280 removed. What it leaves open: whether a move keeps
  its own speed fields; an overspeed in a change is found only when the change is due, since a virtual
  signal has no limits; a change the axis cannot follow leaves it Idle with the block's `failed` raised, not
  in Error; a replacement on a rotary axis has no direction; the ECOMODUL is not converted (by reading, it
  can be, the same small change). Not verified on a drive.
- **Dropped** (you, 2026-12-24): a generic system for grouping targets, asked on 2026-12-23 ("I quite like
  the idea of having a smaller set of target types"). Spiked on the ECOMODUL driver
  (`target-groups.spike/RESULTS.md`): it works, and it does not make the kinds fewer. You: "I suppose the
  grouping could be dropped, although it's a shame that these multiple ways of specifying speed and
  acceleration cannot be combined." Done on your word of 2026-12-24:
  - Analog counts are numbers, so the kinds go from nine to seven. An analog input's own rule (its counts move
    every period and are no events) was first kept as a statement of its device and then removed on your word
    ("Yes, remove `moves_every_period` everywhere"): every change of a number is an event. A terminal whose
    counts should not be events can declare a measurement.
  - A target can be a part of another: the description states it (`TargetInfo::part_of`) and the name shows it
    (`<whole>.<part>`). You: "Go for the declared tie in the description with the naming rule." An axis's
    conditions are parts of the axis. A machine names an IO-Link sensor once, by one signal on its port; the
    sensor's further signals and its condition are parts under the sensor's own names. What this took away: a
    machine can no longer name one signal of a sensor itself or leave one out, and the key `signal` of a
    signal's table is gone. For a sensor with several channels the first channel's measurement carries the
    sensor's name and the other channels are its parts; no such sensor is on a machine yet.
  - A safety block is written once in the machine file. Its copy latched at the stop is a part the EK1960's
    driver declares, `<block>.at_stop`, for every block of a device that has a stop trigger (you, 2026-12-24:
    "Yes, build the latched copy as a part"). The key `at_stop` is gone; a machine cannot pick which blocks get
    a copy. Each block keeps its two entries, `state` and `diag`: a shorter way of
    addressing a block was tried and dropped on 2026-12-03 (`safety-function-block-status.md`, "Change after
    the rig run"), and you confirmed on 2026-12-24 that it stays dropped.
  - Commanded speed and torque are not readable (you: "I don't think commanded speed and torque need to be
    readable").
  - **Open**: whether a move keeps its own speed and acceleration (you: with speed and acceleration commanded
    apart, the ones in `MoveTo` and `MoveBy` are "technically redundant"; `MoveProfile` is where that split
    breaks down). Checked on 2026-12-24: a move's speed is fixed when it is taken, and a second move or a
    speed command during a move is refused as busy; an axis has no speed or acceleration target today.
- **Idea that led to it** (you, 2026-12-23): an axis as a collection of targets. A move could be commands given
  together, and an axis-command target could keep the move with speed changes; what stays is that the targets
  of one axis belong together by their names only. You: "Alright, maybe it is not a good idea."

- **Open**: the machine file has no key for an axis's limits and conversion, so a machine states them in code. The
  rest of what it states about an axis can be in the file. Where it reads the numbers from follows from how the front end
  gets its part of the file (section 6).

## 2. The device interface

- **Open**: whether a target's description should carry its driver's table of what a fault code means
  (`Binder::fault_codes`). It does today; 0.0.5's severity per row is not taken over.

## 3. Axes

### Open

- A drive that picks the way round by an object of its own (CiA 402's positioning option code 0x60F2, from
  the standard, seen on no drive) needs the direction itself. Today the cycle makes the way round into the
  position the drive counts to, and no driver can ask for the direction.
- Turning at a speed on a rotary axis: the manual says the iX7NH's modulo holds in profile position mode
  only.
- A guard that limits positions has to know `MoveBy` too, or get the position a move ends at from the cycle.
- Nothing holds a followed axis within its travel: a speed has no end the cycle can check.
- An axis follows the last speed for good when nothing gives a next one: no supervision of the giver.
- No torque limit is declared by the iX7NH driver, and none reaches the drive as a backstop.
- An axis whose travel is not stated gets no software limit written. Whether the drive's stored one has to
  be switched off is not looked up.
- The sled drive's encoder output: the laser scanner is wired to it, "it is very important" (you, 2026-12-23).
  The PolyMX machine states 0.0.5's value for it. When the value in the drive differs, the driver saves the new
  one, tells the drive to restart itself (Software Reset, manual 9.9) and stops the start; the next start finds
  the value in place (built 2026-12-23). **Not verified** on a drive: that the software reset makes the saved
  value active, and what the drive's side of the ring does meanwhile. A changed modulo setting does the same (you, 2026-12-23).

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

- ECOMODUL: the process data mapping with the speed and the ramps of a move, on any drive; a new setpoint
  with Change Set Immediately during a move; the ramps in mode 3; the status bits and quick stop in mode 4; a
  change of mode at standstill; an unpowered axis given speed 0 in the process data.
- iX7NH: what it does on a disable in motion; the modulo function, on any drive; a homing acceleration
  written to 0x609A; the simulated drive's behaviour in the cyclic velocity and torque modes.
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

- The PolyMX front end sending `Enable`. The draft has no front end.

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
  move replaced or queued while one runs; a torque limit during a move; a deceleration of its own and jerk; a
  position latched by the drive on an input's edge; setting the reference at runtime; more of the drive's
  readings (following error, warnings, limit switches, temperature).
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
- **Postponed**: a conversion for an analog signal or a measurement, such as a calibration curve; a serial
  device behind a terminal, until one needs a driver.

## 5. The port

- **Postponed** (2026-12-22): limits on a virtual signal, and a virtual signal that holds a measurement. A
  measurement that clients write also needs a new kind of target.
- **Open**: what a full events queue triggers beyond a dropped change being counted. You, 2026-12-23: the
  fallback "will have to be designed later"; the front end's design assumes the realtime part handles a full
  events queue on its own.
- **Built in the trial** (2026-12-24, decided 2026-12-21): a server started with a debug option gives clients
  SDO read and write; without it, none. The option is the gRPC service's (`ServiceOptions::object_access`);
  the port's mailbox always has read and write. The write has no test of its own below the gRPC crate.
- **Postponed with the distributed clocks**: terminals that stamp several edges per period (EL1258, EL1259,
  EL2258). Prepared on 2026-12-24, proposed by the session "Ethercat server higher-level abstractions" and
  accepted by you: the two values of `Event` are `#[non_exhaustive]` themselves, so a field for an edge's time
  can be added, and `Event::Changed` states that one target can have several changes in one period.
  - For when it is built: a driver must be able to report an edge itself (a pulse within one period leaves
    the compared value unchanged), and `RealtimeConfig::capacities` counts one change per target and period.

## 6. Front end and clients

Decided on 2026-12-23 and in the settled document (*The front end*); the design run's log is `frontend.md`.
`SharedPort` in the trial's `ethercat-frontend` is not what was decided and is to be replaced.

- **Built in the trial** (2026-12-23, to be reviewed with the whole): the pump thread, the client handle and the
  abstractions' trait, in `ethercat-frontend`.
- **Built in the trial** (2026-12-24, to be reviewed with the whole): the new gRPC interface, accepted by you
  ("The gRPC interface is accepted, I'll do a more thorough review during the final design review. Add it to
  the draft."), as the crate `ethercat-grpc`: plain calls, targets by name, the client's version as call
  metadata with 0.0.5's compatibility rule, SDO read and write behind the debug option. A machine's `main`
  binds a TCP address and calls `ethercat_grpc::serve` (you, 2026-12-24: the crate "should probably have a
  utility for starting the server, as that is mostly specific to gRPC"); the utility also serves gRPC
  reflection, as 0.0.5 does, and probes connections so that a client that went away is found. A `main` that
  wants another transport adds `service` to a tonic server of its own. What the interface did not settle and
  how it was built is in `grpc-interface.draft/README.md`, *Settled while building*. **Provisional**: the
  interface version's value (`proto/INTERFACE_VERSION`) and the crate's public names. **Not measured**: a follower that does not read is ended only after
  the connection's own buffer is full, a few thousand small readings with default window sizes.
- **Decided, not built**: the two steps of the switch.
- **Open**: where each of 0.0.5's 47 gRPC calls goes in the first step: on the handle, in the PolyMX layer, or
  dropped. Its fault and stop histories have no counterpart below the port.
- **Open**: the Python client for the new gRPC interface.
- **Built in the trial** (2026-12-28, on "Try making a really nice debug interface that would feel good to use,
  and would be usable on all future machines"; by a fork over about an hour, with a headless browser driving
  it against `polymx-server --sim`; Claude ran the workspace again: 830 passed, 0 failed, 1 ignored): the crate
  `ethercat-debug-panel`, a program of its own that is a normal client of the gRPC interface and serves one
  web page, built from the description alone. It has a list of targets with a widget per kind and parts
  folded to any depth, a view of the ring, a schematic from an SVG file the machine gives (`--schematic`), and
  object access where the server allows it. A level can be set to toggle by itself, which is how a person
  stands in for a client that a fallback block expects. Screenshots: `debug-panel.screenshots/`. PolyMX's
  example schematic is a side view with the lengths its sources give; the script that drew it is kept beside
  the screenshots. **Not built**: login or encryption, trends over time, several commands in one group from
  the page, a direction for a rotary move. **Not verified**: any browser but Chromium; the display of a single
  stale reading.
- **Your decisions on that list** (2026-12-28): point 1, telling a stale reading, is not built ("a lot of code
  to write for little gain"); point 2, a marker for conditions, is doubted ("Isn't the name self
  explanatory?") and waits for what the protection rule's bypass needs; point 3, a safety block's states as a
  list, "could do, if it's not too much extra code"; point 6, display groups, "Do it": a part takes its whole's
  group and the cycle's own targets get one. Point 4 was explained again and is not decided.
- **Built in the trial** (2026-12-28, by a fork; the workspace run again by Claude: 884 passed, 0 failed, 1 ignored): a part takes the
  display group of the nearest whole that states one, to any depth; the cycle's own targets are in a group
  of the front end's (`CYCLE_DISPLAY_GROUP`); an abstraction can state its group (`FrontTarget::display_group`).
  A safety block's states are one list, `BlockState` in the port and an enum in the proto; a number the list
  lacks still reaches a client as that number. **Provisional**: the group names "Light lift" and "Ring and
  cycle"; the proto's zero value is the safety logic's own "undefined". **Left to you**: 49 of PolyMX's 152
  targets have no group, since the file gives none (`Sled`, the distance sensors, the safety blocks, the
  signals of function blocks).
- **What the debug interface found hard in the gRPC interface** (the fork's list, for your decision):
  1. `Follow` tells value changes only, so a reading that goes stale is never told; the panel reads everything
     once a second beside it.
  2. Nothing marks a target as a condition; the panel infers it.
  3. A safety block's states exist only as a comment; the page has its own list of words.
  4. A function block's targets are found by their name's prefix, and a refusal names the block by index.
  5. The bus's targets are found by a prefix the panel derives from one name.
  6. 79 of PolyMX's 147 targets have no display group (axes, sensors, safety blocks).
  7. A device's ring position is only its place in a list, and nothing says whether a device is present or
     running.
  8. A rejected group reports only its first rejection.
  9. A command to an unknown target fails the call, while a reason "unknown target" also exists.
  10. The boot id uses all 64 bits, so a page gets it as text.
  11. The torque's unit is a scale, which reads badly beside a value.
- **Built in the trial** (2026-12-24; the gap was reported by the session "Ethercat server higher-level
  abstractions", and you: "Add bus state for clients as number targets"): the cycle's own targets, which every
  machine has, are `bus.exchange_failed` (as before), `bus.failed_exchanges`, `bus.overruns` and
  `bus.functions_max` (in microseconds; replaced on 2026-12-28, see section 8). They are numbers a client reads and follows like any target, and a
  function block too. A count stops at the largest a number holds. Whether the ring exchanges at all while it
  mismatches the configuration is in the description's `ring_mismatches`, not in a target.
- **Measured by that session** (2026-12-24, bench, 1 ms cycle, virtual signals only): from a gRPC client's
  command to the effect the client sees, about 0.7 ms on average and 1.6 ms at most
  (`split-architecture.draft/crates/polymx-demos/RESULTS.md`, last section). Its binary `client_latency`
  calls `ethercat_grpc::serve`; a change to that function's signature breaks it.
- **Found while building** (2026-12-24): gRPC's own buffering does hide a client that stopped reading from the
  pump, until the connection's window is full; how many readings that is on the rig's settings is not
  measured.
- **Decided** (you, 2026-12-23): the first step stays minimal, as it is replaced later; no function block for a
  client that goes quiet is added there, though 0.0.5's sessions gave that fallback.
- **Open**: how clients are supervised in the end (heartbeats). The settled document's section 6 is an example
  that works with what exists (you, 2026-12-23).
- **Open**: how a front end is stopped, and what `main` does when it ends.
- **Open**: an SDO read for a client that does not block a thread.
- **Open**: how the front end gets what it needs of the machine file (you, 2026-12-17: `main` reads the file
  and hands each part a typed configuration of its own). The signals' groups are no longer in the port;
  `ethercat_machine_file::Machine` has them for `main`.
- **Open**: three things the port lacks for a layer with a port on both sides (the chat "Ethercat server
  higher-level abstractions", 2026-12-23). Not needed by what was decided; kept in case such a layer returns.
- **Not measured**: a client over a network through a switch, also with the network congested.
- **Postponed** (you, 2026-12-23): behaviours in the front end, as an optional module, until a machine has
  behaviour that computes; a client giving data of a kind the port does not have; a machine's own calls beside
  the generic interface; a second front end such as ROS 2.
- **Built in the trial** (2026-12-28, taken out of the postponed items by you; by a fork, the workspace run
  again by Claude: 871 passed, 0 failed, 1 ignored): an abstraction states which targets of the machine it is
  made of (`FrontTarget::made_of`), and the front end describes those as its parts in the description clients
  get. A target that is already a part, or that the machine lacks, stops the front end's start. PolyMX's light
  lift is in its server (`polymx-machine/src/light_lift.rs`): an axis made of `Light1` and `Light2`, with its
  height as a part; the lights stay reachable. The debug interface shows it with the two lights folded under
  it, without a change. **Not built**: move settings on the lift itself; a display group for the lift.
- **Built in the trial** (2026-12-28, on "Make the protection rule a block type with a bypass"): the function
  block type `collision_protection`. It refuses lowering the actuator while the axis stands in a stated
  stretch, moves or is not known; refuses a move of the axis unless an input confirms the actuator is clear;
  and stops an axis that moves without that confirmation. A client-held `<block>.bypass` lifts all three and
  shows as the condition `<axis>.protection_bypassed`, which a function block can now give a target
  (`Config::condition_of`). PolyMX's block `SledFlipperProtection` has the stretch 506 000 to 1 204 000 um,
  **provisional, not confirmed by you**. **To know**: a disabled sled counts as "position not known", so the
  flipper cannot be lowered while the sled's power stage is off; the bypass is not in the fallback block, so
  it stays on when clients go quiet; a person at `polymx-server --sim` needs the bypass before the sled
  moves, since nothing in the simulated ring connects the flipper's valve to its sensor.
- **Not verified**: a start of the real ring with more devices than the default of 16, on the bench. The
  number is the machine's to state (`EthercrabBus::<64>::with_max_devices(..)`): the real ring reserves
  about 232 bytes per possible device and group, part of it on the stack of the thread that starts the ring.

**Postponed**: timing below 1 ms, distributed clocks, and two gaps of the draft's thread setup (the TX/RX
thread is not pinned to a core; nothing holds `/dev/cpu_dma_latency`). They are in `realtime-limits.md`.

**Decided** (you, 2026-12-28: "Yes to all three"); the first two are built:
- **Built on 2026-12-28** (837 passed, 0 failed, 1 ignored): the functions' longest time since the start said
  nothing about now once it had grown. In its place are two measurements in microseconds,
  `bus.functions_time` (the last period) and `bus.functions_longest` (the longest within the last second).
  Neither is an event. The cycle's own targets are five now, so every other target's id moved up by one.
- **Built on 2026-12-28** (843 passed, 0 failed, 1 ignored; the run before it confirmed the previous build's
  837): simulated devices are behind the feature `simulated-ring` and each in a file of its own, so that a
  reviewer of the core can leave them aside ("I want to keep the draft core small"). A server built without
  the feature holds no simulated device and refuses `--sim` with a message. `--sim` gets its ring from the
  file for every machine: a device family says how to simulate each of its models, beside the device
  interface, which is not touched; PolyMX's own ring is gone. A machine can still give `run` a ring of its
  own. Measured: the core is 14612 source lines, with 2931 behind the feature; before, about 200 lines of
  simulated devices sat in core files and nothing was behind a feature. **To know**: the feature is not
  additive: with it on, every family and every sensor model must offer a simulated device or the build fails,
  and a machine's crate has to pass the feature on to its device crates. **Found, low**: `run` binds the
  address before it refuses `--sim`, so a taken address hides the real reason.
- **Planned for the Gazebo work**: a simulated device has a second face, for what is wired to it (pins, a
  measured distance, a drive's shaft). A model of the whole machine connects to those faces and replaces no
  device ("Could the simulated devices supply a hardware interface instead so that it wouldn't have to be
  replaced?"). Today's per-device methods that tests use to set inputs are its seed.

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
