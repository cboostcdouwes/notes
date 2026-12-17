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

**Open**: the device crates still need the decoding library without the feature, because they read their own
embedded profile files with it (`REPORT.md`, *Did not fit*, 1).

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
- Per model there is a simulated device, written from the manual, below the real device code: the same driver
  runs against it (**Decided** 2026-11-09 and 2026-11-11).

## The port: open points

**Open**: what "applied" means (the proposal's own pick: carried by an exchange the devices acknowledged). Since
2026-12-17 it says nothing about the target's level after the function blocks ran: a cycle function that sets
the target again does not change the outcome.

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

## Open points

In a proposed order of discussion: first what the interfaces above still leave undecided, then the larger
questions from the review sheet (`old/split-design-discussion.md`), which this document does not answer.

From the interfaces:

1. The ring in the machine file or in code; the flag for a ring that does not match.
- How the front end gets what it needs of the machine file: your leaning of 2026-12-17 is that `main` reads the
  file and hands each part a typed configuration of its own; `group` and `kind` then leave the realtime
  `Signal`. Where `active_low` is applied is settled: see point 15.
5. A wrong name is reported at the start, not at the call that asks for the handle (the trial's choice).
7. The device crates' embedded profiles and the decoding library.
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
      number from is the open point about who reads the machine file. The iX7NH's table keeps
      `axis_length_uu`, `speed_max_uu` and `accel_max_uu`.
    - An axis without a travel is accepted (**decided** 2026-12-17). **Built** and not reviewed by you: the
      machine has to say so, by stating limits with both sides open (`Limits::UNBOUNDED`); the iX7NH and the
      ECOMODUL refuse an axis for which nothing is stated, so that a forgotten travel does not start a linear
      axis without its check and backstop. Such an axis gets no software limit written; whether the drive's
      stored one has to be switched off is not looked up.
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
        - `Rotary` (a `Linear` scale, the turn, a `Direction`): the position reads within one turn, a move to
          a position goes the shorter, the positive or the negative way, a move by a distance turns that
          far. The direction is fixed per axis; a move with speed changes is refused.
      **Open:** an axis without end. The drive's position still counts every turn, and a move it cannot
      hold any more is rejected as out of range. Only the drive can start its position over: the iX7NH's
      setting 4 of 0x240B fits the moves `Rotary` gives a driver; the ECOMODUL has nothing for it, short of
      setting its reference again at standstill. Also open: a direction per command; turning at a speed; a
      guard that limits positions has to know `MoveBy` too, or get the position a move ends at from the
      cycle.
    - An analog input, an analog output and a measurement take no conversion yet. A calibration curve would be
      one; **postponed** by you on 2026-12-17 until a machine needs it.
    - The analog input kind (**decided** 2026-12-17) is in the port and the realtime part; no terminal driver
      declares one. Its changes are not events, by Claude's choice, as with a measurement's value.
16. A layer above the port for composition; you set it apart from function blocks on 2026-12-16.
17. Whether 0.0.5's gRPC interface can stay as a front end.
18. The mailbox: a write path, and a diagnostic switch for arbitrary SDO access.
19. More, and more exotic, hardware.
20. Simulation beyond the devices (parked 2026-12-15).
