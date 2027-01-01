# TODO

## Split design ([server-architecture.md](server-architecture.md))

- [x] ECOMODUL with `0x6007 = 0`: the server killed during a slow move; the lights stop by themselves, 1.5 mm further (2026-12-30)
- [ ] Settle its `TODO:` parts
      ([what is not settled](server-architecture.unsettled.md))
- [ ] Review the [split architecture draft](split-architecture.draft/REPORT.md) (built, not reviewed)
- [ ] Choose from the [simplifications of the draft](split-architecture.simplifications.md) (2026-12-30, prototypes, 9 decisions); add its flipper test before the machine
- [ ] Add the [four driver tests](split-architecture.deliberate-faults.md) (2026-12-30): switching an EK1960 output off is untested; before the machine
- [x] Decided (user, 2026-12-30): record the drives' images and commands for the [check of the one axis state machine](split-architecture.simplifications.md)
- [ ] Choose from the [libraries for the draft](split-architecture.libraries.md) (2026-12-30): two worth taking, about 100 lines
- [x] First test of the draft on the machine (2026-12-30; [log](machine-test-2026-12-30/)); its nine points worked off, see the rounds file's end
- [x] Second test on the machine (2026-12-30, [logs](machine-test-2026-12-30-second-test/), results at the rounds file's end)
- [x] The new end of homing tried on the machine (2026-12-30): 143 of 143 moves taken, the bit cleared 9 times; logs and recordings in [the second test](machine-test-2026-12-30-second-test/)
- [ ] After the refactor's pull requests, in one of its own (user, 2026-12-30): `zero_speed_um_s` 2000 in place of 100 in 0.0.5's `light-lift.toml` (tried on the machine, 2026-12-30: 9.4 s from 40 mm, was 23.6 s by calculation)
- [ ] Decide: 0.0.5 has the same fault without a deadline, the first move after a homing never starts (8 of 64 with its order of commands, 2026-12-30); repair it there, or leave it to the new server
- [x] The server's log tells the safety logic's fault bits: input changes at `debug`, turned on for the safety controller in PolyMX's `compose.yaml` (2026-12-31)
- [x] The panel gives several commands in one group (2026-12-30, **Together**)
- [x] A test run with the bus recorder on, with a hold and a resume of the sled (2026-12-30, [recording](machine-test-2026-12-30-second-test/recordings/)); copy the longer one after the last machine test
- [x] Port the prototype of the one axis state machine to the current draft (2026-12-30, [patch](split-architecture.evidence/one-axis-state-machine.patch))
- [x] The shared axis driver merged into the draft (2026-12-30), with tests added for the rules that lost theirs with the old drivers
- [x] Third machine test (2026-12-30, run by the session on the abstractions, [results](machine-test-2026-12-30-third-test/results.md)): the shared axis driver, the safety circuit opened in a move, 0.0.5's client and a killed server passed; a drive's supply off and on is not possible without unplugging
- [x] 0.0.5 runs on the machine again (2026-12-30, 17:05 UTC, with the user's yes); 0x2400 of the sled's drive set to 0 first, as in the [deploy README](split-architecture.draft/crates/polymx-machine/deploy/README.md)
- [x] The front end logs every call that gives commands, with who asked from the layer that calls it, in place of the gRPC crate (user: yes; merged 2026-12-30)
- [x] One kind of number (2026-12-30); replaced by three kinds on 2026-12-31
- [x] Three faults in the draft repaired (2026-12-31): `move_end` after a drive braked by itself, a homing the drive never started, two loops of 0.0.5's interface that ended silently ([rounds](device-support-growth.rounds.md))
- [x] Three kinds of values, integers (64 bits), floats and booleans, merged (user, 2026-12-31: "build #2")
- [x] Told the session "EtherCAT draft simplifications" that the three kinds are merged (2026-12-31). It rebuilds the axis's combined tests with `rstest` and tries `proptest-state-machine` (user, 2026-12-31, through that session: "Yes, rebuild the axis tests with both once that's merged. Also try the state machine crate."); the user looks at the result before it is merged
- [ ] Conversions a machine writes itself and a scale by points, on top of "One kind of number" and before "Machine file read directly" (user, 2026-12-30; built by the session that wrote the simplifications)
- [x] Replay the machine's recording with the ported axis driver (2026-12-30, [result](split-architecture.simplifications.md))
- [x] Port the new end of homing to the shared axis driver (2026-12-30, [patch](split-architecture.evidence/one-axis-state-machine.patch))
- [x] Replay the longer recording with the shared axis driver (2026-12-30: same images in the same order, [result](split-architecture.simplifications.md))
- [x] `no_output_leaves_its_start_value_after_a_loss_of_control_without_a_command` (`ethercat-machine-file/tests/control_lost.rs`) fails now and then: a command just before a device loses its supply is answered after 500 ms, when control is lost, and the test looks after 3 periods. The server is right; let the test wait until every command has its outcome (done 2026-12-30)
- [x] User, with the split session: decide per idea what it changes in `machine.proto` and `ethercat-port` ([table](split-architecture.simplifications.md)), before it is merged; "Machine file read directly" is accepted (2026-12-30)
- [x] User: the messages of the single `Outcome` and the sentence per refusal in the port are accepted (2026-12-30)
- [x] N7: the number `bus.control_loss`, 0 or the cause, in place of `bus.in_control` and `State.control_loss`; `TargetInfo.codes` made at the start; safety blocks as numbers with named codes (user: "Accepted."; merged 2026-12-30)
- [x] Two loops of 0.0.5's layer end without a word if they fall behind, and then a loss of control no longer ends the sessions or a stop is no longer recorded (`interface_of_0_0_5/sessions.rs`, `end_at_each_control_loss`; `safety.rs`, `stops`). `fell_behind()` tells it. Before the machine runs on the new server (repaired 2026-12-31)
- [x] `#[non_exhaustive]` removed from the port's enums but `Event` (user, 2026-12-31: yes)
- [x] The test "every value has its own name on the wire" of the [simplifications](split-architecture.simplifications.md): not replaced yet, the user decides once that session presents all its tests (user, 2026-12-31). Suggested to it: the directions of a move, no list for `Value`, `strum::EnumIter` for the causes of a loss of control. Accepted by the user (2026-12-31); in `described-followers-and-wire-names.patch`
- [x] Built what was decided on the interfaces (2026-12-30): one `Outcome` with the rejection's sentence, `DeviceReply`, N3 out, N9's three functions in `ethercat-server`, a comment on `Follow` that tells when no change is missed
- [x] User: the [changes made in the two interfaces](interface-changes.md) since 2026-12-24 are decided but for N10 (2026-12-30)
- [x] Merge three patches approved by the user on 2026-12-30, from the [evidence](split-architecture.evidence/): `simulated-lights-keep-homing-attained`, `five-driver-tests` (replaces `four-driver-tests`), `libraries-for-drawing-and-registers` (its register access ran on the bench, same answers as before)
- [x] User: the tests of the axis and Beckhoff crates go on running only with the features they use; `axis-and-beckhoff-tests-always-run.patch` is not merged (2026-12-30)
- [ ] Merge the simplifications under "Take: little against them", approved by the user on 2026-12-30. In: one record per target, a call has an answer, one outcome (2026-12-30)
- [x] Merge `one-limit-method.patch` ([evidence](split-architecture.evidence/)): `limit` takes the limits of an axis too, `limit_as` goes, and an axis's limits on a device's signal are a configuration error (user, 2026-12-30; 1217 tests pass)
- [x] Report on tests that become one described system with properties, for the whole draft ([report](split-architecture.simplifications.md), "Tests combined into described systems", 2026-12-30)
- [x] Rebuild the axis's combined tests on the draft with `rstest` (table) and `proptest` (sequences), and once with `proptest-state-machine` to compare, after the three kinds of values are merged (user, 2026-12-31); by the session of the simplifications. Also (user, 2026-12-31): simulated drives whose behavior varies in delays, bits that stay or drop out, commands not taken; then `cargo-mutants` on the two drivers, and once on the simulated drives to see what comes of it
- [x] User: version 1 of the axis tests, `rstest` + `proptest` (2026-12-31)
- [x] Merged (2026-12-31): `one-table-and-sequences-for-every-drive.patch` ([evidence](split-architecture.evidence/))
- [x] Merged (2026-12-31): `send-queue-accept-ignore.patch` and `end-of-a-move-forgotten-once.patch` ([evidence](split-architecture.evidence/))
- [x] Merged (2026-12-31), in this order: the four patches with the tests of the three driver gaps and the other "Do" rows of "Tests combined into described systems" (user, 2026-12-31): [homing-rates-and-models](split-architecture.evidence/homing-rates-and-models.patch), [described-control-and-queues](split-architecture.evidence/described-control-and-queues.patch), [described-iolink-and-safety-controller](split-architecture.evidence/described-iolink-and-safety-controller.patch), [described-followers-and-wire-names](split-architecture.evidence/described-followers-and-wire-names.patch). Sent to the split session on 2026-12-31. The port is not changed
- [x] User: combine the tests listed as "worth doing" in that report and delete the 10 (2026-12-31)
- [x] Merged (2026-12-31): [described-starts-fallback-and-times](split-architecture.evidence/described-starts-fallback-and-times.patch): those tests; 9 of the 10 deleted, since the interlock test now names the machine's own protected pairs.
- [x] User: the second set is accepted, with `Io::move_end` as `AxisReading::move_end` (2026-12-31)
- [x] The second set of described tests is merged: [described-tests-second-set.patch](split-architecture.evidence/described-tests-second-set.patch)
- [x] User: the simplifications session's repair of the iX7NH (a `Stop` right behind a `Move` or `Home`) is merged (2027-01-01)
- [x] User: new tests use the four fixtures, and the existing tests are converted (2026-12-31)
- [x] The existing tests are converted to the shared fixtures (2026-12-31)
- [x] Merged (2026-12-31): [tests-on-shared-fixtures.patch](split-architecture.evidence/tests-on-shared-fixtures.patch), on the draft of 2026-12-31 after the second set
- [ ] Low: `ethercat-testkit/tests/axis_at_rest_first.rs` looks redundant beside `moving_axis_without_control.rs`; only its case of a device that is back before the server first looks is nowhere else
- [x] iX7NH: a `Stop` or `Disable` right behind a `Home` or `Move` read as standing while the drive still began. Merged (2027-01-01): the late stop of [late-stop-and-interrupted-enable.patch](split-architecture.evidence/late-stop-and-interrupted-enable.patch)
- [x] iX7NH: a safety circuit that opens during an `Enable` and closes within 10 s let the power stage come on without a new `Enable`. Merged (user, 2027-01-01): [interrupted-enable.patch](split-architecture.evidence/interrupted-enable.patch), with its fixed case put back in the axis tests
- [ ] Every drive, low: `Enable`, `Disable`, `Enable` within a few periods leaves the axis off with `power_lost`, and needs one more `Enable`, where the drive acts 4 or more periods late (recorded: 2). It takes the on of the first `Enable` for that of the second (`ethercat-devices-axis/src/axis.rs`, `next_stage`). The random histories hit it about once in 100,000
- [ ] User: decide on [rare-cases-from-random-input.patch](split-architecture.evidence/rare-cases-from-random-input.patch): the fixed histories of the axis tests replaced by a second random test. Reviewed (2027-01-01), advice: merge, and then drop the fixed case `its_circuit_opened_and_closed_before_it_was_on` too. With 15 faults put back in `axis.rs`, 5 runs each, what the tests of today notice every time the new ones notice every time
- [ ] Three rules of `ethercat-devices-axis/src/axis.rs` can be taken out without a test of that crate failing (2027-01-01): a move the drive took but did not begin (`next_begun`, `Begun::Taken`), a drive fault while the axis switches on (`next_stage`), and waiting for an old Setpoint Acknowledge to go before a move (`advance`)
- [ ] Next machine test: `Stop` right behind a `Move`, and right behind a `Home`, on the iX7NH, recorded. Not in any recording: whether the drive takes a motion while Halt is on, and what bit 10 then shows
- [x] User: the gaps in the driver tests are closed in the most general way, and `end-of-a-move-forgotten-once.patch` is merged (2026-12-31)
- [x] User: the other "Do" rows of that report are accepted (2026-12-31)
- [x] Combined test of the names on the wire (`ethercat-grpc/src/convert.rs`), when it is moved to the draft: also the three directions of a move, and the commands by name, since a round trip does not see two that are swapped both ways. Needs the user's yes, because the port changes: drop `Value::ONE_OF_EACH`, generate `NotReached::ONE_OF_EACH` (suggested by the split session, 2026-12-31). Built without a change of the port (2026-12-31), also the directions and the commands by name
- [x] Merged `enable-keeps-the-move.patch` (2026-12-30): an `Enable` during a move dropped the speed changes ahead
- [ ] The other faults found with the combined tests: list in that report
- [ ] Merge the simplifications under "Take after your decision", approved by the user on 2026-12-30 (the recorder as decided there); conditions in the [report](split-architecture.simplifications.md)
- [x] The machine file read directly into its types, in the changed format (2026-12-31)
- [x] The five recordings of the drives also in the form of a recording of the ring (2026-12-31, [converter](drive-recordings-to-ring.py))
- [ ] Recorder, in a third pull request of its own: it records on the bus (user, 2026-12-31), every device, while the server is in normal use, to check the simulated devices with. Built in the draft ([crate](split-architecture.draft/crates/ethercat-recorder/)), not yet used on the machine. The recording of the drives' drivers and its replay go once the axis driver is reviewed and tested on the machine
- [x] One `Conversion<T>` with `Points`; the light bars set as a brightness (merged 2026-12-30). With integers as a kind of their own, how it is attached to a device's number changes ([three kinds](device-support-growth.rounds.md))
- [x] The draft formatted with `cargo fmt` (user, 2026-12-31). Before a patch or copy from before that day is merged: format its base and its patched files with the draft's `rustfmt.toml` too
- [ ] `cargo fmt --check` in the checks of the split's pull requests (user, 2026-12-31: yes)
- [ ] On the machine: that the sled's drive takes the 1 the driver writes to 0x2110 (built 2026-12-31)
- [x] Logging wherever it can be of use (user, 2026-12-31)
- [x] The narrower driver interface, and a device as a table (merged 2026-12-31)
- [x] The tests that could hang have a time limit, and four that judged by a fixed time no longer do (2026-12-31). On a computer so busy that the cycle is held up, a test can still fail: the server then refuses commands, as it should
- [x] 0.0.5's interface is a crate of its own in the draft, `polymx-interface-0-0-5` (2026-12-31)
- [x] Merged (2026-12-30): the test that the simulated drives answer the recorded start-up ([patch](split-architecture.evidence/simulated-drives-answer-the-recorded-start-up.patch)), before "One CoE module" and the shared object dictionary
- [x] Merged (2026-12-31): one CoE module, one simulated CiA 402 axis, and the shared object dictionary for the simulated devices, on the user's two conditions
- [x] `move_profile` as a sequence is merged (2026-12-30), with tests for the five faults nothing noticed
- [ ] A slow move of the sled with speed changes, one of them with a hold, on the machine with the draft: `move_profile` was rewritten since it last ran there
- [x] Merged (2026-12-31): the stock server that runs any machine file ([crate](split-architecture.draft/crates/ethercat-stock-server/)), and one log task for dropped changes and missed deadlines
- [x] Merged (2026-12-31): core types and inherited priority; PolyMX's machine file by hand, no translation of 0.0.5's configuration, and several axes as one in the file; the panel passes the gRPC interface on as JSON, with a heartbeat that ends with its page
- [ ] The panel's page tests (`node --test`) in the checks of the split's pull requests, beside `cargo test`
- [ ] The rest of the approved list, all accepted (user, 2026-12-31): the EK1960's places in its process data (bench first)
- [x] The demos on the normal server (2026-12-31)
- [x] Usability test (user, 2026-12-31): the machine works, 48 of our 49 machine tests pass on the agent's file ([task, result and report](usability-test-2026-12-31/result/REPORT.md))
- [x] An axis that loses power or torque before it stopped homes again, on every drive (user, 2026-12-31)
- [x] The bypass of the sled and the flipper stays as it is: nothing switches the protection on by itself (user, 2026-12-31)
- [x] From the usability test (user: yes, 2026-12-31): a complete example that a test checks, `ethercat-stock-server/complete-example.toml`, in place of `machines/demo.toml`; the misleading messages of `--check`
- [x] The reference of the machine file, generated from the code (2026-12-31): `machine-file-reference` in the stock server's crate; [what it printed that day](split-architecture.machine-file-reference.preview.md)
- [x] Recordings played back in the debug panel, (2026-12-31)
- [x] One crate for the recording of the ring, of the interface, and their playback together: `ethercat-recorder` (user, 2026-12-31)
- [x] Playback stays, as a single system (user, 2027-01-01): the server records the ring and the clients' readings in one file, and `ethercat-playback` plays it
- [x] Usability test again, with today's draft (user, 2027-01-01): the machine works on simulated devices, 17 of our 18 machine tests pass on the agent's server ([report](usability-test-2027-01-01/result/REPORT.md))
- [x] From that test (user, 2027-01-01): an axis's state on a `<text>` of a drawing; the check of the order of `move_profile` and the protection is gone; an example of an abstraction, `ethercat-stock-server/examples/stamp_as_one_target.rs`; the design language in the comments of `complete-example.svg`
- [ ] User: refuse limits with `min` above `max` wherever a machine file states them, in `Limits` of the port (`ethercat-port/src/types.rs`). Limits of a signal are refused already; those among the keys of a machine's own block are not
- [ ] User: inputs of `--sim` that a client can set (wish from that test; suggested for after the PRs)
- [ ] User: decide on the section "Tests" of that report
- [x] The drawing's format in the instructions for setting up a machine, with an example drawing (user, 2026-12-31)
- [x] MPL-2.0 (`triple_buffer`, in the port) and Zlib (`foldhash`, through `serde_json`) are allowed in the draft's `deny.toml` (user, 2027-01-01); `cargo deny check` passes
- [x] Ignored with the reason, in the draft's `deny.toml` (user, 2027-01-01): nine advisories on `heapless` 0.8 (RUSTSEC-2026-0574 to 0582) make 0.0.5's release check (`server/deny.toml`, `scripts/check_release.sh`) fail, in 0.0.5 too. EtherCrab needs 0.8, so no update helps. `serde_json` is updated in the draft and still old in 0.0.5 (2026-12-31)
- [ ] With the drives: the open rows of the review of 2026-12-27, listed at the end of the [rounds file](device-support-growth.rounds.md)
- [x] The lights' moves at a lower acceleration than their homing (2026-12-30, `LIGHTS_MOVE_ACCELERATION_UM_S2`)
- [ ] Findings of the [review of the draft](split-architecture.review.md) (2026-12-29): 13 to fix before the machine, 6 checks on the machine
- [x] Draft's real bus: working-counter check before the rig (`TODO` in
      [bus/ethercrab.rs](split-architecture.draft/crates/ethercat-realtime/src/bus/ethercrab.rs))
      — a lost terminal is noticed and its commands rejected (bench, 2026-12-29;
      [results](split-architecture.draft/crates/polymx-demos/RESULTS.md))
- [x] Draft: a terminal whose power returns takes part again without a restart (built 2026-12-30; replaces the decision of 2026-12-29)
- [x] Draft's real bus: report an SDO abort as `MailboxError::Abort`, not `Bus` text (2026-12-30; not seen on a device yet)
- [x] `#[non_exhaustive]` on the two values of `Event`, and the rule "several changes of one target in one
      period" (2026-12-24)
- [x] Draft's real bus: `PDI_LEN` was below the PolyMX ring's process data; now in the `Bus` trait, at 0.0.5's value (2026-12-22)
- [x] iX7NH on the rig: the drive refuses 0x1C33:01 (abort 0x06010002, read only) and takes 0x1C32:01 (2026-12-30)
- [ ] EL6224 on the rig: one diagnosis history message (0x10F3) after an IO-Link event
- [ ] ECOMODUL bench unit: new process data mapping, modes 3 and 4
- [ ] Axis drivers: the differences left through the opaque interface
      ([list](server-architecture.unsettled.md#where-the-two-drivers-differ-through-the-interface))
- [ ] ECOMODUL bench unit: a new setpoint with Change Set Immediately during a move (its move with
      speed changes rests on it)
- [x] `Enable` for the sled: the 0.0.5 layer's `Home` gives it (`interface_of_0_0_5/homing.rs`); a client of the new interface gives it itself
- [x] The axis's logic stays in the realtime crate (decided 2026-12-21;
      [record](old/server-architecture.unsettled.2026-12-22.md#proposal-the-axiss-logic-outside-the-realtime-crate))
- [x] Realtime crate: one record per target; sequences in a file of their own (2026-12-22)
- [x] Endless axis only on a drive that starts its own position over (2026-12-21); a direction per move (2026-12-22)
- [x] Drive drivers: shared code in `ethercat-devices-axis` (`cia402`, `limits`, `interface`, `speed_changes`, `power`; 2026-12-22)
- [x] iX7NH: no `power_lost` on a `Disable` when the drive answers one exchange late (2026-12-22)
- [ ] Bench: start the real ring with a device count above the default (`EthercrabBus::<N>::with_max_devices`)
- [x] Homing and the position window in the axis's unit (2026-12-22), with decimals; the sled in millimetres (2026-12-30)
- [x] Names for the CiA 402 homing methods (2026-12-22)
- [ ] Home switch homing methods 8, 9, 12, 13, 24, 25, 28, 29: check on a drive; the start refuses them until then
- [x] 0.0.5 does not report a failed sled homing: stays as it is, the split server is the basis for the next version (2026-12-22)
- [x] Axis features in place of a list of commands; both drives alike on failed homing, fault code 0, hold, failed exchange, fault and reference (2026-12-22)
- [x] One deadline for every axis command; the port made ready for a front end; `ethercat-frontend` with the shared port and the guards (2026-12-22)
- [x] Front end: design run ([log](frontend.md)); decided 2026-12-23, to be reviewed
- [x] Front end, step 1: place 0.0.5's 47 gRPC calls (handle, PolyMX layer, dropped)
- [x] Front end, generic crate in its final form in the trial: pump, client handle, abstractions ([crate](split-architecture.draft/crates/ethercat-frontend/); 2026-12-23); `SharedPort` is in `old/shared-port.rejected/`
- [x] A generic grouping of targets: dropped (2026-12-24; [spike](target-groups.spike/RESULTS.md))
- [x] Analog counts merged into the number kinds; the gRPC draft carries the version as call metadata;
      the trial renamed to `split-architecture.draft` (2026-12-24)
- [x] A target as a part of another (`part_of`), with the naming rule; `moves_every_period` removed (2026-12-24)
- [x] Built in the trial (2026-12-24, [spike](speed-settings.spike/RESULTS.md)): speed and acceleration as parts, moves without a speed of their own, `move_profile`, limits on virtual numbers, the replacement rule as a property test
- [x] A group of commands stops at its first rejection, in one cycle; documented in the protocol (2026-12-24)
- [x] An axis as a target with parts, its conversion a scale only: spiked ([results](axis-split.spike/RESULTS.md)) and built in the trial (2026-12-24)
- [x] Decided 2026-12-24: a function block's sets pass no guard; no checked second call
- [ ] Decide: whether a move keeps its own speed and acceleration
      ([what is not settled](server-architecture.unsettled.md), section 1); before the gRPC crate
- [x] gRPC interface accepted and built in the trial as `ethercat-grpc` (2026-12-24; [what building settled](grpc-interface.draft/README.md)); thorough review with the final design
- [ ] Idea: a generated description file of the machine for client authors (git hook), with the hardware setup; not worked out
- [x] iX7NH: a changed encoder output setting restarts the drive and stops the start; the laser scanner is wired to that output (2026-12-23)
- [ ] iX7NH on the rig: that Software Reset (0x2700 = 9) makes a saved setting active, and what the ring sees meanwhile
- [ ] Configuration: how a machine states it and how each part gets it (asked 2026-12-23; PolyMX's file: [machine.toml](split-architecture.draft/crates/polymx-machine/machine.toml))
- [x] The seven questions of the [configuration proposal](machine-configuration.proposal.md) answered (2026-12-24)
- [x] The configuration built in the trial, steps 1 to 4 (2026-12-24); proposal accepted 2026-12-28
- [x] Stop-detection keys on the axis's signal; the audit of the trial for hand-copied facts; the debug interface `ethercat-debug-panel` with ring view and schematic (2026-12-28; [screenshots](debug-panel.screenshots/))
- [x] Display groups for parts to any depth, the cycle's own targets and abstractions; a safety block's states as a list in the interface (2026-12-28)
- [ ] Decide whether PolyMX's file states a display group for the 49 targets without one (`Sled`, distance sensors, safety blocks, function block signals)
- [ ] Decide: point 4 of the debug interface's list (a function block's signals and the name in a refusal); the stale reading (1) is dropped, the condition marker (2) waits
- [x] The flipper and sled protection rule as the function block type `collision_protection`, with a bypass (2026-12-28); PolyMX's own type since 2026-12-31, as the light lift is PolyMX's own code
- [x] PolyMX's stretch for it, partly under from 506 to 1204 mm, tested by the user (2026-12-30: "The current flipper limits are good, I tested them.")
- [x] `serve` no longer hangs at its end; a scale's direction is the sign of `device`; the fallback block checks its values at the start (2026-12-24) (function block types and the fallback block in the file; queue sizes, client limits and display groups; `clap`, `main` and `run`)
- [x] The fallback function block's four points answered (2026-12-24); one heartbeat per block to be discussed at the design's presentation
- [x] The scale as one conversion for every numeric target, in a module of its own; `unit`, `scale`, `limits` in the machine file (2026-12-24)
- [x] Bus state for clients as number targets: `bus.failed_exchanges`, `bus.overruns`, `bus.functions_max` (2026-12-24)
- [x] Front end, step 1: 0.0.5's services on the handle, the light lift among them (2026-12-29)
- [ ] Front end, step 2: the new gRPC interface, front targets, the Python client (a design of its own)
- [ ] Rig: how long both drives take from `Enable` to Operation Enabled (the driver allows 10 s)
- [ ] iX7NH on the rig: a homing acceleration written to 0x609A, where a machine states one
- [x] The device interface's section in the settled document (2026-12-22)
- [x] Settled document: bus, port and conversion blocks as the draft has them (2026-12-22)
- [ ] Crate names: `ethercat` is a reserved name, so the crates are renamed at some point
- [ ] End-to-end client latency through a real output and input (needs the EL1008; [the output alone](split-architecture.draft/crates/polymx-demos/RESULTS.md))
- [ ] gRPC latency from another computer through a switch, also with the network congested ([spike](grpc-latency.spike/RESULTS.md)); needs two computers
- [ ] Rig: the flipper hand-over under 0.0.5 and under the split server ([test](flipper-handover-performance-test.md)); postponed by you on 2026-12-30; the 0.0.5 run can go once the machine is free ([script](flipper-handover-test/handover.py)), the split server's needs the front end
- [ ] Rig: record more full cycles ([recorder](flipper-handover-test/record_cycle.py), reads only; ask before connecting, it was stopped on 2026-12-23 because extra clients might cause a problem), then put the [measured times](flipper-handover-performance-test.md#appendix-measured-times) in `estimate_savings.py`
- [ ] Rig: `RobotGripperPressed` never came on in two recorded robot grips (2026-12-23): check press depth, sensor, wiring and `active_low`
- [ ] QC application: may the sled's blow-off minimum run while the robot moves away from the sled pickup, as it does at the flipper? ([estimate](flipper-handover-performance-test.md#appendix-expected-savings-in-the-whole-cycle): up to 1 s per plate)
- [ ] Demos on the rig: first run, comet lamp switching ([README](split-architecture.draft/crates/polymx-demos/README.md))
- [ ] Demo binaries print their usage line after any failure
- [ ] Decide: capability launcher into the repository ([README](capability-launcher.draft/README.md))
- [x] Draft: one lost frame stops the bus for good (EtherCrab's `io_uring` loop, [results](split-architecture.draft/crates/polymx-demos/RESULTS.md))
- [x] Draft: the pump can drop a new client's outcome, the client then waits for good (same results)
- [ ] Draft: an error when the cycle misses more than a certain number of periods in a row; number and handling open
      ([what is not settled](server-architecture.unsettled.md#8-the-realtime-part))
- [ ] Bench: what to do about idle-state wake-ups (`/dev/cpu_dma_latency` needs root) and cross-core
      wake-ups (pinning); the last 0.3 ms needs kernel tracing; fault paths, a CoE device ([results](split-architecture.draft/crates/polymx-demos/RESULTS.md))
- [ ] Ring loopback: 3 ms between edges ([results](old/ring-loopback.spike/RESULTS.md))
- [ ] Rig `igb`: keep `rx-usecs 0` across reboots
- [x] Explainability role: hand the [brief](explainability-brief.md) to the architecture coordinator
- [x] The built decisions are in the settled document: sections 13 and 14 (2026-12-22)
- [ ] Keep [design-history.md](design-history.md) current: a row for every solution designed, changed or dropped
- [ ] Keep [redesign-fixes.md](redesign-fixes.md) current: a row for every problem of 0.0.5 the split design fixes
- [ ] Keep [architecture-overview.md](architecture-overview.md) and [drivers-and-bus-overview.md](drivers-and-bus-overview.md) current after each design change; its last check date is at its end

## JAT ECOMODUL axis ([HANDOFF.md](ecomodul/HANDOFF.md))

- [ ] `r8169` coalescing: find what resets the udev rule; then the rig PC
- [ ] `docs/DEPLOYMENT.md`: EtherCAT NIC requirements
- [ ] Bench: software limits [-40000, 0] refuse + targets
- [ ] Stop brakes slower than configured (low urgency)
- [ ] Light lift torque at 10 mm/s: motor's rated current
- [ ] At release: bump `API_VERSION` for `LightLift`

## EK1960 TwinSAFE controller ([safety-function-block-status.md](safety-function-block-status.md))

- [ ] `F688` bits 1–7, `F788` bits: meaning from the TwinSAFE project
- [ ] Status plane step 6 on the rig (entry indexes, H11, H7)
- [ ] RxPDO `17FE` stays unassigned unless "Standard Outputs active"

## Versioning ([decisions.md](decisions.md))

- [ ] Before 1.0: what a major bump means for read-only clients

## Web debug panel ([web-panel/](web-panel/))

- [ ] What a dropped browser link does to a tab's claims
- [ ] Interlock pairs as a three-way switch

## Architecture map ([README](architecture-map/README.md))

- [ ] Review the map's findings: design vs draft signatures (`doc-differs`, `doc-incomplete`),
      types interfaces name but do not include (`interface-leak`), interface items with no design
      block (`undesigned`)
- [ ] Decide when the interfaces are settled enough for `./build.py --accept` (the baseline)
- [ ] Untrack `architecture-map/archmap/__pycache__/` (committed before `.gitignore` had it)

## Small fixes

- [ ] Stale `SLED_AXIS_CONFIG` references (README, three client comments)
- [ ] Unreachable name check in `Ix7nh::init`

## Single source of truth ([single-source-interdependencies.md](single-source-interdependencies.md))

- [x] (2026-12-31, against the code of that day) Trial: act on the audit of hand-copied facts ([trial-duplication.md](single-source-audit/trial-duplication.md), 2026-12-28): 45 findings, 32 in the final code
- [x] The three duplications in generic code fixed; homing methods from the CiA 402 list with a driver's overrides; the functions' time as two measurements, `bus.functions_time` and `bus.functions_longest` (2026-12-28)
- [x] Simulated devices behind the feature `simulated-ring`, each in a file of its own, with a generic simulated ring for `--sim` (2026-12-28)
- [x] An abstraction states what it is made of; PolyMX's light lift is in its server and shows in the debug interface with its lights folded under it (2026-12-28)
- [ ] Planned for the Gazebo work, not now: a hardware face on every simulated device, which a model of the machine connects to

- [ ] Decide which duplicated facts to fix, in what order
- [ ] Decide D10: `Stop` polarity and vision-light fallback differ between machine files
- [ ] Fix stale copies (listed in the note)
- [ ] API_VERSION single-source PR

## Postponed

- [ ] Simulation beyond the devices, Gazebo (`~/Cboost/PolyMX-QC/nl-polymx-gazebo-spike/`)
- [x] Bus recorder ([crate](split-architecture.draft/crates/ethercat-recorder/))
- [x] Calibration curve: `Points` in the machine file ([conversions](server-architecture.md#11-conversions))
- [ ] A driver for a serial device behind a terminal (when one is needed)
- [ ] A short process data mapping for a drive (until a machine runs into a limit)
- [ ] Where the cycle waits (exchange first or last), as a setting of the machine ([parked questions](server-architecture.unsettled.md#9-parked-questions))
- [ ] Realtime setup of an industrial PC ([realtime-limits.md](realtime-limits.md))
- [x] Debug panel usability pass: schematic first, pins, one-click switching, axes moved by the travel bar and by dragging (2026-12-28)
- [ ] Debug panel: the rest of your usability points ("some more I forgot right now"); a watch-only lock, offered; `Esc` doing two things; the narrow layout of the widget beside the view
- [x] The machine file states which features an axis offers; PolyMX's sled offers positioning only (2026-12-28)
- [x] PolyMX's lights offer moves only too (2026-12-28)
- [ ] Open: a followed speed or torque is held to no limit of the file where a machine's axis offers it
- [x] The whole cycle's time, the wake-up lateness and the exchange's time as targets, and a log line for missed deadlines, at most one a second (2026-12-28)
- [x] (checked 2026-12-31) `server-architecture.md` lacked what was built on 2026-12-28: debug panel, display groups, `made_of` and the light lift, `collision_protection`, `features`, a safety block's states, the feature `simulated-ring`
- [x] A machine's drawing is a file of its release, beside the machine file; not handed out through the gRPC interface (you, 2026-12-28)
- [x] PolyMX's drawing moved to `polymx-machine/polymx-schematic.svg` (2026-12-28)
- [ ] Where in a machine's release its drawing lies is not laid down
- [ ] Your decisions on `open-points.proposals.md` (14 points, checked by the explanation session) and `first-step-call-map.proposal.md` (being written, not yet checked)
- [ ] Before the switch: `nl-polymx-automated-qc/flexcompose.release.yaml` asks for `slide_speed_mm_s:=1239`, above the sled's maximum of 1000 mm/s; the new server rejects it where 0.0.5 lowers it (you, 2026-12-28: "Reject"). Decided (you, 2026-12-30): lower it to 1000 there, in a workspace of that repository
- [ ] Open, from the bench (2026-12-28): the ring never recovers after a lost frame (EtherCrab's io_uring loop waits without a time limit); an expired output watchdog goes unnoticed; whether outputs retake their last level after a recovery
- [ ] Walk-through of 2026-12-28 answered (51 answers in `device-support-growth.rounds.md`); builds queued from it: pinned 0.0.5 config, disable during a move as a key, software limits switched on, `keeps_reference` on the iX7NH, out-of-range direction, last-period wake and exchange times, protection's refusal text; then display groups, refusal by name, which command was rejected, lost-events log line, `--describe` as a feature, register access, the lift's offset and settings, per-mille lights, panel Esc and fullscreen; then the Python client
- [x] The *Decision* of `device-support-growth.md` is reviewed (you, 2026-12-28)
- [x] The ring's loop is EtherCrab's plain one, with async-io's thread at the cycle's priority and a check at start (2026-12-29)
- [x] The draft's loop ran on the bench under load: 0 failed exchanges, 0 overruns in about 105 000 cycles (2026-12-29)
- [x] The draft logs through `tracing`, filtered by `RUST_LOG` (you, 2026-12-30)
- [x] Proper logging for the refactor (you, 2026-12-28): conditions, axis states, outputs, what function blocks state, and commands (2026-12-30)
- [x] The model `ILR1040-smart-sensor-profile` is in the draft (2026-12-29)
- [x] `ILR1040-smart-sensor-profile` tried on the bytes of the machine's three sensors (2026-12-30, end of the [rounds file](device-support-growth.rounds.md))
- [x] One ILR1040 model in millimeters, on the generic profile driver, with the `quality` added (user, 2026-12-30; built the same day)
- [x] Two tests waited for a distance without a time limit, so a wrong one hangs the suite in place of failing it (`polymx-interface-0-0-5/tests/calls.rs`, the loops around `distance`); before CI runs them
- [x] The distance sensors covered while their bytes were read (2026-12-30): too near and no measurement decoded right, too far not seen
- [ ] Review: extra gRPC services and the whole 0.0.5 layer, with the draft ([as built](first-step-call-map.proposal.md#8-as-built-2026-12-29))
- [x] Which `io.proto` the 0.0.5 layer serves: that of `deploy/test-machine` (you, 2026-12-29)
- [ ] 0.0.5 layer: its own Python client gives commands on the machine (every call that only reads works there, 2026-12-30)
- [x] The 0.0.5 layer: all services (2026-12-29)
- [x] First step: a temporary stub for `Supervision` in the 0.0.5 layer; its machine file kept by hand (2026-12-29)
- [x] The walk-through's three builds are in: 1005 passed, 0 failed, 1 ignored (2026-12-29)
- [x] Answered 2026-12-29: no poll loop; no rated-torque key; the sled without `keeps_reference` for now; the simulated server restarted on the current build
- [x] The tests of the cycle's times take a clock they control (2026-12-29)
- [x] (2026-12-31) Three tests depended on real time or a thread's speed: `ethercat-frontend/tests/abstraction.rs`, two in `ethercat-machine-file/tests/runtime.rs`
- [x] `server-architecture.md` is up to date with the builds of 2026-12-28 and 29 (its state before is `old/server-architecture.2026-12-28.md`)
- [x] Hold is a stated feature of an axis, left out by the lights' driver (2026-12-30); the rig test of the ECOMODUL's Quick Stop is still needed for its stop
- [x] The fault reset is held until the drive leaves its fault, up to a time limit; the EEPROM time limit is 200 ms (2026-12-29)
- [x] iX7NH on the rig: how long its fault reset must be held: one 10 ms cycle is enough (2026-12-30, AL-17 only: 81 of 81 cleared, the statusword leaves Fault 2 cycles after the reset starts; 200 ms is no faster). Method: safety circuit open, bit 14 of 0x2034 set over SDO raises AL-17, bit cleared again before the reset
- [x] Built (2026-12-29): values with decimals read and written (proposal 15 of `open-points.proposals.md`), in one step, axes included
- [x] Lasting failures, step 1: the core's rule, `bus.in_control`, a block's asking, the server's end (2026-12-30)
- [x] The bench run of step 1 (EK1100, EL2008): the paused process, the cable, the server's end and an undisturbed hour pass (2026-12-30)
- [x] Step 2: the ring set up again in the same process, with clients connected (built 2026-12-30, simulated ring only)
- [x] The bench run of step 2 (EK1100, EL2008): passes, after a fix for a late frame (2026-12-30)
- [ ] Step 2 with the drives on the machine
- [x] A late frame ends the process: a note in the documentation is enough (you, 2026-12-30)
- [ ] The test on the machine: the final server with the new interface and the panel ([steps](split-architecture.draft/crates/polymx-machine/deploy/README.md))
- [x] The rotary axis is a `todo!()`; what was built is `old/rotary-axis.removed.patch` (2026-12-30)
- [x] The hand-written file of hardware facts: `polymx-machine/hardware.md` (2026-12-30)
- [x] 0.0.5's log on the rig from 2026-12-14 to 30 has no "Failed to claim receiving frame" (2026-12-30)
- [x] The simplifications of `~/.cache/split-draft-simplify/` are merged (2026-12-30, [record](device-support-growth.rounds.md))
- [x] The gRPC interface's version stays 0.1.0, which is itself the bump of this pull request (user, 2026-12-31)
- [ ] Step 3, after a test with the drives on the machine: the devices' own stored settings, in the device table
- [x] Review of the draft (`split-architecture.review.md`): section 1 and most of section 2 fixed (2026-12-29); finding 1 is `failure-fallback.md`
- [ ] The review's sections 3 to 5 (drivers against their manuals, smaller points, test gaps): nothing fixed there yet
- [x] From the review (2026-12-29): the ILR1040's "no measurement" values (Micro-Epsilon manual p. 5) are decoded as a distance; its vendor/device number differs between that manual (1/1121043) and the draft (1062/8019003); the machine's sensors give the draft's (2026-12-30)
- [x] The faults the review found that 0.0.5 has too are in `redesign-fixes.md` (2026-12-29)
- [x] An axis whose stop was not taken accepts a disable, also where disables are refused while moving (built with the fallback, 2026-12-30)
- [x] The 0.0.5 layer ends its sessions when control is lost (2026-12-30)
- [x] With step 2 of the lasting failures: a simulated device that lost its supply returns without its set-up, and devices behind a lost one are cut off (test utilities, you, 2026-12-30)
- [x] A device's emergency message can make EtherCrab panic during an object read: not guarded against, as unlikely (2026-12-30); known in `server-architecture.unsettled.md`, section 3
