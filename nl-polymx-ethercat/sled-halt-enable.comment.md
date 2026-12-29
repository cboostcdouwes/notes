Tested on the machine on 2026-12-29 (iX7NH firmware 1.25). My first explanation was wrong, and `f3d24c1` alone does not fix #114. `705699f` does.

**Cause:** while the safety circuit is open, Halt keeps the drive in Operation Enabled, even when the server sends servo off (`0x0006`). The servo is then still on when the circuit closes. The next home drops the drive to Switched On, where it stays, even with `0x000F` and Halt clear.

**Fix:** while the circuit is open, the driver sends `0x0006` without Halt.

Home, stop, open and close the safety circuit, home again. The two commits were tested as driver changes on top of 0.0.5:

| Version | Second home |
| --- | --- |
| 0.0.5 | stuck |
| `f3d24c1` | stuck |
| 0.0.5 with servo off while the circuit is open, Halt still sent | stuck |
| `705699f` | homing moves the sled |

Also tested with the fix:

- Circuit opened during a 200 mm/s move and during homing: the sled stayed still after the reset, and homing started again.
- A complete home, followed by a move.
- `EthercatSafe` off for 20 ms: the circuit stayed open, and the drive switched off.

Not covered:

- A drive fault while the circuit is open is only covered by a unit test.
- A drive that does not report the circuit state (`0x60FD` not mapped) can still get stuck. The drive on this machine does report it.

The ECOMODUL (light lift) does not have this bug. Its driver stops with Quick Stop and never sends Halt, and its axes go to Fault when the circuit opens, also when it opens while they brake for a stop (tested). The test did show a separate problem: the lift's fault reset (`0x80` for one 10 ms cycle) usually does not clear the resulting fault (`0x5442`). Held for 200 ms, it cleared the fault both times. That needs its own fix in the ECOMODUL driver.

After the circuit opens, the sled always has to be homed again, also after a stopped move.
