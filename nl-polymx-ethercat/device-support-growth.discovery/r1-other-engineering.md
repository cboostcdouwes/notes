# Discovery H: other kinds of engineering and computing

Input: `brief-problem.md` only (problem and requirements D1 to D13). Lens: fields outside industrial automation where a
shared part stays stable while support for unforeseen things keeps being added. Options are not ranked or judged.
Statements marked *(own knowledge)* were not confirmed by a search result.

## Reformulations

What other fields call this problem:

| Field | Their name for it | What they hold fixed |
|---|---|---|
| Operating systems | driver model; in-tree versus out-of-tree drivers; stable driver interface | bus/device/driver matching, the system-call boundary |
| Computer buses (USB, virtio) | device classes, class compliance, feature negotiation | descriptors, class requests, feature bits |
| Audio software | plugin API with a real-time process callback | the callback contract and its thread rules |
| Graphics, display servers | extension mechanism, extension promotion | a small core protocol plus a registry of extensions |
| Network equipment | data plane / control plane split; the narrow waist (spanning layer) | the per-packet fast path |
| Avionics | incremental certification through time and space partitioning | the partition scheduler and health monitor |
| Compilers, language theory | retargetability; the expression problem | the target-independent part; the type of a variant |
| Databases | catalog-driven extensibility | the executor; types and operators are catalog rows |
| Cluster software | in-tree to out-of-tree plugin migration | a plugin wire interface |
| Spacecraft software | electronic data sheets; component/port/topology models | the framework and the generators |

Furthest from the brief but serving the same purpose: avionics certification (adding one application without
re-verifying the others), network architecture (the hourglass), language theory (the expression problem: new variants
and new operations added independently, statically typed, without touching existing code; D7 and D1 together are this
problem with device models as variants and kinds/commands as operations).

Other formulations:

- **Wider.** What is the weakest shared layer such that everything below it (devices) and above it (clients, machines)
  can vary without it changing? Beck's hourglass theorem states the trade: a weaker spanning layer admits more
  implementations below it and supports fewer applications above it without extension
  (<https://arxiv.org/pdf/1607.07183>). Wider still: is the effect of a change bounded by structure (nobody edits the
  core), by isolation (a fault can't reach the core), or by verification (a change is proven not to alter behaviour)?
- **Narrower.** What does the cycle thread have to know about a device to do one exchange and evaluate the guards (D4)?
  Bytes, offsets, guard predicates. Everything else is a candidate to leave the shared code. And for D12: at which
  textual places do two device branches meet (lists, enums, match arms, protocol files, build manifests)?
- **Inverted (the need goes away).** (a) Adding a device takes no code because the device, or a data file for its
  model, describes itself. (b) Editing shared code is harmless because each machine pins the core version it was
  qualified with and a replay proves a new version equivalent. (c) Unknown devices don't occur because only devices
  that fit an existing profile are bought.

## Worked-out options

H1. Fixed fast path with a rule table; device logic off the cycle thread

- **What.** The cycle thread does three things: exchange the process image, evaluate a table of guard rules against
  it (match on input bits/values, action on output bytes), and publish a snapshot. It contains no device code. All
  device logic (state machines, naming, unit conversion, startup configuration) runs outside the cycle thread, reads
  the latest snapshot, writes a staged output image, and installs its guard rules into the table at startup. The
  handoff in both directions is a lock-free latest-value buffer.
- **From.** Network equipment: the data plane forwards per packet from match-action tables; the control plane, which
  holds the complex and changing logic, only programs those tables; a table miss goes to a slow path on a CPU
  (<https://par.nsf.gov/servlets/purl/10466536>, <https://arxiv.org/pdf/2405.09499>). Handoff mechanism from audio and
  game engines: single-producer single-consumer triple buffer
  (<https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/Core/TTripleBuffer>,
  <https://codeberg.org/BillyDM/triple_buf_64>).
- **Cost carried over.**
  - Device logic sees inputs and delivers outputs one or more periods late, with jitter from a non-real-time thread.
    Per-period setpoint streams (a drive in a cyclic position mode) need either a second real-time thread for device
    code or setpoint generation expressed as a fast-path primitive, which is shared code again.
  - The rule vocabulary is the shared code that can still grow (D1, D13): each guard that the vocabulary can't express
    is a core change. D4 holds only for rules in the table.
  - D6 holds by construction for the cycle thread; a stalled driver shows as stale outputs, so the fast path needs a
    staleness rule per driver.
  - D5: drivers run unchanged against a simulated image. D8: the safety PLC layout and the IO-Link ports are resolved
    outside the cycle thread, the fast path sees only offsets.

H2. Device support as a verified, bounded program run by a fixed interpreter

- **What.** A device model's in-cycle behaviour is a program in a restricted language (no unbounded loops, no
  allocation, no blocking calls), checked for termination and memory safety when loaded, and executed each period by
  an interpreter or compiler that is part of the core and does not change per device. The core exposes a fixed set of
  helper calls (read/write image bytes, read time, emit event).
- **From.** eBPF: the kernel is extended without changing kernel source; the verifier rejects any program it cannot
  prove terminates; loops are bounded; programs accepted by one kernel version stay accepted by later ones
  (<https://docs.ebpf.io/linux/concepts/verifier/>, <https://docs.ebpf.io/linux/concepts/loops/>,
  <https://lwn.net/Articles/795402>). ACPI: hardware-specific control methods ship as AML bytecode in firmware and a
  generic interpreter in the OS runs them (<https://uefi.org/specs/ACPI/6.6/Frontmatter/Overview.html>,
  <https://learn.microsoft.com/en-gb/windows-hardware/drivers/kernel/acpi-driver>).
- **Cost carried over.**
  - A language, a verifier and an interpreter have to be chosen or built and then are the shared core (D13). The
    verifier rejects some correct programs (LWN source above).
  - Driver authors lose the host language's types, libraries and debugger inside the cycle part. Startup logic
    (SDO configuration, reading the safety PLC layout) either stays in host code or needs the language to cover it.
  - The helper-call set is the place that grows when a device needs something new (D1).
  - D6 holds by construction. D5: the same program runs under simulation. D12: one program file per model. D11
    (not wanted) comes along for free.

H3. Descriptor-interpreting class engines: per-model data, no per-model code

- **What.** One generic engine per kind. A model is supported by a descriptor: a data record stating which fields of
  the process image carry which standard meaning ("usage"), their units and scaling, how many instances of which kind
  the device contains, and its startup configuration sequence. The engine parses descriptors at startup and builds its
  tables. A descriptor can also be produced at run time from what the device reports. Deviating models get an entry in
  a quirks table instead of code.
- **From.** USB HID: the device sends a report descriptor defining format and meaning of its data; the OS class driver
  parses it and creates one logical device per top-level collection; "most of the time everything just works, without
  the need to have specialized code in the kernel for every mouse model"; wrong descriptors are handled as quirks
  (<https://docs.kernel.org/hid/hidintro.html>, <https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/>).
  Spacecraft: CCSDS SOIS electronic data sheets describe a device's data formats, conversions, limits, protocols and
  state machines in XML, with implementation generated from them
  (<https://www.esa.int/Enabling_Support/Space_Engineering_Technology/Electronic_Data_Sheets_a_common_language_for_space>,
  <https://software.nasa.gov/software/LEW-19710-1>).
- **Cost carried over.**
  - The descriptor vocabulary and the kind engines are shared code; a model whose behaviour differs (a different drive
    state machine, a different homing sequence) changes an engine or adds a quirk type (D1). The two axis-drive kinds
    in D8 are the first test of whether one engine covers both.
  - D8 mapping: several axes per device is several collections in one descriptor; the safety PLC is a descriptor built
    from the device at startup; the IO-Link master is a descriptor that contains child descriptors per port; startup
    SDOs are a sequence in the descriptor.
  - D9: the descriptor is the one place per model. D12: one file per model. D7: all devices of a kind share one
    engine, so client code is identical by construction; a capability no usage covers needs a new usage (shared).
  - D5: the engines are the real code and run under simulation; the simulator can be driven from the same descriptor.

H4. Bus, driver and class objects with nested buses, multi-function cells and link-time registration

- **What.** The core holds three things: a table of buses, a match from device identity to driver, and the per-period
  call into bound drivers. A driver's `probe` receives a device and registers zero or more function instances with a
  class (kind) library that lives outside the core. A driver can itself be a bus: it enumerates what is behind it and
  hands those children back to the same matching. Drivers and classes enter the build through a linker-collected
  slice, so no file lists them.
- **From.** Linux driver model: buses keep a device list and a driver list; adding to either triggers matching through
  the bus's compare callback, then `probe` (<https://docs.kernel.org/6.8/driver-api/driver-model/index.html>).
  Multi-function devices: a parent driver registers an array of cells and the core creates one child device per cell
  (<https://elixir.bootlin.com/linux/v3.14/source/include/linux/mfd/core.h>); USB composite devices expose several
  functions, each handled by its own driver
  (<https://android.googlesource.com/kernel/common/+/b10dd066ea063/include/linux/usb/composite.h>). Registration
  without a central list: `linkme` distributed slices (Linux, macOS, Windows, no code before `main`) and `inventory`
  (<https://docs.rs/crate/linkme/0.3.5>, <https://docs.rs/crate/inventory/latest>; reported linker breakages:
  <https://internals.rust-lang.org/t/global-registration-a-kind-of-pre-rfc/20813>).
- **Cost carried over.**
  - Driver code runs on the cycle thread; D6 rests on tests and review.
  - D8 mapping: multi-axis drive is a parent with one cell per axis; the IO-Link master is a bus driver with sensors
    as children matched like any device; the safety PLC's `probe` reads the layout and registers what it finds;
    startup SDOs belong to `probe`.
  - D12: a driver is one directory; the linker slice removes the shared list. A crate that is only linked for its
    registrations can be dropped by the linker unless referenced *(own knowledge)*; each machine's binary crate then
    names its driver crates once.
  - D3: core, class libraries, drivers and machine are separate crates from the start.
  - The class libraries carry the kind interfaces; they are shared among drivers of that kind but are not run by
    machines that have no device of that kind.

H5. Named, versioned extension interfaces with a promotion path

- **What.** The core client protocol knows only "device" and a registry call that lists, per device, the names and
  versions of the interfaces it implements. Every kind is such an interface, defined in its own interface-description
  file from which client and server stubs are generated. A capability no kind covers starts as an interface named
  after its vendor or model, in a file next to the driver, with its own generated typed client. When a second model
  needs the same thing it is promoted: a new interface under a neutral name, the old name kept as an alias until its
  clients are gone.
- **From.** CLAP audio plugins: host and plugin each expose `get_extension(id)` with string IDs; a plugin built against
  one 1.x loads in any 1.y host; IDs are unique and carry a version in case the ABI breaks
  (<https://sources.debian.org/src/lsp-plugins/1.2.5-1/modules/lsp-3rd-party/include/clap/plugin.h>). Wayland:
  functionality outside the core protocol ships as XML protocol files with generated bindings and moves through
  experimental, staging and stable directories; the major version is part of the interface name
  (<https://android.googlesource.com/platform/external/wayland-protocols/+/8763980daa8a599e5735e32656824874862fb757/freedesktop.org/README.md>).
  Vulkan: vendor, multi-vendor (EXT) and Khronos (KHR) extensions, many later promoted to core; one XML registry is
  the canonical definition from which headers are generated
  (<https://docs.vulkan.org/spec/latest/appendices/extensions.html>,
  <https://registry.khronos.org/vulkan/specs/1.3/registry.html>).
- **Cost carried over.**
  - Addresses the open part of D7: an unforeseen capability changes the protocol only by adding a file and a service;
    the port and the core protocol stay. Client code for an un-promoted capability is model-specific until promotion,
    and promotion is a rename that clients follow.
  - Clients must ask the registry before use, or generated code must do it; a wrong interface for a device is caught
    at compile time only if device-to-interface facts are also available at client build time (generated from the
    machine configuration).
  - D12: one interface file per kind or capability. D1: the core protocol holds no kind.
  - Says nothing about the cycle thread; combines with any option that does.

H6. Time- and space-partitioned drivers with a health monitor

- **What.** Each driver (or each device family) runs in its own partition: a process or thread with its own memory
  and a fixed time budget inside the period. The core is the scheduler, the exchange, the guards and a health monitor.
  A partition gets its input slice of the image, runs, and hands back its output slice. If it overruns or crashes, the
  monitor applies that partition's policy (hold last outputs, write safe outputs, restart from a fresh copy) and the
  period goes on for the rest.
- **From.** ARINC 653 integrated modular avionics: applications in partitions with robust time and space isolation so
  that one application's functional and timing behaviour is unaffected by the others, which is what lets a change be
  assessed without re-verifying the whole system
  (<https://personals.ac.upc.edu/equinone/docs/2014/emsoft_2014.pdf>,
  <https://cs.york.ac.uk/rts/static/papers/R:Nicholson:2000.pdf>,
  <https://www.faa.gov/sites/faa.gov/files/aircraft/air_cert/design_approvals/air_software/AR-07-48.pdf>). MINIX 3:
  drivers as unprivileged processes, a reincarnation server restarts a failed one from a fresh copy by policy table;
  restart loses driver state, which matters for stateful devices
  (<https://minix3.org/docs/jorrit-herder/dsn-dccs07-talk.pdf>,
  <https://usenix.org/event/osdi08/tech/full_papers/david/david.pdf>).
- **Cost carried over.**
  - D6 is "could, at low cost"; this option's cost is a shared-memory image, a per-period wake/wait per partition, a
    budget per partition, and a policy per partition. Process isolation catches memory faults and panics; thread-only
    partitions catch overruns but share an allocator and an address space.
  - D10: real-time scheduling and shared memory differ between Linux and Windows; two implementations of the
    partition layer, or reduced guarantees on Windows.
  - D4: guards stay in the core and keep acting when a partition is down.
  - A drive's state lives in the partition; restart policy has to say how it is rebuilt from the device.
  - D5: partitions run unchanged against a simulated image. D12 and D3: a partition is a separate build unit.

H7. Entity-component tables with scheduled systems

- **What.** A device function is an entity (an ID). Data about it sits in typed component tables (one table per
  component type: axis state, digital input bank, safety status). Behaviour is "systems": functions that declare which
  component types they read and write and run once per period over all rows that have them. Supporting a model means
  adding component types and systems and inserting rows at startup; the period loop is "run the schedule" and never
  names a component. A kind is a set of component types; a client query is a table lookup by name and type.
- **From.** Game engines: entity-component-system separates identity, data and behaviour; a system acts on every
  entity matching its query, so new component types do not change the loop; structural changes are deferred to flush
  points (<https://en.wikipedia.org/wiki/Entity_component_system>,
  <https://docs.unity3d.com/Packages/com.unity.entities@1.4/manual/optimize-structural-changes.html>,
  <https://github.com/bevyengine/bevy/pull/10756>). Flight software: F Prime components connect by ports in a topology
  file; rate groups call components each cycle; a slip is reported when the work overruns the period
  (<https://fprime.jpl.nasa.gov/v3.6.0/docs/user-manual/overview/port-comp-top/>,
  <https://nasa.github.io/fprime/UsersGuide/best/rate-group.html>).
- **Cost carried over.**
  - The shared core becomes an ECS runtime (written or taken as a library) plus the schedule. A general-purpose ECS
    library allocates on structural changes; all rows have to exist before the first period.
  - System order within a period (decode inputs, kind logic, guards, encode outputs) is declared by constraints
    between systems; two drivers can add constraints that conflict, visible only when the schedule is built.
  - D8 mapping: a multi-axis drive is one device entity with several axis entities; IO-Link sensors are entities with
    a parent relation to a port; the safety PLC inserts rows from the layout it reads.
  - D7: all axes share one command system, so client code is the same per kind. D12: a driver is a plugin that adds
    types and systems in its own files. D6 is not helped.

H8. Make core changes harmless instead of rare: pinned core per machine, conformance kit, replay equivalence

- **What.** The inverted formulation. The shared code may change whenever a device needs it; a running machine is not
  exposed because it builds against the core version it was qualified with (a version pin) and moves to a newer one
  only by choice. Two tools make moving cheap: a conformance kit that every driver and every core version must pass
  (same tests for all drivers of a kind), and recorded process-image traces from each machine that are replayed
  through a new core in simulation, with the outputs compared.
- **From.** Linux: no stable in-kernel interface; whoever changes an interface fixes every in-tree driver in the same
  change (<https://docs.kernel.org/7.1/process/stable-api-nonsense.html>); long-term branches that products pin and
  update after their own testing; "no upgrade ever breaks anything that is working", enforced by reverting
  (<https://docs.kernel.org/process/handling-regressions.html>,
  <https://source.android.com/docs/core/architecture/kernel/releases>). FoundationDB: the whole system runs
  deterministically in one thread with network, disk and time replaced, every change is tested there, failing seeds
  are replayed (<https://apple.github.io/foundationdb/testing.html>). Per-interface conformance suites for
  out-of-tree plugins: Kubernetes CSI (<https://www.kubernetes.dev/resources/keps/625/>).
- **Cost carried over.**
  - D1 as worded (changes get rarer) is not met; its stated reason (risk and cost per change to other machines) is
    addressed by pinning and replay. Whether that satisfies "a core that is done gives stability" is the user's call.
  - Several core versions are in the field at once; a fix needed by an old machine is either back-ported or forces
    its upgrade.
  - D5 already asks for the full stack under simulation; replay adds trace recording on the machines and a
    deterministic core (no wall-clock or thread-order dependence in the compared outputs).
  - D12 is not helped: branches still meet in the shared code, the kernel's rule only says who repairs the drivers.
  - D3: separate repos make the pin natural (a dependency version); the "fix all drivers in the same change" rule
    needs all drivers visible to whoever changes the core.

## Other titles

H9. Single-source model records with generators: one record per device model, from which image accessors, startup sequences, simulator model and client stubs are generated (LLVM TableGen <https://llvm.org/docs/TableGen/BackEnds.html>; Vulkan `vk.xml`).
H10. Sans-I/O drivers: a driver is a pure state machine from input bytes and a time value to output bytes and events; the core owns all I/O and the clock (<https://sans-io.readthedocs.io/how-to-sans-io.html>).
H11. Out-of-tree plugin interface with an in-tree shim: drivers get their own repository and release cadence behind a wire interface; existing in-tree ones are redirected to it (Kubernetes CSI migration <https://kubernetes.io/blog/2019/12/09/kubernetes-1-17-feature-csi-migration-beta/>).
H12. Feature-bit negotiation between core and driver: each side offers a feature set, unknown bits are ignored, so core and drivers of different ages work together (virtio <https://www.oasis-open.org/archives/virtio/202304/msg00002.html>).
H13. Enumerable typed controls for what no kind covers: a device lists controls with ID, type, range and step; standard IDs for common ones, a private ID range per driver (V4L2 <https://docs.kernel.org/5.16/userspace-api/media/v4l/vidioc-queryctrl.html>).
H14. Catalog-driven core: kinds, commands and value types are rows that drivers insert into a catalog the core reads; the core has no hard-coded list (PostgreSQL <https://www.postgresql.org/docs/16/extend-how.html>).
H15. Byte-level waist: the shared core knows only process-image bytes, offsets and the period tick; names, kinds and the client protocol all sit above it (hourglass model <https://arxiv.org/pdf/1607.07183>).
H16. Real-time contract checked by a tool at test time: driver entry points marked non-blocking, a sanitizer fails the simulated run on allocation or lock (RealtimeSanitizer <https://clang.llvm.org/docs/RealtimeSanitizer.html>; Rust wrapper, Linux and macOS only, <https://docs.rs/rtsan-standalone>).
H17. Sanctioned bypass lane: a "complex driver" slot with direct access below the standard layers for devices the standard kinds can't express, kept apart from them (AUTOSAR complex device drivers <https://software-dl.ti.com/mcu-plus-sdk/esd/PLATFORM_SW_MCAL/AM263x/latest/src/Overview_of_MCAL.html>).
H18. Typed solution to the expression problem: kinds as interfaces and models as implementations arranged so both can be added in new files with static checking (Wadler <https://homepages.inf.ed.ac.uk/wadler/papers/expression/expression.txt>; object algebras <https://i.cs.hku.hk/~bruno/oa>).
H19. Drop-in directory registration: one directory per device model, discovered by the build, no shared list or manifest line to edit (news-fragment pattern <https://towncrier.readthedocs.io/en/trunk/>).
H20. Sandboxed general-purpose driver code with run-time metering: drivers compiled to WebAssembly, the host cuts a call off when its fuel or deadline runs out (<https://docs.wasmtime.dev/examples-interrupting-wasm.html>).
H21. Normalising hardware in front of the device: a gateway or adapter makes every device present an already-supported profile, so the server needs no new support (class-compliant bridge devices; *own knowledge*, unlikely).
H22. Qualified parts list: only devices that fit an existing kind and descriptor are bought; a new model is a procurement decision, not a code change (*own knowledge*, unlikely).

## Searches run

No name from the brief was used in a query.

| # | Query (shortened) | Turned up |
|---|---|---|
| 1 | Linux driver model bus device driver binding | Kernel driver-model docs: per-bus device and driver lists, match callback, probe |
| 2 | CLAP audio plugin extensions get_extension real-time thread | String-ID extension lookup on host and plugin, per-method thread tags, 1.x/1.y compatibility, versioned IDs |
| 3 | Wayland protocol extensions wayland-scanner stable staging | XML protocol files, generated bindings, experimental/staging/stable lifecycle, major version in names |
| 4 | control plane data plane fast path slow path match-action | Table-driven data plane programmed by control plane; slow path for what tables can't express |
| 5 | eBPF verifier bounded loops termination | Termination as verifier rule, bounded loops, `bpf_loop`, verifier rejects some correct programs, accepted programs stay accepted |
| 6 | ARINC 653 partitioning incremental certification | Time/space partitioning isolates timing and function per application; reduces, does not remove, re-verification |
| 7 | USB HID report descriptor self-describing generic driver | Descriptor defines format and meaning; class driver parses it; quirks for wrong descriptors |
| 8 | Vulkan extension lifecycle promotion registry XML | Vendor/EXT/KHR tiers, promotion to core, `vk.xml` as canonical source for generated headers |
| 9 | entity component system new component without modifying loop | Systems run over query matches; archetype tables; deferred structural changes; component hooks |
| 10 | LLVM TableGen target description single source | One `.td` source, many generated tables, per-target inclusion; hand-written hooks remain |
| 11 | sans-io protocol pure state machine | Protocol logic with no I/O, bytes in/bytes out, time passed in from outside; Rust crates using the shape |
| 12 | Rust linkme distributed_slice inventory | Link-time and constructor-based registration without a central list; platform tables; reported linker breakages |
| 13 | RealtimeSanitizer nonblocking attribute | Run-time detection of malloc/locks in functions marked non-blocking; compile-time companion analysis |
| 14 | rtsan standalone Rust crate | Rust wrapper with `#[nonblocking]`; Linux and macOS only |
| 15 | Linux MFD cells, USB composite device | Parent driver registers cells, core creates child devices; composite device with one driver per function |
| 16 | microkernel user-space drivers MINIX reincarnation server | Driver processes restarted by policy; works for stateless faults, state lost on restart |
| 17 | V4L2 controls enumerate query | Enumerable controls with type and range; private control ID range per driver |
| 18 | Kubernetes in-tree to out-of-tree CSI migration | Reasons: a plugin bug affects the whole codebase, release coupling; shim redirects in-tree to out-of-tree |
| 19 | hourglass model narrow waist spanning layer | Beck's hourglass theorem; spanning-layer strength trades applications against implementations |
| 20 | deterministic simulation testing record replay | FoundationDB single-threaded simulation, every change tested, seed replay; no source for golden-trace diffing |
| 21 | ACPI AML bytecode control methods interpreter | Vendor behaviour in firmware bytecode, generic OS interpreter, operation regions; interpreter is large |
| 22 | virtio feature bits negotiation | Unknown bits ignored and not accepted; negotiation as the basis of forward compatibility |
| 23 | F Prime components ports topology rate group | Components, ports, topology file, generated code; rate-group slip event on overrun |
| 24 | AUTOSAR complex device driver MCAL | Layering; complex driver as the slot for what the standard doesn't define and as a migration path |
| 25 | PostgreSQL extensibility catalog-driven | Types, functions, access methods as catalog rows; contrasted with hard-coded procedures |
| 26 | expression problem Wadler | Definition, requirement list including independent extensibility, object-algebra solutions |
| 27 | Wasmtime fuel epoch interruption | Fuel (deterministic, slower) and epoch (wall-clock, about 10% overhead) limits; nothing on real-time bounds |
| 28 | Linux LTS pinning versus frozen API | No-regression rule, revert policy, vendors take LTS updates after own testing; nothing on lockfiles |
| 29 | CCSDS SOIS electronic data sheets | Machine-readable device interface descriptions; generated implementation; NASA tool set |
| 30 | real-time audio thread lock-free triple buffer | Triple-buffer implementations for latest-value handoff; wait-freedom not confirmed |
| 31 | changelog fragments towncrier merge conflicts | One file per change in a directory, assembled at release, to keep concurrent work out of one file |
| 32 | Linux "stable API nonsense" | Internal interfaces change freely; the changer fixes all in-tree drivers; only the user-space boundary is stable |
