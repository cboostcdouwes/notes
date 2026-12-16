# Redraft: moving a driver onto the changed device interface

You work in your own copy of a Rust workspace (path in your task). It is a throwaway spike for a design
study: device drivers of an EtherCAT machine behind one device interface, run on a simulated ring.
The interface was just changed in four ways. The core (`crates/ethercat-port`, `crates/ethercat-realtime`,
`crates/ethercat-testkit`), the terminals (`crates/ethercat-devices-beckhoff/src/terminal.rs`) and the iX7NH
drive (`crates/ethercat-devices-ls`) are already moved and pass their tests. Your driver still has the old
calls and does not compile. Move it, keep its behaviour, make its tests pass.

## Read first (in your copy)

- `crates/ethercat-realtime/src/device.rs`: `Device`, `Factory`, `Io`, `Startup`, `Moment`.
- `crates/ethercat-realtime/src/bind.rs`: `Binder`, `Entry`, `Parts`.
- `crates/ethercat-testkit/src/lib.rs`: `Rig`, `ring!`.
- Moved examples: `crates/ethercat-devices-ls/src/ix7nh.rs` (search `condition_of`, `fn state`, `fn startup`,
  `fn bind`) with `crates/ethercat-devices-ls/tests/ix7nh.rs` (search `fn parts`, `fn start`, `edges(`), and
  `crates/ethercat-devices-beckhoff/src/terminal.rs` with `tests/terminal.rs`.

## What changed

| Before | Now |
|---|---|
| `Factory::bind(&self, model, binder: &mut DeviceBinder)` | `binder: &mut Binder` |
| `binder.signals()` gives `&Signal` with a public `name`, `kind`, `group` | `binder.entries()` gives `Entry`: only `entry.config::<C>()` and `entry.error(text)`. A driver can't see a signal's name, kind or group |
| `format!("{}: ...", signal.name)` | `entry.error("...")` or `entry.error(format_args!(...))` |
| `binder.target(signal, kind, initial, range)` | `binder.target(entry, kind, initial, range)`; `binder.unit(local, unit)` is unchanged |
| `io.raise("code")`, `io.clear("code")`: an event on the edge, code is a string | A condition is a target the driver declares when it is bound: `binder.condition("code") -> Local` (named after the device) or `binder.condition_of(target_local, "code") -> Local` (named `<signal name>.code`). In the period: `io.raise(local)`, `io.clear(local)`. These set a level; calling one every period is fine. The cycle reports the change. Edge latches that only existed to raise once can go |
| `Device::image_sizes()` compared by the cycle with what the ring mapped | Gone. The cycle hands `decode` and `encode` whatever the ring granted. The driver checks the granted sizes itself in `startup` at `Moment::BeforeSafeOp`: `bus.image_sizes()`, or `bus.expect_image(inputs, outputs)?` for an exact match. A driver that tolerates several sizes states its own rule there and remembers the sizes |
| `Factory::simulated(model, config)`; `SimBus::new(machine, devices)` | Gone. A test builds its simulated ring: `ring![SimTerminal::new("EK1100"), MySim::new(..)]` and `Rig::new(machine_text, ring, &parts)` (panics if the start fails) or `Rig::start(..) -> Result<Rig, StartError>`. A simulated device gets its parameters from the test, not from the machine file. Prepare it before it goes into the ring; `rig.sim.with_device::<T, _>(position, f)` still reaches it afterwards |
| `Devices::new().with(F)` and `RuleKinds::builtin().with::<R>()` | One registry: `Parts::new().device(F).rule::<R>()` |
| `Rig::new(machine, &devices, &kinds)`, `Rig::prepared(.., prepare)` | `Rig::new(machine, ring, &parts)`, `Rig::start(..)` |
| `rig.condition_edges(position, "code") -> (raised, cleared)` | `rig.edges("<target name>") -> (raised, cleared)`; `rig.changes("<target name>") -> Vec<Value>`. A condition is also a reading: `rig.reading("<name>").value == Value::Digital(true)` |
| Rules: `binder.target(name)` for any target | `binder.any(name)`; a rule can read a condition with `binder.flag(name)` and `view.raised(flag)` |

Change events: the cycle now sends `Event::Changed` for every target whose value changed, as
`Value::changed` in `crates/ethercat-port/src/types.rs` defines it. You don't have to do anything for that.

## Rules

- Change only the files your task names, plus `Cargo.toml` of your crate if needed. Do not edit
  `ethercat-port`, `ethercat-realtime`, `ethercat-testkit`, the terminals or the iX7NH. If the interface does
  not fit, do the best you can inside your driver and report the misfit; do not work around it silently.
- No git commands that write. No network.
- Keep every existing test and its assertions, except where the interface change forces a change (names of
  conditions, how the rig is built, a removed method). List each changed assertion in your report.
- A new behaviour gets one test named for the rule it checks; assert outcomes, not message wording.
- Comments describe the current code only, no history.
- Build and test with the commands in your task; they use `--offline` and their own target folder.

## Report (your final message, plain text)

1. Files changed, with a line each.
2. Tests: how many ran and passed, per test binary. Any test removed or changed, and why.
3. Where the new interface was better for this driver, with `file:line`.
4. Where it did not fit or was worse, with `file:line` and what you did instead.
5. Anything you assumed.
