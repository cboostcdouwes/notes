Tested this exact change on the machine on 2026-12-30, together with #118, on top of 0.0.5:

- 50 lift faults, each cleared by one reset.
- Safety circuit opened while the lift braked: one reset cleared the fault, and the sled and lift homed again.
- The sled doesn't need this change: its current 10 ms reset cleared the drive alarm in 81 of 81 tries (tested with AL-17 only).
