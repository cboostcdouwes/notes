# Hand-copied facts and their interdependencies

Input for the generic/PolyMX split (`generic-polymx-split.md`). Every fact below has, or should have, one source,
and is copied by hand elsewhere: changing it means editing every copy, and a missed copy goes stale silently unless a
test catches it. State as on `origin/development`, 2026-12-08. Evidence per fact (commits, churn, full line lists)
is in `single-source-audit/history-duplication.md` and `single-source-audit/tree-duplication.md`.

Columns: **Source** = where the fact should live. **Copies** = hand copies. **Guard** = what fails when a copy is
missed. **Split** = side (G = generic, P = PolyMX) and phase from the migration table, where the split already
removes or moves the copy.

## 1. Machine description (`config/machine.toml`)

### 1.1 Signal set: name, direction, device, channel, polarity, group, supervised, fallback

Most costly: of the 20 commits that touched `io.proto`, the median touched 8 files. Adding one input (PR 112,
`UPSBatteryFail`) took 10 edits, 7 of them in tests.

| Copy | What | Guard | Disposition |
|---|---|---|---|
| `server/proto/io.proto:22-90` `Input`/`Output`/`AnalogOutput` | name | `Signals::resolve` at startup, both directions | removed with `Io` (G, P2) |
| `client/ethercat_client/client.py:156-218` `Button`/`Sensor`/`AnalogOutput`/`LightColor` | name, re-cased; hand-picked subset | rename: import fails; addition: none | moves to `polymx_ethercat` as the names PolyMX relies on (P, P2) |
| `config/machine-simulated.toml` | name, group, supervised, fallback, polarity (own device/channel) | none; **drifted** (§1.4) | overlay of device/channel overrides on `machine.toml` |
| `client/ethercat_client/testing/fake_client.py:96-165` `MACHINE`, `INTERLOCKS` | everything | `test_fake_client_contract.py:52` | generate into the wheel at build time; fake ships without `config/` |
| `server/src/io_impl.rs:505-613` | name, device, channel, polarity | itself (deliberate tripwire against accidental rewiring, comment `:496-502`) | decide replacement: CODEOWNERS on `machine.toml`, or checked-in wiring snapshot re-approved by one command |
| `server/src/main.rs:993-1008` | SledRelease, vision-light enables: channel, supervised | itself | same as above |
| `server/src/signal_impl.rs:388-818` (~10 tests) | names VisionLight*, Green, ... | itself | tests against generic test machines (G, P1 rule 4) |
| `client/tests/test_io_end_to_end.py:103-152`, `client/tests/test_signals_end_to_end.py:127-173` | name + at-rest polarity, same table twice; **drifted** (signals copy lacks the three vacuum-present inputs) | itself | parametrize from the machine file (`at_rest = active_low`) |
| `client/tests/test_signals_end_to_end.py:113-123,257-267` | name, direction, group | itself | derive from the machine file |
| `docs/guide/signal-toml.md:6-20`, `docs/guide/machine-toml.md` | TOML excerpts; **stale** (`fallback = 0`) | none | include the shipped file or parse the excerpt in a test |
| `scripts/client_contract_check.py`, `scripts/simulation_soak.py` | subsets of names | none | read `Describe` |

Target: adding a signal = one edit to `machine.toml` (plus the simulated overlay only if its channel matters), once
P2 removes the enums and the test rework (§9) lands.

### 1.2 Entry counts

| Copy | Guard |
|---|---|
| `server/lib/src/machine.rs:604-609` (subdevices, input, output, health, analog, interlocks) | itself |
| `server/src/signal_impl.rs:564-567` (`described.len()` + "N inputs + M outputs + 2 analog") | itself |
| `client/tests/test_signals_end_to_end.py:108` (`== 62`, simulated file) | itself |
| `docs/guide/machine-toml.md:39,74` ("41 shipped input names") | none |

Missed twice and fixed in follow-up commits (`49212ce`→`8eac933`, `2324133`→`4ffb084`). PRs 112, 108 and 101 all
edit these lines, so they conflict with each other. Disposition: delete; compare sets (Describe returns exactly the
file's entries) and look up named signals a test needs.

### 1.3 Ring layout: which model at which position

| Copy | Guard |
|---|---|
| `README.md:78-91` ring table | none |
| `docs/guide/diagrams/topology.dot` + `.svg`; **stale** (no EL1084/EK1960, wrong positions) | none |
| `server/src/main.rs:1010-1045` (positions 6, 9, 10 asserted) | itself |
| device numbers in every wiring copy of §1.1 | itself |
| `docs/guide/machine-toml.md:55`, `docs/guide/signal-toml.md:8,15` | none |
| `README.md:156-161` simulated layout and count of real devices in simulation; **stale** | none |

Disposition: generate README table and diagram from the machine file (check fails on diff); `main.rs:1028`
iterates `machine.subdevices`. Ring docs are PolyMX docs (P).

### 1.4 Simulated machine file vs physical machine file

Separate files by necessity (different layout, `Simulated` models, sim-only health output), but name, group,
supervised, fallback, polarity and interlocks are copied. Nothing compares them. **Drifted:**

- `Stop`: `active_low = true` in `machine-simulated.toml:52`, normally open in `machine.toml:71-74`. The e2e tests
  assert the simulated behaviour; the comment "Stop is the only normally-closed input" is wrong for the rig.
- `VisionLight1/2` fallback: `0` (brightest) in `machine-simulated.toml:408,415`, `1000` (dimmest) in
  `machine.toml:496,503`.

Open: deliberate test hook or drift. Either way, rule tests (normally-open inputs `machine.rs:803`/`io_impl.rs:616`,
dim analog fallback `signal_impl.rs:597`) run only on `machine.toml`; running them over every shipped file catches
this class. Disposition: simulated file becomes an overlay; any intended difference is an explicit override.

### 1.5 Interlocks

`server/lib/src/machine.rs:782` asserts FlipperVacuum is interlocked in both shipped files by hard-coding the pair;
`signal_impl.rs:554` and `test_signals_end_to_end.py` name interlock pairs. Disposition: shared via the overlay;
rule test iterates shipped files. Interlocks become built-in guards (G, P4).

## 2. Terminal models (`server/lib/profiles/*.toml`)

| Copy | Guard |
|---|---|
| accessors `server/lib/src/profile.rs:405-466` and test lists `:506-516,618,677` | compiler |
| `driver_for` match `server/src/main.rs:366-382` (string literals; only iX7NH uses the profile's name) | none for a missing arm until a machine file uses it |
| `docs/guide/machine-toml.md:28-38` supported list and channel ranges | none |
| `docs/DIAGNOSTIC_CODES.md:10`; **stale** (omits ECOMODUL, EK1960) | none |
| `README.md` ring table | none |

About 5 files per new terminal. `f9b8ff7` already removed one copied channel count. Disposition: profile registry
(build-script list or `include_dir!`) feeding lookup, tests and a generated docs table (G).

## 3. Axis and motion config

### 3.1 Sled envelope and ceilings (`config/axis.toml`)

| Copy | Guard |
|---|---|
| `client/ethercat_client/slide_cycle.py:25-42` (`AXIS_MAX_MM = 1207`, 1206, `MAX_SPEED_MM_S`, `MAX_ACCEL_MM_S2`) | none |
| `client/debug_panel.py:81,88` (`SAFE_END_MM = 1206`) | none |
| `client/tests/test_slide_cycle.py:169-193` (1207, 40_330) | itself |
| `server/src/sled_impl.rs:39-76` `TODAYS_VALUES` (test-only) | `sled_impl.rs:388` (agreement test) |
| `README.md:239-296`, `docs/guide/axis-toml.md:7-44` | none |

**Stale:** `README.md:259`, `slide_cycle.py:25`, `debug_panel.py:88`, `test_slide_cycle.py:170` point to
`SLED_AXIS_CONFIG`, removed 2026-08-31. `README.md:262` says limits need a rebuild; a restart suffices.
`README.md:281-296` gives wrong slide-cycle defaults; library (`slide_cycle.py:39-45`) and panel
(`debug_panel.py:97-104`) keep two different default sets.
Disposition: server reports envelope and ceilings (extend `Sled.GetProfileCapabilities`); client reads them at
connect. Axes are generic, limits are PolyMX config (G API, P values).

### 3.2 Light-lift config (`LightLiftConfig` in `server/src/light_lift_impl.rs`, values in `config/light-lift.toml`)

| Copy | Guard |
|---|---|
| `docs/guide/light-lift-toml.md`; **stale** (second `positive_limit` `input = 3`, shipped `2`; copied from the test fixture) | none |
| `TEST_CONFIG`/`VALID` in `light_lift_impl.rs:593-628`, test strings in `main.rs` | serde |
| `lightlift.proto`, `light_lift_types.py`, `client.py`, `client/README.md` when a field is exposed | compiler for Rust |

Disposition: docs include the shipped file, or a test parses the doc's TOML with the real parser.

## 4. Versions

### 4.1 API version (`server/proto/API_VERSION`)

Copies: `server/src/bus_impl.rs:365`, `scripts/check_artifacts.py:56`, `scripts/check_container.sh:21,24`,
`client/tests/test_client_transport.py:48,359`, `client/ethercat_client/testing/fake_client.py:285`, the hello stubs
in six `client/tests/test_panel_*.py`, "currently 0.0.5" in `README.md:13,273`, `client/README.md:3`,
`docs/guide/communication.md:39,46` and other guide pages. `client/ethercat_client/_version.py` already derives.
The archived 0.0.6 bump (`c312186`) missed four of them. Guard: only `check_container.sh` in CI.
Disposition: everything reads the file; docs point to it. Split PR planned (TODO). Stays generic (G).

### 4.2 Package version (0.0.5, separate from the API by design)

`server/Cargo.toml:3`, `server/lib/Cargo.toml:3`, `server/Cargo.lock`, `client/pyproject.toml:7`,
`docker/server/Dockerfile:21`, `docker/panel/Dockerfile:10`, `docker-compose.yml:8,45`,
`scripts/check_container.sh:5,12,13`. Guard: none. Disposition: one bump script, or compose and labels from `.env`.
After the split each part has its own (G and P).

### 4.3 Toolchain and build pins

- Rust `1.97.1`: `rust-toolchain.toml:2`, `docker/server/Dockerfile:7`, `docker/dev/Dockerfile:7`,
  `.github/workflows/stability.yml:20`. Disposition: install from `rust-toolchain.toml`.
- Python build pins: `stability.yml:22` repeats `client/pyproject.toml:2`.

## 5. Deployment and runtime defaults (clap defaults in `server/src/main.rs:63-91`)

| Fact | Copies | Note |
|---|---|---|
| EtherCAT interface | `docker-compose.yml:12`, `docs/DEPLOYMENT.md:30-34`, `docs/guide/configuration.md:23` | **disagree**: binary `enp0s31f6`, rest `enp3s0f3` |
| config file set and paths | `docker-compose.yml:15-20`, `docker/server/Dockerfile:22-23` CMD (omits `--light-lift-config`, works via relative default + `WORKDIR`), `scripts/check_container.sh:10,16`, three scripts, e2e launchers (some pass three flags, some one) | |
| lease 200 ms, range 50-60000 (`sessions.rs:7`, `main.rs:91`) | `docker-compose.yml:22`, `README.md:316`, `docs/guide/heartbeat.md:20-21`, tests `sessions.rs:531`, `main.rs:648` | same 9-file change landed 4 times |
| server address `:50051` (`main.rs:67`) | `client.py:374`, `debug_panel.py:55`, `scripts/client_contract_check.py:479`, `docker-compose.yml:14,48`, `check_container.sh:12-17`, examples | `README.md:188` says the panel defaults to localhost; code says `cboost-dd-test` (**stale**) |

Disposition: compose and CMD stop restating binary defaults; docs refer to `--help`. Deployment is PolyMX (P).

## 6. Server constants restated in the client or docs

| Fact | Source | Copies |
|---|---|---|
| pending calls 128, notifications 16 | `supervision.py:105-106` | `README.md:334`, `client/README.md:40`, `heartbeat.md:27` |
| registrations 256, TTL 60 s, 256/session, 4096 outputs | `sessions.rs:8-11` | `heartbeat.md:48-49` |
| diagnostics 250 ms default, 1000 ms max | `diagnostic_request.rs:46-47` | `client.py:1058,1066`, `README.md:401`, `errors.md:40`, `ERROR_CHANNEL_DESIGN.md:108-109` |
| fault store 4096 / 48 MiB / 250 ms / 5 s | `continuous_faults.rs:10-12`, `faults_impl.rs:25-27` | `fault_types.py` (`MAX_IDENTITIES`, `MAX_HISTORY_BYTES`), `ERROR_CHANNEL_DESIGN.md:81-87`, `errors.md:25-26` |
| keepalive 5 s / 20 s | `grpc_server.rs:38-39` | `communication.md:23` |
| cycle 10 ms | `main.rs:195` | `README.md:71`, `heartbeat.md:20`, `operations.md:31`, `CONTINUOUS_SLED_PROFILE.md:36` |
| diagnostic catalog "97 entries" | `diagnostics.rs:36` | `DIAGNOSTIC_CODES.md:30-31` |
| distance sensors 3 | `machine.toml` `sensors = 3` | `debug_panel.py:43` |
| per-mille full scale 1000 | `signal_impl.rs:17` (also in Describe) | `fake_client.py:329,399`, `debug_panel.py:41` |
| proto enum numbers as literals | `sled.proto:29`, `distancesensor.proto:12`, `faults.proto:10-39`, `diagnostics.proto:25-52` | `client.py:232-238` `SledState`, `:345-351` `DistanceQuality`, `fault_types.py:18-38`, `diagnostic_types.py:8-20` |

Guard: none. Disposition: Python takes values from `*_pb2` (as `LightLiftState`, `Button` already do) or from the
server (`Hello`/`Describe` already carry lease and full scale); docs name the constant instead of the number. The
debug panel becomes `Describe`-driven (G, P2).

## 7. Test infrastructure

- Server binary path, launch args and settle time in ~12 client test files (`test_handshake.py:18`,
  `test_io_end_to_end.py:35`, ...). PR 111 adds a shared helper; `test_deployment_preflight.py:12` still skips on a
  missing binary.
- Fixed ports: `test_light_lift_end_to_end.py:22` and `test_sled_fault_reset.py:22` share `50185`; PR 111 moves to
  free ports except `test_web_panel_end_to_end.py:27`.
- `build_devices(..., None)` call sites in `main.rs`, `signal_impl.rs`, `sled_impl.rs` (7 edited by `65ad61d`).
  Disposition: one `shipped_devices()` helper.

## 8. Docs indexes

- Knowledge ID ranges: `docs/KNOWLEDGE.md:15` and `README.md` repeat the last ID per file. Disposition: drop or
  generate.
- Descriptor normalisation code duplicated in `scripts/check_protocol.py:15-36` and `scripts/check_artifacts.py:63-78`
  (code, not a fact).

## 9. Agreement tests

Tests whose assertion is "copy A equals copy B". Goal: delete each once its copy is derived.

| Test | Compares | Prerequisite to delete |
|---|---|---|
| `client/tests/test_fake_client_contract.py:52` | fake `MACHINE`/`INTERLOCKS` vs `machine.toml` | fake generated into the wheel (§1.1) |
| `client/tests/test_fake_client_contract.py:32` | fake vs real client signatures | shared `Protocol` checked by a type checker; or keep (not a data copy) |
| `server/lib/src/machine.rs:604-609` counts | file vs literals | none (§1.2) |
| `server/src/signal_impl.rs:564-567` count and pairs | Describe vs literals | none; keep the kind/full-scale/coupling checks |
| `client/tests/test_signals_end_to_end.py:104-123` count, groups | Describe of simulated file vs literals | none; derive from the file |
| `server/src/io_impl.rs:505,564,601` | wiring vs restated tables | decision on the tripwire replacement (§1.1) |
| `server/src/main.rs:993` | wiring vs literals | same |
| `server/src/main.rs:1028` | ring positions vs literals | rewrite to iterate `machine.subdevices`; keeps the model→driver check |
| `server/lib/src/machine.rs:782` | interlock in both files | overlay, or rule test over all shipped files |
| `server/src/sled_impl.rs:388` + `TODAYS_VALUES` | `axis.toml` vs old compiled-in values | none (migration leftover) |
| `server/lib/src/profile.rs:702` | profiles vs deleted driver constants | none (migration leftover) |
| `server/lib/src/profile.rs:546` | EL6224 ports vs literal 4 | none (migration leftover) |
| `server/lib/src/profile.rs:617,635` counts 36/29 | fault rows vs literal | none; keep the hex-code rule |
| `client/tests/test_slide_cycle.py:169` | client envelope vs literal | server reports the envelope (§3.1); overflow rule reads `axis.toml` |
| `client/tests/test_io_end_to_end.py:151`, `test_signals_end_to_end.py:172` | at-rest table vs simulated file | parametrize from the file; keep the behaviour |
| `scripts/check_artifacts.py:56` | literal `"0.0.5"` | §4.1 |

Not agreement tests (keep): `scripts/check_protocol.py` (two generators, one proto), preflight, handshake,
normally-open and fallback rules (extend to all shipped files), `main.rs:1010` ring build, panel test stubs,
`client_contract_check.py` live comparison, semver fixtures in `api.rs` and `test_semver.py`.

## 10. Copies that stay

Historical records describe what was true then: `docs/validation/*.json`, dated rows in `docs/knowledge/*.md`,
`docs/STABILITY_REPORT.md` measurements, "1207, not 1260" notes, el4002 measurement notes, self-contained test
fixtures (`TEST_CONFIG`, `RING_POSITION = 9`, ix7nh rig fixture).

## 11. Order relative to the split phases

| Work | Before / in phase |
|---|---|
| Fix stale copies (§1.3, §1.4 after decision, §3, §5, §2 docs) | before P1; docs and defaults only |
| Delete count asserts and migration-leftover agreement tests; parametrize polarity tables | before P1; removes conflicts between PRs 112, 108, 101 |
| `API_VERSION` single source | before P1; then PR 105 is a one-line bump |
| Rule tests over all shipped files; simulated file as overlay | P1 (PolyMX config validity tests) |
| Generated fake `MACHINE`; `Describe`-driven panel; enums removed | P2 |
| Wiring tripwire replacement | P1 or P5, with PolyMX deployment |
| Interlocks as guards | P4 |
| Profile registry, constants via `*_pb2`/server, deployment defaults | any; independent |

## Open questions

1. §1.4: is the simulated file's `Stop` polarity and vision-light fallback a deliberate test hook or drift?
2. §1.1: what replaces the `io_impl.rs`/`main.rs` wiring tripwires: CODEOWNERS, a wiring snapshot, or nothing?
3. §1.1: until P2, keep adding typed enum values per signal, or freeze the typed enums and let new signals be
   name-addressed only (`signal.proto` already supports it)?
