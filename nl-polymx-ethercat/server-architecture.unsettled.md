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

- **Open**: the machine file has no key for what a machine states about an axis (limits, homing, position
  window), so a machine states them in code. Where it reads the numbers from follows from how the front end
  gets its part of the file (section 6).

## 2. The device interface

- **Open**: whether a target's description should carry its driver's table of what a fault code means
  (`Binder::fault_codes`). It does today; 0.0.5's severity per row is not taken over.
- **Postponed**: where the two guard functions live (`ethercat_realtime::functions`), until the generic
  shared front-end crate exists (you, 2026-12-22).

## 3. Axes

### Open

- A move whose speed changes come faster than the drive takes them. The iX7NH gives the move up (the axis
  reads `Error`, with one of its four `profile_…` conditions); the ECOMODUL makes the change late. Which of
  the two holds for every drive?
- Where the two drivers still behave differently in the same situation, found while their code was merged
  on 2026-12-22 (three others were made the same that day):
  - A failed homing run: the ECOMODUL raises `homing_failed`; the iX7NH never reads the drive's homing error
    and stays "homing" until a stop.
  - The iX7NH sends the fault reset also while the drive is still reacting to the fault; the ECOMODUL only
    once it is in fault.
  - A fault whose code is 0 reads as code 0 on the iX7NH and as no code on the ECOMODUL.
  - Travel limits with the same lower and upper value: the iX7NH takes them, the ECOMODUL refuses them.
  - During a failed exchange the iX7NH takes only a stop, the ECOMODUL every command.
  - The iX7NH's hold wants a homed axis, the ECOMODUL's does not.
- An axis whose machine lists its commands without `Enable` can never be switched on, and the start does not
  say so; without `Disable` or `ResetFault` those are lost the same way. Only a stop needs no listing.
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

- Conditions one cannot tell: the iX7NH has no `homing_failed`, the ECOMODUL no `safe_torque_off`. The
  iX7NH's own: `halt_unconfirmed` and the `profile_…` four.
- A reason of one drive: the iX7NH's `modulo_inactive`.
- Readings: the ECOMODUL gives no torque and no safe-torque-off state.
- Where the reference is stated as kept, a fault takes it at once on the iX7NH and at the reset on the
  ECOMODUL.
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
  pulse. Neither drive manual tells them apart; the draft places them by the pattern of 7, 10, 11 and 14.
  Check the reference on the drive before a machine uses one.
- iX7NH: that Fault Reaction Active is rightly counted as a fault. No test states it.
- Which iX7NH start-up write the drive refuses: the sync mode on 0x1C32:01 or on 0x1C33:01. The rig's log of
  0.0.5 (read 2026-12-22) has one abort per start, where only those two writes go unlogged, and no refusal of
  the homing speeds.

### Not built

- The PolyMX front end sending `Enable`. The draft has no front end.

### Postponed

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

- **Open**: what "applied" means. Today: carried by an exchange the devices acknowledged. It says nothing
  about the target's level after the function blocks ran. The settled document's section 4 says otherwise: that
  the outcome is published in the cycle that took the command. The draft does that for a virtual signal only,
  and answers for a device's target one cycle later. The section, its picture and section 9 follow the choice.
- **Not built**: limits on a virtual signal, and a virtual signal that holds a measurement. The settled document
  has both; the draft takes an on/off value and an `i32`, without limits.
- **Open**: what a full events queue triggers beyond a dropped change being counted.
- **Decided, not built** (2026-12-21): a server started with a debug flag gives clients SDO read and write;
  without it, none. The draft's port has `sdo_read` only and no flag.

## 6. Front end and clients

Nothing of a front end is built in the trial.

- **Open**: a front end's interface beyond "takes the port": how it is stopped, what `main` does when it
  ends.
- **Open**: a full command queue. Your direction of 2026-12-17: a client gets more latency, not a rejection.
  The port never waits, so the waiting is the front end's. Still to decide: the bound on that waiting, and
  what happens to a command whose client stopped waiting.
- **Open**: whether 0.0.5's gRPC interface can stay as a front end.
- **Open**, with the front end's decisions (you, 2026-12-22): how the front end gets what it needs of the machine file. Your leaning of 2026-12-17: `main` reads
  the file and hands each part a typed configuration of its own. `Signal::group` and `Signal::kind` would then
  leave the realtime part (`ethercat-realtime/src/start/bind.rs`).
- **Carried over**: the prototype's gRPC part (`~/Cboost/nl-cboost-ethercat-lib/crates/ethercat-grpc`), without
  its holder tracking.

## 7. Failures

**Carried over** from the proposal's *Failure handling*, held guards and holders removed.

| Failure | Realtime part | Front end and client |
|---|---|---|
| The front end stalls | Keeps cycling; function blocks keep running; state is overwritten, changes are dropped and counted; while the events queue has no room for every outcome no command is taken | Catches up on the outcomes, none of which was lost |
| The front end ends | Keeps cycling until `main` stops it | `main` decides whether the process exits |
| More commands than the queue holds | Unaffected | Open, see section 6 |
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
