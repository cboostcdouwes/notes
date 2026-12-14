# TODO

- colcon-uv installs a package editable (`uv pip install -e`) even without `--symlink-install`, so a release image's
  venv points at the build stage's source. The Dockerfile reinstalls `polymx_aqc_ai` as a copy (step marked
  TEMPORARY). Fix in colcon-uv (upstream PR or fork), pin it in nl-cboost-docker-ros2, then drop the step.
- The AI node's venv has `onnxruntime-gpu` without the CUDA/cuDNN libraries, so the AI runs on the CPU (about 12 s
  an inspection, health `AI_ON_CPU`). Add them in `nl-polymx-aqc-ai/polymx_aqc_ai/pyproject.toml`, as its
  `docker/Dockerfile.gpu-ros` does, and repin.
- `nl-polymx-aqc-ai` has no `uv.lock`: the node's PyPI dependencies are unpinned, so two builds of one commit can
  differ. Postponed 2026-12-07. Verified route: `uv lock --python 3.12` in `polymx_aqc_ai` (with uv 0.13.8 it
  resolves 37 packages), then in the app's Dockerfile `uv export --frozen --no-emit-project --no-hashes` and
  `UV_CONSTRAINT` for `colcon build`, because colcon-uv's `uv pip install` does not read `uv.lock`.
- `nl-polymx-aqc-ai` `inspection.py:222`: `if 1:` zeroes all four crops, so `crop_*` parameters do nothing.
- `inspection_ai_node` renames the AI node and so its service, but `inspection_ai_service` keeps `/ai_node/inspect`.
- Integration repo: `inspection_enabled:=true` and an `ai_node_params_file` in `flexcompose.release.yaml`, once the
  node is verified on the cell (Vimba camera in the container, `VisionLight1`/`VisionLight2` on its EtherCAT server).
- Integration repo (2026-12-07): `release.sh` makes the planner's runtime capsule in the release's image, from
  `config/motions/`. Its lines were run in a scratch folder against that day's image; a full `./release.sh` from a
  tag has not been run with them. The step is this machine's own, so `release.sh` now differs from the FlexCompose
  integration starter: a hook for machine steps in the starter would let it follow the starter again.
- Integration repo: `flexcompose.release.yaml`'s comment still says "no inspection until the AI node is in the
  image"; the node is in the image since app `72fd29b`.
- Integration repo: the EtherCAT server (`nl-polymx-ethercat`) and the HMI (`nl-polymx-aqc-hmi`) as services of the
  release. Postponed 2026-12-07 until the release with inspection is done; open questions: branch of each, whether
  an app release may restart the EtherCAT master, where the machine files live, HMI as its own image or in the app's.
- Cell HMI (seen on polymx-qc 2026-12-07): container `polymx-hmi` (image `polymx-hmi:2026-11-24-previews`, source
  `nl-polymx-aqc-hmi` branch `feature/polymx-hmi-kiosk`, folder `~/polymx-hmi-kiosk`) runs on Fast DDS only (no
  `rmw_zenoh_cpp` in its image) and loads its message packages from the old cell kit mounted at `/kit`. It will not
  see a Zenoh release. To fix with the HMI-as-service work: build it on the release image, run it on Zenoh.
- EtherCAT versions (2026-12-07): the cell's server runs `045d8f8` (deploy/test-machine, lights `VisionLightSide`/
  `VisionLightTop`); the AI node's client is pinned at `6d7d6f9` (20 commits behind), the app's at `cb78db2`
  (70 behind, from before the light rename). Not tested together on the cell.
- Offline launch of the release line (2026-12-07, no network): `flip_controller` exited with code -11 after the
  EtherCAT server refused the connection; the other nodes exited with a Python error. Not looked into.

## 2026-12-08

- Done since the entries above: the AI node's CUDA/cuDNN libraries (AI repo `b7b7f12`, pinned), inspection on in the
  integration repo with the AI node's and laser scanner's files in `config/`, the stale "no inspection" comment.
- Operator page: decided 2026-12-08 to build it into the app (not a service of its own: `cdr` refuses a dependency
  whose `dependencies.repos` overrides, as the app's does for `packml_ros2`). HMI repo: `launch/hmi.launch.py`
  (gateway, rosbridge, rosapi, page server) and `config/rosbridge.yaml` in `polymx_hmi_gateway`. App: `with_hmi`,
  `hmi_gateway_params_file`, a Node stage in the Dockerfile for the page. Verified in a local image with the
  simulated launch. Open: HMI branch pushed, its hash in the app's `dependencies.repos` (now `PENDING`), then the
  integration repo (`with_hmi:=true`, `config/hmi-gateway.yaml`), `./lock.sh`.
- Operator page in the app: rosbridge's port is fixed at 9090 (the page's default without `bridge.json`); the page
  and bridge listen on 127.0.0.1 only, so a kiosk browser must run on the cell itself.
- `lock.repos` of the integration repo is stale (app at `81205b7`): `./lock.sh` before the next release.
- The EtherCAT server is still not part of the release; on the cell it runs from `~/Software/nl-polymx-ethercat`.

## 2026-12-10

- Operator page: HMI `67a970f` (`feature/hmi-launch-20261210`, on top of HMI PR #3) and app `d566557` committed and
  pushed; image built from the pin and verified with the simulated launch. Open: integration repo commit
  (`with_hmi:=true`, `config/hmi-gateway.yaml`), `./lock.sh`, tag, first full `./release.sh`.
- The sled's load position is in two places: the app's `slide_load_position_mm` default
  (`polymx_qc.launch.py:707`) and `config/hmi-gateway.yaml` (`sled_load_position_mm`) in the integration repo, as
  it was on the cell (`site/gateway.yaml`). A change to one leaves the page drawing the other. One source would
  need the app to pass its value to the gateway, or the gateway to read the sled's.
- The page is built in a Node stage of the app's Dockerfile, which knows the HMI's `frontend/` layout. Through
  colcon instead would need a package in the HMI repo that builds it and Node 22 in the build stage (vite 7 needs
  Node 20.19+/22.12+; the base image has none). Left as is 2026-12-10.
- `nl-polymx-aqc-application/docs/BUILD_AND_RUN.md:7` restates the repositories of `dependencies.repos` by name.

## 2026-12-14

- EtherCAT server as a service of the release (decided 2026-12-14: tip of `deploy/test-machine`, `3af1fcb`; its
  machine files in the integration repo's `config/ethercat/`; its image tagged with the release version, so every
  update restarts the master with the app). Local branch `feature/flexcompose-service-20261214` in
  `nl-polymx-automated-qc/nl-polymx-ethercat` adds `flexcompose.yaml`, `flexcompose.release.yaml` and an empty
  `dependencies.repos` (lock.sh's `cdr` fails without the file). Integration repo: pin, import, cell override
  (`--interface enp3s0f3`, `./config/ethercat:/app/config:ro`, app `depends_on`).
- Checked locally: image builds; `--check-config` accepts `config/ethercat`; simulated, the app's client (`cb78db2`)
  and the AI node's (`6d7d6f9`) both get `compatible=True` (API 0.0.5) and see `VisionLightSide`/`VisionLightTop`;
  the app's simulated-robot launch with `io_simulate:=false` ran 45 s against it without IO errors. Not checked: the
  real bus, and whether the cell's EK1960 runs safety program v5, which `3af1fcb` reads.
- The server now answers on 127.0.0.1:50051 only (its own default); the cell's `docker-compose.yml` bound 0.0.0.0.
- On the cell, before the first release with the server: `docker compose down` in `~/Software/nl-polymx-ethercat`
  (its `restart: unless-stopped` would bring it back on boot, on the same bus and port), and compare its
  `config/*.toml` there with `config/ethercat/` here for edits made on the cell.
- Copies to keep in step by hand: `config/ethercat/*.toml` (source: nl-polymx-ethercat `config/`); the sled's
  travel, in `config/ethercat/axis.toml` and `config/hmi-gateway.yaml` (`sled_travel_mm`).
- FlexCompose passes `BASE_IMAGE` to every build; the EtherCAT Dockerfile has no such argument, so it is unused.

## 2026-12-14, later

- EtherCAT service: changed the same day to live in the integration repo alone (its `flexcompose.yaml` holds
  service `ethercat`, built from `./nl-polymx-ethercat` with `docker/server/Dockerfile`; pin `deploy/test-machine`),
  because a branch in the EtherCAT repo must come off `development`, which lacks 19 commits of
  `deploy/test-machine` (light and pallet sensor renames, `io.proto`, EK1960). No change in the EtherCAT repo; the
  three template files written there earlier were removed. This supersedes the "local branch" line above.
- `lock.sh` skips `cdr` for a service checkout without `dependencies.repos`, so it differs from the FlexCompose
  integration starter. Run in a scratch folder: it locked `nl-polymx-ethercat` at `3af1fcb` and the app at `d566557`.
- Later: move the `ethercat` service block into the EtherCAT repo as templates (cut and paste), once that fits its
  branches; then `imports` it and drop the `lock.sh` skip.
- The checkout `nl-polymx-automated-qc/nl-polymx-ethercat` is on a branch off `development` (the user's), so a dev
  box builds development's server there; the release builds the locked `deploy/test-machine` commit.
- Corrected 2026-12-14: the cell's bus interface is `enp6s0` (the running server's command, read from the cell
  2026-12-07: `--interface enp6s0 --address 0.0.0.0:50051 ... --lease-ms 200`, `config/` mounted from its checkout,
  whose tracked files were unmodified at `045d8f8`). `enp3s0f3`, which the lines above name, is the EtherCAT repo's
  default for the bench. The cell also runs `polymx-ethercat-panel` from the same compose project; the release has
  no panel.
- Decided 2026-12-14: the three EtherCAT files stay in `config/ethercat/` because all of them, wiring included, may
  have to be edited on the machine. Against drift: `dependencies.repos` pins the EtherCAT repo by commit (`3af1fcb`),
  to be moved together with the copies, and `release.sh` runs the release's server with `--check-config` on them
  (lines tried in a scratch folder: passes with the cell's files, fails on an unknown terminal model). It does not
  catch a valid but outdated file. Going back to the image's own files is removing the mount.

## Release v0.1.0-rc3 (built 2026-12-14, integration `5c5c18b`)

- First full `./lock.sh` and `./release.sh` with the capsule step, the EtherCAT check and both services. Bundle:
  `nl-polymx-automated-qc/release-v0.1.0-rc3/` (8.9 GB `images.tar`, both images at `0.1.0-rc3`).
- Checked on the PC: checksums; lock and config equal the commit's; the capsule loads in the release image with
  the bundle's hashes; the release's exact launch line, offline, against the release's EtherCAT server simulated:
  all 15 processes start, the planner loads the capsule, the IO clients connect, the page's bridge starts,
  `flip_controller` no longer exits with -11. Only `ai_node` exits (no camera `DEV_000F315ECFD9`), and startup
  readiness then waits on it alone.
- So on the cell a camera that is off or unreachable keeps the whole machine from becoming ready.
- Not checked anywhere: the real bus on `enp6s0` with safety program v5, camera, scanner, lights, robot, GPU on
  the cell, Zenoh on the cell.
- Cell before first start: old stack and `polymx-hmi` container stopped; `docker compose down` in
  `~/Software/nl-polymx-ethercat` (server and panel); `releases/runs` owned by uid 1000; confirm `enp6s0`.

## Cell check for v0.1.0-rc3 (polymx-qc, read-only over SSH, 2026-12-14 13:30 UTC)

- BLOCKER: no NVIDIA driver loaded. The cell booted today into kernel 7.0.0-48 (installed by unattended upgrade
  2026-12-10); `linux-modules-nvidia-595-open-generic` is still at 7.0.0-44.44 (candidate 7.0.0-48.48 available).
  `nvidia-smi` fails; the app's service asks for `runtime: nvidia` and a GPU. Unattended upgrades are on.
- To do there: stop `polymx-hmi` (ports 8080, 9090) and the old EtherCAT compose project (server 50051 and the bus,
  panel 8000); `~/releases` does not exist yet (cboost-admin is uid 1000, so `runs` needs no chown).
- Fine: Docker 29.1.3, Compose 2.40.3, Docker on boot, nvidia runtime and toolkit 1.20.1 registered; 755 GB free,
  14 GB RAM; `~/.Xauthority` and `/dev/dri` exist; `enp6s0` up; robot controller 10.72.2.1 answers; scanner
  169.254.170.77 answers on `enp2s0f2`.
- EtherCAT: the cell already runs `3af1fcb`, and its three config files have the same hashes as `config/ethercat`.
  So the safety program v5 question is settled.
- Site files: the release's equal the cell's except for the intended changes (IO address 127.0.0.1 instead of
  10.72.1.85, which is another host; light names Side/Top, where VisionLight1 = Top and VisionLight2 = Side; the
  motions' revision). The cell's last live runs (2026-12-10, `runs/localhost-ethercat`) used the same address and
  light names as the release.
- Risk: 169.254.0.0/16 is on both `enp6s0` (metric 101) and `enp2s0f2` (104), so the kernel routes the scanner's
  address out of the EtherCAT interface; a plain ping fails. Whether the scanner library is affected is unknown.
- The cell has a newer test kit, `~/fast-ring-slow-2026-12-10` (newer planner and catalogue `9a1af2d4`, slow
  speeds, another output order). The release carries the 2026-12-03 handoff's motions, not that kit's.
- Not checked: the AI camera's reachability, the kiosk browser.
- Re-check after the user's driver install and reboot (2026-12-14 13:37 UTC): driver 595.112.07 loaded on kernel
  7.0.0-48, `nvidia-smi` lists the RTX 5070, `nvidia-container-cli info` reads it (toolkit now 1.20.2);
  `~/releases/runs` exists, owned by cboost-admin. The old EtherCAT server and panel and `polymx-hmi` came back up
  with the boot and hold 50051, 8000, 8080 and 9090 again. No test container was run (read-only).

## First start of v0.1.0-rc3 on the cell (2026-12-14 13:45 UTC, user ran `update.sh`)

- Start: bus in OP on `enp6s0`, all app processes up, pallet and AI camera opened, the planner's precomputed
  motions loaded, AI models on the GPU, PackML manager started after about 37 s, state STOPPED.
- BLOCKER: RESET (13:49) ended in ABORTED. `laser_detector`: "connecting to scanner failed (code -301)".
  Cause: `169.254.0.0/16` is on `enp6s0` (EtherCAT port, NetworkManager profile `netplan-enp6s0`,
  `ipv4.method=link-local`, set from the desktop on 2026-12-10 18:17) and on `enp2s0f2` (scanner port). The port
  that activates first gets the lower route metric; since the boots of 2026-12-14 that is `enp6s0`, so the connect
  goes out of the EtherCAT port (`ip neigh`: `169.254.170.77 dev enp6s0 FAILED`). On 2026-12-10 `enp6s0` was
  re-activated after `enp2s0f2`, which is why the laser worked that evening.
  Fix (user, on the cell): `ipv4.method disabled` on `netplan-enp6s0`. Not applied yet.
- Known, not blocking: "health reset refused: an abandoned output has not been reclaimed…" from gripper, slide
  and flip at RESET is OI-X-028 (`deps/nl-yaskawa-ros2-driver/docs/OPEN_ITEMS.md`), SR-08 in the EtherCAT repo's
  `docs/knowledge/session-recovery.md`; there the RESET still completed. Not yet seen completing on rc3.
- Open: `ECOMODUL axis 1/2: Fault, statusword 0xc018` at server start; mailbox error on SubDevice 0x100b; 33 s in
  the AI node between "models loaded" and "all lights off"; no error catalogue entries for `laser_detector`,
  `ai_detector`, `ai_node`.
- Correction (2026-12-14 14:00 UTC): the laser worked on 2026-12-10 not because of the activation order but
  because `enp6s0` was given `10.99.99.99/0` from the desktop at 18:17:49 that day. netplan refuses that prefix
  ("invalid prefix length in address '10.99.99.99/0'"), so the address lives in memory only and every boot falls
  back to link-local. The user set the same address again today at 13:57: route to the scanner now goes out of
  `enp2s0f2`, plain ping answers, the EtherCAT server logged nothing during the change. Still to do on the cell:
  a prefix netplan accepts (or `ipv4.method disabled`), else the next reboot brings the fault back. RESET not
  retried yet.
- Restart 14:00 UTC, RESET 14:02 UTC: all 9 equipment modules completed RESETTING, the laser detector connected
  to the scanner (0.08 s), the slide homed, state IDLE after 6.7 s. The health-reset refusal (OI-X-028) came
  again on a freshly started server and did not block the RESET. No cycle run yet.
- START 14:02:36 UTC: cycle refused at the first pick, state SUSPENDED, robot did not move. `robot_controller`
  `prepared_stage`: MEASURED_SHEET_XY_OUTSIDE_PREPARED_DOMAIN (`prepared_planner/.../routes.py:231`). The limit
  is `position_correction_mm` / `yaw_correction_deg` in `config/motions/setup.json`, per slot axis. Pallet camera
  centres from the log against the stack centres in `config/motions/model.json` (my calculation): input_middle
  (-11.5, -0.7) mm, input_far (+16.0, +20.5) mm, input_near UNUSABLE. The 2026-12-10 kit on the cell has the
  same stack centres, so the model is not what changed. Open: pallet position, or camera calibration; the log
  does not say which stack was picked, and no earlier pallet measurements from the turned cell were found to
  compare with. The error is reported as "unexpected error" without the measured offset or the stack's name.
- Second RESET 14:07 UTC took 109 s, IDLE with alarm "planner scene unavailable: input_near: ILR inventory
  disagreement: the stack top moved +210.0 mm ... (about 19 plates measured, 6 expected)". START 14:09 refused
  (`begin_batch` → "stack cycle refused"), ABORTED, user CLEARed to STOPPED. The batch opened by the 14:02 START
  is still open with its counts. The ledger's way out is `op: new_batch` on `/polymx_machine/logic`
  (`machine_node.py:_confirm_new_batch`, valid in STOPPED/IDLE/COMPLETE/ABORTED, operator must have emptied
  outputs and plate holders).
- GAP for a customer run: the operator page has no control for `new_batch`, `remove_picked` or
  `return_picked`; only `interface_map.yaml` names them. Without a shell there is no way out of an inventory
  disagreement.
- Third attempt 14:11 UTC (stacks changed by the user; RESET 2.2 s, no inventory alarm; START accepted):
  refused again at the first pick, ACTUAL_SHEET_OUTSIDE_PREPARED_STOCK_FOOTPRINT (`routes.py:298`), SUSPENDED,
  then stopped by the user. Camera centres against the model (my calculation, slot axes): input_near
  (-25.0, -2.5) mm, input_middle (-7.0, +2.2) mm, input_far (-13.5, +20.8) mm. The ledger picks `input_near`
  first (10 Dec `restacked-new-inventory.log`: `source_slot: input_near`); at 14:02 near was UNUSABLE so the
  middle stack was tried. Footprint half-sizes from `stock_envelope.py` come to about 220.7 x 355.7 mm; near
  needs about 228.5 mm along, far about 356.5 mm across. The 10 Dec kit had the same limits
  (`kit/bundle/routes.json`), and its session logs are named "restacked-…", so the stacks were straightened
  then. Not a release fault: stack placement on the pallet, or a wider correction domain from the planner.
- 14:24 UTC, ninth START: after the user moved the stacks to within about 6 mm of their centres, the first
  `prepared_stage` (pick from `input_near`) was accepted and completed. The hand calculation (camera centre
  minus `model.json` stack centre, turned into the slot's axes) predicted every refusal and this acceptance.
  For the operator the move in the camera image follows from `base_T_cam`: image right is the row from near to
  far, image up is the robot's side.
- First laser scan in the release (14:24 UTC, plate 77ebb782 top) completed, but the laser module at the pinned
  commit `f867f8e` has no defect detection: `pmx_laser_trian_module/scanner.py:137` `_placeholder_detections`
  returns random boxes seeded from the plate side. The release's laser verdicts are therefore not real. To
  settle before a customer run: which laser commit has detection, or run the laser as measurement only.
- Look-ahead photo after the first pick: `input_far` one plate lower and its new top plate about 55 mm from the
  previous one (+39.3 / -38.8 mm in slot axes, yaw about 2.1 deg off). Cause not determined from the log.
- FIRST COMPLETE PLATE on rc3 (14:24:00-14:25:03 UTC, plate 77ebb782): pick, laser scan top, flip, laser scan
  bottom, AI inspection (three image sets in 2.0 s, lights check within 15 %, 5 defects in 468 ms), place on
  output, robot home, `finish_place` ok. About 63 s for the plate. The second plate's pick was refused
  (ACTUAL_SHEET_OUTSIDE_PREPARED_STOCK_FOOTPRINT), as the look-ahead photo of `input_far` predicted; SUSPENDED
  with the robot at home and nothing in the gripper.
- BLOCKER for continuous running, second plate 14:28:42 UTC: `slide_controller` `return_to_load` refused,
  "slide reached the scan start off its slow speed: MOVING at 244mm, 454mm/s, window ... 456–504mm/s at 240mm";
  machine ABORTED with the plate on the sled; robot alarm severity 4 "Trajectory stream refused or failed ...
  prepared protected stop requires an idle healthy driver" (robot interrupted on its parallel track).
  The band is `SCAN_SPEED_TOLERANCE` (`slide_controller/scan_window.py:24`) around `slide_slow_speed_mm_s`,
  checked at the first sample at or past `slide_scan_window_start_mm` (`scan_window.py:118`). Two returns of
  plate 1 passed, the third return failed by 2 mm/s. Same refusal with the same profile ended the 2026-12-10
  session on the cell (`~/fast-ring-slow-2026-12-10/runs/ros/log/python3_44_1796929909139.log`: 451 mm/s at
  240 mm, after two returns), so it is not new with the release. Open decision for the slide's owner: later
  scan window start, wider band, gentler brake, or drive tuning.
- 14:32 UTC: user called the integration test a success and asked for a clean shutdown. Release stopped on the
  cell with `~/releases/current/stop.sh` (exit 0) from state ABORTED; no release container left, ports 50051,
  8080, 9090, 8000 and 7447 free. Plate 2 (picked, scan A not finished) lies on the sled and is still open in
  the ledger under `~/releases/runs`: the next start will ask for `remove_picked` or `return_picked`.
  Left as they are on the cell: `10.99.99.99/0` on `enp6s0` (in memory only), the bundle in
  `~/releases/release-v0.1.0-rc3`, the old stopped containers.
