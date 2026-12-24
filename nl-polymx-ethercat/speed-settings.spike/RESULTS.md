# Spike: speed and acceleration as parts of an axis, speed changes as a function block

Built on 2026-12-24 on your request ("Spike speed and acceleration as parts on the iX7NH, with `MoveProfile`
as a function block that can be added by the machine. I would make the set-point replacement also a behavior
in the function block, as that makes the driver more general."). A throwaway copy of
`split-architecture.draft/`; nothing in the trial was changed. The copy's `README.md`, `REPORT.md` and
`BRIEF.md` are the trial's and do not describe the spike.

**Result: it works on the simulated iX7NH, and it removes more than it adds below the function block.**
`MoveProfile` is gone from the port and the driver. The driver has one new rule, and the function block
serves 0.0.5's `Sled.MoveProfile` with one group of commands. Three of 0.0.5's promises change shape; they
are in section 5.

## 1. What was built

- **Two settings per axis, kept by the cycle.** `<axis>.move_speed` and `<axis>.move_acceleration` are
  parts of the axis: numbers a client or a function block writes, in the axis's unit. They start at the
  highest the machine states for the axis and are held to the same limits. A `MoveTo` or `MoveBy` that names
  no speed or acceleration gets the setting; the cycle fills it in before the conversion. No driver code:
  the configuration declares them for every axis a device binds (`start/config.rs`, `move_setting`), the
  start gives them their limits and first value (`start/mod.rs`), the cycle uses them (`cycle/io.rs`,
  `with_move_settings`).
- **A move given during a move replaces it**, in the iX7NH driver (`ix7nh/mod.rs`, `accept_move`): the same
  target at another speed, or another target. The drive takes it while it moves, by the Change Set
  Immediately handshake that `MoveProfile` used. One given before the drive has taken the move before is
  refused as busy.
- **`MoveProfile` removed** from the port (`AxisCommand::MoveProfile`, `SpeedChange`, `MAX_SPEED_CHANGES`,
  `AxisFeature::MoveProfile`, `AxisRefusal::InvalidProfile`, three conditions), from the conversion, and from
  the iX7NH driver with the module `speed_changes.rs`.
- **The function block `speed_changes`** (`ethercat-realtime/src/functions/utility.rs`), which a machine adds
  for an axis. Its parameters are client-writable virtual signals, as you decided: `<name>.at_1`,
  `<name>.speed_1`, `<name>.at_2`, `<name>.speed_2`, and `<name>.count`, the number of changes the next move
  has. It reads the axis every cycle and, when the axis passes a change's position, gives the axis the same
  move again at the change's speed. `<name>.failed` is a read-only level.
- **The ECOMODUL driver was removed from the copy**, with its tests. Converting it was not asked; stubbing it
  would have been more work than removing it. So were the crates the spike does not need (front end, gRPC,
  PolyMX, demos, bus recorder).

## 2. Numbers

**Tests** (simulated drive, `--no-default-features`):

| | Trial | Spike |
|---|---|---|
| `tests/ix7nh.rs` | 115 | 131 |
| of those, unchanged and passing | | 109 |
| removed with `MoveProfile` or the old rule | | 6 |
| new | | 22 |
| Whole workspace of the copy | | 432 passed, 0 failed, 1 ignored |

Only one old test changed because of the replacement rule: `a_move_during_a_move_is_refused`. The other five
removed tests were `MoveProfile`'s own.

**Lines against the trial** (added / removed):

| Where | Added | Removed | What |
|---|---|---|---|
| Port | 2 | 46 | `MoveProfile` and what belongs to it, removed |
| Realtime: conversion | 3 | 26 | `MoveProfile`, removed |
| Realtime: cycle, configuration, start | 116 | 4 | the two settings |
| Realtime: the function block | 228 | 2 | `speed_changes` |
| iX7NH driver | 28 | 65 | the replacement rule in; the change list out |
| Shared `speed_changes.rs` | 0 | 237 | removed (112 of them its unit tests) |
| `given_up.rs`, `lib.rs`, simulated drive | 7 | 12 | |
| `tests/ix7nh.rs` | 381 | 157 | |

Server code without tests: about 384 added, 280 removed (392 removed counting the module's unit tests). Of
the added lines, 228 are the function block, which a machine that has no speed changes does not use. The
port and both drivers lose `MoveProfile` entirely once the ECOMODUL is converted too; its driver names it in
14 places.

## 3. What became simpler

- **The driver.** It keeps no list of changes, watches no positions, and has three conditions fewer. Its new
  rule is one branch: a move during a move, once the drive has taken the move before, becomes a replacement
  set-point.
- **The port.** One command, one feature, one refusal and three conditions fewer. `AxisCommand` is no longer
  sized by the array of speed changes.
- **Speed is readable and settable as a target.** A debug panel can show and set it without sending a move.
- **Hold and resume** carry no list of changes any more.

## 4. What became harder, or had to be defined

- **A write to a setting during a move** is for the next move. Tested. Making it apply at once is a
  function block's choice: it gives the move again.
- **Start values.** The highest the machine states. Where it states no highest speed the setting starts at
  0, which means "none": a move without a speed is still refused as `SpeedNotStated`. A client cannot write
  0 or a negative number (tested: out of range).
- **Two clients.** The settings are shared, and the last write wins. A client that gives its writes and its
  move in one group gets them taken by one cycle together, so its own move is made at its own values.
- **A move still may name its own speed.** I kept the optional fields. Removing them takes: every test and
  client that names a speed (the trial's `tests/ix7nh.rs` alone calls its helper for such a move about 30
  times) becomes a write and a move; the function block would write the setting and then give the move; and the
  move a driver gets still needs a speed, so either the fields stay for drivers and a client's `Some` is
  refused, or the command a client gives and the move a driver gets become two types.
- **Numbers.** A setting is a number of 32 bits with a sign; a move's speed has no sign. Speeds above
  2 147 483 647 cannot be set. The iX7NH's highest is far below that.
- **The settings have no unit in the description.** The unit of an axis is a fixed text, so "per second"
  cannot be made from it.
- **They are declared for every axis**, also one that takes no moves, because the configuration declares
  them when the device binds and the axis's features are known only at the start. On such an axis they stay
  0 and unused.
- **What a client does for the PolyMX return stroke.** Today one `MoveProfile` command. Now a group that one
  cycle takes together: the changes, their count, the move. Written out in full that is six commands for
  two changes. The positions and speeds keep their values, so a client that leaves them alone sends two
  commands per stroke: `count = 2` and the move.

## 5. 0.0.5's promises (`docs/CONTINUOUS_SLED_PROFILE.md`), one by one

| Promise | With the function block |
|---|---|
| The changes belong to one move; a later plain move changes no speed | Kept. The block sets `count` back to 0 when the move ends. Tested |
| A stop, a fault or the loss of the power stage discards them | Kept, tested for each. They are also dropped when no move starts in the period they were given in |
| Changes not strictly between start and end, in travel order, are refused | Kept, before the move starts: the block refuses the move command and drops the changes. Tested. It needs the move to come in the same group after the changes |
| One or two changes | Kept: a count above two is refused |
| A hold is refused while such a move runs | Kept for a client's hold. A function block's hold does not pass the check; the block then drops the changes. The trial had gone the other way (a held move kept its changes); that behaviour is not carried |
| A change the axis cannot follow halts the axis and ends in Error until a home | **Changed.** The block stops the axis, raises `<name>.failed` and refuses every command that would move the axis until it is homed. The axis reads Idle, not Error: a function block cannot put an axis in a fault. A layer that serves 0.0.5's interface has to show `failed` as its Error |
| Speeds within the drive's cap, an overspeed refused | **No longer refused before the move starts.** A virtual signal has no limits, so a change's speed beyond the axis's highest is found only when the change is due: the cycle rejects the replacement and the block stops the axis. Tested. Limits on a virtual signal (postponed on 2026-12-22) would close this |
| The set-point handshake must finish within a second | Kept by the driver's own deadline (`command_not_taken`, Error) |
| A change starts a ramp; the speed is reached later | Same |

One more difference: the block gives the replacement with the axis's `move_acceleration` setting. A move that
named an acceleration of its own continues at the setting after its first change. A layer serving 0.0.5
writes the setting in the same group.

## 6. Timing

The change reaches the drive in the same period as today. Measured in the spike: the simulated drive has
latched the new speed two periods after the reading first shows the axis past the change (test
`a_change_is_latched_by_the_drive_two_periods_after_the_reading_shows_the_axis_past_it`). Today's driver, by
reading its code and not measured side by side: it notices the crossing in the same period's decode, and
from there both take the same two steps (drop the set-point bit, then raise it). The function block runs
after the decode and before the encode of the same period, so nothing is added.

A function block that only a client's command triggers would be later; this one decides from the reading.

## 7. Does it carry over to the ECOMODUL?

Yes, by reading; not built. The ECOMODUL driver already sends a replacement set-point while moving: a speed
change makes it arm the same target again at the new speed (`ecomodul/mod.rs:1161-1171`) and send it with
Change Set Immediately (`:1199-1208`). What it lacks is the entry: `move_to` refuses a move while one runs
(`:939-946`). Taking one while the phase is `MoveRunning`, as the iX7NH now does while `PpMoving`, is the
same small change. Whether the real drive takes a same-target replacement is as unverified as on the iX7NH;
0.0.5 never used it on the lights.

The two drivers do not get this "by construction" today: each has its own handshake phases, so each needs
the branch. Three ways to make it hold:

1. **A shared test both drivers run.** The three tests of the rule are written against the port, not the
   driver; one module run for each drive's rig would hold both to it. Cheapest.
2. **A capability the driver states.** "Takes a move during a move" beside `wraps` and `keeps_reference`;
   the function block's axis is checked at the start, and a driver that lacks it stops the start with a
   named problem, as for a feature today.
3. **Shared code.** The profile position handshake as one piece both drivers use, as the power stage and
   the deadlines already are. The rule then lives once. The two handshakes differ (the iX7NH settles for a
   few periods and latches Halt), so this is the largest step.

I would do 1 and 2 with the ECOMODUL's conversion and leave 3 for when the handshakes are next touched.

## 8. Alternatives for the function block, weighed

- **Parameters as client-writable signals, armed per move** (built). Matches 0.0.5's command and its
  promises; costs a client one to five more commands in the group.
- **A speed zone fixed in the machine's code** (drafted, not kept): a stretch of the travel passed at its own
  speed, with a switch signal or a direction. A client sends only the move. It cannot serve 0.0.5's
  `MoveProfile`, whose changes are the caller's, and the rule "for one move only" has no meaning for it.
- **Both**: the machine's code gives the first values of the signals (built as the function's `first`
  argument). PolyMX's values could sit there, and a client would only write the count.
- **The replacement in the function block alone, with no rule in the driver**: not possible. A function
  block reaches the drive only through commands, so the driver has to take a move during a move. That one
  branch is what stays in each driver.

## 9. What does not work, and what is not done

- **A rotary axis.** The block gives the replacement without a direction, so the shortest way is chosen
  anew and can turn the axis round. `MoveProfile` was refused on a rotary axis too.
- **A move a function block gives** (not a client) passes no `on_command` check, so its changes are not
  checked against start and end.
- **Not built:** the ECOMODUL; the front end, the gRPC interface and PolyMX's crates on the changed port; a
  layer that serves 0.0.5's `MoveProfile`; the fields' removal from `MoveTo`; a conversion that is not
  linear (the settings were tested with the linear one only).
- **Not verified on a drive:** everything; the simulated iX7NH only.
- The shared build folder grew to 3.4 GB with the second workspace; the quota was not hit.

## 10. Seen in the trial, not changed

- `ethercat-devices-axis/src/ix7nh/mod.rs:537` and `ecomodul/mod.rs:866`: each driver fills in the machine's
  highest speed for a move that names none. With the settings in the cycle that is the same rule a second
  time; it stays reachable only where a setting is 0. Low urgency.
- `ethercat-devices-axis/tests/ix7nh.rs` (`a_held_move_makes_the_speed_changes_still_ahead_of_it_after_a_resume`):
  the trial lets a move with speed changes be held, where 0.0.5's document refuses the hold. Whether that
  was decided is not in the notes I read. To confirm.
- `ethercat-realtime/src/cycle/io.rs:178`: one doc line runs past the line length. Cosmetic.
