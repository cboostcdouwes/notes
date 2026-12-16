# EK1960: the porting agent's report (2026-12-14), as returned

The EK1960 driver is on the new interface and all its tests pass: 21 unit tests, 32 in tests/ek1960.rs (the 31 old ones plus 1 new) and 3 in tests/terminal.rs. The build prints no warnings. I ran only the brief's command and made no git writes. All paths below are under /tmp/claude-1000/s/312215487008/scratchpad/redraft-ek1960/crates/ethercat-devices-beckhoff/.

**1. Files changed**
- `src/ek1960.rs`: moved to `Binder`/`Entry`.
  - An output is now chosen by the signal's own `output = true`.
  - `stop_trigger = true` sits on at most one standard input signal; the device-table key is gone.
  - The stop condition is `binder.condition("stop")`, declared only when there is a trigger. In the period it is raised when the trigger falls and cleared while it is high. The `stop_raised` latch is gone.
  - Bind errors use `entry.error`.
  - `image_sizes()` is removed. The `BeforeSafeOp` rule (the granted image must cover the mapped entries) stays and remembers the granted sizes.
  - `Factory::simulated` is removed, and the `STOP` export with it (now a private const).
  - The binder's `Entry` is imported as `SignalEntry`, so the driver's own `Entry` (a mapped CoE entry) keeps its name.
- `src/ek1960_sim.rs`: unchanged. It took no parameters from the machine file.
- `src/lib.rs`: adds `mod ek1960; mod ek1960_sim;` and `pub use ek1960::Ek1960Factory; pub use ek1960_sim::SimEk1960;`. No el6224 lines.
- `tests/machines/safety.toml`: the device's `stop_trigger = "SafetyActive"` is removed. `SafetyActive` gets `stop_trigger = true` after its `group` line, so the active-low test's text replacement still matches. `SafetyReset` and `SafetyAck` keep `kind = "digital_out"` and gain `output = true`.
- `tests/ek1960.rs`:
  - `parts()` replaces `devices()`/`kinds()`.
  - `ring(prepare)` builds `[SimTerminal EK1100, SimEk1960, SimTerminal EL2008]`, and `started_on` uses `Rig::new`.
  - `refused()` calls `Machine::parse`, `SimBus::with_ring` and `build` directly, so the test keeps the `SimHandle` after a failed start.
  - New helper `stop_trigger_on(signal)` and const `STOP = "EK1960-0000@1.stop"`.
- `Cargo.toml`: unchanged.

**2. Tests**
- Unit tests in `src/ek1960.rs`: 21 ran, 21 passed. They are unchanged apart from the helper renaming `BlockSpec.name` to `context`; the assertions are the same.
- `tests/ek1960.rs`: 32 ran, 32 passed. None removed.
- `tests/terminal.rs`: 3 ran, 3 passed.

Assertions changed because the interface forced it:
- `rig.condition_edges(EK1960, STOP)` became `rig.edges("EK1960-0000@1.stop")` in 8 tests, with the same expected counts: `a_falling_trigger_latches…`, `the_stop_condition_clears…`, `a_newer_stop_replaces…`, `a_trigger_low_from_the_first_exchange…`, `a_trigger_that_rises_or_stays…`, `an_active_low_trigger_falls…`, `the_trigger_is_read_from_its_own_channel`, `periods_with_a_stop_latch…dont_allocate`.
- Three tests build their machine text differently because the key moved, but assert the same thing:
  - `at_stop_without_a_stop_trigger…` removes `stop_trigger = true`.
  - `a_stop_trigger_that_is_not_an_input…` moves the key onto SafetyReset (an output) and onto Lamp.
  - `the_trigger_is_read_from_its_own_channel` moves it onto SafetyDoorLocked.
- In the Lamp case, the refusal now comes from the terminal driver rejecting an unknown key, not from the EK1960. A key on the signal cannot point at another device's signal any more, so that case now proves little about this driver.
- New test: `a_second_stop_trigger_on_the_device_is_refused_before_the_bus_is_touched`, for the rule that a device has at most one stop trigger.
- I printed the errors once in a temporary run, since reverted, to confirm each refusal is refused for its own reason.

**3. Where the new interface was better**
- `src/ek1960.rs:673-686`: the condition is a level, so the `stop_raised` edge latch went away; clearing every period while high is enough.
- `src/ek1960.rs:535`: telling outputs from inputs with its own `output` key is clearer than comparing against `kind` text. The binder still checks `kind` against the declared kind.
- `src/ek1960.rs:698-711`: the image rule is now stated once where it applies, with no `image_sizes()` echoing granted sizes back to satisfy the cycle.
- `tests/ek1960.rs:87-96`: the test builds the simulated ring itself, so preparing the simulated device is a plain value before the ring starts, with no `prepared` callback.

**4. Where it did not fit or was worse**
- `src/ek1960.rs:596`: errors at startup, after bind, about a block (entry not mapped, wrong width) must name its signal. `Entry` borrows the binder, so it cannot be kept in the `'static` device. I store `context = entry.error("function block")` at bind time and prefix startup errors with it, giving e.g. "FB_LightCurtain: function block: the safety project does not map 0xF188:16". That works, but it relies on `Entry::error` producing a prefix. A way to get a name or label that outlives bind would fit better.
- `src/ek1960.rs:494`: the duplicate-block-entry error used to name both blocks. One `Entry` cannot name the other signal, so it now says "{address} is already given to another {live|at_stop} block", naming only the second. No test covers it.
- `src/ek1960.rs:487`: checks across signals (at_stop needs a trigger, duplicate entries) need the entries again after the loop. I keep a `Vec<SignalEntry>` alongside `blocks`, local to bind.
- `src/ek1960.rs:502`: the condition's `Local` must not land among the per-entry targets, so it is declared after all entries. `apply` uses `wired.get(..)` (line 749) so a command to the condition is refused as read-only instead of indexing out of range.
- `tests/ek1960.rs:105-112`: `Rig::start` loses the `SimHandle` on failure, and the "refused before the bus" tests need the simulated device's `sdo_reads()`. I call `SimBus::with_ring` and `build` directly. A `Rig::start` that also returned the handle on error would avoid this.
- `src/ek1960.rs:716, 762`: I keep the granted sizes and use them only in `debug_assert_eq!` in decode and encode. Otherwise the field would be stored and never read (a compiler warning).

**5. Assumptions**
- The `stop` condition exists only when the device has a stop trigger. Without one, `EK1960-0000@1.stop` is not a target.
- `stop_trigger` and `output` on a block are refused, and `stop_trigger` on an output is refused.
- `EntryAddress` is no longer re-exported from lib.rs, since nothing outside the module uses it.
- Outside my scope, but it will break: `crates/polymx-machine/tests/machine.rs:4,258,344` imports `STOP` and calls `condition_edges(safety, STOP)`. It needs `rig.edges("<model>@<position>.stop")`, and its machine file needs `stop_trigger`/`output` moved onto the signals.
## After the report (researcher)

- Section 5, last point: `crates/polymx-machine` is adapted (the translation puts `stop_trigger` on the
  trigger's input signal and `output = true` on the safety device's outputs; the test finds the stop condition
  by the device and the code).
