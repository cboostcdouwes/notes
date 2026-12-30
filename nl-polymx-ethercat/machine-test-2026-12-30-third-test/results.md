# Third test on the machine, 2026-12-30, 16:37 to 16:55 UTC

The draft with the shared axis driver (package of 17:25), the machine's own `machine.toml` (lights' `zero_speed` 2000), the user at the machine. Logs of each step in
[`steps/`](steps/), the server's log and the recording of the drives beside it. Two safety resets.

| Test | Result |
|---|---|
| 1. Shared axis driver | All moves, stops, holds, replaced moves and speed changes as commanded, the sled to 500 mm/s, the lights to 5 mm/s. 58 homings of the sled, each following move taken. Stop from 500 mm/s: 26 mm |
| 2. The flipper's stretch | Not run. The user: "The current flipper limits are good, I tested them." So `partly_under` 506 to 1204 is no estimate any more |
| 3. Safety circuit opened in a move, by `SafetyEthercatSafe` | Sled at 100 mm/s: 9.3 mm further. Lights at 2.5 mm/s: 0.4 mm. All at rest within 0.16 s. After the safety reset nothing moved for 5 s; a move before homing was refused (`not_homed`) |
| 4. 0.0.5's Python client | Outputs, lamps, sled and lift work. Ended without a goodbye in a move, the move goes on to its end, as decided (G2 of `first-step-call-map.proposal.md`) |
| 5. Server killed in a move at 100 mm/s | The sled stands 12 mm after its last reading; the safety circuit opened. In control again 6 s after the start |
| 6. A drive's supply off and on | Not possible: "I don't think I can disable the drive's supply without unplugging cables", and the hardware is frozen |

- `Resume` is refused as busy until the held sled is at rest. 0.0.5 does the same; its state reads 0 mm/s a moment earlier, since it tells whole mm/s.
- The server's log names 0.0.5's session at an output command, but has no line for its sled and lift commands, only the axis's change of state they cause.
- Back to 0.0.5 at 17:05 UTC: 0x2400:00 of the sled's drive read 3, 0 was written over the debug access with the axis disabled, and it read 0. Then the new server was stopped
  and 0.0.5's server started: all devices in OP at the first try, no axis commanded.
