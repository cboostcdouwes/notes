# Performance test: the flipper takes a plate from the sled

Asked for by the user on 2026-12-23, to run on the PolyMX machine once the split server's front end exists:
the same hand-over under 0.0.5 and under the split server, to see what running its steps in the server saves.
Not run yet.

## The scenario

As the user gave it (2026-12-23). The deployed application differs in four points, see the [appendix](#appendix-the-sequence-as-the-deployed-application-runs-it):

1. The sled arrives under the flipper.
2. The flipper is commanded down.
3. Wait for the flipper-down signal.
4. The flipper's vacuum is commanded on.
5. Wait for the flipper's vacuum.
6. The sled's vacuum release is commanded.
7. Wait for the sled's vacuum release.
8. The flipper is commanded up.
9. Wait for the flipper-up signal.
10. The robot arm starts moving.

Where the steps live today: the QC application's flipper node
(`nl-polymx-automated-qc/nl-polymx-aqc-application/source/polymx_qc_app/polymx_qc_app/flip_controller/node.py`;
the `nl-polymx-aqc-application` checkout beside it is older), which commands and
reads through 0.0.5's client. Its `vacuum_on` does more than step 5 says: it polls `FlipperVacuumPresent` with a
debounce and then waits a fixed settle time. Fixed waits are not reaction time and stay the same in both runs.

## What is compared

| Run | Where the steps run |
|---|---|
| A | 0.0.5, the QC application as it is: every command and every wait is a round trip from a client |
| B | The split server, the same steps in a client |
| C | The split server, the steps as fast behaviour in the front end; the client gives one command and waits for the end |

## What is measured

- Per step: the time from the signal's change at the terminal to the next output's change at the terminal. Both
  are in the server's state with their cycle, so the server can log them the same way in every run.
- For the whole hand-over: from the sled's arrival to the flipper-up signal.
- At least 100 hand-overs per run; the median and the slowest, per step and for the whole.

## What it shows

The user's estimate to test: about 50 ms saved per step, about 0.5 s per plate, nearly 10 minutes per day at
1 000 plates. Run B against A shows what the split server alone costs or saves; run C against B what the place of
the steps saves.

## Before it can run

- The front end's design (`frontend.md`) and its fast behaviour, built.
- The hand-over written as such behaviour for PolyMX.
- A way to log a step's two cycles in 0.0.5 without changing its timing. Until then the
  [test script](flipper-handover-test/handover.py) takes the times in a client, to about one server cycle.

## Appendix: the sequence as the deployed application runs it

Traced on 2026-12-23 in `nl-polymx-automated-qc` as its `lock.repos` pins it. The recipe that runs is
`recipe_stack_camera_inspection.yaml`; `flexcompose.release.yaml` selects it. Names in `code` that end in a unit or a count are settings, with
their deployed values in [settings.json](flipper-handover-test/settings.json).

### Differences from the scenario

- **The sled's arrival does not start the flipper.** The laser result and the robot's arrival at its waiting pose
  come in between, so the sled is not always what the flipper waits for.
- **Step 7 waits for no sensor.** The sled's vacuum and blow-off are only read back as commanded. The sled's vacuum
  switch is read once, for the log.
- **The robot also waits for the end of the sled's blow-off** (`sled_release_min_s` after it opened).
  Time saved after the blow-off opens starts the robot earlier only as far as the lift and its waits outlast that minimum.
- **After each stroke the engine waits for a second confirmation**, from a status the flipper node reads every
  `flipper_status_period_s`.

### How one step passes to the next

The engine sends a command to a station node (ROS action). The node does the IO over gRPC and answers. The next step
starts when the answer is in **and** the step's status conditions hold. The engine reacts to every message at once.

| Delay | Median | 95 % | Slowest |
|---|---|---|---|
| Engine sends → node starts | 2.7 ms | 10.3 ms | 16.5 ms |
| Node done → engine sends the next command, no status poll needed | 6.7 ms | 30.4 ms | 50.1 ms |
| Node done → next command, after the down stroke | 122 ms | 197 ms | 205 ms |
| Node done → next command, after the up stroke | 110 ms | 134 ms | 141 ms |

Measured over 100 hand-overs with the release image's engine and nodes, on the dev PC with simulated IO
([harness](flipper-handover-test/ros-delays/run.sh), [samples](flipper-handover-test/ros-delays/delays.json)).
The machine's PC can differ. The last two rows mostly show where a stroke's end falls in the status period: anything
from zero to one period.

On top of that, an output goes on the wire at the server's next cycle, and an input read returns the last cycle's
value.

### The steps

| # | Recipe step | What the node does | Done when | Waits built in |
|---|---|---|---|---|
| 1 | `scan_a_return` | One sled move to the load position with two speed changes; reads the state every `sled_return_poll_s`, then twice more | Sled idle within `slide_load_tolerance_mm`; status: stage `done`, at load | Poll |
| 2 | Join, `scan_a_finish_laser`, `await_wait_a` | Rest of the laser scan and its detection; robot to its waiting pose; pallet photo | All tracks done, robot clear of the flipper, sled at load | **Not measured** |
| 3 | `flip_lower` | Checks the robot is clear (from its last status); `FlipperDown` on; reads `FlipperAtDown` at once, then every `flipper_wait_step_s`; `FlipperDown` off | Switch on within `flip_stroke_timeout_s`; status: down and not up | Poll, then status period |
| 4 | `flip_grip` | `FlipperVacuum` on, read back; reads `FlipperVacuumPresent` every `flip_vacuum_seal_poll_s` | `flip_vacuum_debounce_reads` reads in a row, none counted before `flip_vacuum_debounce_blank_s`, all within `flip_vacuum_seal_timeout_s`; then `flip_vacuum_settle_s` | 0.55 s measured, of which the vacuum itself needs about 0.04 s |
| 5 | `slide_release_to_flip` | `SledVacuum` off, read back; `SledRelease` on, read back; waits `sled_release_lead_s`; logs `SledVacuumPresent` | Status: sled vacuum off (as commanded) | None: 1.5 ms measured |
| 6 | `flip_lift` | As 3, with `FlipperUp` and `FlipperAtUp` | Switch on; status: up and not down | Poll, then status period |
| 7 | `end_slide_release_to_flip` | Waits until `sled_release_min_s` after the blow-off opened; `SledRelease` off, read back | Read back off | The rest of the minimum |
| 8 | `refresh_before_wait_a_to_flipper_pickup` | Logic node: reads the pallet distances, encodes the scene | Answer in | **Not measured** |
| 9 | `wait_a_to_flipper_pickup` | Robot node: waits for the planned path, checks the robot stands still, checks vacuum made, flipper up and sled at load, reserves the flipper, starts the path | Robot moves | **Not measured** |

From sending step 3 to the end of step 7: 1.83 s median, 1.93 s slowest, with a simulated stroke of 0.1 s.

Running beside it, and copied by the test script: the flipper node's status poll (four reads per period), the sled
node's (two reads per period), and each connection's heartbeats.

On a failure the application leaves both vacuums and the flipper's position as they are and closes an open blow-off.

### The test script

[handover.py](flipper-handover-test/handover.py) runs steps 1 and 3 to 7 with the same waits, one connection
per node, and delays drawn from the samples above. Its docstring says how to run it. It has not run on the machine.

- Step 2 is `--laser-finish-s`, zero unless given.
- It ends where step 8 would be sent: the robot does not move and steps 8 and 9 are not in the times.
- A status reaches the engine as late as a command reaches a node: assumed, not measured.
- Between hand-overs it puts the plate back on the sled, which the application never does.
- `--ros-delay none` leaves the ROS delays out but keeps every wait.

Its time from the grip to the end of step 7 agrees within 30 ms with the application's own nodes
([test](flipper-handover-test/test_handover.py)).
