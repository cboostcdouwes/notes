# Brief: function blocks, virtual signals and a configuration built in code

This folder is a copy of `../device-support-growth.redraft/` (read its `README.md` first). It is a
throwaway trial: simulated ring only, nothing runs on hardware. Change this copy; never touch the
redraft, the prototype in `~/Cboost/nl-cboost-ethercat-lib` or the repository
`~/Cboost/PolyMX-QC/nl-polymx-ethercat`. No git commands that write (no add, commit, stash, push).

Build and test as the README says, with `CARGO_TARGET_DIR` set to a directory outside the notes
(`/tmp/claude-1000/s/312215487008/scratchpad/function-blocks-target`) and `--offline`.

## What the user decided (2026-12-16)

These are fixed; do not redesign them.

1. What the redraft calls a rule becomes a **function block**: any behaviour that has to run in the
   realtime part, protective or not. Function blocks are code only: nothing of them is in the machine
   file.
2. There is no trait for them. The configuration takes closures:
   - `config.on_cycle(name, |io| { ... })`: every period, after the clients' commands, also when the
     exchange failed;
   - `config.on_command(name, |io, command| -> Result<(), Refusal> { ... })`: every command of a
     client, before it reaches its target; an `Err` refuses it.
   Each list runs in the order added. Per command the first refusal ends it; later functions do not
   run for that command; what earlier functions set stays. If none refuses, the command is applied
   after them.
3. Both get the same `io`: it reads and sets any signal, wired or virtual. `on_command` cannot wait.
4. A function's own `set` is **not** a command: it passes no `on_command`. What runs in the realtime
   loop is trusted. Within a period the commands are applied first, then the cycle functions run in
   the order added; the last `set` wins. No ownership of an output, no "force" that sticks.
5. **Virtual signals**: `config.virtual_signal(name, initial)` makes a signal no terminal backs.
   A client reads and watches it; a client's write is refused unless the signal was made
   `.client_writable()`, in which case the write is a command like any other and passes
   `on_command`. A function reads and sets every virtual signal. To a client a writable one shows as
   an output kind and a read-only one as an input kind.
6. The port's kinds `HeldGuard` and `Condition` go: a client-held guard is a client-writable virtual
   signal plus an `on_command` function; a condition (a device's fault, the bus's
   `exchange_failed`) is a read-only digital signal. No holder tracking anywhere.
7. `io.read(signal)` gives `None` while a wired input is not known (stale, exchange failed). A
   commanded output and a virtual signal are always known.
8. No `config.variable`. A closure keeps state in the variables it captures.
9. A sequence is an `async` function the cycle polls once per period: `config.sequence(name,
   async move |io| { ... })`, with `io.wait_cycles(n).await` and `io.until(|io| ...).await`. It is a
   helper on top of `on_cycle`, not a change in the cycle. `../async-sequence.spike/src/lib.rs` shows
   the mechanism (a `Waker::noop()` poll per cycle, an owned `io` handle, the future made once on
   the cycle thread from a `Send` start function).
10. The realtime part knows nothing about machine files. It takes a configuration built in code.
    Reading a machine file into such a configuration is a utility in a crate of its own, which a
    machine's `main` calls. A device crate has a plain typed configuration type; filling it from a
    file is a `serde::Deserialize` derive on that type behind a cargo feature of the device crate
    (`machine-file`). The realtime crate ends with no `serde` and no `toml` dependency.

Not decided, leave alone: whether the ring's devices are listed in code or in the file (keep both
possible), a topology-mismatch flag, units, groups of writes, the front end.

## Stage 1: function blocks in the cycle

In `ethercat-realtime` and `ethercat-port`:

- Remove `Rule`, `RuleKind`, `builtin.rs`, the rules' part of the binder and of the machine file
  (`[rule.*]`), `View`, `Actions`, the forces, `TargetKind::HeldGuard` and `TargetKind::Condition`.
- Whether a target is the server's own state (never stale) was read from its kind
  (`TargetKind::own_state`); make it a field of the target's description (wired or virtual), so a
  client can also tell the two apart.
- Add `on_cycle`, `on_command`, `virtual_signal` with `client_writable`, and `sequence` as above.
  Typed handles as today (`Input`, `Output`, `AnalogOutput`, `Axis`, a measurement handle, a virtual
  signal handle); `io.read(handle)` and `io.set(handle, value)` typed per handle; an axis can be
  stopped as `Actions::stop` did. A function must be able to read a measurement (the ILR1040's
  distance).
- A refusal names the function: the command's outcome carries which function refused and its
  reason. Keep the redraft's truthfulness about outcomes: a command whose value did not reach the
  output image in its period because a cycle function set the same target afterwards is not
  reported as applied.
- Nothing may allocate in a period after the start (the redraft has a test for that; keep it
  passing with functions and a sequence registered).
- The redraft's built-in rule kinds (`mutually_exclusive`, `held_guard`) become plain functions in
  code that take the configuration and make the calls above.

In stage 1 the devices are still bound from the machine file inside the realtime crate; only the
rules' side changes. All tests of the workspace pass at the end of the stage.

Tests, on the simulated ring, one per rule and named for the rule, asserting outcomes (values,
outcome variants, the refusing function), never message texts:

- the green lamp: an output follows an input one period later (`PalletAtA` → `Green` on the
  machine in `polymx-machine`, or the demo machine);
- an input that is not known reads as `None` to a function;
- a client's write to a virtual signal that is not client-writable is refused; to a writable one it
  is applied and a function reads it the same period;
- the flipper hold: with a writable signal true, a command to the guarded output is refused and
  names the function; with it false the command is applied;
- functions run in the order added and the last `set` wins;
- the first refusal ends a command: a later `on_command` does not run for it;
- a command that is not refused is applied over what an `on_command` set on its target;
- a function's `set` passes no `on_command`;
- the ejector as a sequence (see the spike): the valve opens the given number of periods after the
  item passed and stays open the given number; a request while one is pending is refused by an
  `on_command`; a reading that is not known is not "passed".

## Stage 2: configuration in code, machine file outside

- `ethercat-realtime`: a `Config` built in code: its period, devices added at ring positions with
  their typed configuration, their signals named, handles asked by name, the function calls of
  stage 1. `start` takes the configuration and a bus. Configuration errors are reported before the
  bus is touched, as today.
- A new crate for the machine-file utility: it owns the file's types (today
  `ethercat-realtime/src/machine.rs`) and the list of device families a file may name, and turns a
  file into a `Config`. `toml` and `serde` are dependencies of this crate, not of the realtime crate.
- Each device crate: its configuration types are plain; `Deserialize` is derived behind the
  feature `machine-file`. Without the feature the crate has no `serde`.
- Tests that build a machine from TOML text keep doing so through the utility. Add at least one
  test that builds a small machine entirely in code, with no file text, and runs the green lamp on
  it.
- Show in a doc comment or example what a machine's `main` looks like: it loads the file with the
  utility, adds its function blocks, starts. The server object is constructed in `main` as a local
  value; there is no `main_with`-style callback.

Check at the end: `cargo tree -p ethercat-realtime --no-default-features` lists neither `serde` nor
`toml`; the whole workspace's tests pass with and without the `machine-file` feature where that
makes sense.

## How to work

- Stage 1 first, all tests green, then stage 2. If stage 2 cannot be finished, leave the workspace
  compiling and its tests passing, and say exactly what is missing.
- Root causes only: no test bent to pass, no error swallowed. Comments describe the code as it is,
  not its history.
- Do not restate values or lists that live in code or files; read or import them.
- Update this folder's `README.md` to describe this draft (what it is, how to build and test,
  where to read).
- Write `REPORT.md` here: what was built per stage, the public calls a machine's code uses (short,
  with one example each), every place where the decisions above did not fit or forced a choice you
  made yourself (say which and why), what is missing, and the exact test command with its final
  result line. Report failures as they are.
