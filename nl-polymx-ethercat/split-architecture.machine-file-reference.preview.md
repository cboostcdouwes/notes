# The machine file

## The file

The keys at the top of the file and its tables.

- `machine`: `"text"`, required. The machine's name.
- `period_us`: `whole number`, required. The period of the cycle, in microseconds.
- `allow_undeclared_devices`: `true | false`, false where it is left out. The file may leave ring positions out, and the devices there stay in PRE-OP. For a test bench; a machine's own file declares its whole ring.
- `realtime`: table. The sizes of the realtime part's queues, and when control of the machine is lost. What is left out keeps the server's own value.
- `realtime.max_commands_per_period`: `whole number`. How many commands one period takes: the size of the command queue.
- `realtime.max_unprocessed_periods`: `whole number`. For how many periods the front end may fall behind before readings are lost.
- `realtime.mailbox_requests`: `whole number`. How many reads and writes of devices' objects may wait.
- `realtime.control_lost_after_ms`: `whole number`. How long after the last whole exchange with the ring every output goes back to its start value and every axis is stopped and switched off.
- `clients`: table. How long clients may keep things waiting. What is left out keeps the server's own value.
- `clients.unread`: `whole number`. How many readings a client may leave unread of what it follows with one call.
- `clients.queue_wait_ms`: `whole number`. How long a command waits for room in the command queue.

## `[[device]]`

A device on the ring, couplers included, with the keys of its model.

- `position`: `whole number`, required. Its place in the order of the cable, from 0.
- `model`: `"text"`, required. One of the models below, or one the machine's own server adds.
- `group`: `"text"`. The group a front end shows the device's signals and its own targets in, where a signal has none of its own.

### Of the model `EK1100`, `EL1008`, `EL1084`, `EL2008`, `EL4002`, `EL9410`

None beyond its signals.


### Of the model `EK1960-0000`

The widths of the standard entries that the safety project maps.

- `inputs`: `whole number`, required. Standard signals this server reads from the safety logic: the width of the 0xF688 entry the safety project maps, unused bits included.
- `outputs`: `whole number`, required. Standard signals this server writes to the safety logic: the width of 0xF788.

### Of the model `EL6224`

What is connected to the master.

- `sensors`: `[{ port = whole number, sensor = "text" }, ...]`, required. The ports that carry a sensor. A port not listed is left as the master starts it.

### Of the model `ECOMODUL`

How the module's axes are set.

- `axis`: table. One table per axis that has a signal, under the axis's number: `axis.1` and `axis.2`.
- `axis.<name>.increments_per_revolution`: `whole number`, required. The drive's position scale: increments per motor revolution (0x608F:01), written at startup and read back. Every position of the axis is in the increments it defines.

### Of the model `iX7NH`

What is wired to the drive and how it is set up: the drive's table in the machine file.

- `positive_limit`: table. The switch that prohibits travel in the positive direction. Without one, startup takes the function off every input: the drive's stored assignment is a normally closed contact, which with nothing wired reads asserted and blocks every move.
- `positive_limit.input`: `whole number`, required. The input as the drive numbers it: DI#1 is 1.
- `positive_limit.normally_closed`: `true | false`, required. Normally closed (the drive's contact B) rather than normally open.
- `negative_limit`: table. As `positive_limit`, for the negative direction.
- `negative_limit.input`: `whole number`, required. The input as the drive numbers it: DI#1 is 1.
- `negative_limit.normally_closed`: `true | false`, required. Normally closed (the drive's contact B) rather than normally open.
- `encoder_output_pulses`: `whole number`. Pulses per motor revolution on the drive's encoder output (0x2422), where something is wired to it. Startup saves a changed value in the drive, which takes it at its next power-on. Without one the drive's stored value stays.

## `[signal.<name>]`

A signal of a device, with the keys of the device's model.

- `device`: `whole number`, required. The ring position of its device.
- `kind`: `"text"`. When given it must be the kind the device declares for the signal.
- `group`: `"text"`. Which signals a front end shows together.
- `active_low`: `true | false`, false where it is left out. The signal is true when its wire is low. For a boolean signal, read or driven.
- `mode`: one of these, "linear" where it is left out. How the axis's positions run.
  - `"linear"`: Positions that keep counting: along a travel, or without limits where the machine states no travel.
  - `{ rotary = { turn = whole number } }`: The axis's position starts over after every turn, so a position is one place of the turn: a rotary table. Its position reads from zero up to the turn; a move to a position goes there the way round the move says (`MoveTo`), and a move by a distance, where the axis takes one, goes that far, however many turns that is. `turn` is one turn in the unit the axis is shown in: 360 where that is a degree. Only a drive that starts its own position over after every turn has one: its driver tells it to (`wraps`). Not built yet: the start of a machine that states one panics before it touches the bus.
- `keeps_reference`: `true | false`, false where it is left out. The axis's reference still holds after its power stage was off: nothing moves the axis then. Left false, the axis is homed again after every time its power stage was off. An axis whose power stage goes off before it stopped is homed again in any case. Only a driver that can keep the reference takes it; with any other the start reports a problem of the configuration.
- `features`: `["positioning" | "speed" | "torque" | "relative_positioning" | "hold", ...]`. What the axis offers clients and function blocks, of what its driver has. The start reports a problem of the configuration where the driver lacks one of them or none is named, and the cycle rejects every command of another feature. Left out, the axis offers every feature its driver has.
- `homing`: table. How the axis finds its reference, in the axis's unit. A driver that homes its axis needs it. The sides its method names are the drive's own, also where the axis's scale is reversed: the method is the drive's run, with the drive's switches.
- `homing.method`: one of these, required. What an axis takes as its reference when it homes: the same name on every drive, whatever number the drive has for it. A drive that has no such method stops the start.
  - `"here"`: Where the axis stands. Nothing moves.
  - `{ index_pulse = { towards = "negative" | "positive" } }`: The motor's next index pulse in this direction.
  - `{ limit_switch = { at = "negative" | "positive", at_index_pulse = true | false } }`: The limit switch at this end of the travel.
  - `{ stop = { at = "negative" | "positive", at_index_pulse = true | false } }`: The mechanical stop at this end of the travel, which the axis drives into.
  - `{ home_switch_to_end = { on_side = "negative" | "positive", reference = { index_pulse = "negative" | "positive" } | { passing = "negative" | "positive" } } }`: A home switch that changes at one point of the travel: on everywhere on one side of that point, off on the other.
  - `{ home_switch_in_travel = { search_towards = "negative" | "positive", stretch_end = "negative" | "positive", reference = { index_pulse = "negative" | "positive" } | { passing = "negative" | "positive" } } }`: A home switch that is on over a short stretch of the travel. The reference is at one end of that stretch.
  - `{ drive_specific = whole number }`: A method only this drive has, by the drive's own number.
- `homing.switch_speed`: `number`, required. The speed while the axis searches the switch or the stop.
- `homing.zero_speed`: `number`. The speed while it searches the reference point after that, for a method that does.
- `homing.acceleration`: `number`. The acceleration of the homing run, for a drive that takes one.
- `position_window`: `number`. How close to its target the axis counts as there, in the axis's unit.
- `disable_while_moving`: one of these, "stop_first" where it is left out. What a `Disable` does that is sent while the axis moves or homes.
  - `"refuse"`: The command is rejected as `Busy`: whoever sent it stops the axis first. An axis that has not slowed down for its stop within a second accepts it, and is switched off in motion.
  - `"stop_first"`: The axis is stopped, and its power stage is switched off once it no longer moves. Until then the axis accepts a `Stop` and a `Disable`, which change nothing, and rejects every other command as busy.
  - `"at_once"`: The power stage is switched off in motion, as the drive does it.
- `scale`: table. The unit the signal is shown in, and what of it the device's numbers stand for. For an axis, a measurement or a number.
- `scale.unit`: `"text"`, required. The unit the signal is shown in.
- `scale.device`: `whole number`. So many of the device's units stand for `units` of the signal's. Negative for a device that counts the other way round.
- `scale.units`: `whole number`. 1 where it is left out.
- `scale.points`: `[[number, ...], ...]`. In place of `device`, for a number and not for an axis: `[[0, 100], [32767, 35]]`, the device's number and the value it stands for, straight between two points.
- `limits`: table. `limits.position = { min = 0, max = 1207 }`, one key per quantity, in the unit the signal is shown in, both ends included; an end that is left out is open. An axis has a `position`, `speed`, `acceleration` and `torque`, a number that is written a `value`.
- `limits.<name>.min`: `number`.
- `limits.<name>.max`: `number`.

### On a device of the model `EK1100`, `EL1008`, `EL1084`, `EL2008`, `EL4002`, `EL9410`

Where on the terminal the signal is.

- `channel`: `whole number`, required. Counted from 0, where the terminal's label counts from 1.

### On a device of the model `EK1960-0000`

What wires a signal to the controller: a standard signal (`channel`) or a function block (`state`, `diag`).

- `channel`: `whole number`. The bit of the standard entry, counted from 0.
- `output`: `true | false`, false where it is left out. Standard signals only: the server writes the channel instead of reading it.
- `stop_trigger`: `true | false`, false where it is left out. Inputs only, at most one per device: the input whose fall marks the period every `at_stop` part is latched in: the fall of the level as the machine reads it, so of an `active_low` input the rise of its wire.
- `state`: `"text"`. The entry with the block's state, `"0xF188:01"`. The server's log lists the entries at its start.
- `diag`: `"text"`. The entry with the block's diagnosis, `"0xF18C:01"`.

### On a device of the model `EL6224`

What wires a signal to the master: the port its sensor is on. The signal names the sensor: its target is the sensor's first signal, and each other signal of the sensor is a target named `<signal>.<the sensor's name for it>`, described as a part of the first.

- `port`: `whole number`, required. Counted from 0, where the terminal's label counts from 1.

### On a device of the model `ECOMODUL`

What wires a signal to the module: which axis it is, and what its table states of that axis beside what every axis's does: what is wired to the axis, and its motor.

- `axis`: `whole number`, required. Which axis of the module: 1 or 2.
- `end_stop`: table. When a homing method that drives into an end stop counts it as found. Required by those methods, refused by the others.
- `end_stop.current`: `whole number`, required. Motor current (0x2699:01), in the drive's current scale (0..=16383, see 0x6078 in the manual).
- `end_stop.time_ms`: `whole number`, required. How long that current must flow (0x2699:02), in ms.
- `inputs`: table. The axis's switches, by the module's inputs they are wired to.
- `inputs.positive_limit`: table. A switch wired to one of the drive's digital inputs.
- `inputs.positive_limit.input`: `whole number`, required. The input, numbered across the whole module as the drive and ECOSTUDIO number them (1..=8), not per axis: the bench's axis 2 has its first input at 3.
- `inputs.positive_limit.normally_closed`: `true | false`, required. Normally closed rather than normally open (0x2170).
- `inputs.negative_limit`: table. A switch wired to one of the drive's digital inputs.
- `inputs.negative_limit.input`: `whole number`, required. The input, numbered across the whole module as the drive and ECOSTUDIO number them (1..=8), not per axis: the bench's axis 2 has its first input at 3.
- `inputs.negative_limit.normally_closed`: `true | false`, required. Normally closed rather than normally open (0x2170).
- `inputs.reference`: table. The reference (home) switch.
- `inputs.reference.input`: `whole number`, required. The input, numbered across the whole module as the drive and ECOSTUDIO number them (1..=8), not per axis: the bench's axis 2 has its first input at 3.
- `inputs.reference.normally_closed`: `true | false`, required. Normally closed rather than normally open (0x2170).
- `rated_current`: `whole number`. The motor's rated current, in the drive's current scale (1..=16383, see 0x6078 in the manual): the current that makes its rated torque. The drive takes a current to follow, not a torque, and has no object for the motor's rated current, so an axis follows a torque only where this is stated.

### On a device of the model `iX7NH`

What the table of the drive's one signal states of the axis, beside what every axis's does.

- `stopper`: table. When a homing method that drives into a stopper counts the stopper as found. Required by those methods, refused by the others.
- `stopper.torque_percent`: `number`, required. Torque limit while driving into the stopper (0x2409), in percent of rated torque like every torque of the axis, with the decimal the drive resolves.
- `stopper.hold_ms`: `whole number`, required. How long the torque is held (0x240A), in milliseconds.

## `[combined_axis.<name>]`

Several axes that clients command as one, each of which stays a signal they command on its own.

- `group`: `"text"`. The group a front end shows it in, with its axes, where they have none of their own.
- `axes`: `{ <name> = number }`, required. `{ Light1 = 0, Light2 = 2000 }`: each axis with where it stands when the combined axis stands at 0, in the unit the axes share. A move sends each as much further. The position that is read comes from the first.

## `[function.<name>]`

A function block: its `type`, and the keys of that type. The blocks run in the order of the file, and the last has the last word.

- `type`: `"text"`, required. One of the types below, or one the machine's own server adds.

### `type = "mutually_exclusive"`

Refuses to switch an output on while another of its members is on.

- `members`: `["text", ...]`, required. The outputs of which at most one is on.

### `type = "held_guard"`

A guard a client applies and releases, which refuses commands in between.

- `require`: `{ <name> = true | false }`, {} where it is left out. `{ DoorClosed = true }`: the levels that must hold when a client applies the guard.
- `refuse`: `["text", ...]`, required. The signals that take no command while it is applied.

### `type = "collision_protection"`

Keeps an axis and an actuator that comes down on its path apart. A client lifts the protection by switching `<name>.bypass` on.

- `axis`: `"text"`, required. The axis that passes under the actuator.
- `partly_under`: table, required. Where the axis is partly under it, so that the actuator would come down on its edge.
- `partly_under.from`: `number`, required.
- `partly_under.to`: `number`, required.
- `lowers`: `"text"`, required. The output that lowers the actuator.
- `confirms_clear`: `"text"`, required. The input that is on while the actuator is out of the axis's path.

### `type = "move_profile"`

Moves of an axis that change speed on the way. A client sends the changes with each move. It comes before a `collision_protection` of the same axis.

- `axis`: `"text"`, required. The axis it moves.

### `type = "fallback"`

What happens when no client toggles `<name>.heartbeat` any more. What it lists refuses commands until the heartbeat is back. It comes last.

- `quiet_ms`: `whole number`, required. How long the heartbeat may keep one level, in milliseconds.
- `set`: `{ <name> = true | false | whole number | number }`. `{ Valve = false, Light = 1000 }`: what outputs are set to.
- `hold`: `["text", ...]`, [] where it is left out. The outputs that keep what they have.
- `stop`: `["text", ...]`, [] where it is left out. The axes that are stopped.
