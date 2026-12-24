# Report: function blocks draft

Both stages are built and the workspace's tests pass. One point of stage 2 is not met: a device
crate still depends on `serde` and `toml` without its `machine-file` feature (see *Did not fit*, 1).

## Test command and result

    export CARGO_TARGET_DIR=<outside the notes>; export CARGO_BUILD_BUILD_DIR=$CARGO_TARGET_DIR
    cargo test --offline --workspace --no-default-features

Exit code 0. Cargo prints one result line per test binary, no total; the binaries that hold tests:

| binary | result line |
|---|---|
| beckhoff unit tests | `test result: ok. 26 passed; 0 failed` |
| beckhoff `tests/ek1960.rs` | `test result: ok. 32 passed; 0 failed` |
| beckhoff `tests/in_code.rs` | `test result: ok. 4 passed; 0 failed` |
| beckhoff `tests/terminal.rs` | `test result: ok. 3 passed; 0 failed` |
| jat unit tests | `test result: ok. 38 passed; 0 failed` |
| jat `tests/ecomodul.rs` | `test result: ok. 32 passed; 0 failed` |
| ls `tests/ix7nh.rs` | `test result: ok. 27 passed; 0 failed` |
| micro-epsilon `tests/el6224_ilr1040.rs` | `test result: ok. 24 passed; 0 failed` |
| machine-file `tests/cycle.rs` | `test result: ok. 50 passed; 0 failed` |
| machine-file `tests/no_alloc.rs` | `test result: ok. 1 passed; 0 failed` |
| machine-file `tests/runtime.rs` | `test result: ok. 6 passed; 0 failed` |
| port `tests/channels.rs` | `test result: ok. 6 passed; 0 failed` |
| realtime unit tests | `test result: ok. 2 passed; 0 failed` |
| polymx-machine `tests/machine.rs` | `test result: ok. 13 passed; 0 failed` |

264 passed, 0 failed, 0 ignored. Before any change the same command gave 234 passed, 0 failed; at
the end of stage 1, 260 passed, 0 failed.

Other checks run:

- `cargo tree --offline -p ethercat-realtime --no-default-features`: `ethercat-port`, `rtrb`,
  `triple_buffer`, `crossbeam-utils`, `libc`, `log`. No `serde`, no `toml`. With the default
  feature `ethercrab`, `serde` is in the tree through EtherCrab's own dependencies.
- Without `machine-file`, per crate (`cargo test --offline -p <crate> --no-default-features`):
  beckhoff 26 + 4 (`in_code`) passed; jat 38 passed; ls 0 tests; micro-epsilon 24 passed (its tests
  read a machine file, so its dev-dependency turns beckhoff's feature on). The tests that read a
  machine file are skipped there (`required-features`): `ek1960`, `terminal`, `ecomodul`, `ix7nh`.
- `cargo build --offline --workspace` (EtherCrab bus compiled, never run): finished, no warnings.
- `cargo run --offline -p ethercat-machine-file --example clamp`: ran on the simulated ring, the
  lamp followed the switch and the command was reported applied.

No crate was fetched; `Cargo.lock` differs from the redraft's only by the new workspace member.

## Stage 1: function blocks in the cycle

- `ethercat-port`: `RuleId`/`RuleInfo` became `FunctionId`/`FunctionInfo`; `TargetInfo.origin`
  (`Origin::Wired` or `Origin::Virtual`) replaces `TargetKind::own_state`; `TargetKind::HeldGuard`
  and `TargetKind::Condition` are gone; `Reading.forced_by` is gone; `Reason::Rule` became
  `Reason::Refused { function, why }` and `Reason::Overridden { function }`.
- `ethercat-realtime`: `rules.rs`, `builtin.rs`, `View`, `Actions`, the forces and the binder's
  rule side are removed. New: `config.rs` (the calls below), `io.rs` (handles, `Io`,
  `SequenceIo`). `functions/utility.rs` (`mutually_exclusive`, `held_guard` as plain functions).
- One period: exchange, decode, clients' commands (each through the `on_command` functions in the
  order added), cycle functions in the order added (a sequence is one of them), encode, publish.
- A device's conditions are read-only digital signals with `Origin::Virtual`; the cycle's own
  `bus.exchange_failed` is one too.
- The device tests' rules (`ek1960`, `ix7nh`, polymx) are functions now. The green lamp, the
  flipper hold and the ejector are in `crates/polymx-machine/tests/machine.rs`.

Tests replaced because the brief removed what they tested:

| was | is |
|---|---|
| `rules_that_dont_bind_are_all_reported_at_start` | `names_the_configuration_cant_resolve_are_all_reported_at_start`, `a_machine_file_that_states_a_function_block_is_refused` |
| loader test: duplicate rule/signal name as one of the problems | same test, `period_us = 0` as that problem |
| `the_rules_still_run...` | `cycle_functions_still_run_in_a_period_whose_exchange_failed` |
| `a_rule_overrides_a_command...` | `a_command_whose_target_a_cycle_function_then_sets_to_another_value_is_reported_overridden` |
| `a_forced_output_refuses_commands_and_keeps_the_forced_value...` | `no_function_owns_an_output_a_command_is_applied_once_the_function_stops_setting_it` |
| the `Watch` condition test | the virtual-signal tests |
| the `OffWhen` test | `a_function_acts_on_the_bus_s_exchange_failed_signal` |
| ek1960, ix7nh and polymx rule tests asserting `forced_by` | function versions asserting `Reason::Overridden` / `Reason::Refused` |

One test changed for another reason: the ix7nh test sent a move right after the function's stop
and expected the force to refuse it. With no force the move reaches the drive, which is still
decelerating and answers `busy`. The test now waits until the axis is idle and asserts that the
move is `Overridden { function }` and the position does not change.

## Stage 2: configuration in code, machine file outside

- `ethercat-realtime`: `Config::new(name, period)` and `config.device(position, model, factory,
  config, signals)`; `Factory` has associated types `Config` and `Wiring`; `Signal<W>`,
  `Binder<W>`, `Entry<W>` carry the typed wiring. `machine.rs` and `Parts` are gone, and so are
  the crate's `serde`, `toml` and `indexmap` dependencies. `start(config, bus, realtime)`.
- `ethercat-machine-file` (new): the file's types, `Families` (the device families a file may
  name), `load(path, &families)` / `config(text, &families)` giving a `Config`.
- Device crates: typed configuration and wiring types (`NoConfig`, `Channel`, `Ek1960Config`,
  `Ek1960Wiring`, `El6224Config`, `Port`, `EcomodulConfig`, `AxisWiring`, ls `AxisConfig`,
  `NoWiring`); `Deserialize` derived behind `machine-file`.
- `polymx-machine`: `families()` instead of `parts()`.
- Every test that reads TOML does so through the utility. `in_code.rs` builds a machine with no
  file and runs the green lamp, without the `machine-file` feature.
- A machine's `main`: `crates/ethercat-machine-file/examples/clamp.rs`.

## The calls a machine's code uses

Devices and signals, in code or from the file:

    let mut config = Config::new("lamp", Duration::from_millis(1));
    config.device(1, "EL1008", Terminals, NoConfig {}, vec![Signal::new("PalletAtA", Channel::new(0))]);

    let families = Families::new().family(Terminals).family(Ix7nhFactory);
    let mut config = ethercat_machine_file::load(path, &families)?;

Handles, by name; a name that does not resolve is reported at start:

    let pallet = config.input("PalletAtA");          // also output, number_output, axis, measurement
    let open = config.target("Open");                // a TargetId, to compare with command.target

Virtual signals:

    let hold = config.virtual_signal("FlipperHold", false).client_writable();
    let busy = config.virtual_signal("Busy", false).read_only();

`on_cycle`, with `io.read`, `io.set`, `io.stop`:

    config.on_cycle("GreenFollowsPallet", move |io| io.set(green, io.read(pallet) == Some(true)));
    config.on_cycle("SafetyStopsSled", move |io| {
        if io.read(safety) != Some(true) { io.stop(sled); }
    });

`on_command` and `Refusal`:

    config.on_command("FlipperHold", move |io, command| {
        match io.read(hold) && moves.contains(&command.target) {
            true => Err(Refusal("the flipper is held")),
            false => Ok(()),
        }
    });

`sequence`, with `wait_cycles`, `until` (and `next_cycle` under both):

    config.sequence("Ejector", async move |io| {
        loop {
            io.until(|io| io.read(sensor).is_some_and(|item| item.value < NEAR)).await;
            io.until(|io| io.read(sensor).is_some_and(|item| item.value >= NEAR)).await;
            if !io.read(request) { continue; }
            io.wait_cycles(DELAY).await;
            io.set(valve, true);
            io.wait_cycles(BLAST).await;
            io.set(valve, false);
            io.set(request, false);
        }
    });

The former built-in rule kinds:

    mutually_exclusive(&mut config, "ClampValves", &["Close", "Open"]);
    let keep = held_guard(&mut config, "KeepClosed", &[("Closed", true)], &["Close", "Open"]);

Start; both results are local values of `main`:

    let (port, cycle) = start(config, bus, RealtimeConfig::default())?;

What `io.read` gives per handle: `Input` `Option<bool>`, `Output` `bool`, `NumberOutput` `i32`,
`Axis` `Option<AxisReading>`, measurement `Option<Measurement>`, `Virtual` `bool`.

## Did not fit

1. **"Without the feature the crate has no `serde`" is not met.** All four device crates parse
   their embedded profile (`include_str!` of the repository's `profiles/*.toml`) with `serde` and
   `toml` at run time, feature or not. Dropping that needs either the profile's values restated in
   Rust or a build step that generates them; the first breaks one-source, the second is a redesign
   of the profiles the brief does not ask for. Done instead: the feature gates only the
   `Deserialize` of the machine-file types. micro-epsilon has no such type and no feature.
2. **The realtime crate's integration tests moved to `ethercat-machine-file/tests/`.** They need a
   device model (beckhoff terminals) and read a machine file; as dev-dependencies of the realtime
   crate those would put `serde` and `toml` in the `cargo tree` the brief checks. The realtime
   crate keeps its two unit tests.
3. **"With and without `machine-file`" for the whole workspace.** A workspace run always has the
   feature on (cargo unifies features; `polymx-machine` and the tests ask for it). "Without" is
   checked per crate, and there the tests that read a file don't run.
4. **A file table a device family can't read** (unknown key, wrong type) now keeps the whole
   device from being bound, so wiring problems of that device's other signals are not reported in
   the same run, and handles to its signals add "no such signal" problems. In the redraft the
   device read its own tables and reported each signal by itself.
5. **Outcome of a command to a virtual signal**: it is `Applied` in the command phase. A cycle
   function that sets the signal to another value later in that period does not turn it into
   `Overridden`; that check exists only for targets with an output image.

## Choices of my own

- `Io` is a handle on state shared between the cycle and every function (`Rc<RefCell<..>>`,
  borrowed per call). This is what lets a sequence own its `io` across periods. Consequence: the
  cycle is not `Send`; `start` builds it on the cycle thread, which is also where a sequence's
  future is made, so that future need not be `Send`.
- `SequenceIo` is a type of its own (it derefs to `Io`). Only it has the waits, so an `on_cycle`
  or `on_command` function cannot wait.
- The device side's `Io` is renamed `DeviceIo`.
- A handle lookup never fails at the call; a wrong name or kind is collected and every problem is
  reported by `start`, before the bus.
- `virtual_signal(..)` must be finished with `.read_only()` or `.client_writable()`; the brief
  names only the second.
- Virtual signals are digital only.
- Reading a measurement gives `None` both when the reading is not known and when the sensor
  reports no measurement.
- `io.set` returns `()` for a digital output and a virtual signal, `Result<(), Reason>` for an
  analog output (out of range). `io.stop` returns `()`.
- Functions added under one name are one function block: one entry in the description, one
  `FunctionId`. The ejector's `on_command` and sequence use that.
- `FunctionInfo` holds only the name.
- Two reasons instead of one: `Refused` (an `on_command` function) and `Overridden` (a cycle
  function set the target afterwards). A function that sets the command's own value leaves it
  `Applied`.
- A device's conditions are `DigitalIn` with `Origin::Virtual`.
- `config.device` takes the factory by value; positions must increase; a position left out shows
  as a ring mismatch at start. Whether devices come from code or the file stays open: both work.
- `Signal::kind` (the file's optional `kind =`) is kept as an expectation the device checks.
- A machine file with a `[rule.*]` table is refused as an unknown field.
- `polymx_machine::translate` returns the 0.0.5 interlocks as data; `function_blocks` registers
  them.
- `held_guard` keeps the redraft's semantics (re-apply and re-release refused) on a
  client-writable virtual signal named after the guard.
- Messages of the EK1960 and the ECOMODUL that named the machine file's tables now say
  "configuration".

## Missing

- Point 1 above.
- No front end or server object exists in this workspace; the example's stand-in for it is a loop
  that prints the port's updates. The example runs on `SimBus`; `EthercrabBus::open` is named in
  its comment only.
- Nothing ran on hardware.

## Outside the brief, not fixed

- `machines/demo.toml:1`: old `[input.*]`/`[output.*]`/`[rule.*]` format, read by nothing, its
  header names a crate that is not in the workspace. Low urgency.

## Where the build wrote

The first baseline run used only `CARGO_TARGET_DIR`; the user's cargo config sets a `build-dir`,
so that run's intermediates went to `~/.cache/cargo/build/`. Every later run also set
`CARGO_BUILD_BUILD_DIR` to the given directory. The configured `sccache` wrapper wrote its own
cache throughout.
