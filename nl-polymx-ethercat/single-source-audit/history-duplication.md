# Facts copied by hand: what the history of nl-polymx-ethercat shows

Scope: `origin/development` (389 commits) plus the unmerged branches `origin/refactor/cleanup-rename`, `origin/feature/input-ups-battery`, `origin/feature/new-gripper-barcode-io` and `origin/archive/*`. Line numbers are on `origin/development` unless a branch is named.
Method: for every non-merge commit, the added and removed tokens were compared file by file, and commits where the same token replacement appeared in 3 or more files were flagged (script: `/tmp/claude-1000/s/368105812446/scratchpad/tok.py`). Then every commit that touched `server/proto/io.proto`, the count assertions, ring positions, versions, the lease, the axis length, ports and config paths was read by hand.

Ranked from most to least costly.

---

## 1. Each signal's declaration: name, wiring, polarity, group, supervised, fallback

**The fact.** Signal X exists, is an input, output or analog output, sits on device D channel C, has polarity P, belongs to group G, and has supervision S and fallback F.

**Source of truth.** Split between two files.
- The name: the enum in `server/proto/io.proto`.
- Everything else: `config/machine.toml`.

The server checks the proto names against the TOML keys itself (`server/src/signals.rs:122-200`, `Signals::resolve`). So that link is a cross-check, not a copy.

**Copies** (the two renames on development alone touch 15 files and about 90 lines):

| Where | What is copied | Why it exists |
|---|---|---|
| `server/proto/io.proto:39-42,92-94,117-118` | name | source (wire enum) |
| `config/machine.toml:121-136,436-500` | name and all metadata | source |
| `config/machine-simulated.toml:96-111,357-412` | name, group, supervised, fallback, polarity; different device and channel | second machine file for e2e tests. Hand-kept parallel, **already drifted** (see below) |
| `client/ethercat_client/client.py:156-218` (`Button`, `Sensor`, `AnalogOutput`, `LightColor`), `:1253` | name, re-cased (`PALLET_AT_INPUT = io_pb2.PalletAtInput`) | typed convenience enums; a hand-picked subset (the 28 newer Safety* signals are absent) |
| `client/ethercat_client/testing/fake_client.py:96-158` (`MACHINE`), `:161-165` (`INTERLOCKS`) | name, device, channel, group, supervised, fallback, interlocks | the test double ships in the wheel without config |
| `server/src/io_impl.rs:505-562` (inputs), `:564-598` (outputs), `:601-613` (analog), `:822` | name, device, channel, polarity | deliberate "tripwire" pin of the rig wiring (comment at `:499-502`) |
| `server/src/main.rs:993-1008` | name, channel, supervised for SledRelease and the vision-light enables; analog device 6 | second pin of the same wiring |
| `server/src/signal_impl.rs:388-818` (about 10 tests) | names VisionLight1/2, Green, ... | tests address the shipped file by name |
| `client/tests/test_io_end_to_end.py:103-152` and `client/tests/test_signals_end_to_end.py:127-173` | name and at-rest polarity | **the same parametrize table twice**; already drifted (the signals copy lacks RobotVacuumPresent, FlipperVacuumPresent and SledVacuumPresent) |
| `client/tests/test_signals_end_to_end.py:113-123,257-267` | name, direction, group | describe assertions |
| `server/lib/src/machine.rs:1217,1312` | name | parse tests |
| `docs/guide/signal-toml.md:6-20`, `docs/guide/machine-toml.md` | TOML excerpt | documentation. **Stale**: it shows `fallback = 0` for VisionLight1; the physical file has 1000 since 648fa56 |
| `server/lib/profiles/el4002.toml:24`, `server/lib/src/drivers/el4002.rs:130-131` | name inside a measurement note | historical record of a rig measurement (can stay) |

**Commits that had to edit many copies:**
- `de88ae8` refactor!: rename lights to top/side: **13 files**
- `53deed2` refactor!: name pallet sensors by position A-D: 8 files
- `2521abe` feat(io): the safety logic's status bits and commands as named signals: 11 files, +554 lines. The same 31 rows were written 6 times: proto, machine.toml, sim toml, fake, io_impl, two e2e tables.
- `11f677b` feat(io): SafetyActive ...: 13 files
- `2324133` + `4ffb084` new gripper and barcode i/o: 10 + 1 files
- `49212ce` + `f87845f` + `8eac933` UPSBatteryFail: 7 + 3 + 1 files
- `2305a7e` pallet-present sensors: 7 files
- `6f94dfc` button lamps: 4 files
- `5d077de` vision light enables: 8 files. The same change also exists as `d790e94`, `c35dfc3` and `de40e6a`, 4 landings of 8 files each.
- `648fa56` feat: machine.toml for new setup (rewire): 8 files
- `25c6be0`, `d55740f`, `aa14ed3`, `afa5ee3`, `40725df`, `add000a`, `04ea640`: earlier adds, 3-11 files each

Of the 20 commits that touch `io.proto`, the median touched 8 files.

**What catches a missed copy:**
- Proto ↔ `machine.toml` keys: yes, `Signals::resolve` at startup and in `cargo test`.
- Fake ↔ `machine.toml`: yes, `client/tests/test_fake_client_contract.py:52-80`.
- io_impl and main.rs pins: yes, cargo test. That is their purpose, but it forces a second hand edit on every rewire.
- Client typed enums: a rename is caught when `client.py` is imported (AttributeError on `io_pb2.X`). An addition is never flagged.
- Simulated ↔ physical file: **nothing**. Drift found by comparing the two files:
  - `Stop` is `active_low = true` in `machine-simulated.toml` but normally open in `machine.toml`, so the e2e tests assert "Stop reads pressed at rest", which is no longer true on the rig. The comment at `test_io_end_to_end.py:106-107` ("Stop is the only normally-closed input") is stale for the rig.
  - `VisionLight1/2` have `fallback = 0` in the simulated file and 1000 in the physical one.
- Docs excerpts: nothing.

**Proposed single source.** Let `machine.toml` (plus a thin overlay for the simulated ring) feed everything else:
- The sim file declares only device and channel overrides and inherits name, group, supervision, fallback and polarity.
- The fake's `MACHINE` is generated into the wheel at build time (`setup.py` already generates from proto).
- The e2e polarity tables are parametrized from the TOML.
- The io_impl and main.rs pins become one reviewed snapshot file (re-blessed by one command).

---

## 2. API / package version (known example; locations not in the brief)

**Source:** `server/proto/API_VERSION:1` (`client/ethercat_client/_version.py` already derives from it).

**Copies outside the known list:**
- `server/lib/Cargo.toml:3`, `server/Cargo.lock:635,812`
- `docker-compose.yml:8,45` (image tags)
- `docker/server/Dockerfile:21`, `docker/panel/Dockerfile:10` (OCI labels)
- `scripts/check_container.sh:5,12,13,24`, `scripts/check_artifacts.py:56`
- `server/src/bus_impl.rs:365`
- `client/tests/test_client_transport.py:48`
- the hello stubs in `client/tests/test_panel_{heartbeat,light_lift,safety_blocks,safety_list,sled_reset,streams}.py`
- `client/ethercat_client/testing/fake_client.py:285` (message text)

**Evidence of missed copies.** `c312186` (archive/sled-homing-readiness-fix, the bump to 0.0.6) edited 7 version sites and **missed** `docker-compose.yml:8`, `scripts/check_container.sh:5,21`, `server/lib/Cargo.toml:3` and one `Cargo.lock` entry.

**What catches it:**
- Only `check_container.sh`'s hello assertion, in CI, would fail.
- The image tags and the lib crate version: nothing.

**Can stay (not the current version, but fixtures for the semver parser):**
- `server/lib/src/api.rs:35-78`
- `client/tests/test_semver.py`
- version-tagged prose in docs/knowledge and docs/validation

**Proposed:** read `API_VERSION` everywhere: Cargo via the build script or `cargo set-version` in a bump script, compose via `${VERSION}` from `.env`, tests via `ethercat_client._version.API_VERSION`.

---

## 3. Number of signals and subdevices in the shipped machine file

**Source:** `config/machine.toml` (counted).

**Copies:**
- `server/lib/src/machine.rs:773-778` (6 asserts: subdevices, input, output, health, analog, interlocks)
- `server/src/signal_impl.rs:565-567` (`described.len()` plus "41 inputs + 18 outputs + 2 analog")
- `client/tests/test_signals_end_to_end.py:108` (`== 62`, against the *simulated* file)
- `docs/guide/machine-toml.md:74` ("41 shipped input names", written out as a word in earlier versions)

**Commits that edited them:**
- machine.rs: `2521abe`, `11f677b`, `648fa56`, `65ad61d`, `5d077de`, `3b31518`, `59c92bf`, `f109fe5` (8)
- test_signals: `2521abe`, `11f677b`, `6f94dfc`, `2305a7e`, `5d077de`, `bea2090`, `0894473` (7)
- signal_impl: 6 commits
- machine-toml.md: `2521abe`, `11f677b`, `2305a7e`, `5a7086f`

**Missed copies:**
- `49212ce` (UPS) missed `machine.rs`; fixed a day later by `8eac933` "test(lib): count the UPSBatteryFail input".
- `2324133` (gripper) missed it too; fixed by `4ffb084`.
- The UPS branch still says "twelve shipped input names" in `docs/guide/machine-toml.md:39` after adding the 13th.
- The UPS, gripper and development branches all bump the same count lines, so they are guaranteed to conflict with each other.

**What catches it:** cargo test and pytest catch the code copies; nothing catches the docs.

**Proposed:**
- Drop the absolute counts.
- Assert invariants instead: every enum value is declared (already in `Signals::resolve`), and describe returns exactly the TOML's entries (compare sets, not lengths).
- Drop the number from the docs.

---

## 4. Ring layout: which terminal sits at which position

**Source:** `config/machine.toml` `[[subdevice]]` list.

**Copies:**
- `README.md:80-91` (table)
- `docs/guide/diagrams/topology.dot` (+ `.svg`). **Stale**: it shows 8·iX7NH and 9·ECOMODUL, with no EL1084 or EK1960; the real ring is 11 subdevices with ECOMODUL at 10 and iX7NH at 11.
- `server/src/main.rs:1010-1045` (positions 6, 9, 10 asserted)
- `server/lib/src/machine.rs:773` (`subdevices.len()`)
- the device numbers in every wiring copy of fact 1
- `docs/guide/machine-toml.md:55` (`device = 9`, the EK1960)
- `docs/guide/signal-toml.md:8,15` (device 3 and 6)

**Commits:**
- `59c92bf` Declare the second EL1008 and third EL2008: README, machine.toml, machine.rs, io_impl, main.rs (5 files, 22-line renumber of io_impl)
- `65ad61d` ECOMODUL at 9: 7 files
- `648fa56` new setup: README, DEPLOYMENT, signal-toml, fake, io_impl, signal_impl, machine.rs
- `11f677b` EK1960 before ECOMODUL: README rows renumbered, main.rs `Some(9)` to `Some(10)`, machine.rs

README warns: "Inserting or removing a terminal renumbers every position after it".

**What catches it:** cargo test for the code; nothing for the README, diagram or docs.

**Proposed:** generate the README table and `topology.dot` from `machine.toml` (a small script run in `check_release.sh` that fails on diff). Key wiring copies by terminal name rather than index where possible.

---

## 5. Default supervision lease (200 ms) and its range (50–60000 ms)

**Source:** `server/lib/src/sessions.rs:7` `DEFAULT_LEASE`. `server/src/main.rs:91` derives from it; the range `50..=60_000` lives only in main.rs.

**Copies:**
- `docker-compose.yml:22` (`${ETHERCAT_LEASE_MS:-200}`, overrides the binary's default with the same number)
- `README.md:316` (value and range)
- `docs/guide/heartbeat.md:20-21` (value and range)
- `docs/STABILITY_REPORT.md:3-5`
- tests `sessions.rs:531`, `main.rs:648`

**Commits:** `7028692` / `84fcdc7` / `a0c7e24` / `908ab6c` "Set supervision lease default to 200 ms": the same 9-file change landed 4 times on different branches.

**What catches it:** the tests pin the constant. Compose and docs: nothing.

**Can stay (records of measurements at that lease):**
- docs/knowledge DP-03, DP-12, DP-19, NHT-06, TO-07/08/14/17/19, SR-07
- the STABILITY_REPORT tables

**Proposed:**
- Remove the `--lease-ms` line from compose (or leave `ETHERCAT_LEASE_MS` unset by default) so the binary's default rules.
- Docs say "see `--help`" or are generated from clap's help.

---

## 6. Sled axis length (1207 mm) and safe band (5–1206 mm)

**Source:** `config/axis.toml:30,41` (`axis_length_mm`, `max_travel_mm`).

**Copies:**
- `client/ethercat_client/slide_cycle.py:30` (`AXIS_MAX_MM = 1207`), `:42` (1206)
- `client/debug_panel.py:81` (`SAFE_END_MM = 1206`)
- `server/src/sled_impl.rs:51,62` (`TODAYS_VALUES`, test-only)
- `server/lib/src/drivers/ix7nh.rs:1702-1704` (test fixture)
- `README.md:239-291`
- `docs/guide/axis-toml.md:12,14,44`
- `client/tests/test_slide_cycle.py:170-193` (pins 1207 and 40_330)

**Commits:** `607282f` "The axis is 1207mm, not the assumed 1260mm" (5 files), `0bfea72` (ends to 5/1206).

**Stale symbol copies.** `README.md:259` and `slide_cycle.py:25` say the limits "come from `SLED_AXIS_CONFIG` in server/src/sled_impl.rs". That constant was removed on 2026-08-31 (`508e2cf`/`0894473`, values moved to `config/axis.toml`). Nothing caught it for 3 months.

**What catches it:** nothing. The client test pins its own copy; nothing compares it with `axis.toml`.

**Proposed:** have the server report the travel envelope (Hello or Sled status), and make `slide_cycle`/the panel read it at connect instead of hard-coding.

---

## 7. Test server ports (known example; new finding)

`client/tests/test_light_lift_end_to_end.py:22` and `client/tests/test_sled_fault_reset.py:22` **both use `127.0.0.1:50185`**. This is a collision if run in parallel or if a server lingers. Others: `:50141`, `:50161`, `:50183`, `:50184`, `:50186` / 8186.

**What catches it:** nothing.

**Proposed:** bind port 0 (or a conftest fixture that allocates a free port) and pass it to `--address`.

Default endpoint `127.0.0.1:50051`:
- **Source:** `server/src/main.rs:67`.
- **Copies:** `client/ethercat_client/client.py:381`, `client/debug_panel.py:62` (a different host, `cboost-dd-test`), `scripts/client_contract_check.py:479`, `docker-compose.yml:14,48`, `scripts/check_container.sh:15-17`, README, docs.
- Never changed, so no cost so far.

---

## 8. Light-lift config field names (config schema)

**Source:** the serde struct in `server/src/light_lift_impl.rs` (`LightLiftConfig`).

**Copies:**
- `config/light-lift.toml`
- `docs/guide/light-lift-toml.md`
- `TEST_CONFIG` (`light_lift_impl.rs:593-622`)
- the `VALID` TOML string (`:625+`) and other test strings in `main.rs`
- the proto `lightlift.proto`, `client/ethercat_client/light_lift_types.py`, `client/ethercat_client/client.py`, `client/README.md` (when the field is exposed)

**Commits:** `cb49be0` replace home_below_sled_base_um with offset_um (8 files), `2129184` min/max_height_um to *_above_home_um (5 files), `953682b` lights to light lift (7 files, file renames).

**What catches it:** the compiler and serde catch the Rust copies; nothing catches the docs.

**Proposed:** have the doc include the shipped `config/light-lift.toml` (or a test that parses the doc's TOML block with the real parser).

---

## 9. Supported terminal models

**Source:** `server/lib/profiles/*.toml` (identity and channels).

**Copies per new terminal:**
- the accessor in `server/lib/src/profile.rs:405-466` and the lists in its tests (`:506-516`, `:618`, `:677`)
- the `driver_for` match in `server/src/main.rs:366-380`
- the "Supported:" list at `docs/guide/machine-toml.md:28`
- the channel ranges at `docs/guide/machine-toml.md:35` (a copy of profile `channels`)
- `README.md` ring table
- `docs/DIAGNOSTIC_CODES.md` (`c789694` "docs: list the EL1084 ...")

**Commits:** `b2c7ed6` EL1084 (5 files) + `c789694`; `ecc8391` EK1960; `b75cca0` ECOMODUL.

A channel count once copied into `machine.rs` (`"EL1084" => Some(4)`) was removed by `f9b8ff7` "terminal channel counts come from the profile". That shows the derive approach already works here.

**What catches it:** the compiler and tests catch code; nothing catches docs.

**Proposed:** a profile registry (`include_dir!` or a build-script list) from which `by_bus_name`, the test lists and a generated docs table come.

---

## 10. Set of config files and their paths

**Source:** clap defaults in `server/src/main.rs:63-84`.

**Copies:**
- `docker-compose.yml:15-20` (all three)
- `docker/server/Dockerfile:23` CMD: **only machine and axis**; the light-lift config is found by the relative default plus `WORKDIR /app`, by accident
- test launchers in `client/tests/test_handshake.py:28-31` and `test_io_end_to_end.py:49-56` (three flags), but `test_signals_end_to_end.py:55`, `test_light_lift_end_to_end.py:39` and others pass only `--machine`
- `scripts/{simulation_soak,status_consumer_check,prepare_commissioning_artifact}.py`
- `scripts/check_container.sh:10,16`

The interface default also differs: `enp0s31f6` in main.rs:63, `enp3s0f3` in compose:12, DEPLOYMENT.md:30-34 and configuration.md:23.

**Commit:** `65ad61d` adding light-lift.toml edited docker-compose plus 7 `build_devices(..., None)` test call sites in main.rs, signal_impl.rs and sled_impl.rs.

**What catches it:** nothing for the Dockerfile.

**Proposed:**
- One test helper (`shipped_devices()`) shared across server test modules.
- One conftest fixture that launches the server for all e2e tests.
- Drop the CMD and compose args that restate the defaults.

---

## 11. Knowledge-file ID ranges

**Fact:** the last ID used in each docs/knowledge file.

**Copies:** `docs/KNOWLEDGE.md:15` ("DP-01 – DP-19") and `README.md` ("DP-15 – DP-19").

**Commits:** `f4a761c` (DP-18 to DP-19 in 3 files), `bfdec31` (DSF-13), `c966ab6`.

**What catches it:** nothing.

**Proposed:** drop the range column, or generate the index.

---

## Latent: copied but not yet changed, so no history cost so far

- **Rust toolchain 1.97.1:** `rust-toolchain.toml:2`, `.github/workflows/stability.yml:20`, `docker/dev/Dockerfile:7`, `docker/server/Dockerfile:7`. Proposed: Dockerfiles and CI read `rust-toolchain.toml`.
- **Python build pins:** `stability.yml:22` repeats `client/pyproject.toml:2`. `client/requirements.txt` and root `requirements.txt` contradict them (removed on cleanup-rename by `28854ae`).
- **Fault enums and limits:** `client/ethercat_client/fault_types.py:13-46` re-states the numeric enum values (not via `faults_pb2`) and `MAX_IDENTITIES` / `MAX_HISTORY_BYTES` from `server/lib/src/continuous_faults.rs:9-12`.
- **Descriptor normalisation:** the function is duplicated between `scripts/check_protocol.py:15-36` and `scripts/check_artifacts.py:63-78` (code, not a fact).

## Process duplication (not file duplication, but it inflates the history)

The same commit landed on 2–4 branches under different SHAs:
- lease default ×4
- "Configure sled vacuum release and vision light enables" ×4
- "Serve the 0.0.5 contract" `d366b40` / `04b2aa4`
- "Rename to Ethercat client" `d7a32e4` / `2b528bd`
- the 0.0.5 docs commits ×2–3

## Copies that must stay (historical records)

- `docs/validation/*.json`: for example `cboost-dd-test-supervision-off-only.json:95-100` still says VisionLight1/2, which is correct for that run. It is the only leftover after the cleanup-rename branch.
- `docs/knowledge/*` rows quoting 200 ms, 1206 mm, 0.0.5, host names
- `docs/STABILITY_REPORT.md` measurements
- the "1207, not 1260" history notes in README, axis.toml and the test docstrings
- the semver parser fixtures
- the el4002 measurement notes naming the light (update the name on rename, or reference the channel)
