# Proposals for the open points

For the open points of `server-architecture.unsettled.md` that could be worked out without the hardware. You
asked for them on 2026-12-28 with "keep a focus on simplicity and elegance", so each proposal is the smallest
thing that closes its point, and several are "change nothing". None is built or decided. The session "EtherCAT
architecture explanation" checked a first version against the code on 2026-12-28; its findings are worked in,
and where it corrected a claim of mine the text says so. The first step's call map is its own document,
`first-step-call-map.proposal.md`.

Paths without a folder in front are relative to `split-architecture.draft/crates/`. "The front end" is the
part of the server above the port that serves the clients; "the first step" is the first of the two steps in
which PolyMX switches to the split server.

**Your decisions** (2026-12-28, by the question tool; your words are in `device-support-growth.rounds.md`,
"The walk-through's answers"). The sections below are the proposals as they were put to you.

| # | Point | Proposal | Your decision |
|---|---|---|---|
| 1 | Display groups for PolyMX's targets without one | a function block's name is its signals' group; `group` also on a device | adopted |
| 2 | Marking a condition in the interface | nothing | closed |
| 3 | A function block in the interface | a refusal carries the block's name | adopted |
| 4 | A device's ring position and presence | nothing | closed |
| 5 | Which command of a group was rejected, and a command to an unknown target | the rejection says which command; an unknown name is "not given" | the first only: an unknown name keeps failing the call |
| 6 | The boot id as text, the torque's unit | nothing; the unit text becomes "‰ of rated torque" | boot id closed; torque in percent with decimals (built) |
| 7 | Who may connect and command | no login; local address and SSH; the panel can be started watch-only | every address in development, local and SSH in production, set by the release process; no watch-only argument |
| 8 | A full events queue | a log line | adopted |
| 9 | A followed axis within its travel | following must be named in `features` where a travel is stated; a function block type later | not adopted: "it would add special cases" |
| 10 | The machine's description as a file | a start argument that writes it; behaviour and hardware in a file beside it | in the draft, well separated, as a feature |
| 11 | The Python client | generated stubs and one thin module, no code per machine | now, without the heartbeat helper |
| 12 | The fault code table in the description | keep it | closed |
| 13 | An out-of-range reading's direction | nothing until a client needs it | build it now (two conditions per sensor) |
| 14 | What an axis's move settings start at | not set, unless the axis's signal states them | not adopted: keep the maximum |

## 1. Display groups for PolyMX's targets without one

49 of 152 targets have none: `Sled` and its parts, the three distance sensors, the seven safety blocks, the
safety controller's own stop condition, and the signals of three function blocks.

**Proposal**:
- A function block's name is the display group of its signals, with no key. This also answers the question
  that was asked and not answered.
- `group` is allowed on a `[[device]]`, for its signals and its own targets.
- The order: a target's own signal states a group, else its whole's, else its device's.

PolyMX's file then states "Safety" once on the safety controller and a group on the sled's and the distance
sensors' signals.

**Without any new key**: `group` on about eleven signals covers everything but the function blocks' signals
and the safety controller's own condition, which no signal names.

**Cost**: the key in one more table of the machine file, and the two rules in the front end's lookup.

## 2. Marking a condition in the interface

The panel takes a target for a condition when it is a level a client cannot write, made by the cycle or a
driver, on a device (`ethercat-debug-panel/page/panel.js`, `isCondition`). You: "Isn't the name self
explanatory?"

**Proposal**: nothing. The three facts the panel uses are in the description, and the bypass's condition
`Sled.protection_bypassed`, the case this point waited for, is shown as one without a change. A marker would
be a second statement of what kind, origin and device already say.

## 3. A function block in the interface

A block's signals are found by the prefix `<block>.` against the description's list of blocks, which is exact.
A refusal names its block by the place in that list (`ethercat-grpc/proto/machine.proto`, `Refusal`).

**Proposal**: over gRPC the refusal carries the block's name, as targets go by name there. The port keeps the
number, and the gRPC crate translates. The panel's own lookup then goes.

## 4. A device's ring position and presence

**Proposal**: nothing. The description's list of devices is ordered by ring position and a target's device is
that number, so a position field would say it twice.

**The limit that stays**: after the start a client learns that a device no longer answers
(`bus.exchange_failed`: not every device acknowledged), not which one. A state per device would need the
cycle to read each device's state in every period.

## 5. Which command of a group was rejected, and a command to an unknown target

0.0.5 has no groups: one call, one command. In the split a client can send several commands that are carried
out in one cycle, in order, and the group stops at its first rejection.

Two gaps, found by the explanation session's check:
- The answer to a group holds one outcome without saying which command it is for
  (`ethercat-grpc/proto/machine.proto`, `Outcomes`). After "speed, acceleration, move", an out-of-range
  rejection can be any of the three.
- A command to a name the machine does not have fails the whole call, with the name in the error's text,
  while a rejection reason for an unknown target also exists.

**Proposal**:
- A rejection says which command of the call it is for, by its place in the call. For an abstraction that is
  the client's own command, not the target underneath.
- An unknown name is answered as "not given", with the existing reason and the command's place. Names are
  checked before anything is given, so nothing of the group is carried out; a rejection in the cycle leaves
  the commands before it carried out. The two cases stay distinct in the answer.
- `Read` and `Follow` keep failing the call on an unknown name: they have no outcome to put it in.

## 6. The boot id and the torque's unit

- The boot id uses all 64 bits, which a web page cannot hold as a number; the panel's own program already
  passes it as text. **Proposal**: nothing.
- The torque's unit reads "× 0.1 % of rated torque". **Proposal**: "‰ of rated torque", the same quantity,
  which reads as a unit behind a value.

## 7. Who may connect and command

The interface has no login. A client may command when it states a compatible interface version.

**Proposal**: keep the interface without a login, and settle access by where it listens.
- The address is local to the machine's PC by default, as the trial's default is. The production application
  runs there.
- A person reaches it through SSH with a port forward.
- The debug panel gets a start argument to run watch-only: it then states no interface version, and the
  server refuses its commands by the rule that exists. This is a guard against a stray click, not access
  control, and needs no change in the server.

**What changes against 0.0.5**: its `docker-compose.yml` listens on every address by default, and its README
describes a panel on another PC. That stops working without SSH.

**To know**: an SSH account gives a shell on the machine's PC, which is more than commanding. A second
address that only watches, for the machine's network, was weighed and is left out until someone needs to
watch without SSH; it would also have to refuse reading a device's objects.

**Why no token or certificates**: they need a place to keep secrets on the machine and in every client, and a
way to renew them. Two clients commanding side by side stays as designed: no command goes ahead of another.

## 8. A full events queue

Corrected by the check: I wrote that a follower misses a change without knowing. It does not. At every update
the front end compares each followed target with what the follower was told last and tells what differs
(`ethercat-frontend/src/pump.rs`, `Pump::run`). What is lost for good is a change and its return within the
outage, and no re-send brings that back; a function block latches what a client must not miss.

**Proposal**: the front end logs one line when the port reports dropped changes (`events_lost`), at most once
a second. That line is the whole reaction. You decided on 2026-12-15 that a full events queue "is an error",
and on 2026-12-23 that its fallback "will have to be designed later"; this makes the error visible and
designs no fallback.

## 9. A followed axis within its travel

A followed speed or torque is checked against no limit. PolyMX's axes offer moves only.

**Proposal, now**: an axis whose signal states a travel offers speed or torque following only when its
`features` names it; left out, such an axis offers moves only. Today `features` left out means everything the
driver has, so a new machine with a stated travel would offer following without anyone having chosen it.
This narrows the default you confirmed on 2026-12-28 ("This would probably be fine") for that one case.

**Later, when a machine first names following on an axis with a travel**: a function block type that stops
the axis when its position plus its braking distance at the stated acceleration reaches an end, and still
lets it move back from there. It reads the axis and gives `Stop`, as `collision_protection` does. It is a
function block so that the core stays as it is and a machine that follows without ends, such as a conveyor,
does not add it. It cannot be verified without a drive.

## 10. The machine's description as a file

**Proposal**: the server's start arguments get `--describe`, which writes the description to standard output
and exits without touching the ring. The format is Markdown: a table of targets per display group with kind,
unit, limits and features, then the function blocks with their signals. A machine's repository keeps the
output under `docs/` and regenerates it in a git hook or in CI. Beside it is a file that people write, with
what the description cannot hold: what each function block does, behaviour the interface does not show, and
the hardware facts. Neither ships to the customer.

**What it takes**, more than a printer (found by the check):
- The abstractions join the description only when the front end starts, and `--check` returns nothing. The
  description has to be put together without a ring, or the file would lack PolyMX's light lift.
- What comes from the ring is left out: the devices found, the mismatches, the boot id.
- `--describe` needs the same exception as `--check` from the rule that `--interface` or `--sim` is given.

JSON was weighed: a program can read it, but a program can ask the server.

## 11. The Python client

0.0.5's client has a method per call and does the session's supervision for its user.

**Proposal**: one generic package: the stubs generated from `machine.proto`, and one module of about 150
lines that connects, states the interface version, and offers describe, read, set, a group of commands, and
follow as an iterator. Targets are names; there is no generated code per machine.
- The names a program states are checked against the description when it connects, so a misspelt name fails
  there and not at its first use.
- The module can keep a signal toggling at an interval, for a machine with a `fallback` block; the program
  names the signal and the interval.
- PolyMX's helpers of 0.0.5 (`LightColor`, `set_light`, the slide cycle) are PolyMX's own code on top of the
  package, in its application's repository.
- PolyMX's present client keeps its interface in the first step (`first-step-call-map.proposal.md`).

## 12. The fault code table in the description

**Proposal**: keep it. A client then shows a drive's fault in words without a copy of the driver's table.
0.0.5's severity per row stays out: nothing in the split uses it.

## 13. An out-of-range reading's direction

Today such a reading is "no measurement".

**Proposal**: nothing, until a client needs the direction. Then: two conditions of the sensor, as parts,
which is how every other state of a sensor is told.

## 14. What an axis's move settings start at

Found on 2026-12-28. In 0.0.5 every move carries its own speed and acceleration. In the split a move takes
them from the axis's two settings, and those start at the highest the machine states (`server-architecture.md`,
Axes: "They start at the machine's highest"). On PolyMX's sled that is 0.0.5's `speed_max_uu` and
`accel_max_uu`, which there only bounded what a move asked for. A first move from the debug panel therefore
runs at the maximum.

**Proposal**, a change to that settled rule: the two settings start not set, which a client reads as 0,
unless the axis's signal states `move_speed` and `move_acceleration`. A move while one is not set is refused.
The reasons that exist for it are named for an axis whose machine states no highest speed
(`AxisRefusal::SpeedNotStated`, `AccelerationNotStated`); they become "not set".

**To know**:
- It guards the first move only. Once a client wrote a speed, a later move without one runs at that speed;
  that is the settled rule.
- PolyMX's light lift has no settings of its own. Its file would state the two settings for both lights, or
  a move of the lift is refused until a client wrote all four.

**Why**: the limit says what the axis may do, not what a move should do. Starting at the lowest the limits
allow was weighed: a move would take hours.

## 15. Whole values and values with decimals, read and written

Added on 2026-12-29, not decided in its details. You: "I'd probably do all scalar (percentage) values in
decimal percent, including the lights", and, on the kind that would take: "It seems there are integer values
and floating point values, it would probably be good to have either for both input and output in a more
general sense." The explanation session checked a first version against the code on 2026-12-29; this is the
version with its findings worked in.

**Today**: a whole number can be read or written (`NumberIn`, `NumberOut`). A value with decimals can only be
read (`Measurement`); it may hold none, and its changes are no events. So the lights' brightness, which a
client writes, is a whole number, in per-mille.

**Proposal, first step**:
- One more kind of target: a value with decimals that is written, with a value of its own in the port, so
  that a change of it is an event and it never holds "none". The four are then whole or with decimals, each
  read or written. Names are for the final review.
- Which signal is which: a device's number with a scale is a value with decimals, read or written. An axis's
  amounts stay whole: its move settings, the positions and speeds it is commanded. Corrected by the check:
  the first version's rule "a signal with a scale" would have turned an axis's two move settings into
  decimals, which `move_profile` and the light lift write as whole numbers. A measurement has decimals with
  or without a scale, as today.
- The conversion does the rounding, as it does today: it takes the decimal and gives the driver the
  terminal's counts. No driver and nothing in the device interface changes for the lights.
- A value that is not a finite number is refused in the cycle, for a client and for a function block alike.
  Limits stay whole numbers in the signal's unit and are compared with the decimal itself.
- The kind is stated where a signal gets its scale, and the start refuses a function block that holds a
  whole-number handle on a signal that became a decimal. Without that, such a block would stop the cycle.
- The fallback block, a function block's limit on a signal and the machine file's `limits.value` accept the
  new kind.
- The lights read and are written in percent with decimals.

**What changes for a client**:
- A light is written as 37.5 where it was 375.
- A written decimal does not read back exactly: 37.5 % is 12 287.625 counts, sent as 12 288, read back as
  37.5011. A client that waits for equality no longer gets it. The first step's layer for 0.0.5 rounds to
  whole per-mille, so 0.0.5's clients read back what they set.
- Adding a scale to a signal changes its type for every client, not only its unit.
- A scaled number that is read no longer tells every change as an event. A follower still gets the present
  value; a change that is undone between two readings is lost. No such signal exists on PolyMX.
- Over gRPC a written decimal is a field of its own. The Python client picks the field by the kind the
  description states, so `40` and `40.0` both work on a light.

**Known limit**: no scaled whole number, such as pulses counted as pieces. No machine needs one today.

**Second step, later**: a torque command with decimals and the sled's stopper torque in percent. No PolyMX
axis offers torque, the command's field in the interface would change its type, and the stopper key hides a
factor of ten: `stopper.torque = 1000` means 100 % today and would mean 1000 % under the new unit without
any error. The key gets a new name when that step is taken. A function block that reads a whole axis gets
its torque in whole percent until then.

**Cost of the first step**: medium. The port gets a kind and a value, the cycle's write path a second value
type with its check and conversion, the gRPC interface a kind and a field (additive), the panel a field that
takes decimals, the Python client the choice of field.

**Alternatives**: written values in whole percent (small; the lights get 100 steps where 0.0.5 gives 1000);
leave written values whole and the lights in per-mille (nothing). One number type for everything was
weighed and is not better: it drops the distinction you asked for, and a count would have to refuse 1.5.

**Asked again**: a virtual signal that holds a value with decimals. It was postponed on 2026-12-22 because
this kind was missing. Once the kind exists it is one more small piece; without it, a function block that
stands between a client and a light gets the client's value as a whole number, so 100 steps.

**Your answers so far** (2026-12-29): no exception for an axis ("I don't see any reason for this"), so an
axis's commanded position, distance, speed and torque and its two move settings take decimals as well, which
makes the torque command part of the one step; a client that waits for equality has a bug, since it gets the
outcome of its command; a scale changing a signal's type is "a fine tradeoff"; a virtual signal with
decimals: "Probably yes." Open: whether a scaled signal can be stated to stay whole.

**Decided** (2026-12-29): built in one step, with no exception for an axis and no way to state that a scaled
signal stays whole. On pulses scaled to pieces you said a virtual signal fits better; no better example of a
scaled whole number was found.
