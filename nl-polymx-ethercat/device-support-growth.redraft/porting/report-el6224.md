# EL6224 and ILR1040: the porting agent's report (2026-12-14), as returned

The EL6224 and ILR1040 are now on the new interface, and all tests pass with no warnings.
- Beckhoff unit tests: 5 of 5.
- terminal.rs: 3 of 3.
- el6224_ilr1040.rs: 23 of 23 (the 22 existing ones plus 1 new).
- micro-epsilon unit tests: 0 (there were none).

One behaviour narrowed: a port that has a sensor but no signal now has no out-of-operation condition. Details are in section 4.

Paths below are relative to /tmp/claude-1000/s/312215487008/scratchpad/redraft-el6224. The copy is not a git repo, so I kept the original crates at /tmp/claude-1000/s/312215487008/scratchpad/el6224-orig/ to diff against.

1. Files changed
- crates/ethercat-devices-beckhoff/src/el6224.rs: bind now takes a `Binder` and walks `entries()`. Errors that named a signal use `entry.error(format_args!(..))`. Each port with a signal gets `condition_of(reading, "out_of_operation")`. The literal 8-entry `OUT_OF_OPERATION` table is replaced by one code string, and its "more ports than condition codes" check is gone. `image_sizes` is replaced by `bus.expect_image(layout.base(n_sensors), 0)` at `Moment::BeforeSafeOp`. decode sets the condition as a level every period, and the `out_of_operation: Vec<bool>` latch is gone. `Factory::simulated` and `IoLinkSensor::simulated` are removed.
- crates/ethercat-devices-beckhoff/src/lib.rs: added `mod el6224; mod el6224_sim;`, `pub use el6224::{El6224Factory, IoLinkSensor, PortSettings, pd_bytes}` and `pub use el6224_sim::{SimEl6224, SimIoLinkSensor}`. No ek1960.
- crates/ethercat-devices-micro-epsilon/src/ilr1040.rs: removed `simulated()` and its imports.
- crates/ethercat-devices-micro-epsilon/tests/el6224_ilr1040.rs: tests build the ring themselves (`ring![SimTerminal::new("EK1100"), master]`, with `SimEl6224::new(sensors)` from the helpers `ilr1040s(n)` and `probes()`), use `Parts`, the new condition names, and one new test.
- Not changed: el6224_sim.rs (it already took its sensors as a constructor argument), both Cargo.toml files, distance.toml, ilr1040_sim.rs, micro-epsilon lib.rs.

2. Tests removed or changed
- Removed the unit test `a_master_wider_than_the_condition_codes_is_refused` in el6224.rs. The rule it checked (ports must not exceed the 8 literal condition codes) no longer exists because the table is gone. `the_master_takes_as_many_sensors_as_it_has_ports` still covers `check_population`.
- Condition names: `condition_edges(MASTER, "port_1_out_of_operation")` became `edges("DistanceB.out_of_operation")`, and `port_0_out_of_operation` became `DistanceA.out_of_operation`. The expected values (1,0), (1,1) and (0,0) are unchanged. This is in `a_port_out_of_operation_reads_no_measurement_while_the_others_keep_reading_and_comes_back` and `a_sensor_reporting_another_identity_reads_no_measurement`.
- In `a_sensor_reporting_another_identity_reads_no_measurement`, the old check was that every entry of `rig.conditions` has source `Device(MASTER)`. `rig.conditions` is gone, so it now checks that every changed target of kind Condition (from `rig.changes`, looked up in `port.description.targets`) has `device == Some(MASTER)`.
- How the rig is built: `Rig::prepared(.., |sim| ..)` became preparing the `SimEl6224` before `Rig::start` or `Rig::new`. This applies to the two refused-write tests and the identity test.
- `refused()` (test file line 76) calls `Machine::parse`, `SimBus::with_ring` and `build` directly instead of going through `Rig`. This keeps the `sim.sdo_writes().is_empty()` "bus not touched" assertions, because `Rig::start` gives no `SimHandle` back on failure.
- The master without sensors is now built with 0 simulated sensors by the test, not from the machine file.
- New test: `an_input_image_other_than_the_populated_ports_need_stops_the_start_naming_the_device` (test file line 495). It uses a test-local `ShortImage(SimEl6224)` (line 465) that grants one input byte too few, and asserts `StartError::Bus` with "position 1". I checked that it fails when the `expect_image` call is taken out.

3. Where the new interface was better
- el6224.rs:286: `condition_of` names each condition after its signal, so the 8-entry literal table goes, and so does the arbitrary port-count limit that came with it (old `check_population` and the removed unit test).
- el6224.rs:404-424: setting a level every period removes the per-port `out_of_operation` latch and its edge logic.
- el6224.rs:396-397: the image check is one line, in the driver that knows the layout.
- Tests: building the simulated master with its sensors in the test removed `IoLinkSensor::simulated()` from the sensor trait. The trait used by the real driver no longer has to know about the simulator. The test's own `Probe` sensor shows this: it no longer implements `simulated()`.

4. Where it did not fit or was worse
- Misfit, el6224.rs:321 and the decode loop at :404: a populated port that no signal reads used to raise `port_n_out_of_operation`. `condition_of` needs a target. `binder.condition(code)` takes a `&'static str`, so a per-port name would mean bringing back the literal per-port table. Following decision 1, I did not invent anything: such a port now has no condition, and decode skips it. No existing test covered this case.
- Test file line 76: `Rig::start` returns only `StartError` on failure, with no `SimHandle`. A "refused before the bus is touched" test can't see the ring, so I called `build` directly in the test. A `Rig::start` that also returned the handle on failure would remove that helper.
- Test file line 465: forcing a wrong granted image size takes a 30-line delegating `SimDevice` wrapper, because there is no hook for it. This is acceptable for one test.
- The `expect_image` error is the generic "ring maps (..) bytes" message, without the master's own explanation (status bytes plus one block per port). I kept it short with a code comment at el6224.rs:395.

5. Assumptions
- The condition code is `out_of_operation`, so the names are `<signal>.out_of_operation`, e.g. `DistanceB.out_of_operation`.
- For the refused-machine-file tests, the simulated master always carries 3 ILR1040s (or 3 probes). The old machine-file-derived sim varied this, but these tests fail at bind, before the bus is touched, so it doesn't matter.
- `ethercat-realtime` stays a dev-dependency of micro-epsilon; the test uses `Machine`, `SimBus`, `build`, `Identity` and `SimDevice` from it.
## After the report (researcher)

- Section 4, first point: `Binder::condition` and `condition_of` now take `&str`, so a name can be built at
  binding. A populated port no signal reads declares `port_<n>.out_of_operation` under the device's label
  again; test `a_populated_port_no_signal_reads_still_reports_out_of_operation`.
