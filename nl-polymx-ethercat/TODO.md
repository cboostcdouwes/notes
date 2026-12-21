# TODO

## Generic / PolyMX split (`generic-polymx-split.md`)

- [ ] Parked 2026-12-15: simulation beyond the devices (plant, physics, Gazebo with the robot) is a future
      extension point; other designs must not rule it out. State and spike are in the split proposal's open
      question 14; spike in `~/Cboost/PolyMX-QC/nl-polymx-gazebo-spike/`. Not applied: Q14's lockstep bullet
      claims "makes runs repeatable", which holds only below the port; a client in another process also needs the
      simulation's clock
- [x] Review the *IO-Link sensors* section of the split proposal (added 2026-11-12 without a design run; Q9: a named
      `[sensor.<name>]` entry with master, port and model). Later expansion noted there, not designed: IO-Link
      devices with several values or outputs, and other terminals with devices behind them (serial, CAN).
      Settled 2026-12-17 (the user): an IO-Link sensor's driver runs in the realtime part, inside the
      EL6224 device, as `function-blocks.draft/` has it
- [ ] ECOMODUL runs with `0x6007 = 0`: check on the rig what its outputs do when the server is killed. Applies to
      today's server too, so not tied to the redesign
- [x] Prototype of the split proposal in `~/Cboost/nl-cboost-ethercat-lib` (2026-11-18): port, realtime part,
      gRPC part, server binary, demo machine; 68 tests. Summary in the proposal's *Prototype (2026-11-18)*

- [x] Ring loopback spike (`old/ring-loopback.spike/`, 2026-12-16): output 4 of the EL2008 at ring index 5 wired to
      input 4 of the EL1008 at ring index 2 (terminal labels, from 1). Written, its tests pass, built as a static
      binary, copied to `polymx-qc:~/ethercat-split-spikes/` (2026-12-16, over the user's open connection). Run once
      there 2026-12-16 with the safety tripped (server stopped for it and started again): `RESULTS.md`. Run again
      2026-12-17 by the user with `--priority 80` (same file). Open: the 3 ms between falling and rising edges;
      what sets `rx-usecs 0` on the rig's `igb` card and why it was not set after the boot of 2026-12-17: with
      the default `rx-usecs 3` every exchange takes about 230 µs longer (`RESULTS.md`), and the setting made by
      hand that day is gone at the next reboot; shorter periods.

- [ ] Design document `server-architecture.md` (started 2026-12-16; cut down to what is settled the same day,
      written for readers of 0.0.5): every `TODO:` heading in it is a part still to settle. The working text of
      those parts and the list *Open points* are in `server-architecture.unsettled.md`. Diagrams:
      `server-overview.puml`, `server-cycle.dot`, `server-write.puml`.
- [ ] Bus recorder (`function-blocks.draft/crates/ethercat-bus-recorder/`, started 2026-12-16): a one-time check
      of the simulated devices against the real ring's start-up; a tool beside the server. Built and checked
      on the simulated ring 2026-12-16 (`device-support-growth.rounds.md`, *Bus recorder built*). Open before
      a rig run: whether a PRE-OP recording should run up to SAFE-OP; the start-up
      writes it makes on the real ring. A run on the rig is the user's to approve. **Postponed** by the user
      2026-12-16.
- [x] Notes of the split design sorted (2026-12-16): superseded proposals, review sheets, diagrams, spikes and
      earlier trials are in `old/` (`old/README.md`). `composition-layer.md` was not edited and still names
      four of the moved files by their old path. Not judged and left in place: `layered-refactor.md`,
      `library-replacement.md`, `beckhoff-catalogue-coverage.md`, and the notes of other topics.
- [ ] Function blocks draft (`function-blocks.draft/`, started 2026-12-16): the redraft with rules replaced by
      `on_cycle`, `on_command`, virtual signals and async sequences, and the configuration built in code with the
      machine file read by a utility crate. Brief in `BRIEF.md`, result in `REPORT.md`: built, tests pass. Profile files
      replaced by code in the drivers on 2026-12-17 (the user's decision); the device crates need `serde` with
      the `machine-file` feature only.
      The iX7NH's limit switches and encoder output are keys of its table, and an axis whose travel is not
      stated has none; the axis length is the machine's, not the iX7NH driver's (the user's decisions of
      2026-12-17).
      Behind the decisions of 2026-12-16 (`server-architecture.md`): a function block can do anything, but the
      draft's `Io` only stops an axis and has no `set` for one; a virtual signal holds a value of any kind, the
      draft's hold a bool; "guard" as the name of a function block that rejects commands is used nowhere in it.
      Done in the draft 2026-12-17: no "overridden" outcome; an axis's travel limits in the description;
      supervision as a function block with a guard (`crates/polymx-machine/tests/machine.rs`).
      Generic limits (2026-12-17): built for analog counts and for an axis's position, speed and acceleration
      (iX7NH and ECOMODUL). Not built: a sensor's measuring range, limits of a numeric virtual signal.
      Conversions (2026-12-17): built. `config.convert`, `Inverted`, `Linear`; the iX7NH and the Beckhoff
      drivers work in device values. Limits stated by the machine (`config.limit`) reach the drivers through
      the conversion; built for the iX7NH and the ECOMODUL. The analog input kind is in the port and the
      realtime part, without a terminal driver. Not built: a conversion for an analog signal or a
      measurement; the light lift's own conversion.
      Any kind of axis (2026-12-17): built, not reviewed: a move by a distance, a ratio in `Linear`, the
      axis mode (`config.mode`, endless with a turn and a direction; the iX7NH wraps in the drive, the
      ECOMODUL keeps counting); tested on both simulated drives. Not built: an axis without end on a drive
      that keeps counting, a direction per command, turning at a speed.
      Machine-specific code out of the drivers (the user, 2026-12-17): highest speed and acceleration are
      limits the machine states; iX7NH homing methods, travel below zero, timeouts as times. To do on the rig: one start with the iX7NH,
      to read from the log which start-up object the drive refuses.
      Queue sizes calculated from `max_unprocessed_periods` (the user, 2026-12-17); what the error of a full
      queue is beyond `Full` and the drop count is open.
      IO-Link (the user, 2026-12-17): `IoLinkSensor` lives in `crates/ethercat-devices-iolink/` with the
      Smart Sensor Profile's process data layouts; the EL6224 is behind the Beckhoff crate's `iolink`
      feature. Built, not reviewed: several signals per device, control signals as outputs, the ILR1040
      in the IO-Link crate, a measurement as a floating point number, the profile's floating point
      layouts, a sensor model per port, quality as a signal of its own (the user, 2026-12-18), a
      number's change as an event, SDO access for a driver while the cycle runs (no driver uses it
      yet). Not built: an IO-Link device's parameters (ADS over EtherCAT only; not implemented for now,
      the user, 2026-12-18) and its events. To do on the rig: read one message of the EL6224's diagnosis
      history (0x10F3) after an IO-Link event, to see its length and where the event code sits.
      An axis's kept reference is stated by the machine (the user, 2026-12-18; built, not reviewed:
      `Config::capabilities`, `Device::stated`); open: whether the axis mode belongs in the
      capabilities; see *Axis commands on both drives* in the unsettled file.
      Axis commands (the user, 2026-12-17; built 2026-12-18, not reviewed): both drivers do or reject
      every command of the port; the ECOMODUL takes a speed per move, follows a speed and a torque,
      holds and resumes; the iX7NH takes enable and disable. To do on the bench unit: the ECOMODUL's new
      process data mapping and its modes 3 and 4, which have run on the simulated drive only.
      The axis interface is opaque (the user, 2026-12-21): two drives with the same capabilities swap in
      place, drivers implement as much of the interface as they can. Not done: the differences between
      the two drivers through the interface, listed under point 15 of the unsettled file.
      Feedback loops (2026-12-17): built, not reviewed: a function block commands an axis, a virtual signal
      holds a number, an axis follows a speed or a torque. Open
      points in `server-architecture.unsettled.md`, point 15.
      Before its real bus meets the rig: the working-counter check, a `TODO` in
      `crates/ethercat-realtime/src/ethercrab_bus.rs`.
- [ ] **Postponed** (the user, 2026-12-17): a calibration curve, until a machine needs it. Possible as a
      conversion of an analog signal; 0.0.5's is `server/lib/src/curve.rs`.
      Simulated ring only. Related: `old/async-sequence.spike/` (an async function polled once per cycle).
- [ ] End-to-end latency test for a client (the user's pick, 2026-12-16): a client writes the looped output and
      watches the looped input over gRPC, so the write, its outcome and the change event are all in the path.
      Nothing written. Needs a gRPC front end on the new design (none in `function-blocks.draft/`); a baseline on
      0.0.5 needs only names for the two loop channels in a bench machine file. Demonstrations proposed beside it,
      not written either: a running light over the lamps, and a delayed reaction to a passing object.
- [x] `polymx-qc` temporary state, second time (2026-12-17, at the user's instruction, for a loopback run
      without `--priority`): the container `polymx-ethercat-server` had restart policy `always` and was
      stopped. Undone 10:09 the same day at the user's instruction: policy `unless-stopped`, container
      started, bus in OP.
- [x] `polymx-qc` temporary state (2026-12-17, at the user's instruction): the container
      `polymx-ethercat-server` was stopped with restart policy `always` for the spike runs. Undone the same
      day at the user's instruction: policy back to `unless-stopped`, container started, ring in OP.
- [ ] Demonstrations on the rig with the draft (the user's direction, 2026-12-16; the 0.0.5 system is not
      edited). Built 2026-12-16, simulated ring only: `Config::allow_undeclared_devices` (ring devices nothing
      declares stay in PRE-OP) with the machine file's key of the same name; `crates/polymx-demos/` with its
      own machine file, the sorter and the comet as function blocks, one binary each and a console in place of
      a front end; static binaries build. Its `README.md` has the steps for the rig. Open: a first run on the
      rig, which is the user's to do or approve (it is also the first run of the draft's real bus); whether
      the lamps take the comet's switching; the port's description does not show the devices left in PRE-OP
      (the start logs them); `server-architecture.unsettled.md` still calls the flag not designed.

- [ ] Capability launcher for development PCs (`capability-launcher.draft/`, the user's direction 2026-12-17):
      `ethercat-launch <program>` starts a program with the raw-socket, scheduling and memory-lock
      capabilities, so a fresh build runs on the bench bus without `sudo`. Built, its tests pass, the file
      capabilities checked in a container (its `README.md`). Installed on this PC by the user 2026-12-17
      (`/usr/local/bin`, group `cboost`); through it the draft's real bus opened its raw socket on `enp66s0`,
      which it is refused without, and `blinker` ran on the bench under `SCHED_FIFO` 80. Open: the user decides
      whether it goes into the repository.

- [ ] Bench on this PC: a coupler only, on `enp66s0` (2026-12-17). For it `crates/polymx-demos/` of the draft
      has `config/bench.toml` and the binary `blinker` (virtual signals only); tests pass, runs on the
      simulated ring. Run on the bench 2026-12-17 through `ethercat-launch` with `--priority 80`, the first run
      of the draft's real bus on hardware: started in under half a second, 9268 cycles of 1 ms, no failed
      exchange, no overrun, `Lamp` changed every 500 cycles. The ring has no process data, so each cycle's
      frame carried only EtherCrab's read of the coupler's state. Shorter periods tried the same
      day, with the card's coalescing on and off (`crates/polymx-demos/RESULTS.md`): a cycle takes about
      32 µs and the mean holds down to 40 µs, but single cycles start up to 3 ms late at every period, so
      periods are skipped now and then at any period tried for 20 s. Open: where the late starts come from
      (PC not tuned: no isolated core, governor `powersave`; the draft's TX/RX thread is not realtime, three
      runs with it at `SCHED_FIFO` 79 did not settle whether that matters); the fault paths (a declared
      terminal that is not there, the cable pulled in OP); the `r8169` items below. The console got an
      `sdo <position> <index> <subindex>` line the same day: on the bench the port's mailbox path works up to
      EtherCrab's refusal (the coupler has no mailbox); real CoE traffic needs a device with a mailbox on the
      bench, and the real bus reports a device's abort as `MailboxError::Bus` text, not as
      `MailboxError::Abort` (`ethercat-realtime/src/ethercrab_bus.rs`, `sdo_read`), untested for that reason. All three
      demo binaries print their usage line after any failure, also one of the bus.

## JAT ECOMODUL axis (`ecomodul/HANDOFF.md`)

- [ ] Check the rig PC's NIC for the r8169 interrupt coalescing that broke bus starts here (fixed on this PC by a
      udev rule; see handoff)
- [ ] 2026-12-17, the draft's real bus on the coupler bench: with coalescing at the `r8169` defaults 9 of 49
      starts reached OP, with both settings at 0 (by hand) 30 of 30
      (`function-blocks.draft/crates/polymx-demos/RESULTS.md`)
- [x] Promiscuous mode looks unneeded: with coalescing off, 10 of 10 starts succeeded with promisc off and 10 of 10
      with it on (2026-11-09). One start right before had failed with coalescing off and promisc off, unexplained
- [ ] The udev rule `90-ethercat-nic.rules` didn't hold on this PC: on 2026-11-09 coalescing was back at the r8169
      defaults (1 / 20000) during the boot (the link also went down and up at 10:48; unknown if related). Find what resets it before the
      rig PC gets the same rule. Seen again 2026-12-17 (1 / 20000) after the bench was connected that day and
      the link had gone down and up
- [ ] `docs/DEPLOYMENT.md`: EtherCAT NIC requirements (coalescing off, promisc if needed)
- [x] Integration (step 9): apply `ecomodul/step2-ring-entry.patch` (ECOMODUL at ring index 9, postponed and
      reverted 2026-11-05), fill in the `"TODO"` values in `config/light-lift.toml`, pass `--light-lift-config` in
      `docker-compose.yml`. On the first rig start, check the log's `Group PDI length` stays within the 128 B
      `PDI_LEN` (estimate ~111-119 B with step 3's 14 B of outputs)
- [x] Light lift values still provisional in `config/light-lift.toml` (2026-11-09): measure
      `home_below_sled_base_um` on the machine (0 for now); check the homing speeds (2 mm/s) and method 18
      once the sensor is mounted. Stroke 0-80 mm of the ~90 mm measured on the bench. Known: the base plate is
      4 mm above the bottom end (machine, 2026-11-10; in `ecomodul/light-lift-test.toml`), so with the sensor
      `home_below_sled_base_um` = 4000 minus the sensor's switch point above the bottom end.
      The sled-base part is superseded (2026-11-23, `cb49be0`): the sled base is dropped as a reference,
      clients calibrate heights themselves, and `offset_um` replaced `home_below_sled_base_um`. The homing
      speed and method checks still stand
- [ ] Bench: both axes keep software limits [-40000, 0] from the driver's setup, so manual moves to + targets are
      refused with "internal limit" (statusword bit 11)
- [ ] Motion test passed on axis 1 (bench, 2026-11-09, with the deadlock fix) and on axis 2 (after dropping the
      `0x608F:02 == 1` check; 8000 inc = 1 turn measured, same timings as axis 1): enable, home (method 34), moves to
      -5 mm and back, stop mid-move with the power stage kept on, disable with the reference kept. The stop braked over 1.8 mm in 365 ms
      from 10 mm/s (reproduced: 1.80 mm / 357 ms). The scan shows 0x6083 = 0x6084 = 0x6085 = 25000 (50 mm/s², as
      configured), profile type 0 (linear), 0x605A = 5. So the drive brakes slower than set, or ~30 ms of delay plus
      ~33 mm/s². Move timings (bench 12:01Z, 10 ms cycle): 5 mm took 837 / 795 ms against 700 ms ideal, 2.8 mm took
      564 ms against 480 ms; stop at -1.30 mm braked over 1.50 mm in 332 ms. After ~3-5 cycles of handshake this
      fits an effective acceleration of ~40-45 mm/s² instead of 50, plus 30-60 ms before a stop brakes. Not
      pinned down (would need a per-cycle position trace); lights not critical, low urgency.
- [x] One "lights" axis over both ECOMODUL axes, built like the sled; decisions and steps 4-8 in the handoff
      (2026-11-05). Steps 4, 5, 6a committed; 6b (gRPC service) committed (`c7145d3`); 6c (supervision loss
      policy) committed (`df46f95`); 7 (Python `*_light_lift` methods) committed; 8 (docs) committed; 8b (debug panel) committed; next: step 9 (integration)
- [ ] Light lift motor lacks torque at 10 mm/s (bench 2026-11-09; 5 mm/s works and is shipped). Drive runs stepper mode at
      3.54 A peak max, 2.65 A while moving, defaults never set for this motor (handoff). Get the motor's rated
      phase current from its data sheet, then raise the currents or lower `speed_um_s` in
      `config/light-lift.toml`
- [ ] At merge/release: bump `server/proto/API_VERSION` for the new `LightLift` service (`lightlift.proto`). Left to the
      release on purpose (user, 2026-11-09), so no two branches each call their API 0.0.6
- [x] Fault codes in `ecomodul.toml` (manual §5.24.3) and drive faults on the fault channel. Option C chosen
      (user, 2026-11-10): 0x603F cyclic, one profile row per DS402 code; the display code (A00 ... E25) read
      from 0x2600 over SDO only while an axis is faulted (the front panel shows no code); D06/D07 `inoperable`
      like the rest. Step 1 written (2026-11-10): rows, 0x603F/0x683F in the TxPDO (13 B per axis), per-axis
      DriveFault records. Untested on hardware: does the module accept 0x603F in its TxPDO (init panics if
      not), and does the PDI stay within 128 B. Step 2 (the 0x2600 display-code read) dropped (user,
      2026-11-10): it needs a new mechanism, a mailbox task off the cycle, so the record names the code family only

## EK1960 TwinSAFE controller (branch `feature/beckhoff-ek1960`, clone `nl-polymx-ethercat-live`)

- [x] Step 1: `SubdeviceTrait::init` returns `Result` (`71c46aa`)
- [x] Step 2: profile, PDO layout check and driver for the standard signals (`F788` out, `F688` in), counts declared as
      `inputs`/`outputs` in the machine file (`26a29ae`)
- [x] Bench, EK1960 alone on `enp66s0` (2026-11-18, scratch program running the lib engine with only this driver):
      OP, 8 outputs at bit 0, 10 s at 10 ms with 0 faults; wrong `inputs`/`outputs` refused naming the object.
      Outputs held at 0 throughout
- [x] Dropped 2026-12-03, the bench setup no longer exists (user). Was: bench: which `F788` bit does what (needs the TwinSAFE project or its ENI export)
- [x] The safety project maps standard outputs (`F688`): bench 2026-11-24, 8 bits at input bit 0 (`inputs = 8`),
      all 0 over 5 s in OP. Bit 0 = machine in safety state (user, 2026-11-24); 0 before the E-stop test, 1 after
      the press, 0 again after reset; the user pressed reset in between, giving 5 safety periods in ~25 s
- [ ] `F688` bits 1–7 and all `F788` bits: meaning still needs the TwinSAFE project
- [ ] Driver supports everything the EK1960 exposes over PDO (user, 2026-11-24; local I/O only, no FSoE routing to
      remote terminals; field names go in the machine file):
  - [x] Step 1: catalog of every mapped entry both directions, logged at init; input entries readable by
        `index:subindex` (`Ek1960::input_value`)
  - [x] Step 2: `SafetyActive` on the Input enum, F688 bit 0; EK1960 in `machine.toml` at index 9 before the
        ECOMODUL (user, 2026-11-24). Signals stay on F688 via `channel` for now; names go in the proto enums like
        other I/O (`11f677b`)
  - [x] Full ring with the EK1960 at 9 (2026-11-24): `SafetyActive` shows in the debug panel. First attempt hung
        the cycle: `Ek1960::update` held the input read guard while taking the output write guard (ethercrab's
        PDI views share one spin lock per device). Fixed in `take_inputs` (`d819982`)
  - [x] Dropped 2026-12-03, the bench setup no longer exists (user). Was: bench: log the full mapping with the current project; enable "Internal I/O" info data and read it again
- [x] Server tests failed on `feature/beckhoff-ek1960` (`config/machine.toml` lacked the `PalletAt*` inputs); fixed by
      rebasing onto `origin/development` (2026-11-24, rebased tip `4b6e550`: 324 lib + 152 server tests pass)
- [x] Docs: the EK1960 and its `inputs`/`outputs` fields in `docs/guide/machine-toml.md` (2026-11-18)
- [x] Safety project rebuild v3 (2026-12-03): PDI_LEN 256 (`4087c13`); standard signals as 1-bit entries of
      0x7000 (29 in) / 0x6000 (3 out), `inputs = 29`, `outputs = 3` (`73d3126`)
- [x] The 29 status bits and 3 commands as named signals (`2521abe`); Safety inputs folded in the panel (`c4ba39d`)
- [ ] Function-block status plane (`safety-function-block-status.md`, decided 2026-12-03: C1 + C7):
  - [x] Step 1: machine file `[safety]` table (device, trigger signal, blocks with State/Diag entries), checked
        against the read mapping at start-up; docs in `docs/guide/machine-toml.md` (2026-12-03, awaiting commit).
        No table in the shipped `machine.toml` yet: the safety project's owner supplies the entries (TwinCAT, EK1960
        process data / ENI), cross-checked against the server's start-up log
  - [x] Fix (2026-12-03, owner's message): standard signals found inside PDOs 0x1BF0/0x17F0, since the info data
        shares index 0x7000; start-up log lists each PDO with raw mapping values (`b1dc4ae`)
  - [x] Step 1b (`d827e9a`): `[safety]` table names each block's entry number in PDO 0x1BF8 (one 24-bit INFODATA_FB_3 entry,
        State bits 0-7, Diag 8-23); replace index:subindex lookup with PDO + entry
  - [x] Step 2 (`2f3acec`): driver builds the cycle-stamped block table; stop record on the trigger's fall (latest only,
        sequence number); UNDEFINED from the bus status while not exchanging; server log lines
  - [x] Step 3 (`8f41715`): `server/proto/safety.proto` (Get, Watch, GetStop, WatchStops), service. API_VERSION
        stays 0.0.5: an added service breaks no client, and a 0.x bump would refuse writes from every
        existing client
  - [x] Step 4 (awaiting commit): Python client wrapper, fake client, tests
  - [x] Step 5: debug panel view of the blocks and the last stop
  - [x] Fix after the rig's first start (2026-12-03, awaiting commit): the device maps 0xF688 (32 bits) / 0xF788 (8 bits)
        and separate state/diag entries 0xF188/0xF18C:0E-14, not the owner's layout; PDO addressing dropped; table and
        counts follow the device; `[safety]` table shipped with the assumed block order
  - [ ] Step 6: rig with rebuild v3: fill in the entry indexes from the start-up log; check H11 (does a block's State
        change land in the edge frame?) and the outage path (H7); then ask what using it showed
  - Open, out of scope: server-side stop verdict (C8), device-side first-out (X5), a post-window if H11 shows lag
- [ ] RxPDO `17FE` (the AND gate on safe outputs) stays unassigned: assigning it means writing `1C12`, against the
      no-CoE-writes decision. Revisit only if the project enables "Standard Outputs active"
- [x] The EL6224, iX7NH and ECOMODUL `init` bodies return `Err` naming the object on SDO failures, through
      `drivers::sdo_write` (2026-11-24, awaiting commit). Deliberately tolerated writes stay tolerated

## Versioning (`decisions.md`)

- [ ] Before protocol 1.0: decide what a major protocol bump means for older read-only clients (reads are open to
      every version today).

## Web debug panel (branch `feature/web-panel`, probe in `web-panel/`)

- [x] First step: `client/serve_panel.py`, `web` extra, end-to-end test, DP-15 – DP-18 (`c966ab6`, 2026-11-23)
- [x] Commit the compose step: `panel` service (profile `panel`), `docker/panel/Dockerfile`, DP-19 (2026-11-23)
- [ ] Decide what a dropped browser link must do to a tab's claims: today only a dead panel process runs the
      fallback; a closed tab and a silent link (~23.5 s) don't, nor a dead launcher outside a container
- [ ] Interlock pairs as a three-way switch (`Vacuum | Off | Release`), built from the interlock: add the interlock
      kind to `SignalInfo`; decide whether `FlipperUp`/`FlipperDown` becomes one too

## Small fixes

- [ ] Stale `SLED_AXIS_CONFIG` references: README *Sled travel limits* says the limits live in
      `server/src/sled_impl.rs` and need a rebuild. They live in `config/axis.toml` and need a restart. Comments in
      `client/ethercat_client/slide_cycle.py:25`, `client/tests/test_slide_cycle.py:169` and
      `client/debug_panel.py:62` cite the same constant. Low urgency; absorbed by P2 if P2 starts soon.
- [ ] Unreachable name check at the start of `Ix7nh::init` (`server/lib/src/drivers/ix7nh.rs:1002`): the topology
      check has already run. Low urgency.

## Single source of truth (`single-source-interdependencies.md`, 2026-12-08)

- [ ] Decide which duplicated facts to fix and in what order (ranked list in the two audit reports)
- [ ] Decide D10: `machine-simulated.toml` has `Stop` active-low and vision-light fallback 0; `machine.toml` has
      normally-open and fallback 1000. Test hook or drift?
- [ ] Fix stale copies: `light-lift-toml.md` positive_limit input 3 vs 2; NIC `enp0s31f6` vs `enp3s0f3`;
      `SLED_AXIS_CONFIG` references; topology diagram; README slide-cycle defaults and debug panel address
- [ ] API_VERSION single-source PR (split out of PR 105; PR 105 then only bumps to 0.0.6)
