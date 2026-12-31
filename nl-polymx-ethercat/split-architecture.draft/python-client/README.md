# Python client for a machine on the generic EtherCAT server

One package, `ethercat_machine`, for every machine. A target is its name, and what a machine has
comes from its description at run time, so nothing here is generated per machine. What every call
and value means is in the interface itself: `../crates/ethercat-grpc/proto/machine.proto`.

## Install

From a checkout of this repository, since the build generates the messages and the stub from the
interface's proto file and takes the package's version from `INTERFACE_VERSION` beside it:

```
pip install ./python-client
```

Nothing generated is kept in the repository. An editable install (`pip install -e`) writes the
generated modules into `src/ethercat_machine/`, where git ignores them.

## Example

```python
from ethercat_machine import Rejected, axis, connect

with connect("127.0.0.1:50051", targets=["Sled", "Sled.move_speed", "Sled.position"]) as machine:
    print(machine.read("Sled")["Sled"].value)          # an axis reads as its state, a word

    try:
        # One group: one cycle carries out both, in this order.
        machine.command([("Sled.move_speed", 200.0), ("Sled", axis("move_to", position=600.0))])
    except Rejected as rejected:
        print(rejected)                                # which command, and why in a sentence

    with machine.follow("Sled.position", at_most_every_ms=100) as positions:
        for told in positions:
            print(told.value, machine.targets[told.target].unit)
            if machine.read("Sled")["Sled"].value != "moving":
                break
```

## Rules

- **Names are checked at the connect.** `connect` reads the description, and a name in `targets`
  that the machine does not have raises `UnknownTarget` there. State every name the program
  uses, so that a misspelt one fails at its start and not at its first use. A name given to a
  later call is checked the same way before anything is sent.
- **Values are plain.** A level is a `bool`, an integer an `int`, a float a `float`, or `None`
  while a sensor has no measurement, and an axis its state as a word. Which of them a target has
  is the `kind` in its description (`machine.targets[name].kind`). A target of floats takes `40`
  as `40.0`; nothing else is converted, so a target of integers, such as a count, rejects `40.0`
  with the reason `wrong_value_kind`. An `int` that 64 bits do not hold raises `ValueError` and
  nothing of the call is sent. A float reads back as close to what was set as its device
  resolves, so a program waits for the outcome of its command, not for the same number. The
  words are the interface's own names without their prefix, in lower case. An axis command is
  made by `axis(...)` with its name in the interface.
- **A code is an integer**, such as a safety block's state, a drive's fault code or the cause in
  `bus.control_loss`. What it means is in the `codes` of its target
  (`machine.targets[name].codes`); a code that is not there has no name.
- **A move by a distance** (`axis("move_by", distance=...)`) is accepted only by an axis whose
  description lists the feature for it. For any other axis the program reads the axis's
  `move_end` part, or its `position` where that holds none, and sends a `move_to`.
- **A reading that never was read** has `fresh_at` `None` and must not be shown as a reading.
- **A group stops at its first rejection.** `command` sends several commands to one cycle;
  `Rejected.command` and `.target` say which one was rejected, the ones before it stay applied,
  and `.queued` is false where nothing of the call reached the machine. `set` is a group of one.
- **Errors keep what the server said.** A `Rejected` shows the server's sentence for a person.
  A program compares its `function_block`, `reason`, `axis`, `not_reached` and `device`, since the
  sentence can change; `Rejected.rejection` is the interface's message with all of it. A command
  without an answer raises `NoAnswer`: the machine may have carried it out. Any other failure of a call is the
  `grpc.RpcError` it came as.
- **The version decides who may command.** The package states the version of the interface it was
  built from with every call. A server that finds it incompatible still answers reads and
  follows; `Machine.may_command` is then false and a command raises `MayNotCommand`.
- **A follow misses no change, unless it is given a time.** Without `at_most_every_ms` every
  change is told, also one that lasts a single cycle. With it, what happens between two readings
  is not told, so a short pulse can be missed.
- **A follow runs until it is closed.** Leave its `with` block or call `close`. A program that
  does not read what it follows has the follow ended by the server.
- **Objects and registers** of a device are read and written only on a server started for
  debugging; otherwise those calls raise `NoDebugAccess`.
- **No heartbeat.** A machine whose function blocks expect a signal to keep toggling gets it from
  the program, with `set`.

## Tests

The tests run against the PolyMX machine's server on its simulated ring, which they start on a
free local port and stop again. Build it first, then install the package with its test extra:

```
cargo build -p polymx-machine --features simulated-ring
pip install "./python-client[test]"
pytest python-client
```
