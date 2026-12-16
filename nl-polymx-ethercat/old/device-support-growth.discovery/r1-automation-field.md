# Discovery r1, lens F: the automation field, blind to the project

Input: `brief-problem.md` only. No project code or notes read. Options are not ranked or judged.
Facts marked *(unverified)* come from memory, not from a search result of this run.

## Reformulations

What the field calls this problem, taken from the sub-fields furthest from a named-device EtherCAT server that still
serve the same purpose:

| Field | Its name for the problem | Its fixed part | Its growing part |
|---|---|---|---|
| Accelerator controls (EPICS) | "device support" / "driver support" | record types and record processing | a driver implementing standard interfaces (asyn) |
| Process industry, modular plants | "plug and produce", Module Type Package | process orchestration layer | a module's description file with its services |
| Fieldbus standards | "device description" plus "device profile" | master, configuration tool | ESI / EDS / IODD / GSDML / EDD file per model; profile per class |
| PLC runtimes | "I/O driver", "process image mapping" | task scheduler, image exchange | device description + library, linked to image variables |
| Robot control (ros2_control) | "hardware component" exporting state/command interfaces | controller manager, resource manager | plugin per hardware, loaded by name |
| CNC (LinuxCNC) | "HAL component" with pins, functions added to a thread | thread scheduler, pin/signal store | component per device or function |
| Lab automation (SiLA 2) | "feature definition" | core protocol | feature file per capability, code generated from it |
| OS kernels (Linux IIO, Zephyr) | "driver model": core / bus / driver, bound by a compatible ID | subsystem core | driver declaring its channels |

Other formulations:

- **Wider.** Where does the boundary between platform and extension lie in a machine-control platform, and what
  crosses it: data (a description), code behind a fixed interface, or ports in a shared image? The population that
  grows is device models, capabilities and machines at once.
- **Narrower.** What is the smallest fixed contract between the period loop and one device's code such that the five
  shapes in D8 (single-axis drive, multi-axis drive, safety PLC with a layout read at startup, IO-Link master with
  devices behind ports, terminal with startup SDOs) fit with no branch in the loop?
- **Inverted (the need goes away).**
  - Editing shared code is harmless because no running machine receives it unasked: each machine pins a core version.
  - There is no shared cycle code: each machine owns its loop and takes parts from a library.
  - No device needs code: every device is a description file.
  - Clients need no kinds: they browse typed symbols by name.

## Worked-out options

F1. Devices as data: one interpreter in the core, a description file per model
- What: the core contains one generic slave handler. A model is a file: identity (vendor/product ID), sync managers
  and PDO entries, the startup SDO list, and for each PDO entry a signal name and type that binds it to a kind's
  field. Adding a model adds a file; the cycle code does not change.
- Field practice: the LinuxCNC EtherCAT driver's `generic` slave type maps PDO entries to named pins "without
  needing any code", with `complexEntry` for bit-packed values. The ros2_control EtherCAT driver's `GenericEcSlave`
  takes a per-slave YAML with PDO mapping, sync managers and SDO startup values, and its CiA 402 plugin uses the same
  file format. Commercial masters take an ENI file generated from ESI files; it carries topology, per-slave init
  commands per state transition, and the cyclic commands. ros2_canopen's proxy driver does the same from an EDS.
- Sources: https://linuxcnc-ethercat.github.io/linuxcnc-ethercat/configuration-reference.html ,
  https://icube-robotics.github.io/ethercat_driver_ros2/user_guide/config_generic_slave.html ,
  https://www.acontis.com/en/understanding-ethercat-eni-files.html ,
  https://ros-industrial.github.io/ros2_canopen/manual/iron/user-guide/configuration/configuration.html
- Cost: a description format and its loader and validator; the interpreter is cycle code that every machine runs.
  Behaviour that is not a mapping (a drive state machine, a layout read from the device, IO-Link data behind a port)
  needs either built-in behaviours selected by the file or an expression facility in the format; each behaviour the
  format cannot express is a change to the interpreter. Under simulation the "driver" that runs is the file plus the
  interpreter (D5). Bears on D1, D9, D12, D13.

F2. Self-registering driver unit behind a fixed cycle interface
- What: the core defines one interface (configure at startup, read inputs, write outputs, safe state) and a registry
  keyed by vendor/product ID. A model is one source file or one package that implements the interface and registers
  itself; the registry is assembled at link time. The loop calls the interface for each configured slave.
- Field practice: in the LinuxCNC EtherCAT driver a device is one `.c` file with a `types[]` table (name, vendor ID,
  product ID, PDO count, init function) and an `ADD_TYPES(types)` line; "you shouldn't have to edit any other
  files", where earlier versions required edits to the build file and two core files. ros2_control loads hardware
  components and EtherCAT modules through pluginlib so that "integrating a new module does not depend on the overall
  framework". CODESYS I/O drivers are a device description plus a function block implementing the I/O driver
  interface. Linux IIO drivers declare their channels in a static table and register with the core at probe.
- Sources: https://linuxcnc-ethercat.github.io/linuxcnc-ethercat/adding-drivers.html ,
  https://github.com/ICube-Robotics/ethercat_driver_ros2 ,
  https://docs.ros.org/en/jazzy/p/hardware_interface/doc/writing_new_hardware_component.html ,
  https://forge.codesys.com/drv/io-drivers/doc/Generic/ , https://docs.kernel.org/6.6/driver-api/iio/core.html
- Cost: the interface must be fixed before the device shapes of future machines are known; a shape it does not cover
  changes the interface and every driver. A link-time registry needs a mechanism in the build (generated list, linker
  section, or an explicit list in the machine's own package). Driver code runs on the cycle thread, so D6 rests on
  tests and review. Bears on D1, D3, D5, D12.

F3. Device-blind core: image exchange plus port-mapped modules
- What: the core knows no device and no kind. It exchanges the process image, runs an ordered list of module
  functions in the period, and copies data between declared ports. A driver, a kind's state machine and a protection
  rule are all modules with input and output ports; which ports connect is configuration.
- Field practice: TwinCAT 3 modules implement a cyclic interface, register with a task, and own data areas that are
  connected to other modules and to EtherCAT devices through process image mappings. PLCnext declares program
  variables and fieldbus data as IN/OUT ports in a Global Data Space; connections are stored in a config file as
  directed connectors, and C++ and IEC programs use the same ports. LinuxCNC HAL components create pins; `net`
  connects pins to signals and `addf` adds a component's function to a thread, which calls the functions in the order
  added. IEC 61499 (4diac) addresses hardware through generic I/O blocks whose I/O points are string parameters.
- Sources: https://infosys.beckhoff.com/content/1033/tc3_c/2491035531.html ,
  https://plcnext.help/te/PLCnext_Runtime/GDS_Global_Data_Space.htm ,
  https://linuxcnc.org/docs/html/hal/comp.html ,
  https://dyn.manpages.debian.org/testing/linuxcnc-uspace/halcmd.1.en.html , https://eclipse.dev/4diac/doc/io_config/
- Cost: a port type system, a link step that checks types and ordering at startup, and a per-machine wiring
  description. Wiring by name moves errors from compile time to startup unless the wiring is generated or checked by
  the build (D7 applies to clients, the same concern applies inside the server). Execution order becomes
  configuration that someone must get right. Bears on D1, D2, D4, D13.

F4. Drivers and clients generated from the device descriptions
- What: a build step reads the vendor's description (ESI for EtherCAT slaves, IODD for IO-Link devices) plus a small
  annotation file per model (which entries bind to which kind field, which startup SDOs) and emits the typed PDO
  layout, the startup list, the kind binding and the client-side stubs. A fact about a model is in the vendor file or
  the annotation file and nowhere else.
- Field practice: configuration tools compile ESI files into the ENI file. The IODD gives data structure, bit
  fields, units and status for an IO-Link device, and interpreter tools build read/write tables from it for any
  vendor's device. SiLA 2 implementations generate server and client submodules from feature files. Zephyr generates
  a header from devicetree nodes validated against YAML bindings, and out-of-tree modules ship their own bindings.
  Rust crates exist for parsing ESI (`ethercat-esi`) and for deriving bit-level wire packing on structs
  (`ethercrab-wire-derive`, marked experimental). The IgH master's command-line tool prints C structs for a slave's
  PDOs *(unverified)*.
- Sources: https://webhelp.kollmorgen.com/kas/Content/3.UnderstandKAS/ENI_File.htm ,
  https://en.wikipedia.org/wiki/IODD , https://git.tdem.in/SICKAppSpaceCodingStarterKit/CSK_Module_IODDInterpreter ,
  https://pypi.org/project/sila2/ , https://docs.zephyrproject.org/4.2.0/build/dts/api/bindings.html ,
  https://docs.rs/ethercat-esi/0.2.0/ethercat_esi/struct.Pdo.html , https://docs.rs/ethercrab-wire-derive
- Cost: a generator to write and maintain, and generated code in the cycle path that nobody reads line by line.
  Vendor files have errors and gaps (the search for the LinuxCNC config generator turned up reports of mishandled gap
  entries and non-unique names), so the annotation file also carries corrections. A layout that exists only at run
  time (the safety PLC in D8) cannot be generated at build time and needs a second path. Bears on D7, D9, D12.

F5. Capabilities as versioned feature definitions, kinds stay closed per feature
- What: the unit of client-visible capability is a feature definition file (commands, properties, types, states). A
  kind is a named set of features. A driver declares which features it implements. The protocol messages and typed
  client code are generated from the feature files. A capability no kind covers becomes a new feature file; the
  port, the core and existing features do not change.
- Field practice: SiLA 2 splits a fixed core from features; "each Feature is described by its Feature Definition, an
  XML file", from which the gRPC messages are generated, and features "may change and evolve". The Module Type
  Package (VDI/VDE/NAMUR 2658) describes a module's services and interfaces so that an orchestration layer integrates
  it without module-specific engineering. OPC UA companion specifications extend a base device model. The Plattform
  Industrie 4.0 model separates capability (abstract description), skill (invocable function) and service.
- Sources: https://en.wikipedia.org/wiki/Standardization_in_Lab_Automation , https://pypi.org/project/sila2/ ,
  https://www.beckhoff.com/en-gb/products/automation/module-type-package-mtp/ ,
  https://reference.opcfoundation.org/specs/OPC-10000-100/4 , https://arxiv.org/html/2307.00827v2
- Cost: a feature definition format and a generator for server and client sides, or adoption of an existing one
  with its constraints. Feature granularity has to be chosen: too coarse repeats the closed-kind problem, too fine
  gives clients a per-device surface again (the failure in D7's reason). Clients must be regenerated when a feature
  they use changes. Bears on D7 (both cases of its open question), D9, D12.

F6. Device code off the cycle thread, on a deadline-watched copy of the image
- What: the cycle thread only exchanges frames, runs the protection rules, and swaps buffers. Each driver (or group)
  runs in its own task or process, reads the input image copy for period N and must deliver outputs before a
  deadline; if it is late or dead the core applies that device's safe outputs and continues. A fault in one driver
  costs that driver's devices, not the period.
- Field practice: PLC runtimes watch each task's execution time; what happens on a trip differs per vendor (one
  stops the task, another stops all tasks unless an event task is defined). PLCnext and TwinCAT exchange data between
  tasks through the process image, copied between cycles, to keep it consistent. The IgH master groups PDO entries
  into several domains per master. Research runtimes run device extensions as WebAssembly modules with a sandbox and
  bounded execution; worst-case execution-time analysis for such modules on PLC-class devices was published in 2026,
  and adoption in real-time settings is described as early.
- Sources: https://engineer.plcnext.help/latest/eCLR_Config_TaskWatchdog.htm ,
  https://product-help.schneider-electric.com/Machine%20Expert/V2.2/en/m241prg/m241prg/D-RU-0004615.html ,
  https://www.plcnext-community.net/robohelp/infocenter/te/PLCnext_Runtime/ESM.htm ,
  https://sys.cs.fau.de/publications/2026/seidler_26_rtas.pdf ,
  https://docs.wasmtime.dev/examples-deterministic-wasm-execution.html
- Cost: either one period of added latency for driver-computed outputs, or a hand-off inside the period with a
  deadline shorter than the period. Lock-free buffers, real-time scheduling for more threads, a per-device safe
  output definition, and deadline accounting. Protection rules must not depend on driver output to stay within one
  period (D4). Windows test builds need the same hand-off to work without real-time scheduling (D10). Bears on D6,
  D1, D4.

F7. Device tree with connectors: a gateway device is a bus for its children
- What: the core holds a tree of nodes. A node has a driver, a slice of its parent's process data, and a parameter
  channel through its parent. A device that contains others (IO-Link master with sensors on ports, drive with several
  axes, modular or programmable device) enumerates its children at startup, from configuration or by reading the
  device, and each child is bound to its own driver by its own ID. The EtherCAT ring is the root node's bus.
- Field practice: a CODESYS device description gives every device connectors; a child attaches where interface
  names match. The EtherCAT Modular Device Profile organises the object dictionary per module (16 objects per area
  per module), lists modules in 0xF010 and identifies each by a profile number. Multi-axis CiA 402 drives repeat the
  0x6000-0x67FF range with an offset of 0x800 per axis (found in a vendor manual; the ETG.6010 directive itself was
  not retrieved). CoE exposes the assigned PDOs in 0x1C12/0x1C13 and the dictionary through the SDO Info service, so
  a layout can be read at startup. An FDI package for a modular device holds a head-station description and module
  descriptions linked by COMPONENT constructs. Each IO-Link port reports validity with a port qualifier per cycle.
- Sources: https://forge.codesys.com/drv/io-drivers/doc/Generic/ ,
  https://ethercat.org/en/downloads/downloads_715D4CF690F241FDAD437BD1C3E0E5E4.htm ,
  https://www.ethercat.org/download/documents/EtherCAT_Device_Protocol_Poster.pdf ,
  https://tgd-hw.github.io/tgmanGH/en/Manual/CZ/SW/COEFW/md/objects.html ,
  https://library.fieldcommgroup.org/62769/TS62769-5/1.2/index_60.html
- Cost: two interfaces instead of one (a device, and a bus that hosts devices), a startup phase that builds the tree
  before the image is laid out, and addressing by path for configuration and diagnostics. Parameter access through a
  parent (IO-Link ISDU through the master's mailbox) is asynchronous and needs a queue outside the period. Bears on
  D8, D1, D12.

F8. No shared loop: each machine owns its period, the generic part is a toolkit
- What: the inverted formulation. The generic part ships parts (master wrapper, kind implementations, protection
  rule building blocks, the client port) and no loop. A machine's own package writes or generates its period: which
  devices, in which order, with which rules. Adding a device for one machine edits that machine's package and adds a
  driver to the toolkit; nothing another machine runs is edited.
- Field practice: a LinuxCNC machine is a HAL file that loads components and adds their functions to threads in a
  chosen order; the distribution ships components, not a fixed loop. Soft-PLC projects are built per machine from
  libraries whose versions are resolved through placeholders that change only by "a deliberate switching to newer
  versions". Master SDKs (IgH, SOEM, commercial stacks) are libraries around which the user application writes the
  cycle.
- Sources: https://linuxcnc.org/docs/html/hal/comp.html ,
  https://dyn.manpages.debian.org/testing/linuxcnc-uspace/halcmd.1.en.html ,
  https://content.helpme-codesys.com/en/LibDevSummary/placeholder.html ,
  https://docs.openedgeplatform.intel.com/dev/edge-ai-suites/robotics-ai-suite/components/realtime_determinism/ethercat.html
- Cost: every machine carries loop code, and what all loops must do (exchange, rule evaluation when the exchange
  fails, timing) is repeated or drifts unless the toolkit provides it as a part, at which point that part is the
  shared code again in a smaller form. Testing of the loop happens per machine. Bears on D1 and D13 by removing their
  subject, on D2, D3.

## Other titles

F9. One driver per profile, a parameter file per model (CiA 402, MDP module profile numbers, IO-Link smart sensor profiles): https://icube-robotics.github.io/ethercat_driver_ros2/user_guide/config_cia402_drive.html
F10. Fixed layout catalogue: remap every device at startup to one of a few standard process-data layouts per kind, as PROFIdrive standard telegrams do: https://www.profibus.com/fileadmin/user_upload/PROFIdrive_System_Description_engl_2021_Update.pdf
F11. Small set of primitive typed interfaces (integer, float, digital, octet, axis) that drivers implement and kinds compose, as EPICS asyn does: https://epics.anl.gov/epics/docs/USPAS2010/Lectures/Asyn.pdf
F12. Self-description first: read every layout from the device at startup (SDO Info, 0x1C12/0x1C13, MDP module list, IO-Link device ID), description files only for simulation: https://www.ethercat.org/download/documents/EtherCAT_Device_Protocol_Poster.pdf
F13. Typed kinds plus a symbol server: any signal readable and writable by name with uploaded type information, for capabilities no kind covers, as ADS symbol upload and OPC UA browsing do: https://infosys.beckhoff.com/content/1033/tf6100_tc3_opcua_server/15621104779.html
F14. Pinned core: the shared loop stays, each machine's build pins a core version, and an upgrade is a per-machine decision with a compatibility range check at startup: https://content.helpme-codesys.com/en/CODESYS%20Development%20System/_rtsl_compatibility.html
F15. Device logic as sandboxed bytecode with an execution budget per period (WebAssembly with fuel, or an expression language as ecmc's in-cycle PLC objects *(unverified)*): https://arxiv.org/pdf/2503.07553
F16. Driver conformance kit: every driver ships a slave emulator built from the same description and must pass a fixed test suite against the unmodified core, replacing review of core changes: https://github.com/leducp/KickCAT
F17. Protection rules as a configured block network over named signals instead of code in drivers or core: https://www.plcnext-community.net/robohelp/infocenter/te/PLCnext_Runtime/Global_Data_Space_configuration.htm
F18. Vendor-neutral axis reference: drivers only fill and read one axis struct each period; all axis behaviour is one shared function-block set, as PLCopen AXIS_REF: https://plcopen.org/system/files/downloads/plcopen_motion_control_part_1_version_2.0.pdf
F19. Adopt an existing runtime as the core (ros2_control, LinuxCNC HAL, a soft PLC) and make the server a client of its symbol or interface layer: https://control.ros.org/jazzy/doc/ros2_control/hardware_interface/doc/hardware_interface_types_userdoc.html
F20. Push the behaviour into the devices: choose and parameterise devices (drive-internal profile modes, safety logic in the safety PLC, sensor profiles) so the server only needs generic I/O and existing kinds: https://www.profibus.com/technology/profidrive
F21. Per-device startup scripts in a hardware library: a model is a script of configuration commands selected by name in the machine config, as ecmccfg does: https://paulscherrerinstitute.github.io/ecmccfg/manual/general_cfg/ethercat_advanced

## Searches

No name from the brief was used in any query.

| # | Query (shortened) | What it turned up |
|---|---|---|
| 1 | ros2_control EtherCAT driver generic plugin slave YAML | `GenericEcSlave` and `EcCiA402Drive` plugins, one YAML per slave, modules declared by plugin name and bus position |
| 2 | LinuxCNC EtherCAT generic slave XML pdo entries pins | `type="generic"` maps PDO entries to pins without code; `complexEntry`; experimental config generator with known defects |
| 3 | EtherCAT ENI file init commands generated from ESI | ENI compiled from ESI by a tool; holds topology, init commands per transition, cyclic commands |
| 4 | EPICS device support, driver support, asyn | generic device support for standard records; a driver implements standard interfaces only |
| 5 | ETG.5001 modular device profile | object dictionary per module, 16 objects per area, 0xF000/0xF010, device and module profile numbers; spec is members-only |
| 6 | IO-Link IODD interpreter process data decoding | IODD describes structure, bit fields, units; interpreter tools; port qualifier per cycle; separate transport from decoding |
| 7 | ros2_control command/state interfaces, pluginlib | resource manager loads components by plugin; interfaces named `<joint>/<type>`; controllers request them at init |
| 8 | TwinCAT 3 TcCOM module concept | cyclic interface registered with a task; data areas; process image mappings between modules |
| 9 | PLCopen motion control AXIS_REF | axis reference "not coupled to a physical drive"; vendors implement the block set; mapping mechanism not shown |
| 10 | LinuxCNC HAL components pins threads addf | component = pins + functions; `addf` order = execution order; `net` connects pins |
| 11 | Rust EtherCAT derive macro PDO struct | `ethercrab-wire-derive` bit-level packing (experimental); `ethercat-esi` parser; no typed-subdevice generator found |
| 12 | OPC UA device model, FDI package, EDD | base device model; FDI server builds its model from the EDD; modular devices via COMPONENT |
| 13 | CODESYS runtime I/O driver, device description | driver = device description XML + function block; connectors with matching interface names; versioned |
| 14 | Beremiz EtherCAT ESI code generation | not confirmed; found slave-side generators only |
| 15 | SiLA 2 feature definition gRPC | core vs features; XML feature files; code generated for server and client |
| 16 | Zephyr driver model devicetree bindings out-of-tree | YAML bindings matched by `compatible`; modules ship own bindings; reported link problems for out-of-tree drivers |
| 17 | ecmc EPICS EtherCAT hardware configuration scripts | per-device startup scripts selected by name; component library for SDO configuration |
| 18 | PLCnext Global Data Space ports | IN/OUT ports, connections in a config file, consistency per task call, fieldbus data as ports |
| 19 | WebAssembly real-time PLC sandbox | WCET analysis for Wasm modules (2026), Wasm extensions in process control (early), fuel-based deterministic interruption |
| 20 | CoE SDO Info, 0x1C12/0x1C13 at startup | index ranges and SDO Info service confirmed; no source for a master's discovery sequence |
| 21 | CiA 402 multi-axis offset 0x800 | confirmed in a vendor object library; ETG.6010 not retrieved |
| 22 | ros2_canopen proxy driver EDS | bus YAML picks a driver per node; proxy driver for devices without a profile; CiA 402 driver for drives |
| 23 | EtherCAT simulation virtual slaves | open-source stack with software slave controller and network emulator; commercial simulators driven by ENI; one in-memory slave simulator for tests |
| 24 | IEC 61499 service interface blocks, 4diac I/O | device-specific block libraries vs generic I/O blocks addressed by string; I/O configured in its own resource |
| 25 | Module Type Package VDI 2658 | module description with services; orchestration layer; vendor sources only |
| 26 | Capability, skill, service model | capability = description, skill = invocable function, service = offering; state machine per skill |
| 27 | EtherCAT master, shared process image, several processes | building blocks only (domains, single owner of the master); no source for the multi-process design |
| 28 | CODESYS library placeholder, version pinning | placeholders change only on deliberate switch; compatibility range between description and runtime |
| 29 | PLC task watchdog, fault isolation | vendor-specific: task stop vs controller stop; not defined by IEC 61131-3 |
| 30 | Linux IIO channels, driver without core change | channels declared in the driver; probe/register pattern |
| 31 | LinuxCNC EtherCAT adding a driver | one file per device with `types[]` and `ADD_TYPES`; earlier versions needed core edits |
| 32 | PROFIdrive standard telegrams, application classes | six application classes, standard telegrams exist; layouts not retrieved |
| 33 | ADS symbol access by name, symbol upload | read/write by symbol path, symbol and type upload, slower than index access |
| 34 | ros2_control EtherCAT driver developer guide | "Creating a new device driver" page exists; contents not retrieved |
