# ECOMODUL: the porting agent's report (2026-12-14), as returned

The ECOMODUL driver now runs on the new interface. The build has no warnings, and all 38 unit tests and 32
integration tests pass again. One behaviour is lost: an axis that has no signal no longer reports its drive fault
(point 4a).

(After this report the researcher let `Binder::condition` take a code built at binding and restored that report as
the target `<model>@<position>.axis_<n>.drive_fault`, with the test's removed lines.)

1. Files changed
- `crates/ethercat-devices-jat/src/ecomodul.rs`
  - `bind` takes `&mut Binder` and goes through `binder.entries()`; signal errors use `entry.error(format_args!(..))`.
  - Each axis's three conditions are declared with `binder.condition_of(target, "drive_fault" | "homing_failed" |
    "power_lost")`.
  - The `Edge` latch and the `axis_N_*` literal arrays are gone. In their place are a `state()` level helper and two
    small structs, `Conditions` and `Wired`.
  - `decode` states the levels every period from what the last step in `encode` left.
  - `Device::image_sizes` and `Factory::simulated` are removed, and so are the imports of `SimEcomodul` and `SimDevice`.
- `crates/ethercat-devices-jat/tests/ecomodul.rs`
  - `Parts::new().device(EcomodulFactory)` replaces `Devices` and `RuleKinds`.
  - A new `start()` helper builds `SimEcomodul`, prepares it and runs `Rig::start(machine, ring![module], &parts())`.
  - A new `condition(axis, code)` helper builds the name `Light<n>.<code>`, and `rig.edges(..)` replaces
    `condition_edges`.
- Unchanged: `src/ecomodul_sim.rs` (the simulator never read the machine file), `src/lib.rs`, `Cargo.toml`,
  `tests/machines/lights.toml`.

2. Tests
- Unit tests in `src/ecomodul.rs`: 38 ran, 38 passed, none touched.
- Integration tests in `tests/ecomodul.rs`: 32 ran, 32 passed. Changed assertions:
  - Condition names, 7 assertions: `rig.condition_edges(MODULE, "axis_1_power_lost")` became
    `rig.edges("Light1.power_lost")`, and the same for `Light2.homing_failed`, `Light1.drive_fault` and
    `Light2.drive_fault`. The expected `(raised, cleared)` counts are the same.
  - How the rig is built.
  - One test cut down: `an_axis_without_a_signal_is_never_powered_and_still_raises_its_fault` lost its last three
    lines (point 4a).

3. Where the new interface was better
- Condition levels replace the `Edge` latch and its own `active` flag.
- `condition_of` names conditions after the signal (`Light1.drive_fault`), so the per-axis literal arrays are gone.
- `entry.error` removes the repeated name prefixes.
- Preparing the simulator before it goes into the ring is simpler than the `Rig::prepared` closure.

4. Where it did not fit or was worse
- a. An axis without a signal: its drive fault used to be raised as `axis_2_drive_fault`. With no target there is
  nothing for `condition_of` to name it after, and `binder.condition("axis_2_drive_fault")` brings back the per-axis
  literal. Such an axis has no conditions, so its fault is not reported anywhere.
- b. Image sizes: the driver's real rule, read from its bounds-checked decode and encode, is that any granted size
  works. So `BeforeSafeOp` refuses nothing; it only remembers the sizes. A wired axis on a short image silently
  never powers or reports, as before.
- c. (minor) The conditions are kept per axis as three `Local`s; the numbers depend on which axes are wired.

5. Assumptions
- Condition codes are the old literals without the `axis_N_` prefix.
- An axis whose process data is missing from the image keeps its last `drive_fault` level ("unknown is not
  fault-free").

## After the report (researcher)

- Point 4a: `Binder::condition` and `condition_of` now take `&str`. An axis without a signal declares
  `axis_<n>.drive_fault` under the device's label and reports its fault again; test
  `an_axis_without_a_signal_is_never_powered_and_still_reports_its_fault`.
