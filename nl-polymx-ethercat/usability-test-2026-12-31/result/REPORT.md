# Report: the plate inspection cell on the framework

The machine file works on simulated devices with the stock server. No machine code was needed. Four things of
MACHINE.md are not fully met (section 4, first four items); the first two matter for safety.

## 1. What I looked for, in time order

| Looked for | Where | Found |
|---|---|---|
| Where to begin | root of the repository | No README there. The file list led to `ethercat-stock-server/README.md` |
| Whether code is needed | that README, its `example.toml` and `main.rs` | No: "any machine whose machine file says all there is to say of it" |
| A fuller example file | `machines/demo.toml` | It has another format and does not load (section 2) |
| Which tables and keys there are | `ethercat-machine-file/src/lib.rs` | Doc comments of the structs. No document lists them |
| Axis setup, order of blocks | `ethercat-realtime/src/start/config.rs`, `functions/utility.rs` | Doc comments |
| Keys per device | `ecomodul/mod.rs`, `ix7nh/mod.rs`, `ek1960.rs`, `el6224.rs`, `terminal.rs` | Doc comments; `tests/machines/*.toml` for the form |
| Homing methods | `ethercat-realtime/src/axis_driver.rs` | The enum. How it is written in TOML: only in strings in `ethercat-devices-axis/tests/every_drive/drives/*.rs` |
| Two lights as one | `ethercat-machine-file/src/lib.rs`, `ethercat-frontend/src/combined_axis.rs` | Doc comments, with almost this example |
| What a power loss does to a kept reference | `ethercat-devices-axis/src/axis.rs` | Only in the code |
| How to test with inputs | `ethercat-testkit/src/lib.rs`, the `*_sim.rs` files | Doc comments |
| How to call the server | `python-client/README.md`, `machine.proto` | Good documentation |

The first complete `machine.toml` passed `--check` at the first try, after reading some 25 source files, whole or in part.

## 2. Stuck, guessed or wrong first

- **`machines/demo.toml` is out of date.** It uses `[input.*]`, `[output.*]`, `[analog.*]`, `[rule.*]` and names the command
  `cargo run -p ethercat-server -- --machine`. Message: ``unknown field `input`, expected one of `machine`, `period_us`, ... `signal`, `function` ``.
  That points to the right tables, not to an example that works.
- **`--check` prints nothing when the file is right.** I looked at the exit code to be sure that it had checked.
- **EL6224 ports count from 0** and the machine's description counts from 1. Found in the error text in the source
  ("which has ports 0 to 3"). Had I used 1 to 3 in both places, the start would have accepted it.
- **The homing side of the lights** is the drive's own, not the light's: going down is the drive's positive direction. The
  comment on `AxisSetup::homing` says so. With the wrong side the message is
  `LimitSwitch { at: Negative, ... } needs a negative_limit input`, which does not mention the reversed scale.
- **Guessed:** that EL6224 "port 1" is the framework's port 0.
- **My test was wrong first:** it lowered the flipper with a sled that had no reference. The message, `the position of the axis is not
  known; SledFlipperProtection.bypass lifts this`, told me at once.
- **My own mistake:** one test build ran without the prescribed variables and wrote 645 MB outside the test folder, to
  `~/.cache/cargo/build/aa/9d17fad9c24405`. I removed that folder with `cargo clean`; nothing else was in it.

Mistakes I made on purpose, to see the message:

| Mistake | Message | Leads to the answer |
|---|---|---|
| `keep_reference` for `keeps_reference` | ``unknown field `keep_reference`, expected one of `axis`, `end_stop`, `inputs`, `rated_current` ``, then 10 follow-up problems | No: the key that was meant is not in the list |
| No `position_window` on the sled, or one on a light | `the axis needs a position window above 0, or its driver does not take one` | Half: one text for two opposite mistakes |
| No `zero_speed` | `homing method 18 needs a zero_speed, or does not use the stated one` | Half: the file has no method 18 |
| Unknown output in `set` | `no target named BarcodeLazer` | Yes, but not in which block |
| `SledFlipperProtection` before `SledProfile` | none, the check passes | No, although the comment says the order matters |

## 3. Where each key was found

- **In a document (README):** only the command line options.
- **In an example or a test's machine file:** `machine`, `period_us`, `position`, `model`, `device`, `channel`, `active_low`, `group`,
  `sensors`, `port`, `inputs`, `outputs`, `output`, `stop_trigger`, `state`, `diag`, `increments_per_revolution`, `axis`,
  the switches in `inputs`, `stopper`, `mutually_exclusive` with `members`.
- **In a comment only, which means opening the source:** `scale` with `device`, `units` and `points`; `limits`; `features`; `keeps_reference`;
  `disable_while_moving`; `position_window`; `encoder_output_pulses`; `homing` with its speeds; a device's `group`; `combined_axis`;
  `collision_protection`, `move_profile` and `fallback` with their keys.
- **Only by reading the implementation:**
  - `method = { limit_switch = { at = ..., at_index_pulse = ... } }` and `{ stop = ... }`: the names come from the enum with
    `rename_all` in `axis_driver.rs`; the written form is only in Rust strings of tests.
  - The values `"refuse"`, `"positioning"` and `"hold"`: the enums in `config.rs` and `ethercat-port/src/types.rs`.
  - Which drive needs `position_window`, `zero_speed` and `acceleration`: `TAKES_A_WINDOW` and `check_homing` in `ecomodul/mod.rs`
    and `ix7nh/mod.rs`, and `drive.rs`.
  - That EL6224 ports count from 0: `el6224.rs`.
  - That `set` of a `fallback` takes a function block's own signal, such as a bypass: `utility.rs`.
  - What happens to a kept reference when power is lost in motion: `axis.rs`, `powerless`.

## 4. Not expressed, or not sure

**Not fully met**

1. **Any program can switch rule 5 off.** `collision_protection` always makes `SledFlipperProtection.bypass`, which every client may
   write, and no key leaves it out. MACHINE.md holds every program to the rule. The file only limits the damage: the bypass is in
   `Supervision`'s `set`, so it goes off when the programs are gone. Closing it takes a server with code of its own that refuses the command.
2. **A light can be trusted at a wrong position.** When a light's power stage goes off by itself during a move,
   `keeps_reference` still holds: `Light1.referenced` stays on. There is no encoder, so the
   position is then unknown. Commands are covered, since a disable in motion is refused. An axis that does not slow down
   for a stop within one second can still be switched off in motion. Shown by an ignored test.
3. **Two programs can make the machine quiet together.** The heartbeat is one level, looked at once per cycle. Two
   programs that write opposite levels in the same cycle cancel out: quiet in 80 of 100 cycles in the test.
   `RUN.md` gives a way to write it that avoids this. Shown by an ignored test.
4. **`SledProfile` takes at most two speed changes per move.** MACHINE.md gives no number.

**Not sure**

- `LightLift` starts both lights together but does not keep them level. In simulation they stayed exactly level. They do not
  when they start uneven or when one light's `move_speed` was set alone. If one faults, the other goes on.
- After homing, the lift reads 0 while Light2 is 2 mm lower than Light1, until the first move.
- Whether the lights keep their reference over a restart of the server or of the drive was not tried. I expect a new homing.
- The settings `Sled.move_speed`, `Light1.move_speed` and the like can still be written while the machine is quiet. Nothing moves by it.
- When the server ends or loses the ring, the suction valves go off too. The rule is only about programs that are gone.

**Chosen where MACHINE.md is open**

- The sled finds its reference again after every time it was switched off (the framework's default), and a disable during a move stops it first.
- The sled has no homing acceleration and no torque limit outside homing, so the drive's own hold.
- For the lights a disable during a move is refused, not turned into a stop.
- The homing switch of a light is its positive limit switch, so it also guards the lower end.
- Stopping when the Stop button is pressed is left to the programs.

## 5. Checked on simulated devices

`check/tests/machine.rs`, 14 tests, all pass. The expected wiring, safety bits and safety functions are read from MACHINE.md.

| Checked | How |
|---|---|
| All wired points | Each one alone: right terminal, bit, heading and sense, and no other signal changes |
| Light bars | 100 % is 0, 35 % is 32767, 67.5 % is half way; outside is refused |
| Safety | 33 bits in, 3 bits out; per safety function: state and diagnosis at the fall of SafetyActive are still there after a restart |
| Interlocks 1 to 4 | Both ways round |
| Sled | Drive objects, homing, travel, limits, pause and resume, no speed or torque, two speed changes on the way |
| Rule 5 | At 5, 505, 506.5, 900, 1203.5 and 1205 mm, in motion, without a reference, and with the switch lost during a move |
| Lights | Drive objects, direction, limits, reference kept after a disable, disable in motion refused |
| Supervision | Not before 200 ms; what holds, goes off, stops and stays; refusals; the return of a program |

`check/lift.py` against the running server with `--sim`: passes. It checks `LightLift` (homing, 2 mm offset, level during a move,
76 mm limit), a light moved alone, a profile move of the sled with the bypass on, and the stop when the program ends.
The server ended with exit code 0.

**Not checked**

- Anything on real devices, and the commands for the real ring in `RUN.md`.
- Whether real homing works: the simulated drives end every homing at 0 after a fixed time, without a stopper or a switch.
- The distance sensors' values: only that the three ports are in operation.
- Drive faults and their reset, a failing ring, a device that drops out, and safe torque off.
- The start at which the drive does not hold 1024 pulses yet; the simulated drive already holds them.
- How the headings look on a display, and the debug panel.
- The timing of the cycle.

## 6. The three changes that would have helped most

1. **One reference page for the machine file**, with every table, key, allowed value and default, per device model and block type. The
   text already exists as comments, spread over about ten source files.
2. **One complete example that is checked by a test**, with an axis with homing, a scale, limits, a combined axis, a safety controller
   and every block type. Replace `machines/demo.toml` by it.
3. **Make the protections hold by themselves:** a key that leaves the bypass out, a reference that is dropped when power goes off in
   motion, and a heartbeat that several programs can share. Until then, say so where the keys are described.
