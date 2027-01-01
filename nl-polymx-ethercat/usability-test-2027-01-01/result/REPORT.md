# Report: the plate inspection cell, by a first outside user

The cell does on simulated devices what MACHINE.md asks, with two reservations: the flipper protection comes on again when the
server restarts (4.3), and nothing ran on a real ring (5.4). The machine file holds everything except the flipper
protection and the light lift.

## 1. In time order

| Looked for | Where | Found |
|---|---|---|
| Where to begin | `README.md` | It points to the stock server's README |
| The form of a machine file | `ethercat-stock-server/complete-example.toml` | Nearly every key, in use |
| Every key, choice and default | `machine-file-reference` | Yes. This and the example were enough for all devices, signals and axes |
| A block for rule 5 (flipper over sled) | The reference's block types | None fits: no block looks at an axis position or refuses an axis's moves |
| Two axes as one (LightLift) | Stock README | "An abstraction ... code of its own"; not how |
| How to write a block | `ethercat-realtime/src/functions/utility.rs`, `cycle/io.rs`, `start/config.rs`; `ethercat-testkit/tests/what_a_function_block_can_do.rs` | By imitation |
| How to name a block type in the file | `ethercat-machine-file/src/lib.rs` and its example `clamp.rs` | Yes |
| How to write an abstraction | `ethercat-frontend/src/targets.rs` and the front end's tests | The doc comment of `FrontTarget`; no complete one to copy |
| What a block sees of commands earlier in the same period | `cycle/mod.rs`, `devices-axis/src/axis.rs`, `drive.rs` | Only in the implementation |
| How to let the sled move in `--sim` | `ethercat-server/src/simulated.rs` | `SimulatedRing::of_the_machine` |
| How to test | `ethercat-testkit`, the `Sim*` types | Doc comments, and the framework's own tests |
| The format of the drawing | `ethercat-debug-panel/README.md#the-schematic`, `complete-example.svg` | Yes |
| A client | `python-client/README.md` | Yes |

## 2. Stuck, guessed or wrong first

| What | Message or sign | Did it lead to the answer? |
|---|---|---|
| The file on the stock server | Two problems: unknown type `flipper_over_sled`; this server makes no abstraction | Yes, both at once and clear |
| `LightLift.position` was described as 0 to 78000, should be 0 to 76000 | None; seen in `--describe` | No. The limits of an axis's *part* have quantity `Value`, those of the axis `Position`; I had shifted only the latter |
| In the stock `--sim` the sled can never move: `FlipperAtUp` stays off and no client can set an input | The protection's own refusal | No. Read `simulated.rs`, then wrote a simulated flipper |
| `SimulatedRing::of_the_machine` exists only with the feature | Read before it failed | `main` needs two `cfg` lines |
| May `FlipperDown` and a sled move in one call pass together? | None | Read `drive.rs`: an accepted command shows at once as `Moving`, so the second is refused. Then tested |
| `Measured`, `SimProfileSensor` not found | The compiler suggested another, similar name | No. They are in `ethercat_devices_iolink::smart_sensor` |
| Read a drive object with sub-index 0 in a test | Panic "no entry found for key", `coe_sim.rs:154` | No. It names neither object nor sub-index; it had to be 1 |
| The simulated iX7NH's name | An assertion of mine | Yes, by showing the name: "iX7NH - Standard EtherCAT drive" |
| The sled appeared to brake at 31 611 mm/s² | My assertion on acceleration | No. The simulated drive drops to zero speed in the last period. I check speeding up, and the limit in object 0x6084 |
| The axis's state on a `<text>` of the drawing stays empty | None | **A fault in the framework.** `ethercat-debug-panel/README.md:119` says the text becomes the state; in `page/panel.js` (the `watch` at about line 1500) the branch for an axis only sets `data-state`, and the text is written in the branch for other targets. Seen again with one added `<text data-target="Sled">`. I left the texts out; the shapes show the state by color |

Three mistakes were my own and not the framework's: proptest's persistence setting, two weak steps in
`try_the_cell.py`, and texts that overlapped on the drawing.

## 3. Where each key or value came from

**Reference and example, both:** the device keys (`sensors`, `inputs`, `outputs`, `increments_per_revolution`,
`encoder_output_pulses`), `channel`, `active_low`, `output`, `stop_trigger`, `state`/`diag`, `scale`, `features`,
`limits`, all `homing` keys, `inputs.positive_limit`, `keeps_reference`, `disable_while_moving`, `position_window`, `stopper`, and the
blocks `mutually_exclusive`, `move_profile` and `fallback`. That `channel` counts from 0 while the label counts from 1 is stated
in the reference, where it is needed.

The reference even has this cell's light bar, `[[0, 100], [32767, 35]]`, as its example of `scale.points`.

**Worked out from the documentation, not stated there:** the lights count down when they go up, so `scale.device` is negative
and the sensor at the bottom is the *positive* limit. The example has an axis like this, which made it easy.

**Doc comments in the source:** `on_command` (only commands of clients) and `on_cycle` with their order, both in
`ethercat-realtime/src/start/config.rs`; that an abstraction's command is sent alone, in `ethercat-frontend/src/client.rs`; `block_type`, `virtual_signal`, `client_writable`, `condition_of`, `commanded_by`,
`FrontTarget`, `after_a_rejection`, and the testkit.

**Only from the implementation:**

| What | File |
|---|---|
| An accepted command shows as `Moving` to later commands of the same period | `ethercat-devices-axis/src/drive.rs`, `axis.rs` |
| The limits of an axis's part have another quantity than the axis's | `ethercat-port/src/types.rs`, `ethercat-devices-axis` |
| How an axis and its parts are tied in an abstraction (`part_of` the first one) | `ethercat-frontend/src/targets.rs` and tests |
| Giving `--sim` devices of one's own | `ethercat-server/src/simulated.rs` |

## 4. What the file could not say

### 4.1 Code

Lines without comments and blank lines:

| For | Why the file was not enough | How I found out | Lines |
|---|---|---|---|
| `SledFlipperProtection`, `src/flipper_over_sled.rs` | No block type depends on a position, or refuses an axis's moves while an input is off | `functions/utility.rs` and the testkit's tests | 61 |
| `LightLift`, `src/light_lift.rs` | No abstraction can be had from the file | `targets.rs` and the front end's tests | 237 |
| Bringing these together, `src/lib.rs`, `src/main.rs` | A server of one's own | The stock server's `main` | 48 |
| A flipper for `--sim`, `src/flipper_sim.rs` | Simulated inputs cannot be set | `simulated.rs` | 84 |

The tests are 928 lines. The lift is by far the largest part. Much of it describes seven targets that an axis made by
the framework gets for nothing: the axis, its position, speed, move end and reference, and two settings.
Forwarding the whole `SimDevice` trait twice is most of the flipper simulation.

### 4.2 Choices where MACHINE.md leaves it open

Flipper protection:
- 506 and 1204 mm themselves are forbidden. Below 506 mm the flipper may be lowered.
- Lowering is also refused while the sled moves or has no reference.
- "Confirmed up" is: `FlipperAtUp` on, `FlipperAtDown` off and the lowering valve off. Homing and resuming count as moving.
- If that is lost during a move the sled is stopped. If the sled is found in the forbidden part with the valve on, the valve goes off.

Lights and lift:
- The lift goes from 0 to 76 mm, the heights both lights reach. When the lights are not level it still reads Light1's height.
- A lift move sets both lights to the lower of their two speeds and accelerations, and leaves them so.
- After homing the lights stand 2 mm out of level until the first lift move.
- If one light fails or is stopped in a common move, the other is stopped.
- Disabling a moving light is refused, not delayed.

Supervision and the rest:
- In the quiet state `Stop` and `Enable` of the axes are refused as well: `fallback` refuses every command.
- Light bars start at 100 %, which is 0 V.

### 4.3 Not expressed, or not sure

- **The protection comes on again when the server restarts.** MACHINE.md says nothing switches it on again by itself. The
  framework has no signal that keeps its value over a restart. Protected after a restart is the safe side, but it is not the
  letter of the rule.
- **The suction valves go off when the server loses control of the ring or stops.** Supervision holds them only while the server runs.
- The lights must be homed after a restart of the server, though the screw has held them: the reference is not kept over it.
- After homing the sled stands at 0, below the 5 mm it may be sent to.
- `SledProfile` allows two speed changes per move. MACHINE.md does not say how many the scanner needs.
- Lift speed and lift move cannot go in one call.
- The `SledProfile` signals have no unit in `--describe` or on the panel: a virtual signal cannot have one.
- `ResetFault` on the lift goes only to the lights that have a fault.

## 5. What was checked

### 5.1 Tests: 31, all pass (`cargo test -p plate-cell-server`, about 30 s)

| Of MACHINE.md | How |
|---|---|
| Wiring, headings | Tables: each input and output at its own point, each signal under its heading |
| Light bars, distance sensors | Voltage at several brightnesses; each sensor its own distance |
| Safety controller | All 33 + 3 bits; each function's state and diagnosis kept when `SafetyActive` falls |
| Rules 1 to 4 | Each pair, both ways: the second refused until the first is off |
| Rule 5 | 505.9, 506, 1204 and 1204.1 mm; no reference; moving; group commands; hold and resume; homing; end switch lost on the way; a speed profile; switching it off, which survives quiet, a failed ring and homing |
| Rules 1 to 5 together | A property over 200 random command sequences |
| Rule 6 | Quiet at 20 periods exactly; what goes off, holds and stays; refusal; return |
| Sled | Drive objects, limits, units, no speed or torque command, profile in both directions |
| Lights | Homing direction, speeds and switch; limits; disabling refused while moving; reference kept |
| Lift | Range, level on the way, a light alone, one light failing or refusing, quiet state |
| Drawing | Every signal of the cell is on it |

### 5.2 Do the tests notice a fault?

I put nine faults in, one at a time: four in the flipper protection, three in the lift, one wrong boundary and one wrong
interlock member. Each made at least one test fail. Then the sources were restored.

### 5.3 A served run

Server with `--sim`, debug panel, and a Python client (`try_the_cell.py`) over gRPC. Refusals named the right block; the
lift at 10 000 um had the lights at 10 000 and 12 000; the sled did 100 mm/s between its two speed changes; the
quiet state was right. No overruns; the longest cycle was about 1 ms of 10. `panel.png` is the panel at the end of it: the sled and the
lights are drawn where they are, and the red box shows the protection is off. The safety functions read
"undefined" there, because the simulated EK1960 reports state 0. `--check` has no problems, and clippy reports nothing in the new crate.

### 5.4 Not checked

- The real ring, `--interface`, and the rights it needs; the real drives, sensors, wiring and mechanics. So also not: whether
  the signs of both directions of travel are right, or that 100 % torque for 1 s finds the stopper.
- Real-time behavior: `--priority`, `--core`, and the release build.
- The drawing with a mouse, in dark mode, or with the sled moving. I looked at still pictures only.
- Two clients at the same time, and recording.

## 6. The three changes that would have helped most

1. **A lift, or any group of axes that moves as one, as a ready-made abstraction**; or else an example crate with one. It was over half of
   the code, and the only part I had to put together from doc comments and tests. At least let an abstraction axis
   get its standard parts from the axes it is made of.
2. **A block type for "this only while that"**: refuse an output or an axis's moves depending on an input's level or an axis's
   position range, with a bypass and its condition. Collision protection of this kind seems common, and it would have left only the lift as code.
3. **Setting simulated inputs from a client in `--sim`.** Without it, a machine whose moves depend on an end switch cannot
   be tried without writing simulated devices.

Smaller: the missing axis text on the drawing (section 2); say in one place what a block sees and when (order, commands of the same period, commands by blocks); signals that keep
their value over a restart; units for virtual signals; name the object and sub-index in the panic at `coe_sim.rs:154`; document
the rights `--interface` and `--priority` need.

## 7. About this test

- In `repo/` I added `crates/plate-cell-server`; cargo added its entry to `Cargo.lock`. Nothing else changed.
- The framework's `complete-example.toml` has lights set up almost like this cell's, so the lights took less finding out than
  they would for another machine.
- Listing my own processes, I saw the command lines of two debug panels that are not mine, with the path of another
  drawing. I opened nothing there and left them running.
- `machine.toml` and `machine.svg` are in `result/` and, the same, in the crate, where the tests read them.
- My working files are still beside `result/`: `run/`, `draw.py` (makes `machine.svg`), `mutate.py` and its log, `scenario.py`,
  `test.log`, `notes.txt`, `env.sh`, `machine-file.md`, `Cargo.lock.orig`. None is needed.
