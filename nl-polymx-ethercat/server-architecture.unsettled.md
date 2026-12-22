# Server architecture: the parts that are not settled

What `server-architecture.md` leaves out because it is not final. Cut down on 2026-12-22 to what is still open,
not reviewed, not built or not verified. The text before that, with the settled items and the weighed
proposals, is `old/server-architecture.unsettled.2026-12-22.md`. What you decided, in your words, is in
`device-support-growth.rounds.md`.

Status words:

- **Open**: needs your decision.
- **Built, not reviewed**: in the trial `function-blocks.draft/`, its tests pass on the simulated ring, and the
  choice was Claude's. A decision of yours it follows from is named with its date.
- **Decided, not built.**
- **Not verified**: taken from a manual or the simulated device, never seen on hardware.
- **Carried over**: from the split proposal or its prototype, not looked at since.

Paths without a folder in front are relative to `function-blocks.draft/crates/`.

## 1. The start

- **Open**: what the start does on a ring that does not match the configuration. **Carried over** and built:
  the ring stays in PRE-OP, the port opens, the description lists the mismatches, every command is rejected.
- **Built, not reviewed** (you, 2026-12-22: it is good as it is; a machine offers it as a command line flag or
  a machine file option, as it wants): `Config::allow_undeclared_devices`
  (`ethercat-realtime/src/start/config.rs`). The ring may then hold devices nothing declares; each stays in
  PRE-OP. A declared position that holds another device, or none, still keeps the whole ring in PRE-OP.
- **Built, not reviewed**: a wrong signal name is reported at the start with every other problem of the
  configuration, not at the call that asks for the handle.

## 2. The machine file

- **Open**: whether the ring's devices are listed in the machine file or in code, with only the wiring in the
  file. Your leaning of 2026-12-16 is the file.
- **Open**: how the front end gets what it needs of the machine file. Your leaning of 2026-12-17: `main` reads
  the file and hands each part a typed configuration of its own. `Signal::group` and `Signal::kind` would then
  leave the realtime part (`ethercat-realtime/src/start/bind.rs`).
- **Open**: the machine file has no key for a limit, so a machine states an axis's travel, speed and
  acceleration in code. Where it reads the numbers from follows from the point above.
- **Built, not reviewed**: `active_low` is a key of the machine-file utility, which attaches the inversion. It
  holds for outputs too.
- A model's constants in its driver were copied from 0.0.5's `server/lib/profiles/`. There are two copies for
  as long as 0.0.5 lasts.

## 3. The device interface

`ethercat-realtime/src/device.rs` (`Factory`, `Device`, `Startup`, `DeviceIo`) and `bus/sim.rs` (`SimDevice`).

- **Open**: the interface as a whole. It is the trial of 2026-12-14, never chosen among the options of
  `device-support-growth.md`. Added since, each **built, not reviewed**:
  - `Device::stated`: once per target before the start touches the bus, the driver gets what the machine
    states (`Stated`: limits, turn, kept reference) and answers which of it it does itself (`Taken`: wraps,
    kept reference, commands). A further fact adds a field to each and no method.
  - `Binder::fault_codes`: an axis's description carries its driver's table of what a fault code means, so a
    front end can explain a code without knowing the driver. 0.0.5's severity per row is not taken over.
    **Open**: whether the description should carry the table.
  - `Binder::period`: a driver counts its timeouts in the machine's period.
- **Built, not reviewed**: `Bus::pdi_len` (you, 2026-12-22: "Change the bus trait to include the PDI
  length."). A bus states how many bytes of process data one exchange carries, and the start refuses a ring
  that needs more. Both rings carry the same number (`PDI_LEN` in `ethercat-realtime/src/bus/mod.rs`), so a
  ring too large for the real one fails on the simulated one; a test can give the simulated ring another
  (`SimHandle::set_pdi_len`). The number is one generous maximum that no machine states (you, 2026-12-22:
  "Set the higher fixed maximum PDI."). The real bus's `MAX_SUBDEVICES` is a fixed number of the same kind,
  not raised.
- SDO for a driver during a period: the path is **accepted** by you (2026-12-22: "The SDO path looks good to
  me, I don't think this would cause any violation of the blocking or allocation rules."), and is in sections
  4 and 5 of `server-architecture.md`. The code is **built, not reviewed**. `DeviceIo::sdo_read` and `sdo_write` never wait; the mailbox thread carries the transfer
  out; `Device::sdo_done` gets the answer in a later period (`ethercat-realtime/src/runtime/device_mail.rs`).
  - One transfer per device at a time, at most `SDO_BYTES` bytes, only to the device's own object
    dictionary. A driver may write.
  - The mailbox thread serves the devices before the front end's requests.
  - Not built: a second half of a driver that runs on the mailbox thread and may block.
  - No driver uses it; one test device does (`ethercat-testkit/tests/device_sdo.rs`).
  - Known limits, accepted by you on 2026-12-18, none covered by a test:
    - Devices that each ask again as soon as they are answered keep the front end's requests unserved.
    - A mailbox thread that has ended leaves every asking device pending, and nobody is told.
    - A full queue is a panic on the cycle thread when asking and a silently dropped answer when answering;
      one transfer per device keeps both from happening.
    - A device that does not answer delays every other transfer by the bus's mailbox timeout.
    - Waking the sleeping mailbox thread is one system call on the cycle thread per transfer asked for.
- **Open**: a serial device behind a terminal. Your decision of 2026-12-17 that a sensor's driver runs in the
  realtime part names IO-Link sensors only.

## 4. Axes

Decided by you on 2026-12-21: the axis interface is opaque. Users do not think about which drive they have,
a driver implements as much of the interface as it can, and two drives with the same capabilities can be
swapped by editing the machine file. Everything below is how the draft does that, on the iX7NH
(`ethercat-devices-drives/src/ix7nh/`) and the ECOMODUL (`ethercat-devices-drives/src/ecomodul/`).

### What the machine states about an axis

**Built, not reviewed**: one call per axis, `Config::configure(axis, AxisSetup { mode, keeps_reference,
commands })`, every field with a default (`ethercat-realtime/src/start/config.rs`). The name `AxisSetup` is
Claude's, because each drive crate has an `AxisConfig` for its table in the machine file. Not in the
description for clients.

- `keeps_reference` (you, 2026-12-18: a machine decision, and the machine may not overrule a drive that
  loses its position by itself):
  - Unstated, the reference goes when the power stage is off, asked for or not. The PolyMX crate states it
    for the lights.
  - A kept reference the driver does not take stops the start. Both built drivers take it.
  - A fault still takes the reference, and so does a homing run that was cut off.
  - iX7NH with a kept reference: nothing that would move the axis is taken before the drive is back in
    Operation Enabled.
- `commands` (you, 2026-12-21: the start refuses a drive that lacks a command the machine uses):
  - A driver answers the kinds of command it takes, once. The cycle keeps one list per axis and rejects
    every other command before it reaches the driver, with `Reason::NoSuchCommand` on every drive.
  - The list is the machine's where it states one, else the driver's.
  - A stop needs no stating. A move by a distance is there where the driver takes a move to a position.
  - The ECOMODUL takes a torque only on an axis whose `rated_current` is stated.
- `mode`: see *A rotary axis*.

### The power stage

**Built, not reviewed** (you, 2026-12-21: it waits for `Enable`): off from the start, and after a `Disable`, a
fault or a loss of power, until an `Enable`. While it is off or still coming on, the axis reads `Disabled` and
nothing that would move it is taken, `Home` included. A faulted axis answers `Faulted` first. The iX7NH's
`Disable` switches off at once, not braked.

**Not built**: the PolyMX front end sending `Enable`. The draft has no front end.

### Moves

**Built, not reviewed:**

- A move that names no speed or acceleration is made at the highest the machine states. With no highest
  speed stated it is rejected.
- A move by a distance, `AxisCommand::MoveBy`: the cycle makes the move to a position of it, from where the
  axis's last move ends, or from its position after a stop, a homing run, a switch-off or a fault. The cycle
  shows that end as `AxisReading::target`. A driver never gets a `MoveBy`. Both drivers refuse a move during a
  move.
- A move with speed changes, on both drivers. The ECOMODUL sends the same target again at each change's
  speed, with Change Set Immediately.
- Hold and resume, on both drivers, also of a move with speed changes: a resume makes the changes still
  ahead and goes on at the speed of a change the axis braked past. The ECOMODUL's hold is made by the driver
  (a quick stop that keeps the move), since every halt option of the drive switches it off.
- Every iX7NH move needs a homed axis. Homing method 35 takes the present position as the reference without
  a move.
- `Linear::ratio`: the drive's units per so many units, for a gear. Readings are rounded to the nearest.

### A rotary axis

**Built, not reviewed** (you, 2026-12-17: the machine determines the modulo, as an axis mode; 2026-12-21: only
a drive with the capability has one; 2026-12-22: a direction per command, names accepted):

- `AxisMode::Rotary { turn }` (named so by you on 2026-12-22; an axis without limits is a linear one with no
  stated travel). The position reads within one turn; a move by a distance turns that far. A
  move with speed changes is refused.
- `AxisCommand::MoveTo { .., direction: Option<Direction> }`, `Direction::{Shortest, Positive, Negative}` in
  the port. Without a direction the move goes the shorter way. A guard sees the direction. The driver gets the
  move without one: the cycle has made the way round into the position the drive counts to.
- A direction on an axis that is not rotary is rejected, `AxisRefusal::NotRotary`.
- **Open**: a drive that picks the way round by an object of its own (CiA 402's positioning option code
  0x60F2, from the standard, seen on no drive) needs the direction itself. The cycle would then leave it on
  the command for a driver that says so; today no driver can.
- A driver answers whether its drive starts the position over itself (`Taken::wraps`). Where it does not, the
  start reports a problem of the configuration. The ECOMODUL does not.
- The iX7NH does: modulo mode 4 and the turn as modulo factor, stored in the drive. Both take effect at the
  drive's next power-on, so a start that had to change them stops and asks for a power cycle; so does a
  linear axis on a drive with a modulo stored. A move is rejected when the position reads outside one turn.
- Which way round is worked out in the realtime crate (`Rotary` in `ethercat-realtime/src/cycle/convert.rs`).

### A speed or a torque to follow, and function blocks

**Built, not reviewed** (you, 2026-12-17, on feedback loops: "Yes, add all three to the draft"):

- A function block commands an axis: `io.set(axis, command)`, held to the limits and the conversion as a
  client's command, seen by no guard.
- `AxisCommand::Speed` and `AxisCommand::Torque`: followed until the next one, ended by a stop only. A
  conversion converts the speed; a torque stays in 0.1% of rated torque, with `Quantity::Torque` for limits.
- The iX7NH follows them in its cyclic synchronous velocity and torque modes, only once homed. The ECOMODUL
  follows a speed in mode 3 and a torque in mode 4, the torque taken as proportional to current.

### Reasons and conditions

**Built, not reviewed**: one set for every drive in the port, `AxisRefusal` and `axis_condition`
(`ethercat-port/src/types.rs`). `Reason::Device` stays for what one drive alone has. The value names are
Claude's. `power_lost`: the power stage went off without a `Disable` and without a fault, until the next
`Enable`.

### Limits

**Built, not reviewed** (you, 2026-12-17: speed and acceleration caps are the machine's, through the
conversion):

- No driver declares a maximum speed or acceleration of its own, so that a drive's maximum cannot stand in
  for one the machine left out.
- Both drivers refuse the start without a stated highest acceleration: a stop before the first move brakes
  at it. The ECOMODUL checks the stated speed against what the drive takes.
- PolyMX: the sled's limits are 0.0.5's `speed_max_uu` and `accel_max_uu` divided by `uu_per_mm`; the light
  lifts' are 0.0.5's values in increments.
- An iX7NH travel may start below zero.

### Per drive

**Built, not reviewed:**

- iX7NH, what is wired to the drive (you, 2026-12-17: named options, unstated means none wired). Keys of the
  drive's table: `positive_limit`, `negative_limit`, `encoder_output_pulses`.
  - No limit switch stated: startup takes the limit function off every input that has one, inputs 3 to 6
    included.
  - A stated switch the drive refuses stops the start; a limit function that cannot be taken off is logged.
  - No encoder output pulses stated: the drive's stored value is not written. The PolyMX machine states
    0.0.5's value for its sled. **Open**: whether anything is wired to that output.
- iX7NH homing: every method of the manual is accepted. The stopper's torque and hold time are a table
  `stopper` that the stopper methods require and the others refuse.
- iX7NH: a start-up write the drive refuses is logged with its object.
- ECOMODUL: the speed and the ramps of a move travel in the process data. Each axis's RxPDO carries 0x6081,
  0x6083, 0x6084, 0x60FF and 0x6071 beside the three objects it had: the eight objects the manual allows one
  PDO. This replaces the mapping that ran on the bench unit.
- A machine has no say in a drive's mapping. **Postponed** by you on 2026-12-22: a short mapping, until a
  machine runs into a limit.

Left as they are:

- iX7NH: the sync mode is written as free run. The draft's bus has no distributed clocks.
- In a drive's table, in drive units: the iX7NH's position window and homing speeds, the ECOMODUL's homing
  speeds. A machine crate converts them itself.

### Where the two drivers still differ through the interface

- **Open**: a move whose speed changes come faster than the drive takes them. The iX7NH gives the move up (the
  axis reads `Error`, with one of its four `profile_…` conditions); the ECOMODUL makes the change late. Which
  of the two holds for every drive?
- Conditions one cannot tell: the iX7NH has no `homing_failed`, the ECOMODUL no `safe_torque_off`. The
  iX7NH's own: `halt_unconfirmed` and the `profile_…` four.
- A reason of one drive: the iX7NH's `modulo_inactive`.
- Readings: the ECOMODUL gives no torque and no safe-torque-off state.
- Where the reference is stated as kept, a fault takes it at once on the iX7NH and at the reset on the
  ECOMODUL.
- An axis without a conversion is in its drive's own units. Torque is in parts of the motor's rated torque on
  both, so the same number is a different force on another motor.

Expected to differ and not a gap: the drive's table in the machine file, its fault codes, the limits it
declares.

### Not verified

- ECOMODUL: the new process data mapping, on any drive; a new setpoint with Change Set Immediately during a
  move; the ramps in mode 3; the status bits and quick stop in mode 4; a change of mode at standstill; an
  unpowered axis given speed 0 in the process data.
- iX7NH: what it does on a disable in motion; the modulo function, on any drive; the simulated drive's
  behaviour in the cyclic velocity and torque modes.
- Which iX7NH start-up write the drive refuses: the sync mode on 0x1C32:01 or on 0x1C33:01. The rig's log of
  0.0.5 (read 2026-12-22) has one abort per start between the halt option and the encoder output, where only
  those two writes go unlogged. It has no refusal of the homing speeds (0x6099), which 0.0.5 would log; 0.0.5's
  code comment that the drive refuses them is wrong, and the simulated drive takes them since that day.

### Open

- Turning at a speed on a rotary axis: the manual says the iX7NH's modulo holds in profile position mode
  only.
- A guard that limits positions has to know `MoveBy` too, or get the position a move ends at from the cycle.
- Nothing holds a followed axis within its travel: a speed has no end the cycle can check.
- An axis follows the last speed for good when nothing gives a next one: no supervision of the giver.
- No torque limit is declared by the iX7NH driver, and none reaches the drive as a backstop.
- An axis whose travel is not stated gets no software limit written. Whether the drive's stored one has to
  be switched off is not looked up.
- An axis without a position reference, such as a conveyor (you, 2026-12-22: for later). Today it is a linear
  axis with no stated travel that follows a speed; both drivers still want a homed axis first, and the
  drive's position counter runs full.
- One homing configuration for every drive (you, 2026-12-22). Today each drive's table has its own homing
  keys, in drive units. Proposed in the chat, not built.
- A homing chosen per command, for an axis that homes in two stages (you, 2026-12-22: can wait). `Home` takes
  no argument today; a choice later changes that command for whoever builds or matches it.
- Shared code for the two axis drivers: the power stage, hold and resume, speed changes and homing are
  implemented once in each. Both are in one crate since 2026-12-22 (you: "Do the axis merge."), a module
  each; nothing is shared between the two yet.

### Not in the draft

Listed for you on 2026-12-17, none asked for:

- In the port: a position given anew in every period (paths over several axes, gearing, cams, a gantry); a
  move replaced or queued while one runs; a torque limit during a move; a deceleration of its own and jerk; a
  position latched by the drive on an input's edge; setting the reference at runtime; more of the drive's
  readings (following error, warnings, limit switches, temperature).
- Beyond a command: an axis that is not one drive; an axis without a position (a conveyor, a spindle); two
  encoders on one axis; drive parameters changed at runtime; torque in physical units.

## 5. IO-Link, measurements and numbers

**Built, not reviewed** (you, 2026-12-17 and 2026-12-18: the trait in `ethercat-devices-iolink` with the smart
sensor profile's layouts, a sensor model per port, a measurement is a floating point number, quality is a
signal, an event is anything a client is interested in):

- `IoLinkSensor`: a device states its signals (name, kind, unit), each a measurement, a level it sends or a
  level it takes. A machine-file signal on a master names the port and, for a device with several signals,
  the device's signal (`signal = "SSC.1"`).
- The profile's layouts (2nd edition, version 1.2, annex C) are data in `smart_sensor.rs`; `ProfileSensor` is
  a device that follows the profile. Signal names are the profile's item names.
- A substitute value and a value outside the profile's limits read as no measurement. **Open**: whether an
  out-of-range reading keeps its direction.
- The profile's uncertainty flag is a level beside the measurement. The ILR1040's `quality` is a number, 0 to
  3. They are not merged into one kind.
- An integer measurement is its count times ten to the power of the scale octet. A driver never reports a
  value that is not a finite number.
- A device's number is a target of kind `NumberIn`, read by a function block with `config.number_input`.
- A virtual signal holds a level or a number (`i32`, kinds `NumberIn` and `NumberOut`). No limits on a
  number.
- Events: a change of a number is one, a device's and a virtual one's alike. A measurement's change is one
  only when it starts or stops being there. An analog input's counts make none.
- EL6224: a table of what is fitted per port, `sensors = [{ port = 0, sensor = "ILR1040" }]`. It carries any
  process data length, and output process data for a device with a signal it takes. A port out of operation:
  a measurement reads none, a level and a number keep their last reading and go stale, and every wired signal
  of the port has the `out_of_operation` condition.
- The process data length byte: with bit 7 set the count is the octets less one. 0.0.5 reads it one octet
  short (`server/lib/src/drivers/el6224.rs`); the bytes on the bus are the same.
- The analog input kind is in the port and the realtime part; no terminal driver declares one.

**Not verified**: anything but the six-octet input mapping on a master; that the ILR1040's process data has
the shape of the profile's 48-bit layout (its description file was not found).

**Not built**: a device's parameters and events on the EL6224 (you, 2026-12-17; AoE not for now, 2026-12-18).

- Parameters go by ADS over EtherCAT only, so the server cannot read or write them on this master.
- Events: the master sets Device Diag (0xF101:0D) when a new message is in its diagnosis history (0x10F3).
  The bit is in a TxPDO the draft does not assign. A message is read by SDO and acknowledged by an SDO write
  to 0x10F3:03, which a driver can do.
- What stops a decoder: three sources give three message lengths, and where the event code sits is not
  documented. One message read from the rig's terminal would settle it.

**Open**: which IO-Link devices are expected beyond the ILR1040. **Postponed** by you on 2026-12-17: a
conversion for an analog signal or a measurement, such as a calibration curve, until a machine needs one.

## 6. The port

- **Open**: what "applied" means. Built: carried by an exchange the devices acknowledged. It says nothing
  about the target's level after the function blocks ran.
- **Built, not reviewed** (you, 2026-12-22: "one cycle always takes an entire queue instead of a maximum number
  of commands", and refusals within a group "are accepted as part of the design"): a cycle takes every
  command that is queued when its command step starts, and `Commands::submit_all` queues a group all or none
  (`ethercat-port/src/channels.rs`). Claude's choices:
  - No second buffer: the one queue's block write makes a group appear whole, and the cycle takes what is
    queued at that moment.
  - The command queue holds `RealtimeConfig::max_commands_per_period`, which is now the bound on a cycle's
    work. A full command queue is therefore no longer "the cycle fell behind" (your rule of 2026-12-17) but
    "the front end has more than one cycle takes"; it waits a cycle.
  - While the events queue has no room for an outcome of every queued command, the cycle takes none, so a
    group is never split.
  - `max_unprocessed_periods` sizes the events queue only, with one change per reporting target per period.
  **Open**: what a full events queue triggers beyond a dropped change being counted.
- **Decided, not built** (2026-12-21): a server started with a debug flag gives clients SDO read and write;
  without it, none. The draft's port has `sdo_read` only and no flag.

## 7. Front end and clients

Nothing of a front end is built in the trial.

- **Open**: a front end's interface beyond "takes the port": how it is stopped, what `main` does when it
  ends.
- **Open**: a full command queue. Your direction of 2026-12-17: a client gets more latency, not a rejection.
  The port never waits, so the waiting is the front end's. Still to decide: the bound on that waiting, and
  what happens to a command whose client stopped waiting.
- **Open**: whether 0.0.5's gRPC interface can stay as a front end.
- **Carried over**: the prototype's gRPC part (`~/Cboost/nl-cboost-ethercat-lib/crates/ethercat-grpc`), without
  its holder tracking.

## 8. Failures

**Carried over** from the proposal's *Failure handling*, held guards and holders removed. A client that goes
quiet is settled (`server-architecture.md`).

| Failure | Realtime part | Front end and client |
|---|---|---|
| The front end stalls | Keeps cycling; function blocks keep running; state is overwritten, changes are dropped and counted; once every event slot is reserved no further command is taken | Catches up on the outcomes, none of which was lost |
| The front end ends | Keeps cycling until `main` stops it | `main` decides whether the process exits |
| More commands than the queue holds | Unaffected | Open, see section 7 |
| An exchange fails | Function blocks still run; the affected readings are not known | Reads show the age; commands to those devices are rejected |
| The ring does not match | Open, see section 1 | |
| A cycle overruns its period | Counted in the bus's state | Visible to clients |
| A panic on the cycle thread | The process exits; the devices' own watchdogs take their outputs to their fallback | The connection drops; a new boot id after the restart |
| The server restarts | Every virtual signal is back at its initial value | A new boot id tells clients so |

**Open**: a stop path from machine protection to the hardware.

## 9. The realtime crate: layout and size

**Built, not reviewed** (you, 2026-12-22: modules instead of crates, the folder style of 0.0.5, the functions
module public). `ethercat-realtime/src/lib.rs` lists the modules by when their code runs. The module names are
Claude's.

- The two bus implementations use `bus/mod.rs` and nothing else of the crate, bar the real bus's one call to
  `runtime::priority::spawn_realtime`.
- `runtime/priority.rs` holds all of the crate's `unsafe`.
- New code: `Cycle::new` and `MailboxServer::new`.

**Built, not reviewed**, libraries (you, 2026-12-22: `ethercrab-wire`, `thread-priority`, `thiserror`, and
`proptest` "to test behavior instead of specific cases"):

- `thiserror`: the five error types of the port, the realtime crate and the machine-file crate.
- `thread-priority`: the scheduling policy and priority of a thread. One `unsafe` block is left in
  `runtime/priority.rs`, for the memory lock and the core pinning, which that library does not have.
- `ethercrab-wire`: the four process data layouts of the two drive drivers, as structs. The drivers grew by
  about 65 lines for it, and its own documentation calls it experimental. The simulated drives keep their
  own byte handling, so that a wrong layout is not wrong on both sides.
- `proptest`: the conversions' rules that hold for every value, and the command queue's rule.

**Open**: the candidates of 2026-12-21 that are left. Line numbers are code lines without comments, blank
lines and tests, counted that day.

| # | What | Lines | What it takes away |
|---|---|---|---|
| 4 | One record per target in place of the parallel lists in `Core` and `Cycle` | 30 | Nothing |
| 5 | Sequences (`Config::sequence`, `SequenceIo`, `NextCycle`) | 60 | A wait in a function block becomes a counter in `on_cycle`. You asked for them on 2026-12-16. |
| 8 | Conversions as a closed set (`Inverted`, `Linear`) | 60 | A nonlinear axis would change the crate. Not recommended. |

- Candidate 5 also removes why `Io` is an `Rc<RefCell<Core>>`: the 12 `borrow()` sites, the rule that no
  borrow is alive across a function call, and the cycle being built on its own thread.
- Candidate 6, removing SDO for a driver during a period, is off: you accepted the path on 2026-12-22.
- Candidate 7, removing the way round on a rotary axis, is off: you asked for a direction per command on
  2026-12-22, which keeps it in the server.

Looked at and left: a move by a distance in the drivers (rounds every step separately, so repeated moves
drift where the scale is no whole number); the typed handles of `cycle/io.rs`; the limits path; outcomes
after the next exchange.

**Postponed**: timing below 1 ms, distributed clocks, and two gaps of the draft's thread setup (the TX/RX
thread is not pinned to a core; nothing holds `/dev/cpu_dma_latency`). They are in `realtime-limits.md`, by
the session "Ethercat server higher-level abstractions".

## 10. Larger questions

From the review sheet (`old/split-design-discussion.md`), not answered anywhere:

- A layer above the port for composition; you set it apart from function blocks on 2026-12-16
  (`composition-layer.md`).
- More, and more exotic, hardware. Other drives were checked against the interface from their manuals:
  `other-drives-against-the-interface.notes.md`.
- Simulation beyond the devices (parked 2026-12-15).
