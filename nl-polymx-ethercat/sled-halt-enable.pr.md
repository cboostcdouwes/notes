# Fix sled that cannot be enabled again after a stop

Fixes #114

After a stop, the sled could not be homed again once the safety circuit had opened and closed, for example through the light curtain. Only a server restart helped.

While the safety circuit is open, the Halt latched by the stop (controlword bit 8) keeps the drive in Operation Enabled. The servo is then still on when the circuit closes, which the manual does not allow. The next home drops the drive to Switched On, where it stays.

The driver now turns the servo off (`0x0006`) while the circuit is open, and sends Halt and the setpoint bits only in Operation Enabled with the circuit closed. The latch stays, so a stopped move is not resumed.

## Difference from the fix suggested in #114

- **Sending Halt only in Operation Enabled (2):** not enough. On the machine the drive still got stuck, with Halt clear. The Halt that causes it is sent in Operation Enabled, while the circuit is open.
- **Clearing the latch when the drive leaves Operation Enabled or faults (1):** not done. With Halt set, the drive does not leave Operation Enabled when the circuit opens, so this would come too late.
- **Unit test (3):** done, also for the open circuit and for a fault reset.

## Testing

`exchange` is split out of `update` so that tests can run a full cycle.

Machine test on 2026-12-29: home, stop, open and close the safety circuit, home again.

| Version | Second home |
| --- | --- |
| 0.0.5 | stuck in Switched On |
| Halt only in Operation Enabled | stuck in Switched On |
| Servo off while the circuit is open, Halt still sent | stuck in Switched On |
| This PR | homing moves the sled |

With this PR, a complete home and a move also worked. After opening the circuit during a move at 200 mm/s and during homing, the sled stayed still when the circuit closed, and homed again.

The machine ran 0.0.5 with this driver change. A drive fault while the circuit is open is only covered by a unit test.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
