# Review of `split-architecture.draft` (2026-12-29, 09:26 to 11:27)

**Reviewed:** the draft of Notes commit `bb14e7f`, all crates. Line numbers are of that state; paths are under `split-architecture.draft/crates/`. The draft was edited during the review; what that settled is under [Already settled](#already-settled).

**Evidence:** **P** proven by a test or a run on the simulated drives, the bench or a browser. **T** traced in the code, not run. **HW** needs the real drive to know the effect. Points already in `TODO.md`, `server-architecture.unsettled.md` or `open-points.proposals.md` are left out, unless something new was found.

## Verdict

- The defect of #114 (Halt sent while enabling) is in neither driver.
- Not ready for the machine before findings 1 to 9 are fixed: in each, an axis keeps moving, starts, or can no longer be commanded when it should not.
- The normal paths are solid: about 6 million simulated periods with random commands, faults and outages broke no safety rule. The defects sit at the edges: failed exchanges, a stop or disable during homing, commands in the same period, and the light lift as one axis.

## 1. Fix before the machine

| # | Ev. | Finding | Where | Smallest fix |
|---|---|---|---|---|
| 1 | P | **An outage that lasts stops nothing.** Failed exchanges are only counted. With incomplete exchanges the simulated sled finished its move through 2000 failed periods, without the flipper being confirmed. 0.0.5 gave up after 100 ms. | `ethercat-realtime/src/cycle/mod.rs:166-177` | After a stated time, stop the axes and refuse motion, or end the cycle |
| 2 | P | **One failed `accept` ends the gRPC server**, for example when the process has no file descriptors left. The machine then runs without anyone able to command it, or the process ends with exit code 0. | `ethercat-grpc/src/serve.rs:68-83`, `ethercat-server/src/running.rs:232` | Skip failed connections in the incoming stream; return an error when the server ends unasked |
| 3 | P | **Light lift: `Hold` and `Disable` can do half their work.** If one light has arrived, `Hold` answers `NoMove` and the second light moves on; the other way round the first is stopped but cannot be resumed. `Disable` answers `Busy` but has switched one light off. `Stop` does reach both. | `polymx-machine/src/light_lift.rs:145-173` | Choose the lights by their state, as `ResetFault` does |
| 4 | P | **The sled may start while the flipper is being lowered.** The protection only looks at `FlipperAtUp`, which stays high until the flipper has left its switch. In the test the sled went from 1 169 570 to 2 016 500 drive units. | `ethercat-realtime/src/functions/utility.rs:188-192` | Also refuse a move while the lowering output is on |
| 5 | P | **ECOMODUL: a stop during homing brakes at the last move's ramp.** After a gentle move this took 250 s in the simulation. The iX7NH uses the last acceleration in the same way; its manual does not say which ramp Halt uses in homing (HW). | `ethercat-devices-axis/src/ecomodul/mod.rs:1112-1118` | Set the ramp when homing starts |
| 6 | P | **ECOMODUL: the start bit still goes out after an accepted `Stop` or `Disable`** when the exchange before it failed, because the old outputs are only replaced after a good exchange. An existing test asserts this, against section 14 of the design. | `ecomodul/mod.rs:1666-1682` | Clear the motion bits at once on `Stop` and `Disable` |
| 7 | P/HW | **iX7NH: a stopped or cut-off move may resume.** Halt is not kept after a move ended by a fault, power loss or disable, and `Stop` followed by `Home` releases it. The simulated drive hides this by forgetting its setpoint. | `ix7nh/mod.rs:852-863, 1341-1347, 1361, 1404-1408`; `ix7nh/sim.rs:637` | Keep Halt latched whenever a phase is abandoned and when homing ends; let the simulated drive keep its setpoint |
| 8 | P | **`Disable` and `Enable` in one period leave the move running** on an axis with `disable_while_moving = "at_once"`. The ECOMODUL reads `Idle` meanwhile. PolyMX's lights refuse a disable while moving. | both drivers, `disable` | Send at least one exchange with the stage off |
| 9 | P | **A `Home` that is rejected still clears `failed` of `move_profile`**, after which the axis moves without having been homed. | `functions/utility.rs:478-480` | Clear it when homing succeeds |
| 10 | P/HW | **ECOMODUL: axis 1 is set up before it is selected** in 0x3001. If the drive was left on axis 2, axis 2 gets axis 1's settings (manual p. 76). 0.0.5 has the same order. | `ecomodul/mod.rs:1355-1360` | Move the write of 0x3001 above `configure_axis` |
| 11 | P | **Starting the server fails on a loaded PC.** EtherCrab's default limit of 10 ms for a device's EEPROM is too short. Bench, under load: 10 of 189 starts failed, against 0 of 181 with 200 ms. Quiet PC: 1 of 136 against 0 of 132. | `ethercat-realtime/src/bus/ethercrab.rs:122` | State a limit of 200 ms |
| 12 | P | **Debug panel: a second finger starts a move.** Any `pointerup` ends the drag of a travel bar and sends the move, also when the second finger is on STOP. | `ethercat-debug-panel/page/panel.js:270-300` | Compare `pointerId`; cancel on a second pointer |
| 13 | P | **Debug panel: STOP can wait without limit.** Commands queue in the browser once about six pages are open, and have no timeout. | `panel.js:202` | One connection for all follows, a timeout, and STOP ahead of the rest |

## 2. Fix before release

**Cycle and commands**
- P: with `stop_first`, a drive that ignores Halt is never switched off, though `Disable` was answered `Applied`: still at full speed after 200 periods (`cycle/io.rs:295-336`). An ignored stop on the ECOMODUL has no deadline either (`ecomodul/mod.rs:685-690`). Fix: switch off after a stated time.
- P: a motion command from a function block is accepted during a failed exchange, where a client's is refused (`cycle/io.rs:341`).
- P: `Applied` is also answered for a command that a later one replaced before it went out (`cycle/mod.rs:200-206`), and for an iX7NH fault reset lost in a failed exchange (`ix7nh/mod.rs:1511-1514`).
- P: `move_profile` loses its speed changes when their count is written in a failed period (`utility.rs:302-306, 441-470`).
- P: the fallback may switch on both members of an interlock. 0.0.5 refused such a file at the start (`machine.rs:617-658` there).
- P: moves around zero on a rotary axis can be wrong by up to a turn: resume, replacement and `MoveBy` (`ix7nh/mod.rs:667-672, 751-784`). PolyMX has no rotary axis.
- T: a clean end of the server does not stop the axes first; the open point in `unsettled` only names the ring. By its manual (0x605E, p. 10-100) a fault on the iX7NH lets the motor run free, so ending the server during a move probably means coasting (HW).

**Front end and gRPC**
- P: a follower is not told when a value becomes known for the first time (`ethercat-frontend/src/pump.rs:366-383`).
- P: if the pump thread panics, commands are still carried out but never answered, and the exit code is 0 (`pump.rs:311-360`, `running.rs:223-232`).
- P: a command waits past `queue_wait` when the cycle stops publishing (`ethercat-frontend/src/client.rs`, `give`).
- P: repeated `Stop` during a long outage ends up blocking every command (`ethercat-port/src/channels.rs:216`).
- P: calls with very many targets delay other clients by up to about 1 s; limit the size of a call.
- P: an abstraction may take the name of an existing target; a new follower gets older values after the present one; the mailbox thread may never end (`ethercat-port/src/mailbox.rs:102`).
- T: `at_most_every` in the library overflows for very long times.
- T: a late change is reported with the freshness of the newest period (`pump.rs:323`).
- T: tonic's limit on reset streams is back at 20, where 0.0.5 set 1000.

**ECOMODUL**
- P: a second `Stop` while a followed setpoint brakes changes the drive's mode (`ecomodul/mod.rs:983-994`).
- P: moves replaced in quick succession are given up after 1 s, because the deadline is not restarted (`932-938, 1087`).
- P: a quick stop by the drive itself reads as `Idle`, with the reference kept (`1188-1194`).
- P: `position_window` in the file is ignored (`1573-1591`).
- P: a drive stuck in Fault Reaction Active cannot be reset (`power.rs:74-79`).
- P: when the drive answers one exchange late, the first `Home` after a failed one fails at once; the second works.

**Beckhoff and distance sensor**
- P: a `stop_trigger` with `active_low` works backwards (`ethercat-devices-beckhoff/src/ek1960.rs:642-655`), and a stop that already stands at the start is not reported.
- P: the ILR1040's "no measurement" reads as a distance of 2 147 483 644 (`ethercat-devices-iolink/src/ilr1040.rs:63`). See [the sensor's manual](#the-distance-sensor).
- T: an EL6224 with `sensors = []` does not start on newer terminals (`el6224.rs:312-314, 361-364`).

**Debug panel**
- P: a held Enter repeats a command (`panel.js:1240`); the stand-in heartbeat runs on when nobody reads (`src/pages.rs:113`); the panel does not end on Ctrl-C.
- T: no check of `Host` or `Origin`, so a web page opened in the same browser can reach the panel (`src/routes.rs:77`); the page may be framed (`routes.rs:41`).

## 3. Drivers against the documentation

Only what differs. Sources: LS iX7NH manual V1.7, JAT ECOMODUL 20080048-6.92, Beckhoff EL6224 v3.5.0 and EK1960 v2.1.0, the ESI files, the Micro-Epsilon ILR1040 IO-Link manual. The enable sequence, status decoding, fault reset, setpoint handshake, process data layout and homing numbers match.

### iX7NH (sled)

| Object or behaviour | Manual | Driver | Effect |
|---|---|---|---|
| Software limits 0x2400 | p. 10-57: used after homing, but **at once** on a multi-turn encoder with 0x2005 = 0 | 0x2005 is not read | HW: homing into the stopper may be blocked by the limits; homing has no deadline (`281, 1153-1164`) |
| Maximum torque 0x6072 | p. 10-41: counts only with 0x2110 = 0 or 1; default is 2 | 0x2110 not written (known) | The torque limit may do nothing |
| Input sync mode 0x1C33:01 | p. 10-16: read-only | Written (`1138`) | Very likely the refused write in `TODO.md`; drop it |
| Homing "stopped", bits 13/12/10 = 0/0/1 | p. 10-98 | Not handled (`1380-1402`) | Reads `Homing` until someone stops it |
| Setpoint after a followed speed | p. 10-96: bit 4 means nothing in velocity mode | Does not wait for positioning mode (`1361`) | The move's start can be lost |
| Homing acceleration 0x609A | p. 10-109 | An older value stays when the file states none | P: homes at the old value |
| Warning and limit bits 7 and 11 | p. 10-97 | Not read | A move the drive stops itself stays `Moving` |
| 0x2004, 0x6091, 0x607F, 0x6068 | direction, gear, speed limit, window time | Not checked | A drive set up elsewhere moves differently without a word |
| Method -3 | p. 5-34: stopper only | Comment says it backs off to an index pulse (`1024`) | Comment only |

### ECOMODUL (lights)

| Object or behaviour | Manual | Driver | Effect |
|---|---|---|---|
| 0x6007, loss of communication | p. 226 | Not written, not read (partly in `TODO.md`) | HW: a light may finish its move after the server is gone |
| 0x2171, 0x2172, limit switch masks | p. 160: without them the switches are not monitored | Not written | HW: a wired limit switch may only work for homing |
| 0x2173, reaction to a limit switch | p. 161-162: may clear the quick stop itself | Not read | Shown as `Idle` |
| 0x607C, 0x607E, 0x6067/68, 0x2699:03-05, 0x6085, 0x607F | home offset p. 170, polarity p. 130, window p. 125, homing range p. 171 | Not written, not checked | A stored value shifts the zero or turns the direction |
| Speed 0x606C | p. 133: steps of about 1024 inc/s | Zero is taken as standing | Can read as standing while still braking |
| Homing "interrupted", 0/0/1 | p. 113 | Not handled | Reads `Homing` for ever |
| End of homing | p. 232: check bits 12 and 15 after the release | Not checked | A reference the drive does not confirm goes unnoticed |
| Following error, limit active, warning: bits 13, 11, 7 | p. 112-113 | Not read | Nothing tells that the axis stopped at a switch |
| Software limits 0x607D | p. 162: positioning mode only | Written | A followed speed or torque has no limit in the drive; PolyMX's lights offer moves only |
| Timeout on every movement | p. 232-236 | None, by design | A move that never arrives reads `Moving` for ever |

### The distance sensor

The manual's page 5 answers the open question on `ILR1040-smart-sensor-profile`: the six octets are a signed 32-bit value, a scale octet (-3, so the value is in mm), two switching signals, and the quality in bits 2-3. Substitute values are -2147483640 and 2147483640 (out of range) and 2147483644 (no measurement data). That is the profile's layout plus the quality. One doubt is left: the manual states vendor 1 and device 1121043, the draft and 0.0.5 expect 1062 and 8019003. Manual: <https://www.micro-epsilon.com/fileadmin/download/manuals/man--optoNCDT-ILR-1040-IO--de-en.pdf>

### Beckhoff

| Object or behaviour | Documentation | Driver | Effect |
|---|---|---|---|
| EL6224 default 0x1C13 | p. 88 and ESI: five or six PDOs | Assumes one | The `sensors = []` start failure above |
| EL6224 input object per port | p. 89: 0x60n0 | 0x6000 for all | Works on the rig in 0.0.5 |
| EL6224 port status | p. 98: the reason is in the high nibble | Kept as yes or no (`el6224.rs:372-380`) | A wrong sensor and a pulled cable look the same |
| EL4002 output after bus loss, user scale | ESI: stored in the terminal | Not checked | A terminal set up elsewhere gives another voltage |

## 4. Smaller points

- Start: a queue size of 0 panics (`ethercat-port/src/channels.rs:39`). `quiet_ms` 0 or very large and `period_us` up to 2^32 are accepted.
- Machine file: leaving out `scale.units` or `second_light_higher_by` is accepted silently.
- `translate` changes the defaults of 0.0.5's supervision (`polymx-machine/src/lib.rs:341-352`).
- Many object calls by clients keep the drivers' own transfers waiting (`runtime/mailbox.rs`, `pass`).
- A scale can round a small speed to 0.
- ECOMODUL: inputs 5-8 are accepted; an end-stop current above 16219 is accepted; losing power during a move keeps the reference.
- Bus recorder: a test accepts `Rejected` as good (`ethercat-bus-recorder/tests/polymx.rs:251, 320`); `--out` is only opened after the run; comparing with an empty recording gives 0 differences.
- Python client, added during the review and only read: a timed-out command raises gRPC's bare error, though the command may have been applied.
- `cargo deny` reports advisories on `heapless` 0.8 (through EtherCrab) and `serde_json`. The affected functions are not used here; update when convenient.

## 5. Gaps in the tests

884 small changes were made to 15 core files, one at a time; 178 went unnoticed by the test suites run on them. Many of those have no effect. These do, and deserve a test:

- a safety controller output being switched **off** (`ek1960.rs:719`), and two outputs on one channel (`531`);
- the sensor's output data (`el6224.rs:400-416`);
- Halt after a followed setpoint (`ix7nh/mod.rs:1447-1454`), and "target reached" as a condition for the end of a move (`889`) and of homing (`1397`);
- a new acceleration in a replaced move (`ecomodul/mod.rs:936`);
- several speed changes due in one period, and a resume past one (`utility.rs:398-424`);
- the next try when a drive does not take the disable after a stop (`cycle/io.rs:333`);
- the front end's own commands being sent once (`pump.rs:456`);
- the lift's freshness being that of the older light (`light_lift.rs:200`).

The test `moves_given_at_any_time_during_a_move` in the testkit also passes when every move is refused as busy.

## 6. To check on the machine

1. **Sled:** cut the power during a move, then `Enable`: does it move? Then `Stop`, `Home`: does the old move resume? (7)
2. **Sled:** home, `Disable`, `Enable`, home again with the software limits on.
3. **Sled:** read 0x2005, 0x2110, 0x607C, 0x2004, 0x6091, 0x2012.
4. **Lights:** end the server during a move: do they stop? Read 0x6007.
5. **Lights:** read 0x3001, 0x2171-0x2173, 0x607C, 0x607E, 0x6067, 0x6068, 0x6085.
6. **Distance sensor:** cover it and look at the value; read its vendor and device ID.

## Already settled

Changed by other sessions during the review, so not listed above:
- the sled's servo came back by itself when safe torque off closed: my test failed on the 09:26 state and passes on the draft of 11:26;
- the ring did not recover after a lost frame: replaced by EtherCrab's plain loop (not tested by me);
- a new client's outcome could be lost (not tested by me);
- the two tests of the cycle's times depended on the clock: they were the only failures in 198 runs of the whole suite (8 times).

The other iX7NH tests (7, 8, the homing acceleration and the rotary moves) still fail on the draft of 11:26. The rest was not repeated on it; the changes since 09:26 do not touch those places.

## What was checked and found sound

- The baseline: 995 tests passed, 0 failed, 1 ignored; clippy clean.
- Random stress on the whole simulated machine and on both drivers, also with answers up to 4 periods late. The only hits were an `Enable` that finished after an outage.
- 8432 damaged machine files: no panic. Every misspelled key tried is refused.
- Bench (EK1100, EL2008, 10 ms): no failed exchange and no overrun; a wrong ring is refused with a clear message.
- The pinned 0.0.5 configuration equals that of `deploy/test-machine`.

**Not covered:** the real drives, the EK1960 and EL6224 on a real ring, safety logic, a client over a real network, and the code added after 09:26 beyond reading its differences.
