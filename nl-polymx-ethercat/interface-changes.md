# Changes in the gRPC interface and the port since 2026-12-24

What changed in [`machine.proto`](split-architecture.draft/crates/ethercat-grpc/proto/machine.proto) and
[`ethercat-port`](split-architecture.draft/crates/ethercat-port/src) between the version you accepted (vault commit `4e0bf95`,
2026-12-24 13:45) and 2026-12-30, for you to approve or reject. Later changes are put to you before they are built.
What the simplifications would still change is not in here: [their table](split-architecture.simplifications.md#what-the-ideas-change-in-machineproto-and-ethercat-port).

Quotes are your words, from [`device-support-growth.rounds.md`](device-support-growth.rounds.md) unless another source is named.

## Not put to you before they were built

Your decisions (2026-12-30): N3 and N4 go, and are out; N7 is changed to the number `bus.control_loss`, 0 or the cause, in place of `bus.in_control`, with the codes' names made at the start ("Accepted."), done; N10 is decided on 2026-12-31: `#[non_exhaustive]` goes but for `Event`, done; the lists wait for the tests of the simplifications; the others are accepted, N9 with the functions that one crate alone uses moved there
(`cycle_times`, `not_answering`, `is_condition` to `ethercat-server`, done).

| Nr | Interface | Change | Reason | Without it |
|---|---|---|---|---|
| N1 | both | `Description.simulated` | The panel shows that no real machine is behind it | You, afterwards: "I suppose it's alright" |
| N2 | both | The refusal `ACCELERATION_NOT_STATED` | A move takes its acceleration from a setting of its own (G5). Where that holds none, the client is told which of the two settings it is | One refusal for both settings, next to `SPEED_NOT_STATED`, which was there |
| N3 | gRPC | `Read` and `Follow` fail where a call names more targets than the machine has. No new field | A call cannot make the server work through a list of any length | The list is limited only by the size of a message |
| N4 | port | `Updates::wait_at_most`, with the enum `Waited` | Review finding: a command that waits for room in the full queue waited longer than `queue_wait` when the cycle published nothing | The front end times its own wait with tokio's timer; the port needs nothing. The simplification "A call has an answer, a follow has readings" does it so |
| N5 | port | `Update.events` ends at the events reported when the update was taken. No new name | Review finding: a client that starts to follow could get an older value after the present one | The fault comes back |
| N6 | port | `WakesWhenDropped` | Review finding: the mailbox thread could sleep on after its last user was gone | The fault comes back, unless the thread looks by itself every few ms |
| N7 | port | `State.control_loss`, with the struct `ControlLoss` (count, cause, duration, over) | The log line at a loss and a return, which you accepted with the [fallback](failure-fallback.md). Not in gRPC. The log is its only user; the 0.0.5 layer follows `bus.in_control` | The log follows `bus.in_control` at every change and misses nothing, but has no cause to tell |
| N8 | port, seen by clients | A level per device, `<model>@<position>.not_answering` | You decided that a lost device is reported clearly; that it became a target was not put to you | The log alone names the device |
| N9 | port | Five functions that look something up in the description: `function_block_of`, `cycle_times`, `not_answering`, `is_condition`, `not_answering_device` | Used by the front end and the server's log, and by some tests | Each can live in the crate that uses it; the two used by two crates would be there twice |
| N10 | port | `ALL` on six enums, `ONE_OF_EACH` on four, and the library `strum` | Tests check with them that the gRPC crate and the 0.0.5 layer convert every value | A value added to the port could be forgotten in a conversion without a failing test |
| N11 | port | `Mailbox::transfer` and `Answered`: the reply goes to a function in place of a channel | A gRPC call that reads an object or a register, and 0.0.5's `Diagnostics.Read`, hold no thread while they wait | A thread per read that waits |
| N12 | port | `TargetInfo.unit` is a `String`, was a fixed text | The unit comes from the machine file | Units only from a list in the code |

## gRPC: from your decisions

| Nr | Change | Reason, and your decision |
|---|---|---|
| G1 | Kinds: boolean, integer, float, axis (G21). In and out are no kinds any more: `Target.writable` tells it. `Measurement` is `Decimal` | "It would probably be good to have either for both input and output" (2026-12-29); `writable` from the simplifications of 2026-12-30 |
| G2 | Positions, distances, speeds, torques and limits are `double` | On keeping them whole: "I don't see any reason for this" (2026-12-29) |
| G3 | An axis reads as its state; `AxisReading` is gone. Position, speed, torque, move end, held, fault code and safe torque off are targets, the axis's parts | "Spike it, if it seems to work then build it" (2026-12-24) |
| G4 | A new part `<axis>.referenced`. No new field | "An axis that has home counts" (2026-12-28, question 40): the protection has to know it of an axis that is switched off |
| G5 | `MoveTo` and `MoveBy` lose `speed` and `acceleration`; they are the parts `move_speed` and `move_acceleration` | "Spike speed and acceleration as parts" (2026-12-24), adopted the same day |
| G6 | `MoveProfile` and `SpeedChange` are gone, with their feature and their refusal | "`MoveProfile` as a function block that can be added by the machine" (2026-12-24) |
| G7 | The feature `RELATIVE_POSITIONING`: only an axis that lists it takes `MoveBy` | "Treat it the same as a hold" (2026-12-29) |
| G8 | The feature `HOLD`: only an axis that lists it takes `hold` and `resume` | "They're not a hardware feature for the ECOMODUL" (2026-12-30) |
| G9 | A group stops at its first rejection: `REASON_EARLIER_OF_GROUP_REJECTED` | "Build the group that stops at its first rejection" (2026-12-24) |
| G10 | `Rejection.command`: which command of the call was rejected | "Only which command" (2026-12-28, question 3) |
| G11 | `Refusal.function_block` is a name, was a number | "Name over gRPC" (2026-12-28, question 2) |
| G12 | `Rejection.not_reached` with the enum `NotReached`, in place of `REASON_RING_MISMATCH` and `REASON_NOT_EXCHANGING` | The reason on every refused command after a loss of control: "The decision is accepted, go ahead." ([fallback](failure-fallback.md)); one list of causes from the simplifications of 2026-12-30 |
| G13 | `Target.display_group` | "Do it." (2026-12-28) |
| G14 | A safety block's state is the enum `BlockState`, was a number. Since 2026-12-30 a number again, whose names are the target's `codes`, and its diagnosis is the target `<block>.diag` | "Could do, if it's not too much extra code." (2026-12-28; it was 132 lines together with G13) |
| G15 | `ReadRegister` and `WriteRegister`, with three messages, on a server started for debugging | "I'm thinking also register writes", "Writes, but not the EEPROM" (2026-12-28, questions 23 and 26) |
| G16 | `part_of` also ties the two lights to the light lift. No new field | "Yes, queue it behind the debug interface." (2026-12-28) |
| G17 | One `Outcome` for a `Command` call: the cycle, and the rejection if there was one. `Outcomes` and `NotGiven` are gone; a full queue is `REASON_QUEUE_FULL` | "Accepted.", and on the exact messages "This seems right for now." (2026-12-30) |
| G18 | `Rejection.explanation`: the reason in a sentence for a person | The same decision |
| G19 | One `DeviceReply` for the four debug calls, in place of `ObjectReply` and `RegisterReply` | "Accepted." (2026-12-30) |
| G20 | `ReadRegister` and `WriteRegister` take any length that fits in one frame; only two comments changed | "yes" (2026-12-30) |
| G21 | `Kind` is `BOOLEAN`, `INTEGER`, `FLOAT` or `AXIS`; `Value` has `boolean`, `integer` (`int64`) and `float` in place of `digital` and `number`, and `Number` is `Float`. A command gives a target its own kind of value | "I would have three kinds of numbers, integers, floats, and booleans" (2026-12-30); on the change as shown: "build #2" (2026-12-31) |

## Port: from your decisions

The port has the same changes, except G10, G11, G13 and G16, which the front end and the gRPC crate add. What it has beside them:

| Nr | Change | Reason, and your decision |
|---|---|---|
| P1 | `QueuedCommand`: a command the cycle reads says whether it follows in a group | G9 |
| P2 | `AxisCommand<Amount>` with `amount` and `try_map`: decimals from a client, whole numbers of the drive for a driver | G2 |
| P3 | `Value::is_finite`, and `Limits` that hold no value that is not a number | G2: decimals can be infinite or not a number, and the cycle refuses those |
| P4 | `axis_part`: the names of an axis's parts | G3, G4, G5 |
| P5 | `bus_target`: the names of the cycle's own targets. `BusState` is gone | "Add bus state for clients as number targets" (2026-12-24) |
| P6 | Eight times among them: functions, cycle, wake-up and exchange, each of the last period and the longest of a second | Your question of 2026-12-28 how to make the timing available; "Add both" (question 46). Their names are provisional |
| P7 | `bus.in_control` (since 2026-12-30 the number `bus.control_loss`), and `NotReached::AskedFor` for a function block that asks for the start state | The [fallback](failure-fallback.md); "It would probably be good to have this facility" |
| P8 | `Transfer`, `EEPROM_INTERFACE_REGISTERS` and `MailboxError::EepromInterface` | G15 |
| P9 | Four of an axis's conditions are gone: three of speed changes, and safe torque off | G6; safe torque off is a part (G3), so that "unknown" can be told |
| P10 | `Reason`, `AxisRefusal` and `NotReached` display as a sentence and are errors; an `AxisRefusal` becomes a `Reason` with `?` | "This seems like a single line of `thiserror`: `#[from]`"; on a sentence per refusal in the port: "yes" (2026-12-30) |
| P11 | `TargetInfo::new(name, kind)` | "put the function in the port if the TargetInfo definition would get smeared out otherwise": it was written out in nine places |
| P12 | `Value::Integer(i64)` and `Value::Float(Option<f64>)` with `integer()` and `float()`, in place of `Number`, `whole` and `counts`; the field `TargetInfo::measured` is the function `is_measurement()`: a float that no client writes | G21 |
| P13 | Every enum but `Event` lost `#[non_exhaustive]`: a new value is a breaking release of the port | "Yes, remove `#[non_exhaustive]` except on `Event`." (2026-12-31) |
| P14 | Names: the condition `drive_ignored_command`, was `command_not_taken`; `QueuedCommand`, `TargetKind::accepts` and `CycleEnd::read_commands`, were `Taken`, `takes` and `take_commands`; the sentences of `WrongValueKind` and `ServerLate`. `machine.proto`: comments only | One word per meaning: a client sends, a command is queued, the server accepts or refuses, the drive acts or ignores. Approved by you, through the session on the simplifications (2026-12-31) |
| P15 | `Quantity` and `Limits` can be read from a machine file, only with the feature `machine-file` | "Machine file read directly": "Acceptable." (2026-12-30) |
