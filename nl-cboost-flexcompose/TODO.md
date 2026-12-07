# TODO

Most important first. `§n` = FLEXCOMPOSE_DESIGN.md section.

## Next: PolyMX on the new starters

**`tmp/machine-starter-imports/PLAN.md` step 6** (other repos, on `feat/flexcompose-integration`, never on
`main`): the app as a service repo (its temporary pip step in its `Dockerfile` and `bootstrap.sh`; its
`dependencies.repos` settled 2026-11-18: all pins exist, `packml_ros2` on `feature/packml-2022`, the simulated stack
cycle passes in the dev box), inference as an as-image service around
`Dockerfile.serve`, `nl-polymx-automated-qc` as the integration repo; `./lock.sh`, a test release, a run on the
machine; the dev box in VS Code on Linux, then Windows.

- **Decided 2026-12-02 (user): private git dependencies reach the app image's build through one HTTPS token, a
  BuildKit secret `github_token`**, used per `RUN` step via `GIT_CONFIG_COUNT/KEY_0/VALUE_0` (`url.https://x-access-token:
  TOKEN@github.com/.insteadOf https://github.com/`), never in a layer; pip and uv both go through git. Covers the
  EtherCAT client of `requirements-ethercat.txt` (app PR #27: cb78db2, no checkout in `dependencies.repos`) and later the
  AI node's cbt2 0847f4b, inference 744b072, EtherCAT client 648fa56. SSH agent rejected (67adfdc removed it). To check:
  FlexCompose passing Compose `build.secrets` and a top-level `secrets:` (`environment: GH_TOKEN`) through, and the
  integration `release.sh` / dev box supplying the token (`gh auth token`). Next after step 3: merge app #27 (head
  e42fe8b, robot pin 6706365 = robot #25, the planner `prepared_stack_geometry` fix), take its `dependencies.repos`,
  HSE folder `deps/nl-cboost-yaskawa-hse`.
- **App #27 merged** (8656e2f, 2026-12-02); adaptations checked (uncommitted at writing): HSE from
  `deps/nl-cboost-yaskawa-hse`, EtherCAT client cb78db2 as a wheel from `requirements-ethercat.txt` with the build
  secret, dev box `--force-reinstall` of the client last, `build.secrets` + top-level `secrets: github_token`
  (`environment: GH_TOKEN`) in the app's release override; FlexCompose passes them, Compose accepts both files
  without a token. Token found nowhere (build log, history, files). Seen once in 3 runs at shutdown, after a passed
  cycle: `[polymx_machine] The following exception was never retrieved: cannot use Destroyable because destruction
  was requested` (a shutdown race in the app, harmless so far). Build speed-ups proposed: `.dockerignore` of
  Dockerfile/bootstrap/flexcompose*/docs, and a BuildKit cache mount on colcon's build folder (also the starter).
- **Build speed-ups measured (2026-12-02):** `.dockerignore` of non-image files + ccache cache mount: Dockerfile-only
  change 2 s, app-code change 230 s (colcon 97 s) vs 706 s cold; image files identical. ccache helps only on a builder
  that persists (local, persistent CI runner); cache mounts are not exported by `--cache-to`.
- **Decided 2026-12-02 (user): output to a host folder at `/runs`** (handover), replacing the named volume of edc943a:
  integration mounts `../runs` (= `releases/runs`, `create_host_path: false`, uid 1000) and `./config:/site:ro`; the
  app's override sets `ROS_HOME`/`ROS_LOG_DIR` under `/runs`, `init`, `stop_signal: SIGINT`, 45 s grace, `cap_drop: ALL`.
  The integration repo took the starter's `config/` support (release.sh, bundle start/update, `.gitignore`). Step 2's
  launch line passes `/runs/state/...` for the data. Seen in a plain simulated launch, with and without these settings:
  rviz2/stack_settings die without a display, `machinestate_bridge_node` exits 1: it can't reach the EtherCAT server (the test container has no network).
- Naming (user, 2026-12-02): the planner's prepared bundle is "the planner's precomputed motions" (its motion catalogue, wait
  table and runtime capsule, identified by five hashes); not "v6", not "bundle" (FlexCompose's release folder is the
  bundle). The real name is settled later. The app's own argument names (prepared_bundle_path) stay as they are.
- **Step 2 (2026-12-02):** the integration override's command is the kit's cycle.sh launch line at its speeds (user
  chose the handover's speeds, no extra caps), `/site` and `/runs/state` paths, `prepared_pickup_descent_blend:=false`,
  `inspection_enabled:=false` until the AI node (user), inspection arguments kept. Missing until the planner's
  precomputed motions arrive: `prepared_bundle_path` and the five hashes. All 99 arguments are declared (12 via
  constants); the launch accepts them.
- **For Jacob (2026-12-02, user): rename `prepared_bundle_path`** and the planner's "bundle" vocabulary, together with
  settling the name of the precomputed motions. It originates in the robot repo's planner (`cfc90d0`,
  `prepared_application.create_provider` declares the ROS parameter on the robot controller) and the app (`617cfac`,
  `polymx_qc.launch.py:405`/`:894`, `commissioning/prepared_session.py:246`/`:270`); the kit's cycle.sh passes it.
  Ask for the old name to keep working for a while. Until then the release's launch line must use the old name.
- **Handover rev 16 (read 2026-12-02):** no recipe folders or binaries are handed over; each kit folder is replaced
  (image/ by base 0.4.1 + install steps, image-laser/ by the laser repo's SDK, image-ai-shm/ gone, image-ai-lights-off/
  by the AI repo's Dockerfile.gpu-ros at 1abe7bd, hmi-image/ by the HMI repo's Dockerfile at 9e1b3b5). Still from
  Jacob: the planner's precomputed motions + hashes, input-stacks.json for them; two kit files without a repository
  (fastdds_startup_discovery.xml, needed on Fast DDS; tools/kit_check.py, an offline pre-start check). AI gap:
  Dockerfile.gpu-ros copies unpinned `dependencies/`; a colcon-uv build from the pinned pyproject avoids it, but
  needs the GPU runtime pins only that Dockerfile has (onnxruntime-gpu[cuda,cudnn]==1.23.2, nvidia-cudnn-cu12>=9.7,
  nvidia-cublas-cu12>=12.8, ensemble-boxes). Commissioning needs no kit script: the planner's
  `polymx_planner.runtime_capsule.commission_runtime_capsule(catalogue, wait, capsule_out, commissioning_out,
  source_root=<dist-packages>, 3 expected hashes)` in a RUN after the pip install (pins planner sources, dependency
  versions, Python build); the capsule and commissioning hashes come out of the build, so the launch needs them from
  a file in the image (a launch script). Open: where the build gets the precomputed motions (out of git, by hash).
- **Decided 2026-12-02 (user): Zenoh instead of Fast DDS** (no exact replica of the validated setup needed), router
  in the app's container: the image's entry point starts `rmw_zenohd` (listening on localhost only through
  `ZENOH_CONFIG_OVERRIDE` for the router alone) unless one answers on localhost:7447. Simulated cycle passes (51 s vs
  48 s). Drops the Fast DDS patch/backport and `fastdds_startup_discovery.xml`. Zenoh SHM (off in rmw_zenoh 0.2.13)
  on through the image's `ZENOH_CONFIG_OVERRIDE=transport/shared_memory/enabled=true` (2026-12-02): 48 MiB pool per
  process, which it mlocks, so the app's template sets the feature `enable_ulimits` (memlock -1; Docker's 8 MiB gives "OS
  error 12" and a silent TCP fallback) and its release override `ulimits: rtprio: 1` (its watchdog threads, SCHED_FIFO 1; SYS_NICE alone didn't help);
  /dev/shm 4 GB from enable_shared_memory. Timed: simulated cycle 50.2 s with or without SHM; a 37 MB Image between
  two Python processes 210 ms vs 225 ms (rclpy's conversion dominates). Open for the AI step: its 37 MB responses are
  replies, which Zenoh's comment says can hit an in-transit watchdog race under high CPU load (zenoh#2628; workaround:
  drop query/reply from transport_optimization.messages), and a pool of 48 MiB holds one such message; the HMI must use Zenoh and this router; a stationary soak
  before a cell day. Found: on Zenoh the five driver nodes exit 1 at stop (after releasing their IO): orchestrator-ros2
  `driver/node.py:141` `rclpy.try_shutdown()` races the SIGINT handler's shutdown ("rcl_shutdown already called").
- **Goal (user, 2026-12-02): a test run of the real cycle without AI** once all its parts are in.
- **Decided 2026-12-03 (user): the kit's config and scripts are largely temporary fixes; don't take them as they
  are.** Site files for the run without AI: `pallet_camera.params.yaml` = pallet_cam_ros's template (pinned 058884d)
  with only the placeholders, camera network and EtherCAT address filled in (template's size_margin_mm 2.0, kit had
  4.0), `calibration-turned-20261119.json` as measured, `destinations.json` (kept because the launch line names it);
  input-stacks.json comes from Jacob with the precomputed motions; laser/AI files with inspection; ilr-references and
  the kit's other calibration files are read by nothing. Launch line: left as is (99 args; 46 equal the launch
  defaults, 53 differ, ~26 of them behaviour flags only Jacob can classify). No XDG_CACHE_HOME (HSE re-reads the axis
  parameters per start). polymx-qc's disk was cleared by the user (783 GB free).
- **EtherCAT server now on polymx-qc itself (user, 2026-12-03):** container polymx-ethercat-server:0.0.5 (+ panel),
  host network, 0.0.0.0:50051; the release's io_address and the camera's depth_address are 127.0.0.1:50051. The
  "server back on cboost-dd-test" step is gone. calibration-turned-20261119.json fetched (status "candidate", hash
  b725f7cf, matches).
- **The new precomputed motions are not on polymx-qc (searched 2026-12-03):** no text file anywhere mentions
  867a5257 (a set's artifact hash is text in its runtime-commission.json, `artifact_sha256`, not a file hash); the only
  catalogue newer than 2026-11-24 is the old set in the deckproof kit/bundle (artifact 3502272c); no archive holds a
  set; no Docker image built since 2026-11-24 except EtherCAT 0.0.5. Jacob has to hand them over.
  The container pallet-camera-qc-deckproof (image polymx-pallet-cycle-runtime:2026-11-24-laser) holds no kit: it
  bind-mounts ~/pallet-camera-qc-2026-11-24-deckproof/{kit,site,runs}; the image has no /kit and no set, and the
  container's own layer only adds the /kit mount point. So its kit is the old set (3502272c).
- **Release test without the robot (user OK 2026-12-03, after the site-files commit):** (1) throwaway clone in
  ~/.cache: lock.sh, commit lock.repos, local tag v0.1.0-dryrun.1 (never pushed), release.sh; (2) on polymx-qc: copy
  bundle, runs/, touch ~/.Xauthority, update.sh; (3) docker compose run of the simulated cycle (scripts/ isn't in the
  image: mount it); (4) read-only EtherCAT check from the image (hello, 3 ILR distances, sled state). Not start.sh with
  the real line. The 12-01 configuration's code is in no commit (kit planner = b4fe579 + 3 modules; the release planner
  refuses the old set: PLANNER_IMPLEMENTATION_CHANGED_REPREPARATION_REQUIRED, tested); Jacob will fix the process for
  the precomputed motions later. A simulated robot with real IO is refused by polymx_stack.launch.py on purpose
  (simulate and io_simulate must match).
- **Release test 2026-12-03:** throwaway clone ~/.cache/polymx-release-test (user committed lock.repos 4a9c068 and
  tagged v0.1.0-dryrun.1 there; my git hook blocks git writes even in scratch). First release.sh: image built (4.6 GB),
  then the PC (31 GB + 4 GB zram) hit OOM during `docker save` (17:38): VS Code 7 GB, tmpfs 6.7 GB, dockerd 2.7 GB,
  rust-analyzer 1.2 GB; the OOM killer took VS Code, then the PC went down. Rerun with a MemAvailable < 2 GB guard on
  docker save. Out of scope (FlexCompose starter release.sh, low): the locked checkout goes to `mktemp -d` = /tmp,
  which is tmpfs here (~0.7 GB for PolyMX, 576 MB of it hse).
  Rerun: release.sh 73 s, lowest MemAvailable 15 GB; bundle 4.4 GB, checksums ok. On polymx-qc
  (~/flexcompose-release-test, runs/ beside it, `touch ~/.Xauthority` done): scp 115 s (no rsync there), SHA256SUMS ok,
  docker load 17 s (9.57 GB listed). Simulated cycle via `docker compose -f compose.release.yaml run` passed, 46.6 s,
  one Zenoh router, no SHM/priority warnings (only "DISPLAY not set" over SSH). Read-only EtherCAT check: API 0.0.5 on
  both sides, ILR 2120 / 2102 / 1580 mm (valid), Sled NOT_HOMED with safe torque off. Not tested: start.sh with the
  real line (would reach live IO); possible later with the EtherCAT server stopped.
- **Handoff of the new precomputed motions (Downloads/release-handoff-2026-12-03.zip, 2026-12-03):** artifact 867a5257,
  prepared 2026-11-30, offline kit check passed, not run on the cell; input-stacks.json bound to it; planner pin 6706365
  (ours); cycle.sh.reference = the kit's line for it. Kept out of git (user): transferred by hand for the test.
  Commissioning in the release image works (10 s) but is NOT deterministic (two runs: capsule 1f267210 / 37c9bf9f),
  so the capsule/commissioning hashes come from the image or machine where it's commissioned. The planner and app
  enforce no slow first run (physical_geometry_qualified=false is read by nothing at run time; the app's first-run
  values MOVJ 10 %, MOVL 150, contact 4 mm/s are only prepared_trial's): slow = our launch overrides. Launch line now
  = the reference (descent blend true, no motion_speed_limit_mms) except /site,/runs, io 127.0.0.1, inspection off.
  test/run_prepared_start_ros.py with the set in the release-test image: passed, preflight checked_without_actuation
  (14.5 s). Out of scope (app, medium): test/run_prepared_session_ros.py:459 mocks GetDistanceResponse with
  timestamp_ms, which the pinned client's proto (API 0.0.5: acquired_mono_ms, age_ms) lacks, so its --full-cycle run
  fails before any motion.
- **Real-cycle test (user, 2026-12-03):** the machine-side script stays out of git (vault/scratch): commission the
  hand-copied set in the loaded release image, then `docker compose run` the release's compose with the set mounted,
  input-stacks.json over /site, its five hashes and slow overrides = the app's first-run values
  (prepared_movj_speed_percent 10, prepared_movl_speed_mm_s 150, prepared_contact_speed_mm_s 4,
  motion_speed_limit_vj_pct 10, motion_speed_limit_mms 150). Release: user locks, tags (v0.1.0-rc2), release.sh.
  Script: vault `polymx-run-with-set.sh <release folder> <handoff folder> [NAME:=VALUE ...]`; commissions once per
  release image + artifact into ../commissioned/<image id>-<artifact> (temp folder renamed when complete), refuses
  while the release project (nl-polymx-automated-qc-release) or the kit (pallet-camera-qc*) runs, runs the release's
  own line + set args + slow speeds via `docker compose run`. Tested in simulation on the PC: later args win (checked
  with ros2 param get), input_stacks_file from the handoff, no planner refusal. lock.repos rewritten (identical to the
  release test's); the user committed and tagged v0.1.0-rc2.
- **Next (user, 2026-12-07): the full package.** First the AI node and the laser scanner (AI build per the 2026-12-02
  decision, no research:design; user wants to try the programming:implement skill for it), then the HMI and the
  EtherCAT server as services of the integration repo. Decided: the EtherCAT server runs in the same Compose project
  as the app, as the customer runs it; components are turned on and off by hand (`docker compose stop/start
  <service>`) where an app restart must not drop the outputs, since start.sh/stop.sh act on all of them.
- **First real cycle from a release: done 2026-12-03 (v0.1.0-rc2, slow speeds).** release.sh 78 s, lowest
  MemAvailable 12.6 GB; on polymx-qc in ~/flexcompose-release-test (release-v0.1.0-rc2, handoff/, commissioned/,
  runs/ with the logs rc2-first-cycle-*.log). Photo → pick → scan A → flip → scan B → place in ~110 s; the second
  plate went on from the look-ahead photo. What it took:
  - Servo power refused (0x3450) on the first reset: the cell, not the release; the next reset energized it.
  - The far stack's plates measure 377.5 mm wide: size_margin_mm 2.0 (template) rejected them, the kit has used 4.0
    since 2026-11-20. Fixed in the integration repo's config (to commit); edited by hand in the installed rc2's
    config on polymx-qc, so the next rc carries it.
  - A transient far-stack ILR reading (+572 mm, at 17:58 in the first run) latched an inventory disagreement in
    runs/state/plates/batch.json, which refuses every START across restarts. Cleared with the operator command
    `ros2 action send_goal /polymx_machine/logic polymx_qc_msgs/action/LogicCommand "{op: new_batch}"` in the app
    container (machine at rest; outputs and holders confirmed empty by the user). The HMI isn't on this stack's
    Zenoh yet, so this is the only way to send it.
  - Every reset logs FAILED_PRECONDITION "health reset refused: an abandoned output has not been reclaimed" from
    the EtherCAT server for gripper, slide and flipper; resets complete anyway. Cause unknown (ask the EtherCAT
    server's owner).
  - The camera is at 10.0.1.10, config says ip 10.0.1.20: harmless (same subnet, opened by serial), low.
  - A Stop during output_to_home (plate 2 placed, arm on its way home) left the plate journaled `picked` and the arm
    off HOME. Plate: taken off output2_1 by hand, then `{op: remove_picked, plate_uuid: …}` on the same action.
    Arm: Reset declines (RETURN_TO_START_NEEDS_PLANNER_SUPPORT for an interrupted output_to_home) and Start refuses
    off HOME; the pendant is the way back. Test-run procedure: STOPPED → Reset (releases the controller's command
    hold, `release_stop_hold`, only called from RESETTING) → no Start/Stop → pendant TEACH, to HOME → REMOTE → Reset
    → Start. A Stop or Hold re-engages the hold. HOME = catalogue home_pose_words [488638, -571127, -63446, 1800000,
    0, -440970].
  - Jacob released the hold this time with a script of his own: not on polymx-qc (history, recent files); probably
    run from his PC over the office network. Ask him for it.
  - For Jacob (medium): Reset's return home doesn't cover an interrupted output_to_home (and maybe other stages).
  - Full speed not run yet (user asked; advised: more slow plates, then e.g. MOVJ 30 / MOVL 500 / contact 20, then
    the release's own speeds; motion_speed_limit_mms launch default 100.0). The user ended the test as successful.
- **GUI on polymx-qc (user, 2026-12-03): keep enable_gui, rviz later; for now `touch ~/.Xauthority` there so up
  passes.** The machine auto-logs in to GNOME on Wayland: Xwayland :0 with its cookie in
  /run/user/1000/.mutter-Xwaylandauth.<random> (XAUTHORITY, new name per login), no ~/.Xauthority; FlexCompose's Linux
  GUI feature mounts $HOME/.Xauthority (create_host_path: false). Options when rviz is needed: the feature mounts
  ${XAUTHORITY:-$HOME/.Xauthority} (FlexCompose fix for any GNOME/Wayland host; over SSH export DISPLAY=:0 and
  XAUTHORITY), or polymx-qc-only autostart (xauth merge into ~/.Xauthority, or xhost +SI:localuser:cboost-admin).
- **polymx-qc checked over SSH (2026-12-03, read-only):** current kit `~/pallet-camera-qc-2026-11-24-deckproof`
  (cycle.sh 2026-12-01 14:59). Its `site/` has the eight README files (plus calibration/provenance files the app doesn't
  read: calibration-codex, charuco, hand_eye_seed, historical-intrinsics (only a dev tool reads the calibration's
  absolute `intrinsics` path), laser-baseplate-rig, level-survey, pallet_camera.params.yaml.before-turned-stacks).
  input-stacks.json is bound to the old set's artifact 3502272c. cycle.sh vs the release line: tilt edge `right` and
  `vacuum_loss_reads:=15` match; `laser_scan_duration_s` is 10.0 there, 1.8 in Jacob's handover copy (ask Jacob;
  inspection off for now). The kit compose set `XDG_CACHE_HOME` under /runs: HSE's controller axis-parameter cache
  (`hse/paramcache.py`), else lost per container. The new precomputed motions (867a5257) are not on the machine; the
  old set is in kit/bundle with its hashes in kit/bundle.env. Host: **root disk full (19 MB free of 98 GB;** Docker
  images 30.8 GB, build cache 9.7 GB, home 45 GB) - a 4.6 GB release can't load; Docker 29.1.3, user in docker group,
  nvidia runtime + CDI, RTX 5070, 14 GB RAM, 16 cores, Vimba X present; no `~/.Xauthority` (GNOME on Wayland, Xwayland
  auth in /run/user/1000/.mutter-Xwaylandauth.*), which enable_gui mounts; quad NIC profiles enp2s0f0 10.0.1.1/24,
  f1 10.0.2.1/24, f2 10.0.3.1/24 + 169.254.170.1/16, MTU 9000, all without carrier; controller 10.72.2.1, camera and
  laser don't answer (cell off?); cboost-dd-test up, 50051 closed. HMI container polymx-hmi running (Fast DDS).
- **Steps to a cycle on the cell** (2026-12-02; app 3d5ea49 committed the Python install): ours now: base 0.4.1 in the
  app (done, bc45d88); laser SDK in the app image (done, uncommitted: stage `laser-sdk`, SDK's aravis 0.8.35 lean + libmescan + pylinllt, +10 MB; release image only, the dev box has no SDK: a real scanner reports scanner_unavailable there; `PYTHONNOUSERSITE` dropped for now, add back when something breaks; its Dockerfile parts are marked "Laser scanner:" so it can still become its own service: for crash restarts `respawn` in the app launch is the cheap option, for C memory bugs the gain of a second container is the Fast DDS shared-memory path (maybe closable with a laser-only profile, unverified) and exploit containment); release environment (domain 219, localhost, Fast DDS profile, NPY/OPENBLAS, /runs);
  compose (init, SIGINT, grace, IPC/shm, cap_drop, /site = config/, /runs); handover launch line at low speed. Waiting on
  Jacob: pins branch + robot fix (EtherCAT client cb78db2: token or checkout); the planner's precomputed motions (new set), commissioned in the image,
  input-stacks.json; Fast DDS 2.14.7 rebuild or Zenoh (soak either way); AI image. Then site files from polymx-qc,
  lock/tag/release, host prep, EtherCAT server back (owner, image from 2324133), kit_check, slow first run. A first
  cycle with `inspection_enabled:=false` skips the AI, the laser and the HMI.
- **Handover doc from the app's author (2026-12-02):** https://claude.ai/artifact/A5g3KasYepzbwrFBaSMfoE ("PolyMX
  QC release handover"; read-only for us). It reviews PR #9 (our branch) as "right format, take the pins, versions and
  launch line from this page". It conflicts with our state as follows:
  - the stack environment needs `PYTHONNOUSERSITE=1`, which hides our uncommitted `pip install --user` in the app
    `Dockerfile`; that change is not committed (merge itself is 00da84b). Reworked (uncommitted, 2026-12-02): app
    `requirements-python.txt` (the kit's versions + pypylon 26.6), installed as root into `/usr/local` with
    `--no-deps --ignore-installed`; image 4.59 GB, simulated cycle passed with `PYTHONNOUSERSITE=1`;
  - base `cboost-ros2-jazzy:0.4.0` (local copy) still has rclpy 7.1.12 although 7.1.13 is in the apt repo since
    2026-11-05: probably a cached `apt upgrade` layer; rebuild with `--no-cache` to get the rclpy fix;
  - pins come by commit from app branch `feature/release-pins-20261202` (not pushed): HSE from
    `Cboostbv/nl-cboost-yaskawa-hse` d003f46, no `nl-polymx-ethercat` checkout (its `setup.py` breaks colcon),
    client cb78db28; robot pin moves to `feature/planner-package-modules-20261202` (planner wheel lacks
    `prepared_stack_geometry`);
  - laser-triangulation and pallet-cam with `--no-deps`, plus a 19-line constraints file;
  - the run: `route_mode:=prepared` with the planner's precomputed motions (new set, commissioned inside the release image), `/site`
    files, two containers (qc + ai, shared IPC), `ROS_DOMAIN_ID` 219 (ours 215), io_address 10.72.1.85:50051;
  - middleware: patch sources in app `middleware/fastdds/`, the built library only with the author; rclpy fix is in
    stock rclpy 7.1.13;
  - EtherCAT server on cboost-dd-test restart-looping since 10:16 UTC that day.
  - Fast DDS shared-memory fix (2026-12-02, user): upstream in Fast DDS 3.6.3, waiting on a backport. Jazzy's
    rmw_fastrtps 8.4.x needs it in a 2.14 release (`ros-jazzy-fastrtps`); then rebuild the base `--no-cache`, bump the
    app, and drop the patched-library route. Until then stock 2.14.7: slow first run and a soak.
  - Rev 12 (read 2026-12-02) adds: install the client from `requirements-ethercat.txt` (cb78db2, API 0.0.5) last with
    `--force-reinstall --no-deps` (needs a GitHub token in the image build: every repo but packml is private; never
    clone recursively, pallet-cam's submodules bring the EtherCAT checkout back); Fast DDS patch must be rebuilt for
    2.14.7 (base 0.4.1 has rclpy 7.1.13, verified); the image bakes in stack, pip packages, commissioned precomputed motions
    (commissioned after the final pip install, source root = the site-packages dir of `prepared_application.py`) and
    launch script, only `/site` and `/runs` mounted; compose: `init: true`, `stop_signal: SIGINT`, grace 45 s/30 s,
    ROS_HOME/ROS_LOG_DIR/XDG_CACHE_HOME under `/runs`; HMI is a third container via the HMI repo's
    `deployment/polymx/docker/compose.yaml`; the AI bring-up image can't be rebuilt from Git (intermediate images only
    on polymx-qc); `input-stacks.json` must be regenerated for the new precomputed motions (Jacob offers). Jacob hands over recipe folders,
    middleware binaries, pypylon wheel, environment.sh, cycle.sh, fastdds_startup_discovery.xml,
    commission-capsule.sh, tools/kit_check.py.
- **Decided 2026-12-02 (user): aqc-ai is a node in the app service** (same image and container; replaces the
  separate ai container of the handover and step 9's stopgap). Notes from before the decision: **aqc-ai as a ROS node in the release** (asked 2026-12-02; not in the plan yet, which still says "inference as an
  as-image service around `Dockerfile.serve`"). The AI repo already is a ROS package built by colcon-uv into its own
  venv (`install/polymx_aqc_ai/venv`), and its dev box builds it that way; Jacob's ai image (`docker/Dockerfile.gpu-ros`)
  doesn't: pip into `/opt/ai-venv`, colcon only for the interfaces and PackML. The app image builds only
  `polymx_aqc_ai_interfaces`. Proposed: the AI repo as its own service (Dockerfile + release override), a separate
  container. Open: PyPI colcon-uv (0.5.2 in the base) "ignores the dependency on the interfaces package" per the
  README, the repo ships a patched 0.5.1; private git sources (cbt2 0847f4b, inference 744b072, ethercat client
  648fa56) need a token or checkouts + `tools/checkouts.gitconfig`; pyproject lacks onnxruntime-gpu/CUDA, which the
  Dockerfile adds by hand; no `uv.lock`; model weights' location unknown (asked Jacob).
- **Later: the app's Python dependencies as one uv project** (asked 2026-12-02, deferred): a `pyproject.toml` in the app
  with the libraries as path dependencies, `uv.lock`, one `--system-site-packages` venv whose site-packages is on
  `PYTHONPATH` (ROS nodes run `/usr/bin/python3`), `uv sync --frozen` in the image and the dev box; replaces
  `requirements-python.txt`. Not one venv per library: they share processes (one numpy). Needs: laser-triangulation
  and pallet-cam to declare `opencv-python-headless` and drop open3d (else `override-dependencies`); a token or path
  source for the EtherCAT client; a fixed venv path for commissioning. Base 0.4.1 has uv 0.13.8 and colcon-uv 0.5.2.
  Offer `research:design` when picked up.
- Done 2026-11-11/12, steps 1-5: base image `cboost-ros2-jazzy:0.3.0` (`nl-cboost-docker-ros2` 5d36715: `cdr`
  pinned by commit `ROS_TOOLS_REF`, `~/.colcon` the user's); FlexCompose imports (de2c8e5); `templates/service/`
  (49a4d2d); `templates/integration/` imports its services and releases from a lock (8ad532a, `feat!`; e2e 47
  checks). Notes: round 8 in `machine-starter-template.md`, the *Decision* drafts of `machine-repo-layout.md` and
  `machine-release-programs.md` (F2 deferred), the vault's `CLAUDE.md` (Rust); confirmed by the user, L2 kept over L6, `tmp/machine-starter-services/`
  deleted (2026-11-12).
- **Service starter: the source check fails on message packages** (found 2026-11-16 in the PolyMX app; the user
  fixed it in the app only for now). rosidl installs code generated from `.msg`/`.srv`/`.action` into `/opt/app`:
  the C glue of the Python bindings (`site-packages/<pkg>/{msg,srv,action}/_*_s.c`, `_*_s.ep.rosidl_typesupport_*.c`)
  and Rust bindings (`share/<pkg>/rust/`, confirming design §12's Rust gap). The app's Dockerfile removes them in
  stage build; the starter needs the same, a `fix:` with an e2e fixture that has a message package.
- **Service starter: `bootstrap.sh` runs rosdep over all of `src/`** (found 2026-11-19 in the PolyMX integration
  box). The Dockerfile installs only for the service's packages and what they need (`--packages-up-to`), so a fresh
  dev box installs more than the image, and fails on keys the image never meets: `packml_plc` (unused by the app)
  exec-depends on `opcua-pip`, which rosdep refuses under PEP 668. The app's own box only works because `opcua` was
  installed there earlier. Proposed: the same `--packages-up-to` selection in `bootstrap.sh` (starter, then the app).
  Separate question: a pip key the service does need fails in both (rosdep wants `PIP_BREAK_SYSTEM_PACKAGES=1`).
- **Lock per service, and a build that never clones** (user's decisions 2026-11-19 and 2026-11-23; committed
  2026-11-24, 25b8cc7). `lock.repos` holds `<service>` and `<service>/deps/<repo>`, each service resolved
  from its own `dependencies.repos`; the machine-wide `override: true` is dropped. The service `Dockerfile` has two
  stages and copies the checkout with its `deps/` (no `resolve` stage, no SSH mount, no named build context);
  `.dockerignore` holds `**/.git`; the integration override is a stub (`services: {}`, the CLI demands the file).
  An image built outside a release needs `deps/` filled first (`cdr` on the PC, or `bootstrap.sh --update` in a
  host-src box); an as-image service's dependencies are cloned on the PC before the first `up`.
  Next steps, each its own commit:
  1. Done and committed 2026-11-24 (67adfdc): the `release:build` fragment drops `ssh: [default]` and `release.sh` its
     `SSH_AUTH_SOCK` guard (they belong together: BuildKit refuses `ssh: default` without an agent socket); the e2e
     runs with no agent; README and design §13; REQUIREMENTS.md V4 (confirmed by the user): `fact-ssh-access` became
     `fact-git-access`, `private-clones` covers a service's own box and any git credential.
  2. HTTPS URLs as the starters' standard (asked 2026-11-23: other developers and the original app repo use
     HTTPS, as do its pip `git+https://` requirements). First check in VS Code that an HTTPS clone works in the
     box through Dev Containers' credential sharing; SSH users map with `url."git@github.com:".insteadOf`. Until
     that check, `private-clones` (any git credential) is verified for SSH only; design §13 still says Dev
     Containers forwards the SSH agent.
     **Checked 2026-12-01: HTTPS works.** In the PolyMX integration box (`nl-polymx-automated-qc-app-1`, VS Code
     attached), with SSH disabled (`GIT_SSH_COMMAND=false`, no agent, no prompts), a private repo cloned over HTTPS
     through Dev Containers' forwarding helper. That helper reaches the host's `gh auth git-credential`, and it only
     works while a VS Code window is attached (a plain `docker exec` shell lacks `REMOTE_CONTAINERS_IPC`). Side
     effect: Dev Containers copies the host's `~/.gitconfig`, including its github.com-specific
     `!/usr/bin/gh auth git-credential` helper. The box has no `gh`, so each HTTPS fetch prints
     `/usr/bin/gh: not found` twice before the forwarding helper succeeds. This is harmless noise; fix it in the base
     image or the host config. PolyMX switched to HTTPS 2026-12-01 (app fc95747, integration 27ee59f, relocked with
     SSH disabled). The starters switched 2026-12-02, uncommitted: `templates/*/dependencies.repos`, the starters'
     READMEs (prerequisites) and devcontainer comments, the GitHub label in both diagrams, design §11 and §13 and a
     decision row (Git URLs), the e2e comment. REQUIREMENTS.md unchanged: `private-clones` and `fact-git-access`
     already name any git credential; a verification row is the user's.
  3. PolyMX. The app: done 2026-11-24, uncommitted (`Dockerfile` two stages with the pip wheel paths under
     `src/deps/`, `.dockerignore`, two comments); its image built from the checkout without an agent
     (`polymx-qc:test-noclone`, 3.8 GB, 15 packages, the four libraries import, no compiled source), with capped
     parallelism through a temporary base image (`polymx-capped-base:test`: `MAKEFLAGS=-j2`, colcon
     `parallel-workers: 2`; 5.5 min), as only 9 GB was free. Then the integration repo (`lock.sh`, `release.sh`, the
     stub override, re-lock): it needs the app's commit pushed first, because `lock.sh` clones from GitHub.
     Could, in the app: `.dockerignore` leaves out `deps/nl-cboost-yaskawa-hse/docs` (576 MB of manuals; the build
     context is 621 MB).
  Could: `lock.sh` warns when two services lock different commits of a repository they share. Could: the
  override optional for a template that only imports, so the stub file can go (small CLI change).
- PolyMX integration repo on the new starters (2026-11-26, uncommitted; the app's side is committed and pushed,
  b021f41): `lock.sh` and `release.sh` are the starter's, the override is the stub, `lock.repos` is the lock per
  service (the app at b021f41 and its 9 dependencies under `deps/`). Dry run from the lock, in
  `~/.cache/polymx-release-dryrun` (not the real `release.sh`, which needs a commit and a tag): checkout, generate,
  the image built without an agent and with capped parallelism (`cboost-c-nas:5100/polymx-qc:0.0.0-dryrun`, 5 min 23
  s), and the app's simulated stack cycle (`scripts/simulate_stack_cycle.py`, 2 plates, recipe sled) passed in a
  container started from the generated `compose.release.yaml` (73 s). Committed and tagged `v0.1.0-rc1` by the user
  2026-11-26. The first `./release.sh` (user, 2026-11-26 11:34) ran out of memory with 10 GB available: a `cc1plus`
  in the image build triggered the OOM killer, which killed VS Code; no bundle. Next: `./release.sh` again with
  about 17 GB free, or the parallelism cap below first; `make install` (the installed `flexcompose` predates
  bda5329 and still adds `target: release`, harmless for the app); a run on the machine; VS Code on Linux, then
  Windows.
- PolyMX repo renames (2026-12-01, done): GitHub renamed the app to `nl-polymx-aqc-application` and the integration
  repo to `nl-polymx-aqc`. Both app checkouts, their boxes' project names and the notes folder follow; `cdr` is on
  the host (`uv tool install`); relocked (27ee59f). The integration repo's local folder still has the old name
  (renaming it gives its box a new project and an empty workspace volume). The lock changed after `v0.1.0-rc1`, so
  the next release needs a new tag.
- **PolyMX: what a real cycle on the cell still needs** (read from the app's docs and launch files 2026-11-26,
  rechecked 2026-12-02, nothing tried on hardware; the release-check hook was dropped by the user 2026-12-02: not
  needed now). Steps 1 and 3 done 2026-12-02 (uncommitted, integration repo `flexcompose.release.yaml`): the
  30 Sep cell values, gates open, `motion_speed_limit_vj_pct:=1`, release gap default 3 mm, `ROS_DOMAIN_ID=215`,
  `restart: "no"` (user's answers). Calibration mode runs from the same image with `docker compose run`; it needs
  `kit_dir` on a volume (step 2). Step 2 done 2026-12-02 in the app repo (uncommitted; integration override
  committed as 4369fd5): the Dockerfile makes `~/.local/state` as cboost-user, the app's `flexcompose.release.yaml`
  mounts the named volume `polymx-state` there. Without the mkdir a volume at a path missing from the image is
  root-owned and unwritable (tried). Then: push, `./lock.sh` in the integration repo, commit, tag, release.
  Communicated cell-run branches (2026-12-02, user; list in the session, scratch clones in ~/.cache/polymx-branches):
  app feature/cell-run-fixes-20261202 (40e3755), robot, yaskawa-ros2 driver, yaskawa_hse_driver fork (same pip
  package as nl-cboost-yaskawa-hse), pallet-cam (ROS pkgs the app depends on), laser-triangulation (Python lib the
  app imports, pmx_laser_trian), aqc-ai (app needs polymx_aqc_ai_interfaces), state manager, orchestrator-ros2, HMI.
  Decided: the user merges the cell-run branch into feat/flexcompose-integration (only dependencies.repos conflicts);
  then I resolve deps + Dockerfile (laser wheel, hse fork path); then the HMI as a service of the machine (its
  deployment/polymx/docker/Dockerfile builds on BASE_IMAGE = the cell runtime image and needs frontend/dist built
  first; message packages could come from the app image's /opt/app instead of a /kit mount). All the override's
  launch arguments still exist on the cell-run branch (checked). The lock edc943a is superseded by the merge.
  Merge resolved 2026-12-02 (uncommitted in the app): dependencies.repos with the communicated branches; Dockerfile
  and bootstrap.sh install laser-triangulation, pallet-cam's root library, the HSE fork and the robot repo's
  `source/prepared_planner` (polymx_planner, prepared_*; tesseract-robotics, numpy==2.5.4) with pip `--user` as
  cboost-user (root pip can't remove Ubuntu's psutil/numpy). Test image 5.9 GB; simulated stack cycle passed (74 s).
  Open: the app's BUILD_AND_RUN.md "Five Python dependencies" table lacks pmx_pallet_cam and the planner; the
  Dockerfile is in its own build context (COPY . src), so any Dockerfile change rebuilds the build stage (11 min).
  Steps, 2026-12-02: (1) the cell's launch command (user has it) into the integration override's
  `command:`, per-cell files (`input_stacks_file`, `destinations_file`, `kit_dir`, `planner_model_file`) into
  `config/`; (2) a volume for `~/.local/state/polymx/`; (3) `restart: "no"` for PolyMX (`start-on-boot-choice`
  says polymx must not start unattended; the app template has `restart: always`); (4) stage the validated
  middleware in the app's Dockerfile and run through `with-validated-runtime.sh` (needs the validated
  `libfastrtps.so.2.14.6`, not in the repo); (5) the server on cboost-dd-test must match the locked client
  (faf82d9); the app's deployment doc wants the server on the same host (ML-52, lease 200 ms); (6) the IPC: Docker,
  NVIDIA toolkit, DISPLAY/Xauthority for rviz, disk; (7) tag, `release.sh`, copy, `update.sh`, the cell checklist
  of the app's BUILD_AND_RUN.md. The release runs `polymx_stack.launch.py` without arguments: real arm at
  `controller_ip` 127.0.0.1, gates closed, so the cell's values belong in the machine's override (`command:`). The
  EtherCAT server: for now it runs on a separate machine, `cboost-dd-test:50051` (user, 2026-11-26), so the app
  gets `io_address:=cboost-dd-test:50051` and the machine needs no server service yet. If it becomes one: a
  release-only service in the app's `flexcompose.release.yaml`, built from `deps/nl-polymx-ethercat`
  (`docker/server/Dockerfile`, no stage `release`; `privileged`, host network). Its TOML configuration could then
  live in the integration repo (asked 2026-11-26): a `config/` folder that `release.sh` copies into the bundle and
  the machine's override mounts; the server's `--check-config` guards a config that doesn't fit the server version;
  dev boxes can't get machine files through the template today.
  Spike 2026-11-26, in `~/.cache/polymx-config-spike` (no repo changed): a machine override with a service
  `ethercat` (build context `nl-polymx-automated-qc-application/deps/nl-polymx-ethercat`, mount
  `./config/ethercat:/app/config:ro`) and `io_address:=...` in the app's `command:`. The server image built from
  the lock through `compose.release-build.yaml` (1.5 min; needs the fragment without `target: release`, which is
  uncommitted in the FlexCompose checkout). The mount path stays relative to the bundle folder; the server reads
  the mount, not the copy its Dockerfile bakes in; `--check-config` through `docker compose run` works in the
  bundle. Config and server must come from one commit: the dev checkout's files (2a24002) were refused by the
  locked server (faf82d9, four pallet inputs newer), and the locked files by the image 0.0.5 of 11 Nov. To build:
  `release.sh` copies `config/` to the locked checkout and the bundle, lists every file in `SHA256SUMS` (`find`,
  not a fixed list), and runs the check before `docker save`. Open: who owns `axis.toml` and `light-lift.toml`
  (measured on the machine; an edit there breaks the bundle's checksums), and the image name (0.0.5 is a local
  tag that two different builds carry).
  Configuration files (decided 2026-12-02, user: simpler than a shared folder; all files the same, edited per
  release, a colored warning): uncommitted step in the integration starter. The bundle carries `config/`, the
  services mount `./config/...` from the release folder, `SHA256SUMS` covers every file; `update.sh` skips the
  config lines, `start.sh` warns per edited file from `SHA256SUMS`. An edit stays in its release (also on a
  rollback); a new release brings its own files. Next for PolyMX: `config/ethercat/` in the integration repo once
  the server is a service of this machine; `--check-config` before `docker save` is still open.
  Server as a dependency of the app, config in the integration repo (asked 2026-12-02, generate tried in
  `~/.cache/polymx-config-spike/tree2`): the app's `flexcompose.release.yaml` declares a release-only service
  `ethercat` with `build.context: ./deps/nl-polymx-ethercat` (rebased to `./nl-polymx-aqc-application/deps/...`);
  the integration override adds `command:` (interface) and `./config/ethercat:/app/config:ro` (not rebased, so the
  bundle's folder). No FlexCompose change needed. The app repo is now `nl-polymx-aqc-application`, cloned over
  HTTPS (integration repo 1f5292a, 27ee59f).
  Config in the dev boxes (asked 2026-12-02): the integration template can't change an imported service (generate
  refuses a service named in both). Works without FlexCompose (tried in tree2 with `docker compose config`): a
  committed plain `compose.devbox.yaml` in the integration repo adds `./config:...` to `app`, and
  `.devcontainer/app/devcontainer.json` lists both files in `dockerComposeFile`; relative paths resolve against the
  first file's folder, the repo root. Cost: unchecked by FlexCompose, and the CLI `up` needs `-f` twice. Proper
  form, if more machines need it: a `flexcompose.devbox.yaml` override for the devbox targets, as for releases.
  The integration repo is committed (556660f, 5ebe03e `chore: lock 0.1.0-rc1`) and `release-v0.1.0-rc1/` exists.
  `target: release` removed from the `release:build` fragment 2026-11-26 (committed, bda5329). `build: .` now gets `BASE_IMAGE` in the long syntax (it was refused before).
  `BASE_IMAGE` injection, the other half of F2, stays.
  The validated middleware (patched Fast DDS, rclpy backport, `scripts/with-validated-runtime.sh`) is not in the
  image. The ledger, datastore and captures are in `~/.local/state/polymx/` in the container: no volume, lost at
  every update. The detectors are not wired into the recipe (the app's OI-A-010, OI-A-011). Unverified: the rviz
  panels on the IPC's display, the GPU, `restart: always` against no unattended restart.
- **Service starter: `colcon build` has no parallelism cap** (found 2026-11-18). It runs as many packages and
  compilers as there are cores; `packml_ros` takes about 1.2 GB per compiler. In the PolyMX dev box that ran the PC out
  of memory and took the desktop with it; the image build failed in a 10 GB builder and passed with 17 GB free
  (2026-11-19, 2 min 23 s). Proposed: build args with low defaults for `--parallel-workers` and `MAKEFLAGS` in the
  starter's Dockerfile (a `fix:` with the e2e), then the app's copy; a note for the dev box build.
- PolyMX app's release image built alone, 2026-11-19: `polymx-qc:test` (3.8 GB) passes every stage, the source check
  included; `hse` and the three other libraries import, `State.COMPLETED` exists.
- PolyMX app, temporary (step 6): rosdep skips `python3-yaskawa-hse-driver` (the `hse` library, not on PyPI; since
  2026-11-18 `Cboostbv/nl-cboost-yaskawa-hse` is in `dependencies.repos` and installed by pip like the other three)
  and `ament_python` (`nl-cboost-machine-state-manager` lists it as a dependency;
  it belongs in `<build_type>`); the middleware (patched Fast DDS, rclpy backport) is not staged in the image.
  Inference runs inside the app for now (user, 2026-11-12).
- **`nl-polymx-aqc-ai` (the AI node, built by colcon-uv) in the app** (asked 2026-11-16, nothing built or changed).
  Windows users use the cboost dev box, so no native Windows build is needed (user, 2026-11-16): plain colcon-uv
  0.5.2 from PyPI can replace the repo's patched copy in `tools/colcon-uv` (the patch is Windows paths plus a
  dependency-order fix that the app doesn't need). Read from source, not run:
  - Dev box: `uv` 0.13.8 and `colcon-uv` 0.5.2 are in the base image's Dockerfile (2026-11-16, built and tried
    locally with a toy package; no image released yet). Its three private git dependencies are HTTPS URLs in
    `pyproject.toml`, while the boxes have only the SSH agent.
  - Release image, three blockers: those git dependencies can't be fetched in stage build; colcon-uv installs the
    package editable, so the venv points at source the release stage doesn't copy; the source check fails on the
    `.h`/`.c` files of the wheels in the venv.
  - Open: its pins (cbt2, inference, ethercat-client `9194de7` vs the app's `c966d7e`) are outside `cdr` and the
    lock; Vimba X in the image, and the camera from a dev box on a Windows host, not checked.
  - colcon-uv suits nodes, not the app's three pip libraries (each package gets its own venv, nothing can import it).
- The ros-tools pin is a commit; a tag in `nl-cboost-ros-tools` (e.g. `v0.1.0`) could replace it in one `ARG` line.

## Release targets: open points

Release targets and both starters are done (design §13). The prototype's documents are in git history: `git show
88758e0:prototypes/release/<file>` (`release-target.md`: constraints, questions and decisions, C/A/P/D/Q codes;
`release-options.md`: the four layouts compared; `concept-1/`: the polymx reference). The machine starter's history:
`machine-starter-template.md` and `tmp/machine-starter/` (the plan of 2026-11-02, replaced).

- **Parked (user, 2026-11-10): Windows speed and `devbox:volume`**, until the dev box and release process works as
  a whole. Decided: recommend keeping the checkout in the WSL filesystem with `devbox:host-src` (untested; which
  GUI/GPU fragments fit a box started from WSL is unknown); for Docker Desktop users who want `devbox:volume`, seed
  the box's empty `src/` from a read-only mount of the host checkout. An inline `post_start` hook for that was tried
  (it worked in a spike) and reverted: the user prefers the repo's `bootstrap.sh` to do the clone, with FlexCompose
  adding only the mount. Since 2026-11-12 the starters offer `devbox:volume` with a manual clone into the empty
  `src/`; the seeding stays parked.
- **Slow first build of a new dev box** (asked 2026-11-16; `research:design` offered, user: later). Slow per the
  user: both rosdep/apt and compiling the repos of `dependencies.repos`; both `devbox:host-src` and `devbox:volume`
  are in use; idea: a PC that builds nightly. Not measured, and no requirement covers it yet (REQUIREMENTS.md
  first). Options looked at:
  1. *Prebuilt underlay* (fits both answers best): a nightly image per service with the rosdep installs and the
     dependencies built in; the box builds only its own repo, `deps/` is cloned only to edit one. Open: the image
     must match the pins; `image:` is also the release's `BASE_IMAGE` (set it explicitly in the release override).
     Also open (2026-11-16): a moving `:nightly` tag or dated tags; editing one dependency shadows it under
     prebuilt packages built against the old one;
     `bootstrap.sh` must source the underlay before rosdep; the nightly PC's SSH key; registry clean-up.
  2. *Shared compiler cache* (ccache/sccache, remote storage on the NAS): works for both types and existing boxes,
     C/C++ compiling only, not apt. Neither tool is in base 0.3.0.
  3. *Seeded volume* (an image with a built `~/workspaces` fills a new, empty volume): `devbox:volume` only. With
     `devbox:host-src` the host checkout's file times make make/ninja rebuild everything, or skip changed files.
- **Deferred from the plan**: `generate --image <service>` (a per-developer choice between source and image);
  FlexCompose passing `build:` on as written (F2); a warning when an importing template has a workspace service of
  its own; keeping copied starter files in sync (a template tool, with the second machine).
- **Loosen the SSH agent requirement** (asked 2026-11-16; parked by the user until after step 6). The user's
  reasons: CI or headless builds, Windows developers, HTTPS or token access, and fewer hard requirements in general.
  Findings: the agent is demanded where it isn't used. `release.sh`'s `SSH_AUTH_SOCK` guard: the only clone is
  `vcs import` on the host, any git credential works, and the guard would refuse the Windows OpenSSH agent pipe
  (N14: `SSH_AUTH_SOCK` unset). The `release:build` fragment's `ssh: [default]`: with the starters the locked tree
  replaces stage `resolve`, so no build clones (the e2e runs with an empty agent); PolyMX's old layout still needs
  it until step 6. The one real use is the service Dockerfile's `RUN --mount=type=ssh cdr` (built alone, or as an
  image in a dev box). `git@github.com:` URLs in `dependencies.repos` fix the protocol, not the agent. Options, not
  decided:
  1. Drop the guard and the injected `ssh:` (a service that clones in its build writes `ssh:` itself; part of F2
     above); reword `fact-ssh-access` to "git on the developer's PC can read the private repos". Breaking output.
  2. Resolve on the host for the standalone build too (`--build-context workspace=...`): no credentials in any
     build; weakens `service-alone`, needs `cdr` on the host.
  3. Document `docker build --ssh default=<key file>`: no agent, only keys without a passphrase.
  4. Document `git config url."https://github.com/".insteadOf "git@github.com:"` for HTTPS or token users (host
     clones and the dev box; untested whether Dev Containers forwards the credential helper).
  5. A token secret mount next to the SSH mount in the service Dockerfile, when CI needs the in-build clone.
  Suggested: 1 first, then `research:design` for 2-5 with CI as the deciding case.
  **2026-11-23:** the user chose option 2 after a search for a simpler design (the lock per service put `deps/`
  inside each build context, so no `--build-context` is needed): done in the starters, see *Lock per service, and a
  build that never clones* above, whose next steps are option 1 and the HTTPS standard (option 4 reversed).
  Other branches of that search, not taken: a lock in each service repo; the release writing the lock; submodules;
  Compose `include:`; published service images; dev boxes only per service repo (would relax M1).
- **Machines may pull** (REQUIREMENTS.md `release-offline`, `release-registry-pull`): the release file sets
  `pull_policy: never`, which fits today: pulling from an online registry is a Won't. Waits for a request for an
  online update process; then update §13, the `release` target and the README. Until then only §13's wording is
  too strict: it says the machine *has* no registry access, where `release-offline` says it *can* run without one.
- **Bundle without the base layers** (asked 2026-11-16, no decision): `docker load` skips layers the machine has,
  so `release.sh` can drop the base image's blobs from `images.tar` and ship the base once. Tried by hand on Docker
  29.9.3 with the classic image store (btrfs); not tried on the containerd image store or with the base missing.
  Open: the machines' image store, how a new machine or a base bump gets the base, an e2e test to guard it.
- **Polymx Python dependencies**: proposal in `python-dependencies.md` (pip convention now, a private
  package index later). Waits for the colleague reorganising the branches and dependencies. The plan's step 6
  puts a temporary pip step in the app's own `Dockerfile` and `bootstrap.sh` until they are ROS packages (user,
  2026-10-29; the app's repo since 2026-11-10).
- **Polymx fit** (`release-target.md` D1-D13): the release build stops at rosdep (2026-10-22, base 0.2.0):
  `yaskawa_hse_ros` needs `python3-yaskawa-hse-driver` (no rosdep key; see the Python dependencies item) and
  `nl_cboost_machine_state_manager` lists `ament_python` as a dependency (not a key; it belongs in `<build_type>`).
  Open Q17-Q21; try the reference Dockerfile on polymx itself (its
  `stage-runtime.py` scripts, wrapper and artifact).
- **Check in VS Code on Windows.** Linux passed 2026-10-21 on a fresh checkout of the polymx branch
  `feat/flexcompose-integration`: *Reopen in Container*, the
  agent in `postAttachCommand`, six private clones, identity, no *dubious ownership*, clean line endings, push from
  the box, a failing hook (rosdep) shown clearly with the box still usable, and a reopen that skips existing
  checkouts. Windows: the same list, plus line endings on a Windows checkout and the hook's `chown`.
  Open: would `postStartCommand` get the agent too (untested, not needed now).
- **Machine start on boot**: relies on `restart: always` + Docker enabled on boot; not tested with a real reboot. Polymx
  wants `restart: "no"` (D10): then nothing starts on boot; a systemd unit would decouple the two (design §12). Also:
  old release folders keep their `images.tar` (disk), and `keep=3` is fixed in `update.sh`.
- **Revisit (user, "for now" in design §12)**: the override as plain Compose (`name:` and `flexcompose_options`
  refused, no test on purpose; may it switch features?); `--project` always gets `-build`/`-release`; the build
  settings go to every service with `build:`, also a template sidecar.
- **Release settings for production** (health checks, limits, `restart:`, a `.env` per machine): decide with the first
  real release (polymx, or `example/docker-compose-base.yaml`).
- **Dev box starter's personal bootstrap**: still in `postCreateCommand` (once per container); move it to
  `postAttachCommand`, as in the integration starter? Low urgency.
- **Rust in a release** (design §12 known gaps): `colcon-ros-cargo` may install crate sources into
  `share/<pkg>/rust/`, which trips the source check; then remove it in the build stage. When a machine first uses Rust.
- **Prebuilt images in a release**: `release.sh` builds but never pulls, so `docker save` fails on a service without
  `build:` (e.g. `image: postgres:16`) whose image isn't on the PC yet. Fails loudly; fix it only when it happens.

## Base image (`nl-cboost-docker-ros2`)

- **Split into a `devbox` and a `runtime` image** (discussed 2026-10-22). Today the release stage is `FROM` the dev box
  image, so every release image carries 3.58 GB (2.71 GB of it the install layer: rviz2, ros-gz, rqt, build tools).
  Plan: one Dockerfile with two targets, built and tagged together (`runtime`: `ros:jazzy-ros-core`, user, entrypoint,
  rmw-zenoh, mqtt-client; `devbox`: today's image). FlexCompose needs no CLI change: the starter's Dockerfile gets
  `FROM ${RELEASE_BASE_IMAGE} AS release`, set as `build.args` in `flexcompose.release.yaml`; the build stage keeps
  the dev box image (same toolchain). Update design §13. Up: much smaller `images.tar` and machine disk, nothing
  dev-only on the machine. Down: two images to keep in step (same build, same tag, or ABI drift); machines with GUI
  tools on the machine must add them; undeclared runtime dependencies fail on the machine (see the release checks below,
  do those first).
- **Release checks before shipping** (worth it with or without the split: hand-installed packages in a dev box
  never reach the release image either). Each its own step in the integration starter, design §13, and
  `tests/e2e.sh` with a deliberately missing dependency:
  1. Release stage: `ldd` over every ELF file in `/opt/app`, fail on `not found` (like the source check).
  2. `release.sh` smoke test: start the release services briefly; fail if a container exits (optionally check
     `ros2 node list`). Catches plugins loaded by name, missing launch/config files.
  3. Nice to have: import every Python package under `/opt/app`, fail on `ImportError`.
  4. Team decision: a test bench that runs the real bundle (`images.tar` + `.env`) before driving to the customer.
- **Decided for the next tag** (2026-10-22): tag `0.2.0`, a clean start (`0.1.0` stays in the registry, without a git
  tag); registry `cboost-c-nas:5100` (`:5180` also runs the registry UI and breaks more easily).

## Make a CI pipeline to create a release binary and installer
Done and tested with `v1.1.0`: `.github/workflows/release.yml` (on a `v*` tag: test, build with the version stamped,
release with one zip per OS: `flexcompose(.exe)` + `install.sh/.cmd` from `flexcompose-cli/install/`; release notes
from `cliff.toml` via git-cliff, plus the annotated tag's message). Left:
- **Move the release to cargo-dist, with a static `-musl` Linux binary** (user, 2026-11-03; next commit after the
  Rust migration). Wanted from dist: its generated workflow, its shell/PowerShell installers, checksums and
  attestations. Decided: dist's installers replace `install/install.sh`/`.cmd` (drop them); the version is bumped in
  `Cargo.toml` before tagging, so `FLEXCOMPOSE_VERSION` stamping goes; release notes stay git-cliff. Keep the
  fmt/clippy/test/deny checks. A plain `x86_64-unknown-linux-musl` build works without musl-gcc (checked
  2026-11-03: static-pie, 2.2 MB). Update design §8, README install and `release-*` docs to match. Makes the
  `install.cmd`/SmartScreen item below moot.
- Test the Windows zip's `install.cmd` from a release (the Linux `install.sh` from `v1.1.0` works); also whether a
  double-clicked `.cmd` from a downloaded zip gets a SmartScreen prompt.
- The template folders should not be included in the flexcompose changelog, as they do not affect the CLI functionality.

## Gaps that can cost work (§12 known gaps)

- **Shared `./workspaces`, unwarned**: two outputs in one folder (another `--output`) for two `devbox:host` projects
  share it. Warn as `sharedHostFolderWarning` does for one output.
- **Run as `cboost-user`, follow-ups** (fragments and docs committed):
  - Windows (Docker Desktop) not tested: does the hook's `chown` succeed on a Windows bind mount?
- test that all workflows don't overwrite existing workspace volumes

## Gaps that fail at `up` (§12 known gaps)

- **Duplicate template mount** stays twice in the output; Docker refuses it. Dedupe or reject at generate.
- **`devbox:host` + a service mounting `source_workspace`**: nobody declares the volume. Reject at generate.

## Adoption

- **polymx migration** (§11): `nl-polymx-robot` boxes, planned recreate, keep service name `yaskawa`.
- **`enable_gpu` inside WSL** (§12): WSL has `/dev/dxg`, not `/dev/dri`; needs a WSL variant.

## Roadmap (§11)

- **`check` command**: read-only; would `regenerate` change the output (recreate the box)? Where is the workspace?
- **`enable_bootstrap`**: Compose `post_start` runs `bootstrap.sh`, so a plain `up` restores installs. Can't clone
  private repos (no SSH agent outside VS Code), so not for the integration repo's `src/bootstrap.sh` (0b).

## Later / when needed (§12)

- **Reorder the README for readability** (asked 2026-10-22). Today: Install, Quickstart, CLI reference, Template
  format, Targets and features, Releases (~110 lines), Keeping your work safe, Examples, Development, Moving a running
  box. Starting points: the user section *Moving a running box* comes after the contributor section *Development*;
  *Keeping your work safe* (dev boxes) sits after the long *Releases*; the history line now ends *Development*.
  Keep the template READMEs' copies of the diagrams in step.
- **Other images**: workspace path is fixed at `/home/cboost-user/workspaces`; make it per image when needed.
- **Wording**: starter `devcontainer.json` (and README targets table) say "Docker data reset"; the tool says
  "Docker Desktop reset". Pick one.
