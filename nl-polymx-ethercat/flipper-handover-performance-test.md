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
| C | The split server, the steps as a function block (a sequence in the cycle), started by the client through a virtual signal; the client gives one command and waits for the end (decided 2026-12-23; on a simulated machine 7 periods against 10 from a client) |

## What is measured

- Per step: the time from the signal's change at the terminal to the next output's change at the terminal. Both
  are in the server's state with their cycle, so the server can log them the same way in every run.
- For the whole hand-over: from the sled's arrival to the flipper-up signal.
- At least 100 hand-overs per run; the median and the slowest, per step and for the whole.

## What it shows

The user's estimate to test: about 50 ms saved per step, about 0.5 s per plate, nearly 10 minutes per day at
1 000 plates. Run B against A shows what the split server alone costs or saves; run C against B what the place of
the steps saves.

By calculation this hand-over saves less, about 0.25 s with both, and a whole plate about 0.8 s:
see the [second appendix](#appendix-expected-savings-in-the-whole-cycle). With changed waiting rules a plate could save
up to about 4.9 s: see the [third](#appendix-ideas-that-change-the-waiting-rules).

## Before it can run

- The front end (`frontend.md`), built, so that clients can connect.
- The hand-over written as a function block for PolyMX.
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

### The recorder

[record_cycle.py](flipper-handover-test/record_cycle.py) only reads: it records the inputs, the valves of the flipper,
the robot gripper and the sled, the sled's starts and stops and the stack distances whenever the machine changes them,
and prints the times between them. Its docstring says how to run it and how exact it is. Its times replace the assumed
ones in the estimates. The robot's own motion and the photo are not in it: the EtherCAT server does not see them.
The times so far are in the [last appendix](#appendix-measured-times).

Ask before connecting it again: on 2026-12-23 it was stopped because extra clients might be causing a problem on the
machine. The cause is not known. Its load on the machine's PC was not measured.

## Appendix: expected savings in the whole cycle

Calculated on 2026-12-23, not measured: [estimate_savings.py](flipper-handover-test/estimate_savings.py) combines the
measured ROS delays with the poll periods in the deployed code. It assumes 1 ms per gRPC call and a 10 ms server
cycle. Every fixed wait and every debounce is kept.

- **Events**: the client is told of a change instead of polling for it.
- **In the server**: the reaction itself also runs there. The figure comes on top of events.

### This hand-over

| Saved, from sled arrival to robot start | Events | In the server | Total | Per 1,000 plates |
|---|---|---|---|---|
| 0.9 s stroke | 0.20 s | 0.05 s | 0.25 s | 4 min |

The up stroke takes about 0.9 s (the user, 2026-12-23); the down stroke is assumed equal. The sled's blow-off minimum
then ends about 0.1 s after the stroke and hides the rest of what is saved there.
About half of the events' saving is also there for 0.0.5, if the flipper node publishes its end switches as soon as
a stroke ends.

### Every place in the cycle that waits on EtherCAT IO

Per plate, in the order of the cycle:

| Place | What it does today | Events | In the server |
|---|---|---|---|
| Robot takes from the input stack | Reads its vacuum switch every 20 ms, needs two reads; the robot driver polls the result every 20 ms and stops the arm | 0.01 s | 0 |
| Robot lets go, 3 times: sled, sled after the flip, output | Reads the vacuum switch every 50 ms until two reads are off; the next stage repeats that before it moves | 0.29 s | 0 |
| Input stack height after a pick | Three new readings, one per 0.1 s, before the robot leaves the sled | 0.05 s | 0 |
| Sled at the scan start, twice | Reads the sled's state every 0.1 s; the photo waits for it | 0.10 s | 0 |
| Flipper takes from the sled | See above | 0.20 s | 0.05 s |
| Robot takes from the flipper | Vacuum opens on the way in; two switch reads 20 ms apart, a 20 ms poll, settle time, then the flipper's release as a ROS command | 0.02 s | 0.01 s |
| Sled back at load after scan B | Reads the sled's state every 20 ms | 0.01 s | 0 |
| Robot takes from the sled | As from the input stack; then the sled's release and its end as two ROS commands | 0.01 s | 0.02 s |
| Stack heights before 7 robot stages | Three sensor reads each | 0.02 s | 0 |
| Flipper reserved for the robot, twice | Three reads, then a 20 ms poll | 0.03 s | 0 |
| **Sum** | | **0.75 s** | **0.09 s** |

The sum is an upper limit: the scans run beside the robot's moves, so a saving there counts only where the robot
waits for the sled.

Not in the sum: every robot stage starts only after a sled and a flipper status measured since the stage began. Both
are read every 0.2 s, so this can add up to 0.2 s to each of the 8 stages. How much of that hides behind the
stage's own planning is not known.

The robot letting go is the largest one: with the switch followed continuously, the second check is already answered.

These react to EtherCAT IO too, but save no time: the sled position that starts the laser, and the watch that stops
the arm when a carried plate comes loose. The watch needs two reads 0.2 s apart, so events would stop the arm sooner.

### Fixed waits on the same places

Neither events nor the server shortens these. They need trials with plates.

| Place | Wait | Most it could save |
|---|---|---|
| Robot takes from the sled | Stands still until the sled's blow-off minimum has run. At the flipper that minimum runs while the robot moves away | 1.0 s |
| Flipper takes from the sled | The robot waits for the sled's blow-off minimum | 0.1 s |
| Flipper takes from the sled | Vacuum reads ignored at first, then the settle time; the vacuum is there after about 0.04 s | 0.5 s |
| Robot takes from the flipper and from the sled | Settle time after the vacuum is confirmed, partly beside the check that the arm stands still | 0.3 s each |

### What EtherCAT does not touch

A 52 s plate on 2026-10-08 lost about 8 s between robot motions (application knowledge base, RCM-71): starting
motion streams, step changes and grips. That run used an older recipe. Part of it is the robot driver's status, which
comes 5 times per second and which each check that the arm stands still waits for.

## Appendix: ideas that change the waiting rules

Added on 2026-12-23. Calculated by the same [script](flipper-handover-test/estimate_savings.py), nothing tried. Each
saving is the most it can be, and comes on top of the second appendix.

### The hand-over as one command

The server offers "take the plate from the sled" and runs the steps itself. The client sees only the start, the end
and a failure, so each step below can be improved later without changing the client. That is a reason to put the
hand-over in the server even where the time saved is small.

The first improvement is the end of the sled's blow-off: it closes when `FlipperAtUp` comes on instead of after a
fixed minimum. A raised flipper cannot be at the sled, so the blow-off is no longer needed (the user, 2026-12-23).

### Savings

| Idea | At most, per plate | Needs the server? | To prove or decide first |
|---|---|---|---|
| Sled's blow-off ends at flipper up | 0.1 s | No, but it belongs in the command above | - |
| Flipper's vacuum opens during the down stroke | 0.2 s | No | The plate is not pulled crooked |
| Flipper lifts once vacuum held steady for 50 ms, without the settle time | 0.26 s | Yes, for the 10 ms sampling | The grip holds, over many plates |
| Robot leaves the sled while its blow-off still runs; the server closes it | 1.0 s | No, but the server also closes it when the client is gone | The plate stays put |
| "Has let go" answered from the signal's history, 3 times | 0.15 s | Yes | A look back is as reliable as the 50 ms wait |
| Flipper releases during the robot's settle time | 0.3 s | No | The plate is seated before the flipper lets go |
| Sled releases during the robot's settle time | 0.3 s | No | The same; the application has this as `prepared_sled_release_with_grip_settle`, switched off |
| Stack height from a rolling window of distance readings | 0.2 s | No, a stream to the client does it too | The sensor's own update rate; readings while the robot blocks the beam look valid |
| Station conditions checked every cycle instead of from a 0.2 s status, 8 stages | 1.1 s | No | How much hides behind each stage's planning |
| Input stack descent at 20 instead of 10 mm/s | 0.5 s | No, a robot setting | Overtravel, see below |
| **Sum** | **4.1 s** | | |

### Total for all changes

| | Per plate | Per 1,000 plates |
|---|---|---|
| Events and in the server, rules unchanged | 0.8 s | 14 min |
| Ideas above | 4.1 s | 68 min |
| **All changes** | **4.9 s** | **82 min** |

This is an upper limit, not a forecast: it counts every place as if the plate waits for it, and every trial as passed.
The two largest uncertainties are the station conditions (1.1 s) and the blow-off at the robot's sled pickup (1.0 s).

### Robot overtravel after the seal

Events shorten the overtravel but do not prevent it. From the vacuum switch to the arm standing still:

| | Delay | At the input stack, 10 mm/s | At the sled, 100 mm/s |
|---|---|---|---|
| Today | 87 ms | 0.9 mm | 8.7 mm |
| Events to the robot node | 77 ms | 0.8 mm | 7.7 mm |
| And the robot driver reacts to the message instead of polling | 67 ms | 0.7 mm | 6.7 mm |
| A server output wired to the robot controller | 71 ms | 0.7 mm | 7.1 mm |

About 57 ms stays in every row: 20 ms in which the vacuum must hold, and 34 to 39 ms the controller takes to stop
the arm. The wired row assumes that the controller stops as fast on an input as on the driver's stop byte, which is
not tested; it also needs a free output.
Only a lower speed at the moment of the seal, or a shorter hold, reduces it much further.

### Ideas not in the total

| Idea | Rough saving | Why not counted |
|---|---|---|
| Flipper starts down before the sled has stopped | Up to one stroke | Collision risk; the laser result or the robot often decides, not the sled |
| Robot's vacuum opens earlier on the way in | 0.1 to 0.4 s per pickup | Overlaps with the faster descent |
| Laser started by the server at the sled's position, with a shorter slow stretch | 0.08 s per scan | Rough arithmetic; the scans run beside the robot |
| Sled returns as soon as the photo is exposed | Not known | The time after the exposure is not measured |
| Server learns normal stroke and vacuum times, sends the next command early and reports slow cylinders and leaks | Not known | Needs records from the machine |

## Appendix: measured times

Recorded on 2026-12-23 with the [recorder](#the-recorder) while the machine was being tested, under the server that ran
then. Two flips and one plate cycle, so these are first values, not a basis for the estimates yet. Recordings:
[first flip](flipper-handover-test/recordings/flipper-20261223T132324.jsonl),
[cycle with the second flip](flipper-handover-test/recordings/cycle-20261223T144441.jsonl).

### The flipper takes the plate

| | Flip 1, 14:21:57 | Flip 2, 14:49:38 |
|---|---|---|
| Down, command to switch | 1.21 s | 1.21 s |
| Down, switch to switch | 0.95 s | 0.98 s |
| Flipper vacuum, valve to switch | 0.22 s | 0.22 s |
| Down switch until up is commanded | 0.76 s | 0.74 s |
| Up, command to first switch signal | 0.99 s | 0.98 s |
| Up, switch to first switch signal | 0.76 s | 0.73 s |
| Up switch drops out after its first signal | for 0.12 s | for 0.12 s |
| Sled blow-off opens → first flipper-up signal | 1.03 s | 1.02 s |
| Sled blow-off open in total | 1.17 s | 1.26 s |

After flip 1 the flipper's vacuum signal went off 1.7 s after the up switch was steady, with its valve still on for
another 65 s. Why is not known.

### One plate cycle

From 14:49:12.2 until the robot takes the plate from the flipper, 40.2 s. The recorder was stopped there: scan B and the
output are missing.

| Step | Took | Running total |
|---|---|---|
| Robot vacuum valve opens → vacuum at the input stack | 1.59 s | 1.6 s |
| Robot carries the plate → sled vacuum on | 8.88 s | 10.5 s |
| Sled vacuum on → robot blow-off opens | 0.26 s | 10.7 s |
| Robot blow-off opens → sled starts; the robot's vacuum is gone after 0.04 s | 6.78 s | 17.5 s |
| Sled to the scan start, 1205 → 5 mm | 1.44 s | 19.0 s |
| Sled stands still | 3.28 s | 22.2 s |
| Sled back, 5 → 1205 mm | 2.34 s | 24.6 s |
| Sled stopped → flipper commanded down | 1.22 s | 25.8 s |
| Flipper down, grip and up, until the up switch is steady | 3.07 s | 28.9 s |
| Flipper up, until the robot's vacuum valve opens | 9.98 s | 38.8 s |
| Robot vacuum valve opens → vacuum at the flipper | 0.87 s | 39.7 s |
| Robot vacuum → flipper blow-off opens | 0.48 s | 40.2 s |

The sled's vacuum switch came on 0.64 s after its valve opened.

### What this says about the estimates

The estimates above are not changed yet.

- **Largest wait:** the flipper stands up for 10 s before the robot's vacuum opens, more than all estimated savings
  together. Whether that is robot motion, planning or a step by hand is not in the recording.
- **Strokes:** 1.21 s down and 0.98 s up, against the 0.9 s assumed for both.
- **Blow-off ending at flipper up:** the flipper is up just after the 1.0 s minimum, so the estimated 0.1 s is not there.
  The valve closed 0.15 s and 0.24 s after the first up signal; that delay is what remains to be saved.
- **Up switch:** it drops out for 0.12 s right after its first signal, so a reaction to "flipper up" must allow for that.
- **Flipper vacuum:** 0.22 s from valve to switch, against the 0.04 s assumed. Lifting on steady vacuum then saves less
  than the estimated 0.26 s.
- **`RobotGripperPressed`** never came on in two robot grips. Press depth, sensor, wiring or signal setting: to be
  checked before anything uses it.
