# r1-project: options from the project's own code and notes (letter K)

Lens: the problem's own field, read from the 0.0.5 server, the prototype and the design notes. Options are not
ranked. Paths: `S/` = `/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server`, `P/` =
`/home/cboost/Cboost/nl-cboost-ethercat-lib`, `N/` = `/home/cboost/Cboost/Notes/nl-polymx-ethercat`.

## 1. The problem in the project's terms

"The code every machine's period runs through" is, today:

- 0.0.5: the loop in `S/lib/src/ethercat.rs:491-592`, which calls `prepare_output`, `output_ready` and `update` on
  every device through `SubdeviceTrait` (`S/lib/src/subdevice.rs:113-161`), dispatched by `enum_dispatch` over the
  closed enum `SubdeviceDriver` (`subdevice.rs:163-175`). The startup sequence in the same function
  (`ethercat.rs:333-376`) calls the three startup hooks.
- Prototype: `Cycle::step` (`P/crates/ethercat-realtime/src/cycle.rs:216-231`) over the closed enum `Driver`
  (`driver.rs:9-14`) and the closed enum `Binding` (`cycle.rs:70-88`).

### What is edited today

**(a) A new model of an existing kind**

| Case | 0.0.5 | Prototype |
|---|---|---|
| Digital input terminal, at most 8 channels | New `S/lib/profiles/digital_input/<model>.toml`; accessor in `S/lib/src/profile.rs` (pattern `:411-430`) and the list in `by_bus_name` (`:472-486`); an arm in `driver_for` (`S/src/main.rs:366-371`). No edit in `subdevice.rs` or `ethercat.rs`. Limit: one input byte (`drivers/digital_input.rs:8`, `:71`) | `model.rs:8-14` (variant), `:34-42` (name), `:45-54` (identity), `:56-68` (capability), `:86-92` (`ALL`, with its length in the type); `README.md:63`. No edit in `cycle.rs`. Limit: `levels: u8` (`driver.rs:11-12`), one byte per image (`model.rs:71-78`) |
| Digital or analog output terminal | The driver struct is tied to one profile (`drivers/el2008.rs:27-40`, `el4002.rs:24-39`), so: new driver file, `drivers/mod.rs:1-10`, `subdevice.rs:7-10` (import), `:165-175` (variant), `:196-203` or `:206-211` (`as_` arm), `profile.rs` as above, `main.rs:365-431` | Same five places in `model.rs`; `driver.rs:6` if more than 2 analog channels |
| A third axis-drive model | New driver file; `drivers/mod.rs`; `subdevice.rs:7-10`, `:165-175`; a finder in `devices.rs:81-101` (`axis_at` returns `&Ix7nh`, `ecomodul_at` returns `&Ecomodul`; there is no axis trait); `machine.rs:37-40` and `:456` (a policy table per drive); `main.rs:76-84` (config path), `:220-221`, `:338-351`, `:358-431` (signature and arm of `driver_for`); `S/src/io_impl.rs:97-117` (a fallback branch per drive type); `S/src/faults_impl.rs:336`, `:405`, `:443-456` (a reporter per drive type); `S/lib/src/diagnostic_request.rs:15-33`, `:283-303`; `S/lib/src/diagnostics.rs:5-13` (`Namespace`) and its code table; **`ethercat.rs:380-480`** (diagnostic inventory and SDO allowlist keyed on the iX7NH's name, inside the cycle's `run`); a `.proto` and `*_impl.rs` per drive (`S/proto/sled.proto`, `lightlift.proto`), `S/src/grpc_server.rs:76-99`; a Python types module per drive (`client/ethercat_client/light_lift_types.py`) | Not possible: the axis kind does not exist (`README.md:140`). It is case (b) |

**(b) A device with a new shape** (analog input, encoder, a second IO-Link sensor model, an axis in the prototype)

- 0.0.5, on top of the third-drive list: a capability trait in `subdevice.rs` (pattern `:23-111`), an `as_<kind>`
  (`:186-211`), an accessor in `devices.rs:36-48`; per-model optional fields on `SubdeviceSpec`
  (`S/lib/src/machine.rs:177-189`: `sensors`, `channels`, `inputs`, `outputs`), their validation by model-name
  comparison (`machine.rs:499-545`), `channels_of` (`:401-416`), `SignalKind` (`:379-383`); the fallback match
  (`io_impl.rs:118-137`); simulation as either the stand-in driver (`drivers/simulated.rs`) or a `new_simulated`
  mode in the driver (`ix7nh.rs:424`, `ecomodul.rs:836`) with the flag passed in `main.rs:390-400` and the loopback
  at `main.rs:258`. A second IO-Link sensor model edits the master's driver: it imports the sensor (`el6224.rs:1`)
  and its readings are typed `[Option<ilr1040::Result>; MAX_PORTS]` (`el6224.rs:110`).
- Prototype: `model.rs:18-31` (`Capability`), `:71-78`; `driver.rs:9-14`, `:17-33`, `:35-51`, a new accessor
  (`:53-82`); `cycle.rs:70-88` (`Binding`), `:257-270`, `:313-357`, `:437-449` (`check_value`), `:451-464`
  (`write`), `:466-505`, `:617` (`initial_reading`); `machine.rs:130-155`, `:222-225`;
  `P/crates/ethercat-port/src/types.rs:46-66` (`TargetKind`), `:78-82` (`Value`), `:34-42`; `rules.rs:94-103`,
  `:118-126`, `:195-208`, `:228-232`; `sim.rs:34-81`; `P/crates/ethercat-grpc/src/service.rs:172-174`, `:387-392`,
  `:408-409`; `P/proto/ethercat.proto:57-61`, `:106`, `:120`.

### What the prototype has no place for yet (every hard device needs at least one)

| Need | Where it is missing | Who needs it |
|---|---|---|
| SDO write and read at startup, per phase | `bus.rs:37-62` has no startup SDO call; `ethercrab_bus.rs:125-140` goes PRE-OP to OP with no per-device step | iX7NH `ix7nh.rs:1257-1480`, ECOMODUL `ecomodul.rs:1241-1320`, EL6224 `el6224.rs:230-252`, EK1960 `ek1960.rs:777-781` |
| ESC register write between PDI configuration and SAFE-OP | no call | iX7NH `ix7nh.rs:1483-1500` |
| SDO write after OP | no call | EL6224 port settings `el6224.rs:255-290` |
| Image layout decided at startup | `cycle.rs:183` and `:596` take sizes from `Model` | EK1960 `ek1960.rs:410-450`, `:600-636`; iX7NH optional entries `ix7nh.rs:1348-1398` |
| Several values of one period on one target | one `Value` per target (`types.rs:115-124`) | both drives (`ix7nh.rs:121`, `ecomodul.rs:381`), EK1960 blocks (`ek1960.rs:191`), ILR1040 (`ilr1040.rs:93`) |
| Commands with arguments | `Command` = target + `Value` (`types.rs:85-89`) | `ix7nh.rs:540-565`, `ecomodul.rs:944` |
| Several targets, or devices, behind one ring position | `Signal` = device + channel (`machine.rs:31-40`) | ECOMODUL (2 axes, `ecomodul.rs:12`), EL6224 ports, EK1960 (inputs, outputs and blocks) |
| State across periods beyond levels | `Driver` is plain `Clone + Eq` data | drive phase machines `ix7nh.rs:229-283`, `ecomodul.rs:503-750`; stop latch `ek1960.rs:660-700` |
| Conditions raised by a device | `Source` = `Bus` or `Rule` (`types.rs:165-168`) | drive faults, STO, port errors |
| Per-device config from the machine | `Device` = position + model (`machine.rs:25-29`) | `AxisConfig` `ix7nh.rs:33`, `ecomodul.rs:227`; `SafetyBlocks` `ek1960.rs:167` |
| Simulated device per model | only `SimTerminal` (`sim.rs:34`) | all five |

### What has made the shared files change so far (0.0.5 history of `subdevice.rs` and `ethercat.rs`)

- A new **moment**: `pre_op_pdi_init` exists for one device (`subdevice.rs:149-152`); `init` became fallible for
  the drives (commit `7b2c864`); `output_ready`/`prepare_output` (`subdevice.rs:137-145`) for motion commands.
- A new **size**: `DigitalIn::watch` widened to 64 bits for the EK1960 (`subdevice.rs:34-36`, commit `3af1fcb`);
  `PDI_LEN` to 256 (commit `4087c13`); `MAX_SUBDEVICES = 16` (`ethercat.rs:28`).
- A new **way out**: the iX7NH's diagnostic SDO list and startup notices inside `run` (`ethercat.rs:380-480`).

An option can be read against these three: does a device that needs a new moment, size or way out edit the core?

## 2. Other formulations

- **Wider.** A device model touches about ten seams, not one: cycle, startup, machine-file schema, port, protocol,
  client, rules, simulation, diagnostics, faults. D1 names only the first. Wider question: "Which of these seams
  can a device cross without a shared edit, and which are allowed to change per kind?"
- **Narrower.** "What is the smallest set of calls between the period loop and one device's code such that the
  iX7NH, the ECOMODUL, the EK1960 and the EL6224 with its sensors all fit, and the loop never matches on a device
  type?" Narrower still: "stop `SubdeviceDriver` and `Driver` being closed enums."
- **Inverted: what if the need went away?**
  - Devices need no code: every device is data (profile, ESI, a standard profile such as CiA 402). What then
    remains as code is the list of real quirks: the iX7NH's SM-activate poke and halt rules, the ECOMODUL's node
    selection through `0x3001`, the EK1960's layout check.
  - The shared code is not shared at run time: every machine pins a version of it, so a change reaches a running
    machine only when that machine upgrades. D1's reason (risk to other machines) is then met by pinning, and
    what is left of D1 is cost per change and D12.
  - Change is safe instead of rare: recordings and a conformance suite make a core edit cheap to verify.
  - Fewer shapes arrive: devices are bought to fit kinds that exist.
- **By cause.** "The core changes when a device needs a new moment, a new size or a new way out. How does each of
  those three become something a device brings instead of something the core grows?"

## 3. Searches

Web searches used generic technical terms only.

| Search | Turned up |
|---|---|
| Code: `S/lib/src/{subdevice,ethercat,devices,machine,profile}.rs`, all of `S/lib/src/drivers/`, `S/src/{main,io_impl,faults_impl,grpc_server}.rs`, `config/machine.toml`, `git log` of the two shared files | The line lists in section 1; three startup hooks; drivers with interior `Mutex` and commands called from gRPC threads (`ix7nh.rs:357`, `ecomodul.rs:793`); profiles already carry `init_sdo` rows (`profile.rs:31`, `:165`) |
| Prototype: `README.md`, `cycle.rs`, `driver.rs`, `model.rs`, `machine.rs`, `rules.rs`, `builtin.rs`, `bus.rs`, `sim.rs`, `ethercrab_bus.rs`, `types.rs`, `demo-machine/src/main.rs` | Rule kinds are open and registered by name (`rules.rs:28-73`, `demo-machine/src/main.rs:5-9`); devices are not. `SimDevice` is already an open trait (`sim.rs:19-30`) |
| Notes: split proposal (realtime part, SimBus, IO-Link, alternatives, known limits), `capability-set-options.md`, `generic-polymx-split.md`, `layered-refactor.md`, `library-replacement.md`, `generic-api-proposals.md` | "Driver registration" named as an extension point but not designed (`N/layered-refactor.md:120`); "closed driver set" as known limit 11 (`N/ethercat-server-split-architecture-proposal.md:749`); generic PDO terminal as verdict (`N/library-replacement.md:132-136`); ESI as a later want (`N/layered-refactor.md:181-188`); IO-Link sensors as named entries behind a master (`proposal:513-552`); kinds closed, with the open case failing at run time in the 2026-12-03 test (`N/capability-set-options.md:99-110`) |
| Web: LinuxCNC EtherCAT driver, adding a driver | Each driver file ends in a `types[]` list (name, vendor, product, flags, init function) and `ADD_TYPES(types)`; no other file is edited. Callbacks: init, `proc_read`, `proc_write`, optional `proc_reinit` that re-applies configuration a device loses on power cycle; rule "never leave a write only in init". Pins are created by the driver. https://linuxcnc-ethercat.github.io/linuxcnc-ethercat/adding-drivers.html |
| Web: same project, generic slave type | A `generic` type maps PDO entries to named pins in XML with `sdoConfig` rows, no code. https://linuxcnc-ethercat.github.io/linuxcnc-ethercat/configuration-reference.html |
| Web: ROS 2 EtherCAT driver, generic slave | A YAML per module: identity, `sdo` rows, `rpdo`/`tpdo` channels with type, mask, factor, offset and the interface name each feeds; a CiA 402 plugin is a special case of the generic one. How a custom plugin is added was not retrieved. https://icube-robotics.github.io/ethercat_driver_ros2/user_guide/config_generic_slave.html , https://icube-robotics.github.io/ethercat_driver_ros2/user_guide/config_cia402_drive.html |
| Web: ros2_control hardware interfaces | A hardware component exports named state and command interfaces; in current versions the framework creates them from the description file. https://docs.ros.org/en/kilted/p/hardware_interface/doc/writing_new_hardware_component.html |
| Web: Rust link-time registration | `linkme` gathers statics from all linked crates into one slice with no code before `main`; `inventory` uses constructors before `main`; element order is not defined. https://docs.rs/crate/linkme/0.3.4 , https://docs.rs/crate/inventory/^0.3.2 |
| Web: Zephyr device model | Devices are defined per devicetree node by macro and collected by linker section; each device class has one API struct. That there is no central registration is my reading, not a quoted statement. https://docs.zephyrproject.org/latest/kernel/drivers/index.html |
| Web: EPICS asyn | A driver implements standard interfaces (`asynInt32`, `asynFloat64`, ...); generic device support per interface serves the standard record types, so the layer above is written once per interface. https://epics.anl.gov/modules/soft/asyn/R4-36/asynDriver.html |
| Web: EtherCAT modular device profile | Objects per module in blocks of 16: inputs `0x6000+`, outputs `0x7000+`, configuration `0x8000+`, device area `0xF000`; a fieldbus gateway addresses its sub-devices as `0x6000 + n*16`. No IO-Link master profile was found by this search. https://www.ethercat.org/download/documents/EtherCAT_Device_Protocol_Poster.pdf , https://infosys.beckhoff.com/content/1033/el6731/2393902987.html |
| Web: SOEM per-device startup hook | The tutorial sets a per-slave setup function that is linked to the PRE-OP to SAFE-OP transition. The calling code was not retrieved. https://rust-digger.code-maven.com/src/SOEM-sys-0.2.0/SOEM/doc/tutorial.txt |
| Web: IgH master stored configuration | SDO configuration is registered before activation and PDO mapping objects are not to be configured that way (mailing-list replies). Whether it is re-applied when a device returns was **not** confirmed. https://mail-archive.com/etherlab-users@etherlab.org/msg03211.html |
| Web: ethercrab device structure | Examples follow one flow (storage, main device, group with const sizes); a `ds402` module exists in the examples, marked as not well tested. No driver-trait convention was found. https://docs.rs/ethercrab |
| Web: no-allocation check, panic isolation | `assert_no_alloc` aborts or warns on an allocation inside a guarded section; made for audio callbacks. Nothing was found on `catch_unwind` for this use. https://docs.rs/assert_no_alloc |
| Web: sans-IO pattern | Protocol logic as a state machine with `handle_*` in and `poll_*` out, tested with scripted bytes; all examples found are network protocols. https://docs.rs/sansio , https://firezone.dev/blog/sans-io |

## 4. Titles

First pass, 24 titles. Second pass merged near duplicates: "two-tier trait (terminal, controller)" into K5; "opaque
payload lanes in the port" into K7; "MDP object model as the core's device model" into K3; "typed handles generated
from the machine file" into K6. The remaining titles are K1 to K8 (worked out below) and K9 to K24 (section 6).

## 5. Worked-out options

K1. Open device trait, registered by model the way rule kinds are
- **What.** `DeviceKinds::builtin().with::<Ix7nh>()` beside `RuleKinds`. A kind has `MODELS` (identities), a
  `Config` type that deserialises the rest of its `[[device]]` table, and `bind(config, binder)` that declares its
  targets. The bound device has `configure(&mut self, startup: &mut dyn Startup) -> Result<ImageSizes, String>`,
  `decode(&mut self, inputs, ctx)`, `apply(&mut self, command)`, `encode(&mut self, outputs)`. `Cycle` holds
  `Vec<Box<dyn Device>>`; `Binding` becomes (device, local target). `TargetKind` and `Value` stay closed in the
  port, so a new shape still edits port, protocol and client.
- **From.** `P/crates/ethercat-realtime/src/rules.rs:28-73`, `P/examples/demo-machine/src/main.rs:5-9`;
  `N/layered-refactor.md:120`; known limit 11 (`proposal:749`); the LinuxCNC driver's type list.
- **Cost.** `Startup` added to `Bus` (SDO read and write, register write, the phases); `SimDevice` gains
  `sdo_write` and state requests (`proposal:204-216`). One dynamic call per device per step, as rules already have
  (`cycle.rs:50`). `Value`/`Reading` must grow once for the axis (known limit 6). A registration line per driver
  in `builtin()` or in each machine's `main` remains a shared edit (one line; see K9). Per-model machine-file
  fields and their checks leave `machine.rs`.
- iX7NH: `Startup` with SDO read, write and error pass-through, a register write after PDI configuration
  (`ix7nh.rs:1483-1500`), and image sizes returned from `configure` (optional entries, `:1348-1398`); commands
  with arguments; a multi-field reading; a way to raise conditions.
- ECOMODUL: a binder that lets one device declare several targets; SDO read during `configure` (`0x3000`).
- EK1960: `configure` returns the sizes it read; its `inputs`, `outputs` and `[safety]` table arrive as its own
  `Config`; it declares input, output and block targets from one device.
- EL6224 with sensors: its `Config` lists the ports; it needs a lookup of sensor decoders by model (a second
  registry, or a dependency of the master crate on the sensor crates); a startup phase after OP (`el6224.rs:255`).
- Terminals with startup SDOs: `configure` writes the profile's `init_sdo` rows; nothing else.

K2. Flat table of named typed points; kinds are point schemas outside the core
- **What.** Device code exports points (bool, integer, float; read or write) under its target names. The core's
  only data model is the point table: commands write points, state is points, rules bind points. A kind (`axis`)
  is a named schema of points kept outside the core; at startup a device that claims a kind is checked to export
  exactly that schema, so two axis models cannot differ in names (the failure in the 2026-12-03 test). A command
  with arguments is a group of point writes applied in one step plus a strobe point.
- **From.** `S/lib/src/subdevice.rs:23-111` (channels addressed one by one, not as arrays); `N/capability-set-options.md:90`
  ("option 3 with naming conventions", here checked instead of reviewed); LinuxCNC pins created by the driver;
  ros2_control named state and command interfaces; the generic-slave YAML, which names an interface per PDO channel.
- **Cost.** A write-group primitive in the port (today commands apply one by one, `cycle.rs:284-300`). Typed
  client calls come from the schema (generated or hand-written per kind) and are checked against the description
  at connect, not at type-check time unless generated. Values that are not scalars (a stop record, a profile with
  transitions) are flattened into fixed counts of points. The point table is fixed after startup, so a device
  whose points depend on what it reports must declare them in the machine file and be checked.
- iX7NH: points for target, velocity, acceleration, start strobe, halt, hold, state, position, alarm code, STO;
  the two profile transitions (`ix7nh.rs:186-191`) as fixed slots.
- ECOMODUL: the `axis` schema twice under two names; `enable`/`disable` as points outside the schema.
- EK1960: one point per standard signal and two per function block (state, diagnosis); counts declared in the
  machine file as now (`config/machine.toml` `inputs`, `outputs`) and checked in `configure`.
- EL6224 with sensors: the sensor model contributes a point template per port (distance, valid, quality).
- Terminals: one point per channel. Startup configuration is outside this option and needs K1's or K3's.

K3. Entries and plans: device code binds object entries and declares startup as data
- **What.** After configuration the core reads every device's PDO assignment (`0x1C12`, `0x1C13`) and builds an
  entry table (object index, subindex, bit offset, bit length). Device code never sees byte offsets: it binds
  `Field` handles by object index (`bind(0x6041, 0) -> Option<Field>`). Startup is a plan: an ordered list of
  steps as data (write, write and verify, read, register write, try, phase marker, "then" with a function from
  the read values to more steps). The core runs the plan, logs it, serves it as diagnostics, and can run it again
  when a device rejoins. Device code contains no mailbox call and no `async`.
- **From.** The EK1960 driver already does this for itself: `S/lib/src/drivers/ek1960.rs:30-100` (`Field`,
  `Entry`), `:288-342` (`locate`, `layout`), `:410-450` (`read_pdos`). Plan rows: `S/lib/src/profile.rs:165`
  (`SdoWrite`), `drivers/ix7nh_startup.rs:119-160` (write, verify, save, notices), the literal mapping rows at
  `ix7nh.rs:1321-1338` and `ecomodul.rs:22-40`, `:1048-1073`. Rejoin: known limit 2 (`proposal:740`); the LinuxCNC
  driver's `proc_reinit`.
- **Cost.** The plan needs "try" (`ix7nh.rs:1348-1398`), values computed from machine config, and
  read-then-decide (`ecomodul.rs:1241-1320`); with the "then" step it is code again, but synchronous and without a
  bus. Devices that don't answer the assignment objects need a static entry table from their profile. Not
  verified: that every device on the current ring answers those reads. About 300 lines move from the EK1960
  driver into the core, which is then larger (against D13).
- iX7NH: plan rows from its profile and `AxisConfig`; the SM-activate poke as a register-write step at the
  "after PDI" marker; the two optional mappings as "try" steps; binds return `None` for an entry the drive refused.
- ECOMODUL: a "then" step for the node list; binds at `index + 0x800 * axis` (`ecomodul.rs:15`).
- EK1960: binds `0xF688`, `0xF788` and the block entries; its width check becomes a comparison of bound field
  lengths with its config.
- EL6224 with sensors: port rows generated from the sensor's profile (`el6224.rs:276-285`); the sensor decoder
  binds `0x6000 + 0x10 * port` entries.
- Terminals with startup SDOs: the profile's `init_sdo` rows are the plan; a simple terminal is profile data plus
  entries, with no code.

K4. Devices behind devices: a ring position can carry slots with drivers of their own
- **What.** The device table is a tree. A carrier device (IO-Link master, multi-axis drive) declares slots; the
  machine file puts a model in a slot (`behind = 7, slot = 0, model = "ILR1040"`). At startup the carrier receives
  what each child needs as data (identity, process data lengths, settings) and returns the child's slice of its
  image and a validity bit. A child is an ordinary device to the rest of the core: own targets, own freshness,
  own conditions, own simulated device.
- **From.** `N/ethercat-server-split-architecture-proposal.md:513-552` (sensor entries with `device` and `port`,
  and "later expansion" to other terminals with devices behind them); `S/lib/src/drivers/el6224.rs:24-60` (layout
  per port from two profiles); `ecomodul.rs:12-19` (two axes at fixed object and PDO offsets); the modular device
  profile's 16 objects per module.
- **Cost.** A second level in machine file, ring check, description and simulation (`SimBus` per ring position,
  `sim.rs:99`). It solves grouping only; startup, commands and readings still need another option. A single
  CiA 402 axis child could serve both drives, with the drive as carrier, but the quirks sit in exactly that
  shared part (`N/library-replacement.md:130`).
- iX7NH: a carrier with one slot, or no change; it gains nothing unless the axis child is shared with the ECOMODUL.
- ECOMODUL: carrier that does node selection and mapping; two axis children, each with its slice (`RX_BYTES`,
  `TX_BYTES`, `ecomodul.rs:28`, `:40`) and its own config table.
- EK1960: fits least. Function blocks are named fields, not devices; as children they would be read-only slots
  found from the `[safety]` table.
- EL6224 with sensors: the master's driver names no sensor model (removes `el6224.rs:1`, `:110`); a second sensor
  model is a new child driver and nothing else; an unplugged sensor is a stale child under a healthy master.
- Terminals with startup SDOs: unaffected.

K5. Codec on the cycle thread, sequencer beside it
- **What.** A device's code is two parts. The codec is on the cycle thread: decode the image to a plain struct,
  encode a plain struct to the image, give a safe output; fixed size, no state, no loop over data. The sequencer
  holds the state machine (enable sequence, homing, handshakes, latches, statistics, logging) and runs on a device
  thread that the cycle wakes every period. If a sequencer's outputs for this period are not there at encode
  time, the cycle sends the previous ones again and counts a miss for that device. Rules run on the cycle thread
  over decoded inputs and act through the codec's fields. A sequencer that panics or stalls costs its own device.
- **From.** 0.0.5 is half of this by accident: drivers keep state behind a `Mutex` and take commands from gRPC
  threads (`ix7nh.rs:357`, `ecomodul.rs:793`), and `prepare_output` re-sends the desired image
  (`subdevice.rs:140-145`, `ethercat.rs:492-502`). The proposal moved all of it onto the cycle thread
  (`proposal:153`), which is what creates D6. Known limit 9 (log calls in the drive drivers). The sans-IO split.
- **Cost.** A second thread with wait-free hand-over per device (the port's channel types could be reused,
  `P/crates/ethercat-port/src/channels.rs`). "Applied" (`README.md:52`) needs the sequencer's acknowledgement. A
  rule that stops an axis can only set codec-level bits at once; a stop that needs a handshake
  (`ix7nh.rs:256`, `HALT_MAX_CYCLES`) completes in the sequencer. Determinism in tests needs the sequencer to be
  steppable inline (`Cycle::step` on one thread, `README.md:132`). It is the only option here that meets D6 by
  structure, and it is not cheap.
- iX7NH: codec from `write_desired_output` (`ix7nh.rs:430-445`) and the decode at `:1038`; sequencer from
  `advance_pp_phase` and the halt and homing code (`:816-1000`).
- ECOMODUL: codec from `Command::encode` (`ecomodul.rs:438`) and `decode_axis` (`:410`); sequencer from
  `Control::step` (`:624`). Its sensitivity to the period (known limit 1) is served by the cycle always sending.
- EK1960: codec only, built at startup from the layout it read; the stop latch (`ek1960.rs:660-700`) is small
  enough for either side.
- EL6224 with sensors: codec only; quality statistics (`ilr1040.rs:54-90`) in the sequencer.
- Terminals with startup SDOs: codec only. Startup needs another option.

K6. The machine is a Rust type: the ring is composed at build time
- **What.** No registry and no `dyn`. Each driver is a concrete type in its own crate with associated `Config`,
  `Command` and `State` types. A machine crate declares its ring as a type (by macro, or generated by `build.rs`
  from the machine file), and the core is `run::<M: Ring>()`. The shared source names no device and holds no
  list; each machine's binary is its own instantiation.
- **From.** Machines already have a binary of their own for rule kinds (`P/crates/ethercat-server/src/lib.rs:3-11`,
  `P/examples/demo-machine/src/main.rs`). Proposal E generated typed Rust handles from the machine file
  (`N/generic-api-proposals.md:58-59`). `S/src/main.rs:355-357`: "a new terminal model is a release, not a config
  change". Zephyr's per-node device definitions.
- **Cost.** A ring change becomes a rebuild; today only a model change is. The gRPC part is not generic over `M`,
  so each `Command`/`State` type needs a wire form: either drivers implement shared kind traits with shared
  messages (kinds closed again) or each driver brings messages (kinds open). Compile time per machine. The
  generic binary (`ethercat-server --machine <file>`) goes away or keeps only built-in terminals.
- iX7NH: `Command` is an enum with typed arguments and `State` a struct; no shared `Value` has to grow.
- ECOMODUL: `[Axis; 2]` inside one type; its two config tables are its `Config`.
- EK1960: the layout is still read at run time; `configure` returns `Result` and the type holds the fields.
- EL6224 with sensors: generic over its sensor type (`El6224<Ilr1040>`), so master and sensor crates don't name
  each other.
- Terminals with startup SDOs: one generic terminal type parameterised by profile.

K7. A kind is a vertical slice with its own lane through port, protocol and client
- **What.** The core is horizontal plumbing with no kind in it: exchange, pacing, a lane allocator, rule hosting.
  Each kind (digital in, digital out, analog out, axis, distance, safety blocks) is a set of small crates: a
  realtime part (the trait drivers implement, the command and state types, the rule handles), a gRPC part (its
  `.proto` and service) and a client module. At startup a kind registers a lane: a typed wait-free queue and
  state slot that the core sizes and moves without reading. A driver depends on the kinds it implements. A new
  shape is a new slice and a registration; the kinds stay typed and closed per slice, so D7 holds in both of its
  cases.
- **From.** 0.0.5 already has a file per kind on every layer: `S/proto/{io,signal,sled,lightlift,distancesensor,safety}.proto`,
  `S/src/*_impl.rs`, `client/ethercat_client/*_types.py`, registered in `S/src/grpc_server.rs:76-99`; the
  capability traits `subdevice.rs:23-111`. "Service registration" as an extension point (`N/layered-refactor.md:122`).
  EPICS asyn: a driver implements standard interfaces and the layer above exists once per interface.
- **Cost.** The crate rule "neither part can name the other" (`P/README.md:22`) must hold per slice, so three
  crates per kind. The port's types (`types.rs:46-82`, `:85-89`, `:115-124`) become generic lanes; the description
  and fingerprint are assembled from slices. Rules that span kinds depend on each kind crate they bind. Generic
  tools (the debug panel) need a widget per slice. Ordering inside the step stays the core's.
- iX7NH: implements the axis kind; device extras (hold, resume, profile moves) are either in the axis kind as
  optional parts or a second small kind it also implements.
- ECOMODUL: implements the axis kind twice from one device; `enable`/`disable` as above.
- EK1960: implements digital in, digital out and a safety-blocks kind (today's `safety.proto`).
- EL6224 with sensors: implements a distance kind per port; the sensor lookup is as in K1 or K4.
- Terminals with startup SDOs: implement the three terminal kinds. Startup needs K1's or K3's.

K8. Make a core change safe instead of rare: conformance kit, recordings, pinned core
- **What.** Keep any device seam. Add (1) a conformance crate that every driver's tests run: no allocation in a
  step, a time budget per step, no panic on arbitrary input images, startup against the simulated device;
  (2) recordings from the rig replayed per device; (3) each machine pins the core's version in its own repo, so a
  core change reaches a running machine only when that machine upgrades and its recordings pass; (4) core changes
  are additive (a new hook with a default body, as `pre_op_pdi_init` has, `subdevice.rs:152-157`).
- **From.** `P/crates/ethercat-realtime/tests/no_alloc.rs` (`README.md:134`); recordings (`proposal:244-250`);
  D3 (separate repos); D6 as worded ("tests and reviews are absolutely fine").
- **Cost.** A recorder around the real bus and the upkeep of recordings. It answers D1's reason (risk and cost
  per change), not its wording, and does nothing for D12 by itself.
- iX7NH: recordings of the startup SDO sequence and of enable, home, move, halt and a fault.
- ECOMODUL: the same per axis, plus the sync errors above 5 ms as a recorded finding (`proposal:225`).
- EK1960: dumps of the PDO assignment for each safety program version (the widths changed with v5, commit `3af1fcb`).
- EL6224 with sensors: port state changes and an unplugged sensor.
- Terminals with startup SDOs: the SDO sequence and image bytes; the input fuzz covers the rest.

## 6. Other titles

K9. Link-time self-registration: each driver file submits itself to a distributed slice, so no shared list exists (`linkme`; the LinuxCNC driver's `ADD_TYPES`).
K10. One data-driven terminal driver: simple terminals become profile rows with a bit and word layout (`N/library-replacement.md:132-136`; the generic slave types found on the web).
K11. Drivers and rules as one "part" trait: the core is exchange plus ordered parts over images and a shared table of values.
K12. Capability lookup by type (`device.get::<dyn Axis>()`) in place of one `as_<kind>` method per kind on the enum (`subdevice.rs:186-211`).
K13. Schemas composed from closed primitives: a target is a record of bool, integer, float and enum fields with typed commands; the port carries generic records and a kind is a named schema.
K14. One CiA 402 axis core with a quirk table per drive, shared by the iX7NH and the ECOMODUL.
K15. Generate profiles and entry tables from vendor files (ESI, IODD) at build time (`N/layered-refactor.md:181-188`).
K16. Time budget and quarantine per device: the core times each device's step, catches a panic, skips that device and drives its fallback.
K17. Sandboxed drivers with metered execution (WebAssembly with fuel). Unlikely: latency and tooling.
K18. A process per device group, joined to the cycle by shared-memory images (the proposal's "two processes" alternative, moved down a level). Unlikely.
K19. Take an existing realtime device layer (LinuxCNC's, or ros2_control with its EtherCAT driver) and keep only port, gRPC and client. Unlikely: D5 and a kernel-module master (`N/generic-api-proposals.md:68`).
K20. Vendored core: each machine copies the core's source at a version, so nothing is shared at run time. Unlikely: drift against D2.
K21. A purchasing rule: only devices that fit an existing kind or standard profile are bought, so new shapes don't arrive.
K22. A rate per device: a device declares the period it needs (the ECOMODUL, known limit 1) instead of the core's one period changing for it.
K23. Diagnostics owned by the driver: SDO read list, code texts and capability names are data the driver publishes, which empties `ethercat.rs:380-480`, `diagnostic_request.rs:15-33` and `diagnostics.rs:5-13`.
K24. A table of optional phase functions per device (init, read, write, reinit) instead of a trait, so a new moment is a new optional column.
