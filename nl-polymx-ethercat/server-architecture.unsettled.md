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

Paths without a folder in front are relative to `function-blocks.draft/crates/`.

## 1. The machine file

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
- Whether anything is wired to the sled drive's encoder output. The PolyMX machine states 0.0.5's value for
  it.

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
- **Open**: what a full events queue triggers beyond a dropped change being counted. The front end's
  design leans on it (`frontend.md`, open question 2): you expect it to be a fault that triggers the machine
  protection fallback (2026-12-23); nothing does that today.
- **Decided, not built** (2026-12-21): a server started with a debug flag gives clients SDO read and write;
  without it, none. The draft's port has `sdo_read` only and no flag.

## 6. Front end and clients

Two generic crates (you, 2026-12-22): one with what every front end needs, and later one with utilities for
making a gRPC server. Neither knows a machine.

**Not accepted** (you, 2026-12-23): `SharedPort` in the trial's `ethercat-frontend`. It gives every client the
whole state and every change, and a client is to get only the messages it needs. It stays in the trial until its
replacement is decided.

**Proposed** (Claude, 2026-12-23; not decided). The pump gives each client the answers and values that client
asked for and nothing else; a transport only carries them.

```rust
// Provisional names; the two transports stand for crates that do not exist.
let (port, cycle) = ethercat_realtime::start(config, bus, realtime)?;
let pump = Pump::start(port, limits)?;                    // the port's one reader, a thread
let panel = grpc_transport::serve(pump.clients(), tcp_listener);
let vision = shared_memory_transport::serve(pump.clients(), region);
```

- **The pump thread** is the port's one reader. That much is the split proposal's pump; that one gave the whole
  state to every handler, and requests per client are new.
- **A client** stands for one connection. Its requests:
  - the description, which is fixed, and so given without the pump;
  - a command, or several together;
  - one reading of named targets or of the bus's state;
  - the changes of named targets from now on;
  - the readings of named targets, or the bus's state, every so many cycles;
  - the end of either.
- **Its messages** wait in a bounded queue of its own: the outcome of its own command, a change or a reading it
  asked for, that changes may be missing, and the end of the realtime part.
- **A command is submitted by the client's own thread**, behind a lock the clients share, so it waits for no
  pump. The cycle thread never takes that lock. Through the pump a command would wait up to one period longer.
- **Following a target starts with its present reading.** A client that waits for a level already there gets it
  at once, and no change can fall between a read and the start.
- **A change** is what the port reports as one (`Value::changed`). A target that reports none, such as an analog
  input, is refused for following; its readings are asked for at an interval.
- **Readings at an interval:** a newer reading replaces an unread one of the same target, so a slow client gets
  the latest and nothing is counted.
- **A client that does not empty its queue** loses changes, and is told that some are missing; no other client
  is affected. Changes the port itself dropped have no target, so every client that follows changes is told.
- **An outcome always has its place**: a client has a highest number of commands without an outcome, and one
  more is refused at once.
- **A full command queue**: commands wait in the order given, for at most a time the machine configures; one that
  found no room by then is dropped and its client told. No command goes ahead of another (you, 2026-12-23).
- **A client whose connection ends**: every command it gave is still carried out (you, 2026-12-23: a client
  can be a script that gives one command and disconnects at once). At the end of the realtime part a waiting client is told that whether its command took effect is
  not known.
- **A transport** carries those requests and messages over its medium: gRPC over a socket, shared memory. It is
  a crate of its own, and several run at once on the one pump.
- **No async runtime in the generic crate.** A transport brings its own way of being woken when a message is
  queued for one of its clients. A gRPC transport uses its runtime for that, a shared memory transport a thread.
- **The layer above the port** is the realtime port's one reader and gives a port of the same shape, which the
  pump reads (`composition-layer.md`). The pump is the same with or without it. The layer is not designed.

- **Decided** (you, 2026-12-23): following a target is enough for a client that waits for a signal; one that
  needs a fast reaction to a condition gets it as a virtual signal. The front end is the pump with its
  transports, and another protocol is another transport (in the settled document's terms).
- **Open**, in a design run you asked for on 2026-12-23: the front end as a whole, and with it the layer for a
  machine's fast behaviour that is not realtime (*What belongs where* in the settled document). Your view of
  the layer as a port on both sides: "sounds like it would be too restrictive, but that is my gut feeling. It
  would probably also cause delays because of the extra queues, I'm thinking of maybe something like a trait
  instead." The pump is not built before that run.
- **Open**: three things the port lacks for a layer that gives a port of the same shape (found by the chat
  "Ethercat server higher-level abstractions", 2026-12-23, from reading `ethercat-port/src/channels.rs`; not
  judged by you). Each would add to the port; none changes what a front end uses today.
  - The layer cannot pass on how many changes were lost below it: `CycleEnd` counts only its own.
  - A command given to the layer waits up to one period longer: nothing wakes the layer's thread when a command
    is submitted, only when the realtime part publishes.
  - Which commands were submitted together is not visible to the layer: `take_commands` gives a count of all
    that is queued. The layer can only pass on all it took as one, which can be more than the lower queue holds.
- **Open**: how a front end is stopped, and what `main` does when it ends.
- **Open**: an SDO read for a client that does not block a thread. The port's reply is waited for on a thread.
- **Open**: whether 0.0.5's gRPC interface can stay as a front end.
- **Open**, with the front end's decisions (you, 2026-12-22): how the front end gets what it needs of the machine file. Your leaning of 2026-12-17: `main` reads
  the file and hands each part a typed configuration of its own. The signals' groups have left the port and the
  realtime part (2026-12-22): `ethercat_machine_file::Machine` has them for `main`. `Signal::kind` would leave
  as well (`ethercat-realtime/src/start/bind.rs`).
- **Carried over**: the prototype's gRPC part (`~/Cboost/nl-cboost-ethercat-lib/crates/ethercat-grpc`), without
  its holder tracking.

## 7. Failures

**Carried over** from the proposal's *Failure handling*, held guards and holders removed.

| Failure | Realtime part | Front end and client |
|---|---|---|
| The front end stalls | Keeps cycling; function blocks keep running; state is overwritten, changes are dropped and counted; while the events queue has no room for every outcome no command is taken | Catches up on the outcomes, none of which was lost |
| The front end ends | Keeps cycling until `main` stops it | `main` decides whether the process exits |
| More commands than the queue holds | Unaffected | A client waits, then is told that its command was dropped |
| An exchange fails | Function blocks still run; the affected readings are not known | Reads show the age; commands to those devices are rejected |
| A cycle overruns its period | Counted in the bus's state | Visible to clients |
| A panic on the cycle thread | The process exits; the devices' own watchdogs take their outputs to their fallback | The connection drops; a new boot id after the restart |
| The server restarts | Every virtual signal is back at its initial value | A new boot id tells clients so |

**Open**: a stop path from machine protection to the hardware.

## 8. The realtime crate

- **Not verified**: a start of the real ring with more devices than the default of 16, on the bench. The
  number is the machine's to state (`EthercrabBus::<64>::with_max_devices(..)`): the real ring reserves
  about 232 bytes per possible device and group, part of it on the stack of the thread that starts the ring.

**Postponed**: timing below 1 ms, distributed clocks, and two gaps of the draft's thread setup (the TX/RX
thread is not pinned to a core; nothing holds `/dev/cpu_dma_latency`). They are in `realtime-limits.md`.

## 9. Larger questions

From the review sheet (`old/split-design-discussion.md`), not answered anywhere:

- A layer above the port for composition; you set it apart from function blocks on 2026-12-16
  (`composition-layer.md`).
- More, and more exotic, hardware. Other drives were checked against the interface from their manuals:
  `other-drives-against-the-interface.notes.md`.
- Simulation beyond the devices (parked 2026-12-15).
