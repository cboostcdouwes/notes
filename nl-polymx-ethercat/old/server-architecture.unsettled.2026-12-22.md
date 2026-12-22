# Server architecture: the parts that are not settled

Split off from `server-architecture.md` on 2026-12-16, when that document was cut down to what is final. Each
section below stood in it and is replaced there by a TODO heading. Nothing here is decided beyond what is marked
so.

Status words:

- **Decided**: by you, with the date. Your words are in `device-support-growth.rounds.md`.
- **Built**: exists in the trial `function-blocks.draft/` and its tests pass on the simulated ring. Built is not
  decided.
- **Carried over**: from the split proposal or its prototype, not looked at again on 2026-12-16.
- **Open**: not decided.

Code blocks are taken from the trial, comments and bodies shortened, with the file named above each.

## The start: a ring that does not match

**Open**: what the start does when the ring does not match the configuration. The proposal's answer is carried
over: stay in PRE-OP, open the port, report the mismatch, reject every command. You named a flag to allow or
reject a mismatch (2026-12-16); it is not designed.

## Devices and signals in the configuration

A configuration holds the period, the devices at their ring positions, each with a typed configuration of its
family, and each device's named signals with a typed wiring of that family. It is built in code. The
machine-file utility is one caller; a test that needs no file is another. **Decided** 2026-12-16; **Built.**

A machine built without a file (`function-blocks.draft/crates/ethercat-devices-beckhoff/tests/in_code.rs`):

```rust
let mut config = Config::new("lamp", Duration::from_millis(1));
config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
config.device(
    1,
    "EL1008",
    Terminals,
    NoConfig {},
    vec![Signal::new("PalletAtA", Channel::new(0))],
);
config.device(
    2,
    "EL2008",
    Terminals,
    NoConfig {},
    vec![Signal::new("Green", Channel::new(3))],
);
```

`function-blocks.draft/crates/ethercat-realtime/src/config.rs` and `bind.rs`:

```rust
impl Config {
    pub fn new(name: &str, period: Duration) -> Config;

    /// `factory` is the device's family; `config` and the signals' wiring are that family's types.
    pub fn device<F: Factory>(
        &mut self,
        position: u16,
        model: &str,
        factory: F,
        config: F::Config,
        signals: Vec<Signal<F::Wiring>>,
    );

    // Handles by name, for function blocks.
    pub fn input(&mut self, name: &str) -> Input;
    pub fn output(&mut self, name: &str) -> Output;
    pub fn analog_output(&mut self, name: &str) -> AnalogOutput;
    pub fn axis(&mut self, name: &str) -> Axis;
    pub fn measurement(&mut self, name: &str) -> Measured;
    pub fn target(&mut self, name: &str) -> TargetId;   // to compare with a command's target
}

pub struct Signal<W> {
    pub name: String,
    pub kind: Option<String>,    // when given, the kind the device must declare for the signal
    pub group: Option<String>,
    pub wiring: W,               // in the device's own terms: a channel, a port, an axis
}
```

Contract:

- A name is unique in a machine. It is the only way a function block or a client refers to a signal.
- Which signal sits on which channel, and its name, come from the machine file (**Decided** 2026-12-14), so a
  rewiring needs no build. This now rests on the utility, not on the realtime part.

**Open**: whether the ring's devices are listed in the machine file or in code, with only the wiring in the
file. Your leaning of 2026-12-16 is the file. Measured for that question: every driver of the current machine
in one binary costs about 0.9 MB and a few seconds of build time (`device-support-growth.rounds.md`).

## Machine file: the device crates and the decoding library

**Settled** by you on 2026-12-17: "I'd like to do away with the profile files for drivers; they should just be
code, as they are not rewritten without a build and they add unnecessary complexity." Done in the draft: every
driver states its model's facts as constants, and the device crates need the decoding library with the
`machine-file` feature only. The values were copied from 0.0.5's `server/lib/profiles/`, which the draft read
until then; the copy lasts as long as 0.0.5 does. 
- What a fault code means: **decided** by you (2026-12-17), "The fault codes are a property of the drive, so they
  should live in the driver." Done in the draft for the iX7NH and the ECOMODUL, as a table in each driver.
  **Built, not reviewed**: an axis's description carries its driver's table (`TargetInfo::fault_codes`), so a
  front end can explain a code without knowing the driver. The severity of 0.0.5's rows is not taken over:
  every row has the same one, and how failures are reported is still open.
- The iX7NH's startup objects that say what is wired to the drive: **decided** by you (2026-12-17), "Yes, build
  the named options; unstated means none wired." Done in the draft, as keys of the drive's table:
  `positive_limit` and `negative_limit` (`{ input, normally_closed }`, the ECOMODUL's shape) and
  `encoder_output_pulses`. **Built, not reviewed**:
  - No limit switch stated: startup takes the limit function off every input that has one, inputs 3 to 6
    included (0.0.5 clears inputs 1 and 2 whatever their function). An input's other function stays.
  - A stated switch the drive refuses stops the start; a limit function that cannot be taken off is logged
    only, as 0.0.5 does.
  - No encoder output pulses stated: the drive's stored value is not written. The PolyMX machine states
    0.0.5's value for its sled; whether anything is wired to that output is not known to me.
  - The modulo function follows the axis's mode since 2026-12-17: see point 15 under *Open points*.

- Machine-specific facts in the drivers, asked by you on 2026-12-17 ("What other machine-specific code
  still lives in the drivers?"), then: "Fix all the other machine-specific code left in the drivers." and
  "Move the speed and acceleration caps to the machine as limits through the same conversion layer."
  **Built, not reviewed**, in `function-blocks.draft/`:
  - The highest speed and acceleration of an axis: stated by the machine with `config.limit`, in no drive's
    table (`server-architecture.md`, *Limits*). Claude's choices:
    - No driver declares a maximum of its own for them, so that a drive's maximum cannot stand in for one the
      machine left out. The ECOMODUL checks the stated speed against what the drive takes at the start.
    - iX7NH: a highest acceleration has to be stated, or the start is refused: a stop before the first move
      brakes at it. A highest speed that is not stated means no limit.
    - ECOMODUL: a highest acceleration has to be stated, or the start is refused, as on the iX7NH. A speed
      per move: see *Axis commands on both drives* below.
    - PolyMX: the sled's limits are 0.0.5's `speed_max_uu` and `accel_max_uu` divided by `uu_per_mm`; the
      light lifts' are 0.0.5's speed and acceleration in increments.
  - iX7NH homing: every method of the manual is accepted, the stopper's torque and hold time are a table
    `stopper` that the stopper methods require and the others refuse.
  - iX7NH: a travel may start below zero.
  - iX7NH: the two timeouts are times, counted in the machine's period (`Binder::period`).
  - iX7NH modulo: follows the axis's mode, point 15 under *Open points*.
  - iX7NH: a start-up write the drive may refuse is logged with its object when it does. On the homing speeds
    see below.
  Left as they are:
  - iX7NH: every move needs a homed axis. Homing method 35 takes the present position as the reference
    without a move, for an axis that needs no run.
  - iX7NH: the sync mode is written as free run. The draft's bus has no distributed clocks, so no driver has
    another one to offer.
  - EL4002: the range of counts is the terminal's, not a machine's.
  - In a drive's table, in drive units: the iX7NH's position window and homing speeds, the ECOMODUL's homing
    speeds. A machine crate converts them itself, as the PolyMX one does for the light lifts.
- Axis commands on both drives. You (2026-12-17): "The ECOMODUL should follow the same convention as other
  axes, so it would allow a speed per move. Make the implemented axes drivers support anything the port
  supports, or give an rejection." **Built, not reviewed** (2026-12-18, by a subagent, simulated drives
  only); what each command does on each drive is in the drivers
  (`function-blocks.draft/crates/ethercat-devices-jat/src/ecomodul.rs`, `Control::apply`;
  `crates/ethercat-devices-ls/src/ix7nh.rs`, `Ix7nh::command`). Claude's choices:
  - A move that names no speed or acceleration is made at the highest the machine states, on both drives;
    with no highest speed stated it is rejected.
  - ECOMODUL: the speed and the ramps of a move travel in the process data. Each axis's RxPDO now carries
    0x6081, 0x6083, 0x6084, 0x60FF and 0x6071 beside the three objects it had, which is the eight objects the
    manual allows one PDO. This replaces the mapping that ran on the bench unit; the new one has run on no
    drive. The three profile objects are no longer written at the start.
  - ECOMODUL follows a speed (mode 3) and a torque (mode 4). A torque needs a new key of the axis,
    `rated_current`, in the drive's current scale, and is rejected without it: the manual gives the rated
    current object for another model only. Torque is taken as proportional to current.
  - ECOMODUL hold and resume: made by the driver (a quick stop that keeps the move, then the move again),
    since every halt option of the drive switches it off.
  - ECOMODUL rejects a move with speed changes. It could be made by the driver as on the iX7NH; not built.
  - iX7NH takes `Enable` and `Disable`. `Disable` switches the power stage off at once, not braked.
  - Whether an axis keeps its reference while its power stage is off is stated by the machine (you,
    2026-12-18: "An axis keeping or losing the reference is a machine decision. Should an axis
    configuration have a capabilities option?"; capabilities are "what the machine states about an axis";
    may the machine overrule a drive that loses its position by itself: "no"). **Built, not reviewed**, as
    Claude read it:
    ```rust
    // In the machine's code. Provisional names.
    config.configure(light, AxisSetup { keeps_reference: true, ..Default::default() });

    // What a driver gets, once per target before the start touches the bus, and what it answers.
    fn stated(&mut self, target: Local, stated: &Stated) -> Result<Taken, String>;
    pub struct Stated<'a> { pub limits: &'a [(Quantity, Limits)], pub turn: Option<NonZeroU32>, pub keeps_reference: bool }
    pub struct Taken { pub wraps: bool, pub keeps_reference: bool, pub commands: &'static [AxisCommandKind] }
    ```
    Claude's choices:
    - Unstated means the reference goes when the power stage is off, asked for or not. This changes the
      ECOMODUL, which kept it; the PolyMX crate now states it for the lights, with the worm screw as its
      reason (`polymx-machine/src/lib.rs`, taken from the comment that was in the driver).
    - `Device::stated` replaces `Device::endless` and `Device::limits`: one value with every stated fact
      of a target, and one answer saying which of it the driver does itself. A further fact adds a field
      to each and no method. A fact a driver does not answer counts as not taken.
    - A kept reference the driver does not take stops the start as a problem of the configuration. That
      is where a drive that loses its position by itself is not overruled; both built drivers take it.
    - A fault still takes the reference on both drivers, and so does a homing run that was cut off,
      whatever the machine states.
    - iX7NH with a kept reference: nothing that would move the axis is taken before the drive is back
      in Operation Enabled (`not_enabled`), so no move waits for the power stage and starts by itself.
      Its `motion_interrupted` condition is `power_lost` since 2026-12-21 (point 15).
    - One configuration per axis since 2026-12-21 (you: "Could the capabilities be a simple part of the
      axis configuration?", and "Yes" to building it): `Config::configure(axis, AxisSetup { mode,
      keeps_reference, commands })` replaces `Config::mode` and `Config::capabilities`; every field has
      a default, so a plain linear axis needs no call. Conversions and limits stay the calls every
      signal has. Claude's choice: the name `AxisSetup`, because each drive crate has an `AxisConfig`
      for its table in the machine file.
    - Not in the description for clients.
  - A move by a distance reaching a driver is rejected by both: the cycle resolves it before.
  **Not verified** on a drive or in the manual's text: the ECOMODUL's ramps in mode 3, its status bits and
  quick stop in mode 4, a change of mode at standstill, an unpowered axis given speed 0 in the process data;
  what the iX7NH does on a disable in motion.
- Why the iX7NH is said to refuse the homing speeds, asked by you on 2026-12-17: not established that it
  does. The manual gives 0x6099:01 and :02 as writable. 0.0.5's code comment says the drive refuses them;
  0.0.5's `docs/knowledge/hardware-qualification.md` (HQ-08) records one abort per start, "attempt to write a
  read-only object", without the object, and names 0x1C32:01, 0x1C33:01, 0x6067 and 0x6099:01/02 as
  candidates. The draft logs the object of every refused write, so one start on the rig names it. The
  simulated drive still refuses 0x6099.
- Other drives against the interface, asked by you on 2026-12-17 ("Search for another ethercat drive that has
  not been implemented yet, and see if it could be implemented with the existing interface. Could the standard
  ethercat drive interface be used as a reference?"). From manuals only, nothing built; the search's working notes,
  with the sources, are `other-drives-against-the-interface.notes.md`.
  - Fit without a change to the interface: Panasonic MINAS A7B and maxon EPOS4, both CiA 402 over CoE with
    profile position and homing in the drive. A driver is a variant of the iX7NH's. The EPOS4 has no free-run
    sync mode.
  - Fits with work in the driver: Beckhoff EL7041 stepper terminal. No CiA 402 state machine, speed in parts
    of its range, ramps as times; no torque, fault code or safe-torque-off to report.
  - Do not fit: Beckhoff EL72x1 (cyclic modes only, needs distributed clocks, homing by the master) and
    Beckhoff AX5000 (Servo over EtherCAT mailbox, two sync signals).
  - What is missing, by how many of them it stops: distributed clocks in `Bus`; a setpoint generator in the
    cycle for drives that only follow a position per period; Servo over EtherCAT; a mailbox for a device
    after the start; and in the commands a separate deceleration, jerk, a torque limit during a move, a ramp
    for a followed speed, touch probe, a second encoder, following error.
  - The standard (IEC 61800-7-201 for the CiA 402 profile, -301 for its EtherCAT mapping; the ETG's
    implementation guideline ETG.6010 could not be read) as a reference: usable for the driver side, where it
    names the objects and the state machine. It requires the cyclic position and velocity modes only; profile
    position and homing are optional, so a conforming drive may lack what `MoveTo` and `Home` rest on. It has
    no equivalent of `MoveBy` as built here, of a move with speed changes, of the not-homed, idle and moving
    states, of limits or of conversions.

## Realtime part and device family

**Carried over** from the trial of 2026-12-14 (tried, never chosen among the options of
`device-support-growth.md`); typed configuration added 2026-12-16. Calls:
`function-blocks.draft/crates/ethercat-realtime/src/device.rs`.

A family gives a factory. The factory says which models it covers, recognises a device on the ring, and binds a
device from a typed configuration and the typed wiring of its signals. The cycle then calls the device:

| Call | When | Contract |
|---|---|---|
| start-up | At three moments of the ring's start: in PRE-OP, before SAFE-OP with the image laid out, in OP before the first cycle | May block; may read and write SDOs and registers; an error ends the start and names the device |
| decode | Every cycle after a good exchange | Turns the input image into readings; no blocking, no allocation |
| apply | For a command to one of its signals | Accepts or rejects with a reason; changes only its own state |
| accepts without exchange | For a command while the ring is not exchanging | Says whether the command makes sense then |
| encode | Every cycle | Writes the output image for the next exchange |

`function-blocks.draft/crates/ethercat-realtime/src/device.rs`:

```rust
/// One or more device models that share a configuration type.
pub trait Factory: Send + Sync + 'static {
    type Config;   // what a device of these models is configured with, beyond its signals
    type Wiring;   // what wires one signal to a device of these models

    fn models(&self) -> Vec<&'static str>;

    /// Whether what the ring reports at the device's position is this model.
    fn is(&self, model: &str, found: &Identity) -> bool;

    /// Once, when the device is added to the configuration, before the bus is touched.
    /// Checks the configuration and declares one target per entry of the binder.
    fn bind(
        &self,
        model: &str,
        config: Self::Config,
        binder: &mut Binder<Self::Wiring>,
    ) -> Result<Box<dyn Device>, String>;
}

pub enum Moment {
    PreOp,          // mailbox up, process data not laid out: mapping and parameter objects
    BeforeSafeOp,   // process image laid out
    Op,             // before the first cycle
}

pub trait Device: Send + 'static {
    /// Once per moment, in ring order. An error stops the start.
    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String>;

    /// After every successful exchange: inputs to readings.
    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo);

    /// A client's command or a function's set for one of the device's targets.
    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason>;

    /// Whether this command is taken although the last exchange failed.
    fn accepts_without_exchange(&self, target: Local, value: &Value) -> bool;

    /// Every cycle, also after a failed exchange: the outputs for the next exchange.
    fn encode(&mut self, outputs: &mut [u8]);
}

/// What a device can do to itself during the start. Blocking; never available in a cycle.
pub trait Startup {
    fn identity(&self) -> &Identity;
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError>;
    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError>;
    fn register_write(&mut self, address: u16, data: &[u8]) -> Result<(), BusError>;
    fn image_sizes(&self) -> (usize, usize);   // (inputs, outputs), from BeforeSafeOp
    fn expect_image(&self, inputs: usize, outputs: usize) -> Result<(), String>;
}
```

`startup`, `apply`, `accepts_without_exchange` and `encode` have default bodies, so an input terminal writes
`decode` only.

The simulated device of a model (`function-blocks.draft/crates/ethercat-realtime/src/sim.rs`):

```rust
pub trait SimDevice: Send + Any {
    fn identity(&self) -> Identity;
    fn image_sizes(&self) -> (usize, usize);

    /// The object dictionary. An object the real device lacks is refused with the same abort code.
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32>;
    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32>;
    fn register_write(&mut self, address: u16, data: &[u8]);

    /// The ring asks for SAFE-OP. A real device that refuses names why.
    fn enter_safe_op(&mut self) -> Result<(), String>;

    /// One cycle: take the outputs, advance by `period`, produce the inputs.
    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration);
}
```

Contract:

- The cycle names no model and reads no value. A device declares its signals when it is bound and the cycle
  addresses them by number.
- A device refuses the start itself when the ring granted an image it cannot work with.
- An IO-Link sensor's driver runs in the realtime part (**decided** by you, 2026-12-17, as the draft has it):
  the sensor's crate implements `IoLinkSensor`, and the EL6224 device calls its `decode` in the cycle. Nothing
  of it runs at the non-realtime end. The decision names IO-Link sensors; a serial device behind a terminal is
  not in it.
- Where the trait lives (**decided** by you, 2026-12-17): "Move the IoLinkSensor trait to
  `ethercat-devices-iolink` and implement all common smart sensor profile layouts there. The beckhoff crate
  will get an iolink feature." Done in the draft: the crate names no master; the EL6224 is behind the Beckhoff
  crate's `iolink` feature. The ILR1040 is in the IO-Link crate since your "Move the ilr1040 into the iolink
  crate" of the same day; the Micro-Epsilon crate is gone from the draft. **Built, not reviewed**, Claude's
  choices:
  - The trait grew, since the profile's layouts carry more than one measurement: a device states its
    signals (`signals()`: name, kind, unit), each a measurement, a level it sends or a level it takes;
    `decode` and `encode` work on one value per signal. A machine-file signal on a master names the port and,
    for a device with several signals, the device's signal (`signal = "SSC.1"`).
  - The profile's layouts (2nd edition, version 1.2, annex C; the document was read) are data in
    `smart_sensor.rs`, and one type, `ProfileSensor`, is a device that follows the profile: identity, input
    layout, output layout, units. All input and output layouts of annex C are there, the four with a
    floating point measurement included.
  - A substitute value (out of range below or above, no measurement data) and a value outside the profile's
    limits read as no measurement. The direction of an out-of-range is lost.
  - The uncertainty flag is a signal of its own, a level, on a device that has it.
  - An integer measurement is read as its count times ten to the power of the scale octet beside it, so the
    value is in the unit the device's definition states. A floating point measurement is read as it is sent.
  - Signal names are the profile's item names (`MDC`, `SSC.1`, `CSC`), with the channel's number where a
    device has several channels (`MDC2`, `SSC2.1`).
  - The process data length byte was read wrongly in the draft and in 0.0.5: with bit 7 set the count is the
    octets less one (Beckhoff's documentation of 0x80n0:24 says the same). The ILR1040 sends six octets; what
    the draft called "the status byte the master appends" is the sensor's own sixth octet. The bytes on the
    bus are unchanged.
  - EL6224: carries any process data length (32-bit PDO entries, then 8-bit ones; six octets give the
    mapping 0.0.5 uses on the rig), and output process data for a device with a signal it takes (RxPDO
    0x1600 + port, assignment 0x1C12). A port out of operation: a measurement reads none, a level keeps its
    last reading and goes stale; every wired signal of the port has the `out_of_operation` condition.
    Nothing but the six-octet input mapping has run on a master.
  - A sensor model per port (you, 2026-12-17: "Make the master support different sensor models"). The
    master's table lists what is fitted: `sensors = [{ port = 0, sensor = "ILR1040" }, { port = 3, sensor =
    "…" }]`, in place of one model and a count. A port that is not listed gets no settings and no PDO; each
    listed port has the mapping and the place in the image that its own model's process data needs. Refused
    at the start, in the machine file's terms: a port the master does not have, two sensors on one port, a
    model no crate registered.
  **Open**: the ILR1040's process data has the shape of the profile's 48-bit layout, not confirmed: its
  description file was not found; a device that declares fewer than 8 bits for a one-octet layout.
- A measurement is a floating point number in the port (you, 2026-12-17: "Make the port support floating
  point"). **Built, not reviewed**, Claude's choices: every measurement is one, the ILR1040's too
  (`Measurement::value` in `function-blocks.draft/crates/ethercat-port/src/types.rs`); a driver never reports
  a value that is not a finite number, it reports no measurement. The port's value types can no longer be
  compared for total equality (`Eq`), only for equality. Analog counts, limits and axis values stay integers.
- A measurement's quality is a signal (**decided** by you, 2026-12-18: "Make quality a signal."; asked on
  2026-12-17 with "Are uncertainty and quality the same thing?"). Done in the draft: a measurement is a
  number or none, and `Measurement::quality` and the `Quality` type are gone from the port. **Built, not
  reviewed**, Claude's choices:
  - The ILR1040 has a second signal, `quality`, a number: the two bits of its status octet, 0 insufficient
    to 3 excellent. The names of the grades are no longer in the port; they are in the driver's comment.
  - A device's number is a target of the kind the read-only virtual numbers have (`NumberIn`), read by a
    function block through `config.number_input(name)` as a number or none.
  - A sensor with several signals needs the `signal` key on every machine-file signal of its port, so the
    ILR1040's signals now name `distance` or `quality`.
  - The PolyMX crate wires both: `Distance<port>` and `Distance<port>Quality`.
  - A port out of operation: the quality keeps its last value and goes stale, as a level does.
  - Both are the sensor's own statement of how far its reading can be trusted. The profile's uncertainty
    flag stays what it was, a level beside the measurement; the ILR1040's is a number. They are not merged
    into one kind.
- What an event is (**decided** by you, 2026-12-18): "An event would be anything that a client (or the
  frontend) is interested in, or general updates or outcomes, so numbers could create events too or a
  function block could create a condition a client waits on through virtual signals." So an IO-Link event
  gets no kind of its own in the port: a driver shows it on a signal, and the signal's change is the event.
  **Built, not reviewed**: a change of a number is an event, a device's and a virtual one's alike. A function
  block that sets a number anew in every period makes one event per period; the event queue's size counts
  one change per reporting target per period, so that fills no queue, and it is traffic the front end has to
  pass on or drop. A measurement's change is an event only when it starts or stops being there. An analog
  input's counts stay without events.
- SDO access for a driver while the cycle runs (you, 2026-12-18: "Drivers should probably have access to
  SDO."). **Built, not reviewed**, as Claude read it; calls in
  `function-blocks.draft/crates/ethercat-realtime/src/device.rs` and `device_mail.rs`:
  ```rust
  impl DeviceIo<'_> {
      /// Never waits. The answer comes to `Device::sdo_done` in a later period.
      pub fn sdo_read(&mut self, index: u16, sub: u8) -> Result<(), SdoRefused>;
      pub fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), SdoRefused>;
      pub fn sdo_pending(&self) -> bool;
  }

  pub trait Device {
      /// After decode, before the commands. Must not allocate or block.
      fn sdo_done(&mut self, index: u16, sub: u8, answer: Result<&[u8], SdoError>, io: &mut DeviceIo) {}
  }
  ```
  Claude's choices:
  - A device asks in a period and gets the answer in a later one; the mailbox thread carries the transfer
    out. The driver stays one object on the cycle thread; a sequence of transfers is a state machine in it.
    The other shape, not built: a second half of the driver that runs on the mailbox thread and may block.
  - One transfer per device at a time; a second one is refused as pending. No queue can fill.
  - A transfer carries at most `SDO_BYTES` bytes, so asking and answering allocate nothing on the cycle
    thread.
  - A driver may write; a front end still has no write path in the draft (a client's read and write on a
    server started with a debug flag: point 18, decided 2026-12-21, not built). `BusMailbox` gained
    `sdo_write`, which is a
    line more in the bus interface you accepted.
  - The mailbox thread serves the devices' transfers before the front end's requests, one at a time, and
    sleeps until one of them wakes it. It ends when the front end's mailbox and the cycle are both gone.
  - A reading a driver sets from an answer counts as arrived in the period of the answer.
  - Only to the device's own object dictionary.
  No driver uses it yet. Tested with a device defined in the test
  (`crates/ethercat-testkit/tests/device_sdo.rs`), one of the tests on the real threads.
  Known limits, accepted (you, 2026-12-18: "No, these tradeoffs seem fine."), none covered by a test:
  - Devices that each ask again as soon as they are answered keep the front end's requests unserved.
  - A mailbox thread that has ended leaves every asking device pending, and nobody is told.
  - A full queue is a panic on the cycle thread when asking and a silently dropped answer when answering;
    one transfer per device keeps both from happening.
  - A device that does not answer delays every other transfer by the bus's mailbox timeout.
  - Waking the sleeping mailbox thread is one system call on the cycle thread per transfer asked for.
- A device's parameters and events on the EL6224 (you, 2026-12-17: "with devices' parameters and events";
  2026-12-18: "AoE will not be implemented for now."). **Not built.** From Beckhoff's documentation (EL6224
  manual 3.5.0, ED6224 manual 1.1.0, the device description file of 2026-12-10):
  - Parameters of an IO-Link device: only by ADS over EtherCAT. The manual: "cyclic process data can be
    accessed via the PDOs, the acyclic data via AoE"; no CoE object for them exists in any revision's
    dictionary. With AoE out, the server cannot read or write them on this master.
  - Events: the master sets a bit, Device Diag (0xF101:0D), when a new message is in its diagnosis history
    (0x10F3). The bit is in a TxPDO of its own (0x1A81 on newer variants, 0x1A05 on older ones), which the
    draft does not assign; 0.0.5 does not either. A message is read by SDO and acknowledged by an SDO
    write to 0x10F3:03, which the driver can now do.
  - What stops a decoder: 0x10F3 is in the description file of the newest revision only; three sources give
    three message lengths (20, 24, 28 bytes); the message's text is "IO-Link Master Port %d: Eventqualifier
    = 0x%X %s" and where the 16-bit event code sits is not documented. One message read from the rig's
    terminal would settle it.
  - Also there by SDO: lost frames per port (0xA0n0:02).
  - Already there without a mailbox: a port's state from the process data (the `out_of_operation`
    condition).
- Per model there is a simulated device, written from the manual, below the real device code: the same driver
  runs against it (**Decided** 2026-11-09 and 2026-11-11).

## The port: open points

**Open**: what "applied" means (the proposal's own pick: carried by an exchange the devices acknowledged). Since
2026-12-17 it says nothing about the target's level after the function blocks ran: a cycle function that sets
the target again does not change the outcome.

**Queue sizes.** You (2026-12-17): "The port queue size should also be calculated from the maximum unprocessed
cycles, so that a full queue is an error." **Built, not reviewed**, as Claude read it
(`RealtimeConfig::capacities` in `function-blocks.draft/crates/ethercat-realtime/src/runtime/mod.rs`): one setting,
`max_unprocessed_periods`, sizes both queues together with `max_commands_per_period`; the event queue also
counts one change per reporting target per period. **Open**: what the error is beyond what a full queue did
before (a submit returns `Full`, a dropped change is counted): a condition, a signal, a stop. And whether one
number for both directions is meant.

## Front end and clients

Not designed in this document. Fixed so far:

- A front end is added by handing it the port; it serves until shutdown. A server has one (**Decided**
  2026-12-16).
- The vocabulary: a call names a target and does something that depends on its kind; the kinds are in the
  protocol, the names come from the machine (**Decided** 2026-11-11, option 2 of `old/capability-set-options.md`).
- The front end can be exchanged: gRPC, ROS 2, a plain socket (**Decided** 2026-11-11 as a reason for the
  split).

- A full command queue: your direction of 2026-12-17 is that a client gets more latency, not a rejection, and
  that a front end may later warn its clients. The port stays bounded and never waits, so the waiting is the
  front end's. **Open**: the bound on that waiting, and what happens to a command whose client stopped
  waiting for it.

Nothing of a front end is built in the trial. The prototype's gRPC part has this entry
(`~/Cboost/nl-cboost-ethercat-lib/crates/ethercat-grpc/src/lib.rs`), called as in the sketch of `main` in *The
start*:

```rust
/// Serves the port on every connection `incoming` yields, until `shutdown` completes or the
/// listener fails. The caller then stops the cycle.
pub async fn serve<L, C>(
    port: Port,
    incoming: L,
    shutdown: impl Future<Output = ()>,
    config: ServeConfig,
) -> Result<(), ServeError>
where
    L: Stream<Item = io::Result<C>> + Send + 'static,
    C: AsyncRead + AsyncWrite + Unpin + Send + 'static;
```

**Carried over**, not looked at again: the prototype's gRPC part (a pump thread that reads the port, a ledger
of outcomes, the services). Its holder tracking is dropped.

## Failures

**Carried over** from the proposal's *Failure handling*, held guards and holders removed.

| Failure | Realtime part | Front end and client |
|---|---|---|
| A client disconnects or goes quiet | Unaffected; outputs and virtual signals keep their values | Its streams end; a command already queued still takes effect |
| The front end stalls | Keeps cycling; function blocks keep running; state is overwritten, changes are dropped and counted; once every event slot is reserved no further command is taken | Catches up on the outcomes, none of which was lost |
| The front end ends | Keeps cycling until `main` stops it | `main` decides whether the process exits |
| More commands than the queue holds | Unaffected | The command is refused as "full" |
| An exchange fails | Function blocks still run; the affected readings are not known | Reads show the age; commands to those devices are rejected |
| The ring does not match | Open, see *The start* | |
| A cycle overruns its period | Counted in the bus's state | Visible to clients |
| A panic on the cycle thread | The process exits; the devices' own watchdogs take their outputs to their fallback | The connection drops; a new boot id after the restart |
| The server restarts | Every virtual signal is back at its initial value | A new boot id tells clients so |

**Settled** 2026-12-17: the generic server does nothing when a client goes quiet; a machine adds supervision as
a function block (`server-architecture.md`, *A client that goes quiet*).

## Changed against the split proposal

- Protection rules became function blocks: closures added in code, run per cycle or per command, for any
  realtime behaviour.
- The rule kinds named in the machine file, and the rules' section of that file, are gone.
- Held guards and conditions as kinds of their own are gone; both are virtual signals.
- Holder tracking and client identity for it are gone (the proposal's requirement Q8 and its section
  *Client-held guards* describe what was dropped).
- The machine file left the realtime part.
- The machine's `main` constructs and starts the server; the prototype's `main_with` entry point is not the
  shape.

The proposal's text is not edited for any of this.

## Proposal: the axis's logic outside the realtime crate

Asked by you on 2026-12-21 ("work it out"), after "Right now it seems a lot of work is being done in the core
crate for driver support". **Claude's proposal, nothing built, nothing decided.** `Value` stays closed (point
21), so the port keeps the axis's types; this is about the logic.

**Your objection** (2026-12-21): "This doesn't seem ideal either as it breaks the single interface and
introduces new concepts for the axis". Claude agrees and recommends not taking it: with the kinds closed and
the axis one of them, what holds for every drive belongs in the core, and the core's recent changes were the
axis's interface being designed, not support for one drive. Kept below as the record of what was weighed.

**Decided** by you (2026-12-21): "Yes, leave the axis's logic in the realtime crate". Nothing below is built
or to be built.

What is in the realtime crate today, read from the draft:

| Where | What | Goes to |
|---|---|---|
| `convert.rs` | `AxisConversion`, `Linear`, the endless axis's conversion, `AxisMode`, `Direction` | axis crate, machine side |
| `cycle.rs`, at the start | building the endless conversion from mode and scale; comparing `Stated` with `Taken`; the command list of an axis | axis crate: the first on the machine side, the other two on the driver side |
| `io.rs`, per command | rejecting a command the axis lacks; a move by a distance made into a move to a position; where the last move ends (`AxisReading::target`) | axis crate, driver side |
| `config.rs` | `AxisSetup`, `Config::configure` | axis crate, machine side |

What the realtime crate keeps, each general and without knowledge of what an axis does:

1. Limits per quantity of a target, checked before and after the conversion (as now).
2. One conversion hook per target, stateless, over `Value`:
   ```rust
   // ethercat-realtime. Provisional names.
   pub trait Conversion: Send + 'static {
       fn unit(&self) -> Option<&'static str>;
       fn from_device(&self, value: Value) -> Value;
       fn to_device(&self, value: Value, now: Value) -> Result<Value, Reason>;
       fn limits(&self, device: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)>;
       fn device_limits(&self, stated: &[(Quantity, Limits)]) -> Vec<(Quantity, Limits)>;
   }
   ```
   It replaces the closed `Conversion::{Digital, Axis}`. A conversion still fits only the handle of its kind,
   checked by the compiler.
3. What the machine states about a target, passed to its driver unread. `Stated` stays plain data (limits,
   turn, kept reference, and now the stated commands); `Device::stated` answers `Result<(), String>`. `Taken`
   goes: the driver's side does the comparing.

The new crate, `ethercat-axis` (provisional name), depends on the realtime crate; the drive crates and a
machine's crate depend on it. Two halves:

- **Machine side: units.** `Linear`, the endless conversion, and one call per axis:
  ```rust
  use ethercat_axis::{AxisSetup, Linear, configure};
  configure(&mut config, sled, AxisSetup { scale: Some(Linear::new(uu_per_mm, "mm")), ..Default::default() });
  configure(&mut config, light, AxisSetup { keeps_reference: true, ..Default::default() });
  config.limit(sled, Quantity::Position, travel);            // unchanged, general
  ```
  It attaches the conversion and states the facts. The scale becomes part of the setup because an endless
  axis's conversion is built from both, which the cycle's start does today.
- **Driver side: behaviour.** One value per axis that a drive's driver owns and calls at three places:
  ```rust
  // Provisional names.
  pub struct AxisPart { /* the commands the drive takes, what the machine stated, where the last move ends */ }
  impl AxisPart {
      /// In `Device::stated`. An `Err` is a problem of the configuration: a kept reference the drive
      /// does not keep, a stated command it does not take.
      pub fn stated(&mut self, stated: &Stated) -> Result<(), String>;
      /// In `Device::apply`, first. Rejects a command the axis lacks; a move by a distance comes out as
      /// the move to the position it ends at, held to the position's limits.
      pub fn command(&mut self, command: AxisCommand, now: &AxisReading) -> Result<AxisCommand, Reason>;
      /// Where the driver sets its reading: fills in where the last move ends.
      pub fn reading(&mut self, reading: AxisReading) -> AxisReading;
  }
  ```
  One sentence each: a conversion changes units; the axis part makes every drive behave the same.

What it costs:

- The cycle no longer enforces the command list and the move by a distance for every driver; a driver that
  does not use `AxisPart` lacks them. Proposed against that: one set of tests of the axis's rules in the axis
  crate, which every drive crate runs against its simulated drive. The two drivers test those rules
  separately today, under different names.
- A move by a distance is resolved in the drive's units, so its end position is checked against the limits
  in `AxisPart`, not in the cycle: a second place where a limit is checked.
- A machine's `main` calls `configure` from the axis crate instead of `config.convert` and
  `config.configure` for an axis.
- Unverified until built: that the endless axis behaves the same with where its last move ends kept on the
  driver's side.

Alternatives weighed:

- A stateful hook per target in the cycle, above the driver, holding all of it. Keeps the cycle's
  enforcement; the hook then needs the driver's answers, so the cycle has to carry them both ways. More
  surface in the core than the above.
- Only the conversions move (the largest part) and the per-command logic stays in the cycle. Smaller step, no
  loss of enforcement; the core keeps about eighty lines that know axis commands.
- Only files move within the realtime crate. No gain for the core.

Proposed steps, each a step of its own in the trial:

1. The conversion hook; `Linear`, the endless conversion, `AxisSetup` and `configure` in the new crate.
2. `AxisPart` with the command list, the move by a distance and where the last move ends; `Taken`, and the
   cycle's lists per axis, removed.
3. The axis's rules as one set of tests that both drive crates run.
4. A separate decision, not part of this: the power stage, hold and resume, speed changes and homing as
   shared code in the axis crate, which the two drivers now each implement. It would end the differences
   listed under point 15.

**Open**: whether the per-command logic leaves the cycle (step 2) or stays; whether the scale becomes part of
the axis's setup.

## Simplifying the realtime crate

Candidates found on 2026-12-21 after you asked "Search for other simplifications". 1 to 3 are built, 4 to 8 are **open**. Line
numbers are code lines without comments, blank lines and tests, counted that day.

Moves, no behaviour changes. You on 1 to 3 (2026-12-22): "I suppose they don't have to be different
crates, modules works too as long as the split is apparent." **Built, not reviewed**, as modules of the
realtime crate by when their code runs; `src/lib.rs` lists them. Module names are Claude's, provisional. A module with a folder is the
folder's `mod.rs`, as in 0.0.5 (you, 2026-12-22: "Use the folder style").

1. The two bus implementations below the bus's module: `bus/sim.rs`, `bus/ethercrab.rs`. They use `bus/mod.rs`
   and nothing else of the crate, bar the real bus's one call to `runtime::priority::spawn_realtime`.
2. `mutually_exclusive` and `held_guard` stay in `functions.rs`, which holds nothing else (named
   `utility.rs` for a moment on 2026-12-22, see the rounds log), and use only what the crate
   exports; `Config::kind_of` is gone. The module is public and the crate's root no longer exports the
   two (you, 2026-12-22: "Make it public"): a caller writes `functions::mutually_exclusive(...)`.
3. `cycle/mod.rs` holds one period and nothing else, with what a function is called with and the conversions
   below it (`cycle/`). The start is `start/mod.rs` with the configuration and binding below it (`start/`).
   The threads are `runtime/mod.rs` with the mailbox thread, the queue to it and the thread priorities below
   it (`runtime/`); `runtime/priority.rs` holds all of the crate's `unsafe`. New code: `Cycle::new` and
   `MailboxServer::new`, because the start no longer sees their fields.
4. One record per target in place of the parallel lists (`Core`: readings, bindings, always_known, limits,
   conversions, ends, turns, commands; `Cycle`: kinds, reported). About 30 lines of glue in `build` fewer.

Removals, each takes something away:

5. Sequences (`Config::sequence`, `SequenceIo`, `NextCycle`), about 60 lines. They are also why `Io` is an
   `Rc<RefCell<Core>>`: a sequence keeps its `Io` across periods. Without them a function gets `&mut Io`
   that borrows the core for the call, the 12 `borrow()` sites and the rule "no borrow is alive across a
   function call" go, and the cycle no longer has to be built on its own thread. Used by the sorter demo
   and tests. You asked for them (2026-12-16).
6. SDO for a driver during a period (`device_mail.rs`, the SDO half of `DeviceIo`, `Device::sdo_done`,
   `Cycle::answer_devices`), about 190 lines. No driver uses it. You: "Drivers should probably have access
   to SDO" (2026-12-17); a driver keeps SDO at the start either way.
7. Which way round on an endless axis (`Rotary`, `Direction`), about 65 lines and 5 unit tests. A move to a
   position then goes there directly, never across zero; across zero is a move by a distance, and the
   shorter way is worked out above the port. Cannot go to the driver instead: the cycle makes a move by a
   distance into a move to a position, so a driver cannot tell the two apart.
8. Conversions as a closed set (`Inverted`, `Linear`) in place of the two traits and `Convertible`, about
   60 lines. Nothing outside the crate defines a conversion but one test. Against your "some axes could
   also be nonlinear (for example with a linkage)" (2026-12-17): such an axis would then change the crate.
   Not recommended.

Looked at and left: a move by a distance in the drivers (rounds every step separately, so repeated moves
drift where the scale is no whole number); the typed handles of `io.rs` (230 lines, but they are what
makes a wrong kind a compile error); the limits path; outcomes after the next exchange.

## Open points

In a proposed order of discussion: first what the interfaces above still leave undecided, then the larger
questions from the review sheet (`old/split-design-discussion.md`), which this document does not answer.

From the interfaces:

1. The ring in the machine file or in code; the flag for a ring that does not match.
- How the front end gets what it needs of the machine file: your leaning of 2026-12-17 is that `main` reads the
  file and hands each part a typed configuration of its own; `group` and `kind` then leave the realtime
  `Signal`. Where `active_low` is applied is settled: see point 15.
5. A wrong name is reported at the start, not at the call that asks for the handle (the trial's choice).
7. The device crates' embedded profiles and the decoding library: settled 2026-12-17, see *Machine file: the
   device crates and the decoding library*.
8. The device interface itself was tried, never chosen (`device-support-growth.md`, the frontier of options).
9. What a front end's interface is beyond "takes the port": how it is stopped, what `main` does when it ends.

From the review sheet:

11. A stop path from machine protection to the hardware.
12. One write, or a group of writes taken in one cycle or not at all.
13. What "applied" means.
14. The event queue running over.
15. Where units are converted: **decided** 2026-12-17, a conversion the machine attaches to a signal and the
    cycle applies (`server-architecture.md`, *Conversions*). **Built** with it and not reviewed by you:
    - The machine file's `active_low` is a key of the machine-file utility, which attaches the inversion; it
      now holds for outputs too. No driver has the key.
    - The EK1960's stop trigger is the raw bit's fall. A trigger input wired active low is not supported
      (**decided** 2026-12-17: the key for it was removed).
    - The travel of an axis is stated by the machine on the signal, in the conversion's unit, and reaches the
      driver through the conversion (**decided** 2026-12-17, built for the iX7NH and the ECOMODUL). The
      machine states it in code: the machine file has no key for a limit, and where the machine reads the
      number from is the open point about who reads the machine file. The highest
      speed and acceleration go the same way since 2026-12-17.
    - An axis whose travel is not stated has none (**decided** 2026-12-17: "An axis whose travel is not
      stated is assumed to be unlimited."; built for the iX7NH and the ECOMODUL). Such an axis gets no
      software limit written; whether the drive's stored one has to be switched off is not looked up.
    - The axis length is not the driver's (**decided** 2026-12-17: "Yes, drop the axis length from the
      driver"; built). The iX7NH takes the travel as stated; the PolyMX machine crate checks that its sled's
      travel fits on the axis, as 0.0.5 does. A travel may start below zero.
    - Any kind of axis. Requirement from you (2026-12-17): the design covers any kind of axis, endless ones
      included; drivers are generic with as broad a feature set as possible: relative moves, and ideally
      absolute moves on a wrapping position; and it works on other drives too, the ECOMODUL and future ones.
      What the drives' manuals say: the iX7NH wraps in the drive (0x240B, 0x240C: profile position mode only,
      the direction is a stored setting that needs a power cycle) and has a relative bit; the JAT rotary
      table function (mode -11, 0x307B) and the relative option (0x60F2) are not on the ECOMODUL. **Built, not
      reviewed**, all above the drivers so that it is the same on every drive, on a driver that only takes a
      move to a position:
        - A move by a distance, `AxisCommand::MoveBy`. The cycle makes the move to a position of it, from
          where the axis's last move ends, or from its position after a stop, a homing run, a switch-off or
          a fault. The cycle keeps that end and shows it as `AxisReading::target`. A driver never gets a
          `MoveBy`. Both drivers refuse a move during a move, so a move by a distance is taken at standstill
          only.
        - `Linear::ratio`: the drive's units per so many units, for a gear. Readings are now rounded to the
          nearest, where they were rounded towards zero, so that a position reads back as set.
        - The axis mode. You (2026-12-17): "The modulo should be determined by the machine, probably as the
          axis mode of some kind." `AxisMode::Endless { turn, direction }` in the axis's `AxisSetup` (`Config::configure`), beside the
          conversion, which stays a scale; an axis without a stated mode is linear. The position reads
          within one turn, a move to a position goes the shorter, the positive or the negative way, a move
          by a distance turns that far. The direction is fixed per axis; a move with speed changes is
          refused. It replaces the `Rotary` conversion a machine attached.
        - A driver answers whether its drive starts the position over itself (`Taken::wraps`, the
          answer of `Device::stated`). The
          iX7NH does: modulo mode 4 and the turn as modulo factor, stored in the drive. Both take effect
          at the drive's next power-on, so a start that had to change them stops and asks for a power
          cycle; so does a linear axis on a drive with a modulo stored. A move is rejected when the
          position reads outside one turn. Reading or writing the mode object failing stops the start,
          where 0.0.5 logs it. From the manual and the simulated drive only: no drive on the bench.
        - A drive that does not (the ECOMODUL) has no endless axis: the start reports a problem of the
          configuration. **Decided** by you (2026-12-21): "Make it a capability, it sounds like it would
          simplify the realtime core". Built, not reviewed. Which way round a move to a position goes is
          still worked out in the realtime crate (`Rotary` in `convert.rs`): see the candidates under
          *Simplifying the realtime crate*.
      **Open:** a direction per command; turning at a speed, where the manual says the iX7NH's modulo
      holds in profile position mode only; a guard that limits positions has to know `MoveBy` too, or get
      the position a move ends at from the cycle.
    - **Decided** by you (2026-12-17): a command a driver does not have is rejected by the driver, which may
      take it later with a workaround. So no list of what an axis supports is needed in its description; a
      client learns it from the rejection.
    - **Decided** by you (2026-12-21): the axis interface is opaque. "The drive interface doesn't need to be
      literal CiA402, I just want users to not have to think about what drive they're using, so that two
      drives with the same capabilities could theoretically be swapped in place (for instance if one were
      to go out of stock). From now on the drive API will be treated as opaque, so drivers must implement
      as much of the interface as they can and the interface should reasonably support drives that we might
      expect to use in the future."
      Users are the authors of clients and function blocks; a swap may mean editing the machine file (you,
      2026-12-21: "That's fine, editing the machine file is a change that can be made easily.").
      **Decided** by you (2026-12-21), **built, not reviewed** as Claude read it:
        - The power stage waits for `Enable` ("Take the more general route, the polymx frontend can
          implement the special behavior on top of the port."). On both drivers it is off from the start,
          and after a `Disable`, a fault or a loss of power, until an `Enable`. Claude's choices: while it
          is off, also while it is still coming on, the axis reads as `Disabled` and nothing that would
          move it is taken, `Home` included (`not_enabled`); a faulted axis answers `faulted` first. The
          PolyMX front end does not send `Enable` yet: there is none in the draft.
        - The start refuses a drive that lacks a command the machine uses ("I would take the start refusal
          option, but I'm worried about bloating the core."):
          ```rust
          config.configure(sled, AxisSetup { commands: &[Home, MoveTo], ..Default::default() });
          ```
          Claude's choices, made to keep the core small: the port has the commands' kinds
          (`AxisCommandKind`, `AxisCommand::kind`); a driver answers the kinds it takes once, in
          `Taken::commands`; the cycle keeps one list per axis and rejects every other command before it
          reaches the driver, with one reason for all drivers (`Reason::NoSuchCommand`). The list is the
          machine's where it states one, else the driver's. So a driver no longer has reasons of its own
          for a command it lacks (`no_move_profile`, `move_by_unresolved` and `rated_current_not_stated`
          are gone), and the stated list cannot fall behind what clients send. A stop needs no stating
          and no listing. A move by a distance is there where the driver takes a move to a position. The
          ECOMODUL takes a torque only on an axis whose rated current is stated, so a machine that uses a
          torque there without it does not start. This replaces the decision of 2026-12-17 only in where
          the rejection is made: an axis without stated commands still has what its driver takes.
      **Built, not reviewed** (you, 2026-12-21, asked which of the two came next: "Do both"):
        - One set of reasons and condition codes in the port, for every drive:
          ```rust
          Reason::Axis(AxisRefusal::NotEnabled)   // was Reason::Device("not_enabled")
          ethercat_port::axis_condition::POWER_LOST
          ```
          The values are the enum `AxisRefusal` and the module `axis_condition` in
          [types.rs](function-blocks.draft/crates/ethercat-port/src/types.rs). `Reason::Device` stays
          for what one drive alone has. Claude's choices: the two type names and each value's name; the
          iX7NH's `stop_unverified` and the ECOMODUL's `setup_unverified` are one value; a hold with no
          move is its own value on both (the iX7NH answered `busy`); the iX7NH's `motion_interrupted` is
          gone and it raises `power_lost` as the ECOMODUL does: the power stage went off without a
          `Disable` and without a fault, until the next `Enable`.
        - The ECOMODUL takes a move with speed changes: at each change it sends the same target again
          at the change's speed, with Change Set Immediately. **Assumed, not verified on a module**:
          that it takes such a setpoint while it moves (the simulated module does).
        - The iX7NH holds a move with speed changes; `profile_hold_unsupported` is gone. Claude's choice,
          on both drivers: a resume makes the changes still ahead, and goes on at the speed of a change
          the axis braked past.
      Where the two built drivers still differ through the interface, **not changed**:
        - A move whose speed changes come faster than the drive takes them: the iX7NH gives the move up
          (the axis reads `Error`, with one of its four `profile_…` conditions), the ECOMODUL makes the
          change late. Open: which of the two holds for every drive.
        - Conditions one cannot tell: the iX7NH has no `homing_failed`, the ECOMODUL no
          `safe_torque_off`. The iX7NH's own: `halt_unconfirmed` and the `profile_…` four.
        - Reasons of one drive: the iX7NH's `modulo_inactive`.
        - Readings: the ECOMODUL gives no torque and no safe-torque-off state.
        - Where the reference is stated as kept, a fault takes it at once on the iX7NH and at the reset
          on the ECOMODUL.
        - An axis without a conversion is in its drive's own units; torque is in parts of the motor's
          rated torque on both, so the same number is a different force on another motor.
      Expected to differ and not a gap: the drive's table in the machine file, its fault codes, the limits
      it declares.
    - A feedback loop (an inverted pendulum, a force-dependent loop), asked by you on 2026-12-17: through a
      client it gets no bound on its delay; it belongs in a function block. You (2026-12-17): "Yes, add all
      three to the draft". **Built, not reviewed:**
        - A function block commands an axis: `io.set(axis, command)`, held to the limits and the conversion
          as a client's command, seen by no guard.
        - A virtual signal that holds a number: `config.virtual_signal(name, 0)` with an `i32`, new kinds
          `NumberIn` and `NumberOut` and a new value `Number` in the port. Claude's choice over the analog
          kinds, whose value is 16 bits. A number's change is an event since 2026-12-18 (*Realtime part and
          device family*). Limits on one: not built.
        - A speed or a torque an axis follows until the next one: `AxisCommand::Speed` and
          `AxisCommand::Torque`, ended by a stop only, zero stands still. A conversion converts the speed
          (`AxisConversion::speed`, with the reading, so a linkage can); a torque stays in 0.1% of rated
          torque, with a new `Quantity::Torque` a machine can state limits for.
        - The iX7NH driver follows them in its cyclic synchronous velocity and torque modes, with two more
          entries in its output mapping, and brakes a stop at speed zero in velocity mode. The simulated
          drive's behaviour in those modes is assumed, not read from the manual or the rig.
        - The ECOMODUL driver follows both since 2026-12-18: *Axis commands on both drives* under *Machine
          file: the device crates and the decoding library*.
      **Open:**
        - Nothing holds a followed axis within its travel: a speed has no end the cycle can check. Only the
          drive's own limit does, if it applies in those modes (not looked up), or a function block.
        - An axis follows the last speed for good when nothing gives a next one: no supervision of the
          giver. The iX7NH takes a speed or a torque only once homed.
        - No torque limit is declared by the iX7NH driver, and none reaches the drive as a backstop.
    - Axis behaviours without a place in the draft, listed for you on 2026-12-17. In the port: a position
      given anew in every period (paths over several axes, gearing, cams, a gantry); a move replaced or
      queued while one runs; a torque limit during a move; a deceleration of its own and jerk; a position
      latched by the drive on an input's edge; setting the reference at runtime; more of the drive's
      readings (following error, warnings, limit switches, temperature); a direction per command. Beyond a
      command: an axis that is not one drive (two actuators behind a linkage, one axis on two drives); an
      axis without a position (a conveyor, a spindle); two encoders on one axis; drive parameters changed
      at runtime; torque in physical units.
    - An analog input, an analog output and a measurement take no conversion yet. A calibration curve would be
      one; **postponed** by you on 2026-12-17 until a machine needs it.
    - The analog input kind (**decided** 2026-12-17) is in the port and the realtime part; no terminal driver
      declares one. Its changes are not events, by Claude's choice, as with a measurement's value.
16. A layer above the port for composition; you set it apart from function blocks on 2026-12-16.
17. Whether 0.0.5's gRPC interface can stay as a front end.
18. The mailbox: a write path, and a diagnostic switch for arbitrary SDO access. **Decided** by you
    2026-12-21: a server started with a debug flag gives clients SDO read and write; started without it (in
    production), no SDO access for clients. Not built: the flag and the client's write path; the draft's port
    has `sdo_read` only and no flag.
19. More, and more exotic, hardware.
20. Simulation beyond the devices (parked 2026-12-15).
21. What a command is, and where a kind of target is defined. Raised by you on 2026-12-21 ("what are
    commands?"). In the draft a command is one write of one value to one target with one outcome; a level
    and an axis's commands are two things under that one type, and the closed `Value` puts every axis
    command into the port. **Leaning**, not decided or built: a kind of target as a trait with the type it
    takes and the type it reports, defined in the kind's own crate, with typed handles at every use. You:
    "The general verb sounds much cleaner, but I don't like that it introduces what is essentially duck
    typing in the server.", then "The proposed trait sounds good, but I would take a different less general
    name, as "Kind" doesn't tell a reader anything about its function. I would also rename "Reading" to
    something else for the same reason. I don't really like the idea of having multiple queues in the port,
    but that may be difficult to work around."
    You, later on 2026-12-21, on carrying values of any kind through the port: "This type erasure seems
    like it would cause more problems than it would solve". Claude agrees: what changes often is the
    content of one kind (the axis's commands), not the set of kinds, and erasure only helps the second.
    Proposed instead, not decided: `Value` stays closed; the trait gives typed handles at every use over
    it; the axis's types get their own file or crate and its logic leaves the realtime crate.
    **Decided** by you (2026-12-21): "A machine does not have to add a target", asked whether a machine's
    repository must be able to add a new kind of target without a change to the shared port. So `Value`
    stays a closed set and no value of an unknown kind is carried through the port (requirement D19 in
    `device-support-growth.md`).
    Names, you (2026-12-21): "The names are otherwise fine", on `TargetInterface` with `Command` and
    `Status`, sent while asking "Does the trait add any actual improvement over just using the value
    enum?". Claude's answer: little over a closed `Value`; recommended not to add it. Whether it is built
    is open, so the names hold only if it is.
    **Decided** by you (2026-12-21): "Yes, leave the axis's logic in the realtime crate". With `Value`
    closed and no trait added, the draft stays as it is: this point leaves nothing to build.
    The lines below are from before those statements and no longer open: both names; one queue with a fixed-size cell in place of `Value` (a type check per command
    when it is taken, two `unsafe` functions) against one typed queue per kind; guards registered per
    target; the client protocol's kinds (decision of 2026-11-11), which this reopens. The explanation
    session's review of 2026-12-21 is in `device-support-growth.rounds.md`.
