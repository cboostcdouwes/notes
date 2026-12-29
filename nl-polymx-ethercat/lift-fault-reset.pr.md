# Hold the light lift's fault reset until the fault clears

After a safety stop with the light lift powered, its drive (ECOMODUL) goes to Fault (`0x5442`). A fault reset often did not clear it, so the lift could not be used until the reset was repeated or the drive was power cycled.

The driver sent the reset (`0x80`) for one 10 ms cycle, which is too short for the drive. It now holds the reset until the drive leaves Fault, for at most 1 second. If the drive does not accept it, the fault stays and a new reset can be requested. During that second, another reset request is refused as busy.

## Measurements

Measured on the machine on 2026-12-29. The fault was raised by switching the lift on while the safety circuit was open.

| Reset held for | Fault cleared |
| --- | --- |
| 10 ms (current driver) | 4 of 8 |
| 20 ms | 12 of 25 |
| 30 ms | 5 of 8 |
| 40 ms | 25 of 25 |
| 50 ms to 150 ms | 114 of 114 |
| Until the fault clears | 50 of 50 |

After real safety stops, a 10 ms reset cleared the fault in 2 of 14 tries.

The drive left Fault 70 to 110 ms after the reset started, however long the reset was held.

## Testing

- [x] Server tests pass. The two tests for holding and ending the reset fail without the fix.
- [x] Reset held until the fault clears, on top of 0.0.5: 50 faults, each cleared by one reset. That version counted the 1 second limit in bus cycles; this PR uses the clock, which has only been tested in the server tests.
- [x] Safety circuit opened during a lift move: a reset held for 200 ms cleared the fault, and the lift homed. This was a test version, not this exact change.

The sled driver also sends its fault reset for one cycle. Whether that is long enough for its drive has not been tested.

Found while testing #118.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
