# Hand-copied facts in nl-polymx-ethercat (tree as on `origin/development`)

Method: `git archive origin/development` extracted to `/tmp/claude-1000/s/368105812446/scratchpad/dev`
and grepped. Churn = `git log --oneline -S'<token>' origin/development | wc -l` (389 commits total
since 2026-04-07). "Guard" = a test or CI script that fails when the copy drifts.
Already known and not repeated here: API/package version 0.0.5 (~50 places), machine.toml entry
counts in machine.rs:773-778 and test_signals_end_to_end.py:108, port 50051 defaults, fixed test ports.

## Drift that exists today (copy already disagrees with its source)

| # | Fact | Source | Stale copy | Evidence |
|---|---|---|---|---|
| D1 | Light-lift second positive-limit input | config/light-lift.toml (`input = 2`) | docs/guide/light-lift-toml.md:~26 (`input = 3`) | Parsed both TOML blocks; only differing key. The doc appears copied from the test fixture `TEST_CONFIG`/`VALID` in server/src/light_lift_impl.rs:594/628, not the shipped file |
| D2 | Ring topology | config/machine.toml `[[subdevice]]` | docs/guide/diagrams/topology.dot:9-16 (+ committed topology.svg) | Diagram shows 8 = iX7NH, 9 = ECOMODUL, no EL1084/EK1960; machine.toml has 8 EL1084, 9 EK1960, 10 ECOMODUL, 11 iX7NH |
| D3 | Sled envelope source location | config/axis.toml (loaded at start) | README.md:259-263, client/ethercat_client/slide_cycle.py:25-28, client/debug_panel.py:88, client/tests/test_slide_cycle.py:170 | All name `SLED_AXIS_CONFIG` in sled_impl.rs, which no longer exists; README says changing limits "needs a server rebuild" - now restart only (axis.toml header, README:124 contradicts README:262) |
| D4 | Slide-cycle defaults | slide_cycle.py:39-45 (`DEFAULT_SPEED_MM_S=160`, `DEFAULT_DWELL_S=1.0`, `home_first=False`, fields `scan_start_mm/scan_end_mm`) and debug_panel.py:97-104 (`124`, `5.0`) | README.md:281-296 | README describes `top_mm`/`bottom_mm`, "Home first on by default"; library defaults are 160 mm/s, 1 s dwell, home_first False. Two default sets exist (library vs panel) |
| D5 | Debug-panel default address | client/debug_panel.py:62 `DEFAULT_ADDRESS = "cboost-dd-test:50051"` | README.md:188 comment "# localhost:50051" | |
| D6 | Default EtherCAT interface | server/src/main.rs:63 `enp0s31f6` | docker-compose.yml:12, docs/DEPLOYMENT.md:30-34, docs/guide/configuration.md:23 all `enp3s0f3` | Two different "defaults"; binary default matches no documented NIC. Churn enp3s0f3 12, enp0s31f6 6 |
| D7 | Simulated-file channel layout | config/machine-simulated.toml | README.md:156-159 ("inputs sit on channels 0-7 ... every other output above 7") | Pallet inputs are on 19-22, SafetyActive 25, other Safety* on device 2 |
| D8 | Number of typed devices kept real in sim | machine-simulated.toml:13 ("three") | README.md:161 ("two") | EL6224, iX7NH, ECOMODUL = three |
| D9 | Installed profiles | server/lib/profiles/*.toml (9 files) | docs/DIAGNOSTIC_CODES.md:10 | Lists 7, omits ECOMODUL and EK1960 |
| D10 | Analog fallback / Stop polarity | machine.toml (VisionLight fallback 1000 = dimmest; all inputs normally-open) | machine-simulated.toml:59 `Stop active_low = true`, :408/:415 `fallback = 0` | Rules "analog falls back dim" (signal_impl.rs:597) and "every input normally-open" (machine.rs:803, io_impl.rs:616) are only asserted on machine.toml; sim breaks both. Tests test_io_end_to_end.py:105 / test_signals_end_to_end.py:162 encode the sim's NC Stop with comment "Stop is the only normally-closed input", which contradicts machine.toml:71-74. Needs a decision: intended sim-only test hook, or drift |

## Findings, ranked (high = changes often and unguarded)

### H1. Signal set: name + wiring copied into 8-11 files per signal (high)
- Source: config/machine.toml (wiring) + server/proto/io.proto enums (names; deliberately equal to toml keys, signals.rs:43-46).
- Copies (all 61 names each): machine-simulated.toml, client/ethercat_client/testing/fake_client.py:96-157 (`MACHINE`), server/src/io_impl.rs:505-612 (device/channel/polarity table), client/tests/test_io_end_to_end.py:105-148 and test_signals_end_to_end.py:139-169 (at-rest list of every input); subsets in client.py:156-229 (typed enums, legit API), scripts/client_contract_check.py, scripts/simulation_soak.py, server/src/main.rs:993-1006, signal_impl.rs:554+, docs/guide/machine-toml.md:76 ("41 shipped input names").
- Cost evidence: adding Safety* signals (2521abe) touched 11 files; pallet sensors (2305a7e) 7; on the current branch renaming pallets (53deed2) 8 and lights (de88ae8) 13. io.proto changed in 12 commits, fake_client.py 8, machine.toml 15, machine-simulated.toml 14.
- Guards: proto<->machine.toml both directions at server start (signals.rs `resolve`, tests io_impl.rs:677/690); fake MACHINE<->machine.toml (test_fake_client_contract.py:52); machine-simulated name set only via server start in e2e tests. Everything else is a hand copy whose "guard" is the copy itself.
- Single source: machine.toml for wiring; generate the proto `Input`/`Output`/`AnalogOutput` enums (or freeze them and let new signals be named-plane only, which signal.proto already supports); derive fake `MACHINE` from Describe-shaped data generated at build time from machine.toml; derive e2e at-rest lists from Describe + `active_low`.

### H2. Sled axis envelope and ceilings (high churn, unguarded across languages)
- Source: config/axis.toml (axis_length_mm/max_travel_mm 1207, safety_margin_mm 0, speed_max_uu, accel_max_uu, uu_per_mm 40330).
- Copies: server/src/sled_impl.rs:39-76 `TODAYS_VALUES` (test-only, guarded by sled_impl.rs:388); client/ethercat_client/slide_cycle.py:29-35 (`AXIS_MIN_MM`, `AXIS_MAX_MM`, `MAX_SPEED_MM_S=1000`, `MAX_ACCEL_MM_S2=6000`); client/tests/test_slide_cycle.py:174-193 (1207, 40_330); docs/guide/axis-toml.md:7-22 (whole file; currently equal); README.md:239-270; server/lib/src/drivers/ix7nh.rs:1695-1704 (fixture, fine).
- Guard: none between axis.toml and Python. Churn: `1207` 11, `max_travel_mm` 14, `AXIS_MAX_MM` 3.
- Single source: expose the envelope and ceilings over gRPC (extend `Sled.GetProfileCapabilities`, which already carries `max_transitions`) and have slide_cycle read them; docs link to axis.toml instead of embedding it.

### H3. Rust toolchain version (medium-high: 13 commits, unguarded)
- Source: rust-toolchain.toml:2 (`1.97.1`).
- Copies: docker/server/Dockerfile:7, docker/dev/Dockerfile:7, .github/workflows/stability.yml:20.
- Single source: let rustup read rust-toolchain.toml (install with `rustup show`/`rustup toolchain install` without a version after `COPY rust-toolchain.toml`; the server Dockerfile already copies it at line 11).

### H4. Deployment command line duplicated (medium)
- Source should be one: docker-compose.yml:10-22.
- Copies: docker/server/Dockerfile:22 CMD (omits `--light-lift-config`, relies on default path), scripts/check_container.sh:5-16 (image tag `polymx-ethercat-server:0.0.5`, panel tag), docs/DEPLOYMENT.md, docs/guide/configuration.md:20-30, README.md:52-69, 205-214; compose `${ETHERCAT_LEASE_MS:-200}` duplicates server `DEFAULT_LEASE` (sessions.rs:7).
- Churn: `polymx-ethercat-server` 10.
- Single source: compose builds and tags; check_container.sh uses `docker compose build`/`docker compose config --images`; drop the lease default from compose so the binary's default applies.

### H5. Test server launch boilerplate (medium)
- Binary path `server/target/debug/grpc-server` + Popen args + `SETTLE_S` in 12 client test files (test_handshake.py:18, test_io_end_to_end.py:35, test_signals_end_to_end.py:45, test_sled_safety.py:34, test_sled_fault_reset.py:25, test_light_lift_end_to_end.py:25, test_web_panel_end_to_end.py:32, test_faults_end_to_end.py:23, test_auto_heartbeat_end_to_end.py:32, test_safety_client.py:115, test_deployment_preflight.py:7, ...). Churn `grpc-server"` 20.
- Single source: one `server` fixture in client/tests/conftest.py (extends the known fixed-ports item).

### H6. Python enums with hard-coded proto numbers (medium, unguarded)
- Source: proto enums.
- Copies with literal ints: client.py:232-238 `SledState` (sled.proto:29), client.py:345-351 `DistanceQuality` (distancesensor.proto:12), fault_types.py:18-38 `FaultSource/FaultSeverity/FaultLifecycle` (faults.proto:10-39), diagnostic_types.py:8-20 `CollectorState/DiagnosticStatus` (diagnostics.proto:25-52).
- Contrast: LightLiftState, BlockState, LightColor, Button, Sensor already take values from `*_pb2` - the right pattern.
- Single source: `= faults_pb2.SOURCE_CYCLE` etc. No guard today; rarely changes (`SOURCE_SUPERVISION` 7 commits).

### H7. Documented limits/timeouts copied from Rust/Python constants (medium, unguarded)
| Fact | Source | Copies |
|---|---|---|
| lease default 200 ms, range 50-60000 | sessions.rs:7 `DEFAULT_LEASE`, main.rs:91 | README.md:316, docs/guide/heartbeat.md:20-21, docker-compose.yml:22, STABILITY_REPORT (historical, legit) |
| 128 pending calls, 16 notifications | supervision.py:105-106 | README.md:334, client/README.md:40, docs/guide/heartbeat.md:27 |
| 256 registrations, 60 s TTL, 256/session, 4096 outputs | sessions.rs:8-11 | docs/guide/heartbeat.md:48-49 |
| renewal tick/deadline formulas | supervision.py | docs/guide/heartbeat.md:50 |
| diagnostics 250 ms default / 1000 ms max | diagnostic_request.rs:46-47 | client.py:1058 (`timeout_ms=250`), client.py:1066 (`1..1000`), README.md:401, docs/guide/errors.md:40, docs/ERROR_CHANNEL_DESIGN.md:108-109 |
| fault store 4096 / 48 MiB / 250 ms / 5 s | continuous_faults.rs:10-12, faults_impl.rs:25-27 | docs/ERROR_CHANNEL_DESIGN.md:81-87, docs/guide/errors.md:25-26 |
| keepalive 5 s / 20 s | grpc_server.rs:38-39 | docs/guide/communication.md:23 |
| 10 ms cycle | main.rs:195 | README.md:71, docs/guide/heartbeat.md:20, docs/guide/operations.md:31, docs/CONTINUOUS_SLED_PROFILE.md:36 |
| catalog "97 entries: 52/22/4/8/11" | diagnostics.rs:36 `CODES` | docs/DIAGNOSTIC_CODES.md:30-31 (correct today; churn 3) |
| sensors = 3 | machine.toml `sensors = 3` | client/debug_panel.py:43 `NUM_DISTANCE_SENSORS` (churn 3) |
| per-mille full scale 1000 | signal_impl.rs:17 (also in Describe) | fake_client.py:329/399, debug_panel.py:41 (input width only) |
- Single source: client-side ones import or ask the server (`Hello`/Describe already carry lease and full_scale; diagnostics limits could go in `ListDevices` or stay as docs pointing at the constant name). Docs: state the constant name and file rather than the number, or generate the table from the source.

### H8. Model registry (low-medium)
- Source: profile `[identity].name` (server/lib/profiles/*.toml).
- Copies: main.rs:366-382 match literals (`"EL1008"`, `"EL2008"`, ... only iX7NH uses `profile::ix7nh().identity.bus_name()`), machine.rs:200/210/513, docs/guide/machine-toml.md:29 supported list, docs/DIAGNOSTIC_CODES.md:10 (stale, D9), README ring table:78-91, topology.dot (stale, D2), docs/guide/machine-toml.md:38 channel ranges (from profile `channels`).
- Single source: match on `profile::el2008().identity.bus_name()` as for iX7NH; README/diagram generated from machine.toml or replaced by a link.

### H9. Ring table in prose (medium-low)
- Source: machine.toml `[[subdevice]]` (churn in machine.toml 15 commits).
- Copies: README.md:78-91 (correct today), topology.dot (stale), server/src/main.rs:1028-1045 hard-coded positions, docs/knowledge/* (dated, legit).

## Legitimate copies (leave alone)
- docs/validation/*.json: hashes/versions of configs at a dated run - historical records.
- docs/knowledge/*.md rows (e.g. NHT-06 "200 ms lease", HQ-10 "1206 mm", DSH-16 "SAFE_START_MM = 5"): dated evidence, describe what was true then.
- docs/STABILITY_REPORT.md lease figures: measured results.
- Self-contained test fixtures (light_lift_impl.rs TEST_CONFIG, RING_POSITION = 9 in light_lift_impl.rs:830 / io_impl.rs:1001, ix7nh.rs:1695 rig): fixtures, not claims about the shipped machine.
- client.py typed helpers (LightColor, Button, Sensor...): public API subset, values already from io_pb2.
- scripts/check_protocol.py: compares two artifacts generated from the same proto (Rust build vs Python bindings); a toolchain check, not a hand copy.

## Agreement tests

Only tests whose assertion is "copy A equals copy B" are candidates. Tests that check a rule or behaviour are marked as such.

| # | Test (file:line) | Compares | Can one side derive from the other? | Verdict |
|---|---|---|---|---|
| A1 | client/tests/test_fake_client_contract.py:52 `test_the_double_declares_the_machine_it_stands_in_for` | fake_client.py `MACHINE`/`INTERLOCKS` vs config/machine.toml | Yes: generate `MACHINE` at package build (setup.py already generates bindings/manifest from `server/`) from machine.toml, or read Describe-shaped JSON shipped in the wheel. Constraint: `ethercat_client.testing` is used by consumers without the repo, so it must be generated into the package, not read at runtime from `config/` | Agreement; delete after codegen |
| A2 | client/tests/test_fake_client_contract.py:32 `test_the_double_accepts_every_call_the_real_client_does` | FakeEthercatClient method signatures vs EthercatClient | Partly: make the fake a subclass or wrap with `functools.wraps`/`inspect.signature` copying; or define a shared `Protocol`/ABC both implement and let a type checker enforce it. Signatures cannot be fully generated because behaviour differs | Agreement on signatures; replace with a shared Protocol checked by mypy/pyright, or keep (cheap, not a data copy) |
| A3 | server/lib/src/machine.rs:782 `physical_and_simulated_flipper_vacuum_preserve_deployment_mutual_exclusion` | interlock in machine.toml vs machine-simulated.toml | The two files must stay separate (different device/channel layout, Simulated models, sim-only health output). Interlocks are identical today, so `[[interlock]]` (and `group`/`supervised`/`fallback`) could be shared: an `include`/`base` key in the sim file, or generate the sim file from machine.toml + a channel remap | Checks a real rule (FlipperVacuum must be interlocked in every shipped file), but by hard-coding the pair. Better: assert every shipped file's interlocks equal machine.toml's, or share them. Note D10: the other shared attributes (fallback, active_low) already drifted and nothing checks them |
| A4 | server/lib/src/machine.rs:768 `the_shipped_machine_file_parses_and_validates` (counts 11/41/18/2/3) | machine.toml vs literal counts | Counts are derivable (proto enum lengths for 41/18/2) | Parse+validate part is behaviour (keep); count asserts are agreement (known item) |
| A5 | server/src/io_impl.rs:505 `every_input_resolves_to_the_channel_and_polarity_the_rig_was_wired_to` | machine.toml wiring vs a 41-row Rust table | Fully: the table is machine.toml restated. Comment at io_impl.rs:496-502 says it is an intentional tripwire against accidental edits | Agreement (deliberate tripwire). Replace with code review/CODEOWNERS on config/machine.toml, or a checked-in hash of the wiring printed by `--check-config` |
| A6 | server/src/io_impl.rs:564 `every_output_resolves_to_the_terminal_and_channel_the_rig_was_wired_to` | same, 18 outputs | same | Agreement (tripwire) |
| A7 | server/src/io_impl.rs:601 `both_vision_lights_resolve_to_the_analog_terminal` | same, analog | same | Agreement |
| A8 | server/src/main.rs:993 `sled_release_and_light_enables_match_the_wiring` | machine.toml entries vs literals | Fully derivable | Agreement |
| A9 | server/src/main.rs:1028 `each_declared_model_becomes_a_terminal_that_can_do_what_is_asked_of_it` | machine.toml ring positions (1..11) vs literals | Iterate `machine.subdevices` and check each model built the right driver kind; positions then come from the file | Mixed: behaviour (model -> driver kind) with positions copied. Rewrite to iterate the file |
| A10 | server/src/signal_impl.rs:554 `describe_reports_every_signal_with_its_kind_and_coupling` (`len() == 61`) | Describe count vs literal; interlocks FlipperUp/Down, FlipperVacuum/Release | Count derivable from machine.toml; interlock pairs from `[[interlock]]` | Mixed: kind/full_scale/interlocked_with mapping is behaviour; the 61 and the named pairs are agreement |
| A11 | client/tests/test_signals_end_to_end.py:104 `test_describe_reports_the_whole_machine` (`== 62`, group names, members) | Describe of machine-simulated.toml vs literals | Derivable by loading machine-simulated.toml with tomllib in the test | Mixed; the count/group/interlock literals are agreement (known item for the count) |
| A12 | client/tests/test_signals_end_to_end.py:172 and test_io_end_to_end.py:151 `test_every_input_reads_its_wired_polarity_at_rest` | 38/41-row at-rest list vs machine-simulated.toml `active_low` | Fully: parametrize from tomllib over machine-simulated.toml (`at_rest = active_low`) | Behaviour (loopback/polarity on the wire) with a hand-copied parameter list. Keep the behaviour, derive the list |
| A13 | server/src/sled_impl.rs:388 `the_shipped_config_is_exactly_what_was_compiled_in_before` | config/axis.toml vs `TODAYS_VALUES` (sled_impl.rs:39) | Yes: `TODAYS_VALUES` exists only for this test (migration equivalence from when the values were Rust consts) | Pure agreement; delete with `TODAYS_VALUES`. Value validation already covered by sled_impl.rs:~411 `limits_that_contradict_each_other_are_refused` |
| A14 | server/lib/src/profile.rs:702 `the_terminal_profiles_carry_exactly_what_their_drivers_hardcoded` | profile `channels`/`counts` vs literals of deleted driver consts | Profiles are now the only source | Pure agreement (migration equivalence); delete |
| A15 | server/lib/src/profile.rs:546 `the_el6224_profile_carries_the_port_count_the_sensor_driver_used_to_hardcode` | el6224.toml ports vs literal 4 | same | Pure agreement (migration); delete |
| A16 | server/lib/src/profile.rs:617 `the_drive_profile_carries_the_alarm_codes_the_manual_lists` (`36`) and :635 ecomodul (`29`) | profile fault row count vs literal | Count derivable; source is the manual | Count is a tripwire (agreement); the AL-3B hex check is a real rule (codes are hex). Keep the rule, drop the count |
| A17 | client/tests/test_slide_cycle.py:169 `TestAxisEnvelope` (1207, 40_330) | slide_cycle.py `AXIS_MAX_MM` vs literal 1207 (and, by comment, axis.toml) | Yes once the client reads limits from the server (H2) or a test reads axis.toml | Agreement; `test_the_envelope_converts_without_overflowing_the_drives_i32` is a real rule but should read uu_per_mm/max_travel_mm from axis.toml |
| A18 | scripts/check_artifacts.py:56 `assert API_VERSION == "0.0.5"` (and :30/:34) | installed wheel API_VERSION vs literal / vs server/proto/API_VERSION | :30/:34 already derive (read the file); :56 literal is the known version copy | :56 agreement (delete literal); :30/:34 check packaging behaviour (keep) |
| A19 | scripts/check_protocol.py | Rust descriptor.bin vs Python pb2 descriptors | Both generated from the same .proto | Checks that two generators agree (build reproducibility); not a hand-copy test. Keep |

Not agreement (behaviour or rule; keep): machine.rs:803 / io_impl.rs:616 `every_input_is_normally_open` (rule, but only on machine.toml - see D10), signal_impl.rs:597 fallback rule (same), io_impl.rs:951 curve rule, main.rs:1010 `the_machine_file_builds_the_ring_it_declares` (derives from the file already), test_deployment_preflight.py:18 (behaviour on both shipped files), test_handshake.py:55 (both sides read API_VERSION), panel tests with `server_version='0.0.5'` stubs (fixtures), scripts/client_contract_check.py `declared_machine` (rig-time comparison of a live server against its file - intended).

Rule gap worth noting: rules asserted only on machine.toml (normally-open inputs, dim analog fallback, FlipperVacuum interlock is the exception) do not run on machine-simulated.toml, which is how D10 went unnoticed. Parametrizing rule tests over both shipped files is cheaper than any agreement test.
