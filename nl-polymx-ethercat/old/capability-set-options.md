# How clients address the machine: two axes, three options

**Status (2026-12-03): overview.** The choice on the kinds axis was made on 2026-11-11 (closed). This note
records what the options are, what each costs, and the two tests run on 2026-12-03.

## The two axes

A client call names a *target* (`FlipperUp`, `Sled`) and does something to it that depends on its *kind*
(digital output, axis). Each of the two can be fixed in the protocol or come from somewhere else.

| Axis | Fixed in the protocol | Not fixed in the protocol |
| --- | --- | --- |
| **Names**: which targets exist | Every target is an enum value or its own service | Targets are listed in `machine.toml` and reported by the server |
| **Kinds**: what a target can do | A fixed list of kinds, each with fixed signals and commands | Each driver declares its own signals and commands |

The axes are independent. Three of the four combinations make sense:

| | Names in the protocol | Names from the machine file |
| --- | --- | --- |
| **Kinds fixed** | Option 1 | Option 2 |
| **Kinds declared by drivers** | (not sensible: fixed names with unknown shapes) | Option 3 |

## The three options

### Option 1: names and kinds in the protocol

What most of today's server does.

```proto
enum Input { Start = 0; Stop = 1; ... FlipperVacuumPresent = 4; ... }
message GetInputRequest { Input input = 1; }

service Sled      { rpc Home (Empty) returns (Empty) {} ... }
service LightLift { rpc Home (Empty) returns (Empty) {} ... }
```

`io.proto` has one enum per kind with every signal in it. Each axis is its own service, and the two already
differ: `Hold`, `Resume` and `MoveProfile` on the sled; `Enable`, `Disable` and `SetOffset` on the light lift.

### Option 2: kinds in the protocol, names from the machine file

The split proposal's closed set. Today's `signal.proto` already works this way for digital and analog signals.

```python
client.digital_out("FlipperUp").set(True)      # sketch
client.axis("Sled").move_to(position_mm=100, speed_mm_s=200)
```

The protocol knows "digital output" and "axis". It doesn't know `FlipperUp` or `Sled`; the server reports them
in its description.

### Option 3: neither in the protocol

The open set.

```python
client.command("FlipperUp", "set", value=True)  # sketch
client.command("Lift", "move_absolute", setpoint=100, velocity=50)
```

The protocol knows only "target", "signal" and "command". Each driver declares what its targets offer, and the
server reports that in its description.

## Comparison

| | Option 1 | Option 2 | Option 3 |
| --- | --- | --- | --- |
| A wiring change (signal added, renamed, moved) | Protocol and client release | Machine file only | Machine file only |
| A new device model of an existing kind | Protocol and client release | Driver only | Driver only |
| A device with a new shape | Protocol and client release | Change in port, protocol, client and panel | Driver only |
| Generic part reusable for another machine (M1) | No: the protocol holds PolyMX names | Yes | Yes |
| A machine brings a driver from its own repo (M4) | No | Only for existing kinds | Yes |
| Wrong target name caught | At type-check time | At runtime, or at type-check time with a generated client | Same as option 2 |
| Wrong command, argument or value type caught | At type-check time | At type-check time | At runtime |
| Client code written without a server | Yes | Yes for shapes; names need the machine file | Needs the server's description or a saved copy |
| Compatibility check (R8) | Protocol version | Protocol version, plus a fingerprint of the machine file | Fingerprint only; the protocol version says nothing |
| Same code works on two targets of one kind | No: the two axis services differ | Yes | Only if their drivers use the same names |
| Device-specific extras (vendor drive functions, IO-Link parameters) | A new RPC each | Lost, or an optional field on the kind | Exposed as declared |
| Generic tools (debug panel) | Hand-built per signal | One widget per kind | Generic widgets only; can't tell that five signals are an axis |
| Rules bind targets | Compile time | Kind at compile time, name at startup | Name and shape at startup |
| Machine facts stated twice | Yes: enum and machine file | No | No |

## Middle forms

- **Option 2 or 3 with a client generated from `machine.toml`.** Gives typed names, and for option 3 typed
  shapes, without putting either in the protocol. Costs a build step and a check that client and server were
  generated from the same file. Proposals D, E and F in `generic-api-proposals.md` did this.
- **Option 2 with one generic escape kind** (a named parameter read and write, or a named custom command).
  Covers device extras without opening everything. Risk: it becomes the place everything goes.
- **Option 3 with naming conventions per kind** that drivers must follow. This is option 2 enforced by review
  instead of by types.

## How well a language model writes client code against each

Two tests on 2026-12-03, options 2 and 3 only. Each run: one model, one attempt, no running of code, three
functions against a simulated machine with 39 targets, scored by hidden tests. The model got the client
library's source, the machine file and the task text; for option 3 also a saved copy of the server's description.

| Test | Option 3's drivers | Model | Option 2 passed | Option 3 passed |
| --- | --- | --- | --- | --- |
| 1 | Same names for the same kind of device | Haiku | 5 of 5 | 5 of 5 |
| 1 | | Sonnet | 5 of 5 | 5 of 5 |
| 2 | Two axis, two output and two sensor models, each with its own names | Haiku | 5 of 5 | 3 of 5 |
| 2 | | Sonnet | 5 of 5 | 5 of 5 |

- **Option 3 cost about 11% more tokens and 25% more time in every cell**, because the model also reads the
  description (565 lines for 39 targets).
- **Both failures were the same mistake.** The model wrote one helper for both axes and left one of the sled's
  names in it (`moving` where the lift has `in_motion`; `home` where the lift has `reference`). It fails at the
  first call on the lift, and only at runtime.
- **No run got a target name wrong**, so the tests give no evidence that names in the protocol (option 1) help.

Limits: five runs per cell; the driver names in test 2 were chosen by Claude; option 1 was not tested; the
repair loop after a mistake was not tested. The rig was in a scratch directory and is not kept.

Published evidence points the same way, indirectly: wrong names and types are the main error class in
model-written code (94% of compile errors in one study), and a checker that rejects them offline helps more than
type information in the prompt does. Sources are in the Claude session of 2026-12-03.

## Where the project stands

- **Today's server** is option 1 for `Io`, `Sled` and `LightLift`, and option 2 for `Signal`. `DistanceSensor`
  is neither: it addresses a sensor by port number, with no name.
- **The split proposal** is option 2 (closed kinds, answered 2026-11-11; names from the machine file).
- **Option 1 can't stay** if the generic part is to be reused: M1 is a verified Must and a protocol with PolyMX
  names breaks it.
- **Between 2 and 3**, the tests say a model handles both when drivers of one kind share names, and that option
  3 fails at runtime when they don't. That supports option 2, or option 3 only with enforced naming per kind.
