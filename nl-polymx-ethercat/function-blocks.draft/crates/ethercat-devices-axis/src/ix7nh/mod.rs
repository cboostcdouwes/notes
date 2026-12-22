//! The iX7NH servo drive as a positioning axis: home once on a stopper, then Profile Position
//! moves. Ported from 0.0.5's `drivers/ix7nh.rs`; the motion logic is that file's, the edges
//! (startup, readings, commands, conditions) are the device interface's.

mod faults;
mod sim;
mod startup;

pub use faults::ALARMS;
pub use sim::SimIx7nh;

use crate::cia402::{
    ACKNOWLEDGE, CHANGE_IMMEDIATELY, DISABLE_VOLTAGE, DriveState, FAULT_RESET, HALT, SHUTDOWN, START,
    TARGET_REACHED, towards_operation,
};
use startup::{ApplyResult, SdoKind, SdoWrite};
use ethercat_port::{
    AxisCommand, AxisCommandKind, AxisReading, AxisRefusal, AxisState, Limits, MAX_SPEED_CHANGES,
    Quantity, Reason, SpeedChange, TargetKind, Value, axis_condition,
};
use ethercat_realtime::{
    Binder, Capabilities, Device, DeviceIo, Factory, Homing, Identity, Local, Moment, Startup,
    TargetSetup,
};
use ethercrab_wire::{EtherCrabWireRead, EtherCrabWireSized, EtherCrabWireWrite};
use log::{error, info, warn};
use std::time::Duration;

/// The name the drive reports on the ring.
pub(crate) const BUS_NAME: &str = "iX7NH - Standard EtherCAT drive";

/// Modulo Mode (0x240B) 4: the drive's position starts over after every Modulo Factor (0x240C),
/// and a move to a position beyond the factor or below zero goes that far on from where the
/// axis stands, the way round the sign says. 0 is the function off.
const MODULO_ABSOLUTE: i64 = 4;
/// The largest Modulo Factor the drive takes.
const MODULO_FACTOR_MAX: u32 = 0x3FFF_FFFF;

/// A setting the drive keeps: saved individually where it changes, and active only after the
/// drive's next power-on.
fn kept(index: u16, kind: SdoKind, value: i64, note: &'static str) -> SdoWrite {
    SdoWrite {
        index,
        subindex: 0,
        kind,
        value,
        persist: true,
        power_cycle: true,
        note,
    }
}

/// The drive's digital inputs, DI#1 onwards.
const INPUTS: u8 = 6;
/// Digital Input Signal Selection of DI#1; the further inputs follow it.
const INPUT_SELECTION: u16 = 0x2200;
/// The function an input has, in its selection.
const INPUT_FUNCTION: i64 = 0x00FF;
/// In an input's selection: contact B, which reads asserted while the contact is open.
const CONTACT_B: i64 = 0x8000;
/// The input functions POT and NOT: rotation prohibited while the input is asserted.
const POSITIVE_LIMIT: i64 = 0x01;
const NEGATIVE_LIMIT: i64 = 0x02;

/// A limit switch wired to one of the drive's digital inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct LimitSwitch {
    /// The input as the drive numbers it: DI#1 is 1.
    pub input: u8,
    /// Normally closed (the drive's contact B) rather than normally open.
    pub normally_closed: bool,
}

impl LimitSwitch {
    fn selection(self, function: i64) -> i64 {
        function | if self.normally_closed { CONTACT_B } else { 0 }
    }
}

/// The homing methods (0x6098) the drive has (manual 5.6.1).
const HOMING_METHODS: [i8; 21] = [
    1, 2, 7, 8, 9, 10, 11, 12, 13, 14, 24, 28, 33, 34, 35, -1, -2, -3, -4, -5, -6,
];

/// Whether a homing method drives into a stopper: it then holds per torque and time.
fn homes_on_stopper(method: i8) -> bool {
    (-4..=-1).contains(&method)
}

/// When a stopper homing method counts the stopper as found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Stopper {
    /// Torque limit while driving into the stopper (0x2409), unit 0.1% of rated torque.
    pub torque: u16,
    /// How long the torque is held (0x240A), in milliseconds.
    pub hold_ms: u16,
}

/// What is wired to the drive and how it is set up: the drive's table in the machine file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct AxisConfig {
    /// When a homing method that drives into a stopper counts the stopper as found. Required
    /// by those methods, refused by the others; see [`homes_on_stopper`].
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub stopper: Option<Stopper>,
    /// The switch that prohibits travel in the positive direction. Without one, startup takes
    /// the function off every input: the drive's stored assignment is a normally closed
    /// contact, which with nothing wired reads asserted and blocks every move.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub positive_limit: Option<LimitSwitch>,
    /// As `positive_limit`, for the negative direction.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub negative_limit: Option<LimitSwitch>,
    /// Pulses per motor revolution on the drive's encoder output (0x2422), where something is
    /// wired to it. Startup saves a changed value in the drive, which takes it at its next
    /// power-on. Without one the drive's stored value stays.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub encoder_output_pulses: Option<u32>,
}

impl AxisConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.stopper.is_some_and(|stopper| stopper.torque == 0 || stopper.hold_ms == 0) {
            return Err("the stopper's torque and hold_ms must be positive".into());
        }
        let switches = [self.positive_limit, self.negative_limit];
        if switches.iter().flatten().any(|switch| !(1..=INPUTS).contains(&switch.input)) {
            return Err(format!("a limit switch is on one of the inputs 1..={INPUTS}"));
        }
        if let [Some(positive), Some(negative)] = switches
            && positive.input == negative.input
        {
            return Err("the two limit switches are on different inputs".into());
        }
        Ok(())
    }

    /// What each input's selection (0x2200 onwards) holds for a limit switch wired to it.
    fn limit_switches(&self) -> impl Iterator<Item = (u8, i64)> {
        [
            (self.positive_limit, POSITIVE_LIMIT),
            (self.negative_limit, NEGATIVE_LIMIT),
        ]
        .into_iter()
        .filter_map(|(switch, function)| Some((switch?.input, switch?.selection(function))))
    }
}

/// The travel limits as the drive takes them, or `None` for an axis without any: one whose
/// position limits the machine did not state.
fn travel(limits: &[(Quantity, Limits)]) -> Result<Option<(i32, i32)>, String> {
    let stated = limits.iter().find(|(quantity, _)| *quantity == Quantity::Position);
    let (min, max) = match stated.map(|(_, limits)| (limits.min, limits.max)) {
        None | Some((None, None)) => return Ok(None),
        Some((Some(min), Some(max))) => (min, max),
        Some(_) => return Err("position limits need both bounds, or neither".into()),
    };
    let bound = |bound: i64| i32::try_from(bound).ok();
    match (bound(min), bound(max)) {
        (Some(min), Some(max)) if min <= max => Ok(Some((min, max))),
        _ => Err(format!(
            "position limits {min}..={max} UU must be two 32-bit positions, the lower first"
        )),
    }
}

/// The highest the machine states for one of the axis's quantities, in the drive's units, or
/// `None` where it states none.
fn highest(limits: &[(Quantity, Limits)], of: Quantity, name: &str) -> Result<Option<u32>, String> {
    let stated = limits.iter().find(|(quantity, _)| *quantity == of);
    let highest = stated.and_then(|(_, limits)| limits.max);
    let fits = |highest: i64| {
        u32::try_from(highest).map_err(|_| format!("the highest {name} {highest} is not 32-bit"))
    };
    highest.map(fits).transpose()
}

/// The highest acceleration the machine states for the axis, which it has to: a stop before the
/// first move brakes at it, and a move that names none is made at it.
fn highest_acceleration(limits: &[(Quantity, Limits)]) -> Result<u32, String> {
    let highest = highest(limits, Quantity::Acceleration, "acceleration")?;
    let unstated = "state the axis's highest acceleration: a stop before the first move brakes at it";
    highest.ok_or_else(|| unstated.into())
}

/// Why the axis refuses a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    NotHomed,
    Busy,
    /// The power stage is switched off by a `Disable`.
    NotEnabled,
    /// A move names no speed and the machine states no highest speed for the axis.
    SpeedNotStated,
    /// Thresholds must lie strictly between start and target, in travel order.
    InvalidProfile,
    Faulted,
    NotFaulted,
    /// The Halt option has not been written and read back.
    StopUnverified,
    /// A hold needs a move queued or under way.
    NoMove,
    NotHeld,
    SafeTorqueOff,
    /// The position of a rotary axis reads outside one turn: the drive's
    /// Modulo function is not active.
    ModuloInactive,
}

impl From<Refusal> for Reason {
    fn from(refusal: Refusal) -> Reason {
        Reason::Axis(match refusal {
            Refusal::NotHomed => AxisRefusal::NotHomed,
            Refusal::Busy => AxisRefusal::Busy,
            Refusal::NotEnabled => AxisRefusal::NotEnabled,
            Refusal::SpeedNotStated => AxisRefusal::SpeedNotStated,
            Refusal::InvalidProfile => AxisRefusal::InvalidProfile,
            Refusal::Faulted => AxisRefusal::Faulted,
            Refusal::NotFaulted => AxisRefusal::NotFaulted,
            Refusal::StopUnverified => AxisRefusal::SetupUnverified,
            Refusal::NoMove => AxisRefusal::NoMove,
            Refusal::NotHeld => AxisRefusal::NotHeld,
            Refusal::SafeTorqueOff => AxisRefusal::SafeTorqueOff,
            Refusal::ModuloInactive => return Reason::Device("modulo_inactive"),
        })
    }
}

/// How long the drive may take to acknowledge a setpoint. A missing PP acknowledgement must
/// halt instead of silently continuing at the previous speed.
const PROFILE_HANDSHAKE_DEADLINE: Duration = Duration::from_secs(1);

/// The periods a time takes, rounded up; as many as the count holds where it is longer.
fn periods(time: Duration, period: Duration) -> u16 {
    u16::try_from(time.as_nanos().div_ceil(period.as_nanos().max(1))).unwrap_or(u16::MAX)
}

#[derive(Debug, Clone, Copy, Default)]
struct EncoderTransition {
    position_uu: i32,
    speed_uu: u32,
}

#[derive(Debug, Clone, Copy)]
struct MotionProfile {
    transitions: [EncoderTransition; MAX_SPEED_CHANGES],
    len: usize,
    next: usize,
    increasing: bool,
    handshake_cycles: u16,
}

impl MotionProfile {
    /// The next speed change where the axis is at or past its position, taken off those
    /// still to make.
    fn passed(&mut self, actual: i32) -> Option<EncoderTransition> {
        let change = *self.transitions[..self.len].get(self.next)?;
        self.crossed(actual, change.position_uu).then(|| {
            self.next += 1;
            change
        })
    }

    fn crossed(&self, actual: i32, threshold: i32) -> bool {
        if self.increasing {
            actual >= threshold
        } else {
            actual <= threshold
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct MoveParams {
    position_uu: i32,
    speed_uu: u32,
    accel_uu: u32,
}

/// A move that was paused: where it goes, and the speed changes it had not made yet.
#[derive(Debug, Clone, Copy)]
struct HeldMove {
    target: MoveParams,
    profile: Option<MotionProfile>,
}

#[derive(Debug, Clone, Copy)]
enum Pending {
    Home,
    Move(MoveParams),
    Follow(Setpoint),
}

/// What the axis follows from period to period, in the drive's values: a speed in Cyclic
/// Synchronous Velocity mode, a torque in Cyclic Synchronous Torque mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setpoint {
    Speed(i32),
    Torque(i16),
}

impl Setpoint {
    /// The mode of operation (0x6060) that follows it.
    fn mode(self) -> i8 {
        match self {
            Setpoint::Speed(_) => CYCLIC_VELOCITY,
            Setpoint::Torque(_) => CYCLIC_TORQUE,
        }
    }
}

/// Modes of operation (0x6060).
const PROFILE_POSITION: i8 = 1;
const HOMING: i8 = 6;
const CYCLIC_VELOCITY: i8 = 9;
const CYCLIC_TORQUE: i8 = 10;

/// Mirrors the CiA-402 walk validated on the test rig: home once via the configured homing
/// method, then drive Profile Position moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// At Operation Enabled with nothing in progress, or not yet at Operation Enabled.
    Init,
    HomingArm,
    HomingStart,
    HomingFinish,
    SwitchToPp,
    PpSettle(u8),
    PpWaitAckLow,
    PpSendSetpoint,
    PpDropSetpoint,
    PpMoving,
    /// Waiting for the drive to show the mode of the setpoint it is to follow, at a setpoint
    /// of zero and with a latched Halt still held.
    FollowArm,
    /// Following `Inner::follow`, given anew by commands.
    Following,
    /// Ramping to a stop, holding controlword bit 8 (Halt). The counter is only a backstop;
    /// the phase normally ends as soon as the axis reports standstill.
    Halting(u16),
}

/// Diagnostic deadline only. Expiry must never release Halt while velocity is nonzero.
const HALT_DEADLINE: Duration = Duration::from_secs(3);

impl Inner {
    /// How far a position is from the move's target. On an axis whose position starts over
    /// the target counts from any turn.
    fn off_target(&self, position: i32) -> u64 {
        let off = i64::from(position) - i64::from(self.target_position);
        match self.turn {
            Some(turn) => {
                let within = off.rem_euclid(turn.into());
                within.min(i64::from(turn) - within).unsigned_abs()
            }
            None => off.unsigned_abs(),
        }
    }
}

#[derive(Debug)]
struct Inner {
    phase: Phase,
    /// The power stage is to be off: the drive is held in Switch on Disabled, not walked up to
    /// Operation Enabled. So from the start, after a `Disable`, a fault and a power stage that
    /// went off unasked, until an `Enable`.
    disabled: bool,
    /// Hold the stopped trajectory until an explicit replacement command is accepted.
    halt_latched: bool,
    held_move: Option<HeldMove>,
    /// The setpoint the axis follows, or is about to.
    follow: Option<Setpoint>,
    /// The stop under way ends a followed setpoint: it brakes at a speed of zero in Cyclic
    /// Synchronous Velocity mode, which needs no Halt function in that mode.
    follow_brake: bool,
    motion_profile: Option<MotionProfile>,
    /// A failed profile stays Error after Halt; only an explicit Home clears it. Holds the
    /// condition code that says why.
    profile_failed: Option<&'static str>,
    position_actual: i32,
    /// One turn in UU where the machine states the axis as rotary: the drive's
    /// Modulo Factor, after which its position starts over.
    turn: Option<i32>,
    /// [`PROFILE_HANDSHAKE_DEADLINE`] and [`HALT_DEADLINE`] in periods of the machine's cycle.
    handshake_periods: u16,
    halt_periods: u16,
    homed: bool,
    /// The machine states that the reference holds while the power stage is off.
    keeps_reference: bool,
    /// The drive was in Operation Enabled at the last exchange.
    operational: bool,
    /// The power stage went off without a `Disable` or a fault and no `Enable` came since.
    power_lost: bool,
    pending: Option<Pending>,
    target_position: i32,
    velocity: u32,
    accel: u32,
    /// Set once `homing_attained` (statusword bit 12) has been observed low during the
    /// current HomingStart, so a stale latched-high value can't look like an instant completion.
    homing_cleared: bool,
    /// One Fault Reset pulse asked for by a reset command. The next encoded image takes it
    /// whatever the drive's state and sets controlword bit 7 only if the drive is still
    /// faulted. The drive acts on the bit's rising edge.
    reset_requested: bool,
}

/// States a condition's level: raised while `present`.
fn state(io: &mut DeviceIo, condition: Local, present: bool) {
    if present {
        io.raise(condition);
    } else {
        io.clear(condition);
    }
}

/// The axis is the device's only signal; its conditions are declared after it, in this order.
const AXIS: Local = 0;
/// The drive reports a fault in its statusword.
const DRIVE_FAULT: Local = 1;
/// The power stage went off without a `Disable` and without a fault, until the next `Enable`.
const POWER_LOST: Local = 2;
/// The safety circuit has removed the drive's torque. Its own condition because this drive
/// leaves the statusword's fault bit clear under STO.
const SAFE_TORQUE_OFF: Local = 3;
const HALT_UNCONFIRMED: Local = 4;
const FIRST_PROFILE_FAILURE: Local = 5;
const CONDITIONS: [&str; 4] = [
    axis_condition::DRIVE_FAULT,
    axis_condition::POWER_LOST,
    axis_condition::SAFE_TORQUE_OFF,
    "halt_unconfirmed",
];
/// Why a motion profile was given up; at most one lasts at a time.
const PROFILE_FAILURES: [&str; 4] = [
    "profile_target_before_speed_changes",
    "profile_thresholds_skipped",
    "profile_ack_deadline",
    "profile_threshold_before_ack",
];
/// RxPDO 0x1600 as the drive gets it.
#[derive(EtherCrabWireWrite)]
#[wire(bytes = 25)]
struct Outputs {
    #[wire(bytes = 2)]
    controlword: u16,
    #[wire(bytes = 4)]
    target_position: i32,
    #[wire(bytes = 4)]
    profile_velocity: u32,
    #[wire(bytes = 4)]
    profile_acceleration: u32,
    #[wire(bytes = 4)]
    profile_deceleration: u32,
    #[wire(bytes = 1)]
    mode: i8,
    #[wire(bytes = 4)]
    target_velocity: i32,
    #[wire(bytes = 2)]
    target_torque: i16,
}
const OUTPUT_BYTES: usize = Outputs::PACKED_LEN;

/// The entries of TxPDO 0x1A00 every drive maps. The optional Error Code (2 bytes) and Digital
/// Inputs (4 bytes) follow them.
#[derive(EtherCrabWireRead)]
#[wire(bytes = 13)]
struct Inputs {
    #[wire(bytes = 2)]
    statusword: u16,
    #[wire(bytes = 4)]
    velocity_actual: i32,
    #[wire(bytes = 1)]
    mode_display: i8,
    #[wire(bytes = 4)]
    position_actual: i32,
    #[wire(bytes = 2)]
    torque_actual: i16,
}
const INPUT_BYTES: [usize; 3] = [Inputs::PACKED_LEN, 15, 19];

/// How the axis finds its reference, as the machine states it and this drive takes it.
#[derive(Debug, Clone, Copy)]
struct Reference {
    method: i8,
    /// Homing switch and zero search speeds (0x6099), in UU/s.
    switch_speed: u32,
    zero_speed: u32,
    /// Homing acceleration (0x609A), in UU/s², where the machine states one.
    acceleration: Option<u32>,
    stopper: Option<Stopper>,
}

impl Reference {
    fn of(homing: Option<Homing>, stopper: Option<Stopper>) -> Result<Reference, String> {
        let homing = homing.ok_or("the machine states no homing for the axis")?;
        let method = homing.method;
        if !HOMING_METHODS.contains(&method) {
            return Err(format!("homing method {method} is not one the iX7NH has"));
        }
        let zero_speed = homing.zero_speed.ok_or("the homing needs a zero_speed")?;
        if homing.switch_speed == 0 || zero_speed == 0 {
            return Err("homing speeds must be positive".into());
        }
        match (homes_on_stopper(method), stopper) {
            (true, None) => return Err(format!("homing method {method} needs a stopper")),
            (false, Some(_)) => return Err(format!("homing method {method} uses no stopper")),
            _ => {}
        }
        Ok(Reference {
            method,
            switch_speed: homing.switch_speed,
            zero_speed,
            acceleration: homing.acceleration,
            stopper,
        })
    }
}

struct Ix7nh {
    config: AxisConfig,
    /// From the machine's homing, once the axis is configured.
    reference: Option<Reference>,
    /// Position window (0x6067): how close to the target counts as reached, in UU.
    position_window: u32,
    /// The travel limits in UU, as the cycle states them before the start: the drive's own
    /// software limits (0x607D). `None` for an axis without travel limits.
    travel: Option<(i32, i32)>,
    /// The highest speed and the highest acceleration the machine states for the axis, in UU/s
    /// and UU/s²: what a move that names none is made at. No highest speed where the machine
    /// states none.
    highest_speed: Option<u32>,
    highest_acceleration: u32,
    inner: Inner,
    /// The reading as last published.
    status: AxisReading,
    halt_option_verified: bool,
    /// The drive reported a fault in the last decoded statusword.
    drive_fault: bool,
    input_bytes: usize,
    /// From the last decoded statusword; the encode step walks the CiA-402 states from it.
    state: Option<DriveState>,
    mode_display: i8,
    /// Inputs were decoded at least once: before that the drive's state is unknown and the
    /// image stays zero.
    seen: bool,
    /// Inputs were decoded since the last encode.
    decoded: bool,
}

impl Ix7nh {
    fn new(config: AxisConfig, period: Duration) -> Ix7nh {
        Ix7nh {
            reference: None,
            position_window: 0,
            travel: None,
            highest_speed: None,
            highest_acceleration: 0,
            inner: Inner {
                phase: Phase::Init,
                disabled: true,
                halt_latched: false,
                held_move: None,
                follow: None,
                follow_brake: false,
                motion_profile: None,
                profile_failed: None,
                position_actual: 0,
                turn: None,
                handshake_periods: periods(PROFILE_HANDSHAKE_DEADLINE, period),
                halt_periods: periods(HALT_DEADLINE, period),
                homed: false,
                keeps_reference: false,
                operational: false,
                power_lost: false,
                pending: None,
                target_position: 0,
                velocity: 0,
                accel: 0,
                homing_cleared: false,
                reset_requested: false,
            },
            config,
            status: AxisReading::INITIAL,
            halt_option_verified: false,
            drive_fault: false,
            input_bytes: INPUT_BYTES[0],
            state: None,
            mode_display: 0,
            seen: false,
            decoded: false,
        }
    }

    /// One command of the port: done, or refused with why. Every command has its own answer.
    fn command(&mut self, command: AxisCommand) -> Result<(), Reason> {
        let switches = matches!(
            command,
            AxisCommand::Enable | AxisCommand::Disable | AxisCommand::Stop | AxisCommand::ResetFault
        );
        if self.inner.disabled && !switches {
            let why = match self.drive_fault {
                true => Refusal::Faulted,
                false => Refusal::NotEnabled,
            };
            return Err(why.into());
        }
        match command {
            AxisCommand::Enable => self.enable()?,
            AxisCommand::Disable => self.disable(),
            AxisCommand::Home => self.home()?,
            // A speed or an acceleration the move leaves out is the highest the machine states.
            AxisCommand::MoveTo {
                position,
                speed,
                acceleration,
                ..
            } => self.accept_move(
                position,
                speed.or(self.highest_speed).ok_or(Refusal::SpeedNotStated)?,
                acceleration.unwrap_or(self.highest_acceleration),
                None,
            )?,
            AxisCommand::MoveBy { .. } => return Err(Reason::NoSuchCommand),
            AxisCommand::Speed { speed } => self.follow(Setpoint::Speed(speed))?,
            AxisCommand::Torque { torque } => {
                let torque = i16::try_from(torque).map_err(|_| Reason::OutOfRange)?;
                self.follow(Setpoint::Torque(torque))?
            }
            AxisCommand::MoveProfile {
                position,
                speed,
                acceleration,
                changes,
                changes_len,
            } => {
                let changes = changes
                    .get(..usize::from(changes_len))
                    .ok_or(Refusal::InvalidProfile)?;
                self.accept_move(position, speed, acceleration, Some(changes))?
            }
            AxisCommand::Stop => self.stop(),
            AxisCommand::Hold => self.hold()?,
            AxisCommand::Resume => self.resume()?,
            AxisCommand::ResetFault => self.reset_fault()?,
        }
        Ok(())
    }

    /// Switch the power stage on: the drive is walked up to Operation Enabled over the next
    /// periods. A faulted drive is reset first.
    fn enable(&mut self) -> Result<(), Refusal> {
        if self.drive_fault {
            return Err(Refusal::Faulted);
        }
        self.inner.disabled = false;
        self.inner.power_lost = false;
        Ok(())
    }

    /// Switch the power stage off at once, abandoning anything queued, running or held. The
    /// axis is not braked first. Its reference goes as on any other way out of Operation
    /// Enabled.
    fn disable(&mut self) {
        let inner = &mut self.inner;
        inner.disabled = true;
        inner.pending = None;
        inner.follow = None;
        lose_operation_enable(inner);
        self.status.held = false;
        if self.status.state != AxisState::Error {
            self.status.state = AxisState::Disabled;
        }
    }

    /// Request one reset pulse only at standstill; never restore an interrupted move.
    ///
    /// Only a fault the drive itself reports qualifies. An Error left by a failed continuous
    /// profile has no drive fault behind it and is recovered by a home, not by a pulse.
    fn reset_fault(&mut self) -> Result<(), Refusal> {
        if !self.drive_fault {
            return Err(Refusal::NotFaulted);
        }
        if self.status.speed != 0 || self.inner.reset_requested {
            return Err(Refusal::Busy);
        }
        let inner = &mut self.inner;
        inner.pending = None;
        inner.held_move = None;
        inner.homed = false;
        inner.halt_latched = true;
        inner.motion_profile = None;
        inner.reset_requested = true;
        Ok(())
    }

    fn home(&mut self) -> Result<(), Refusal> {
        if !self.halt_option_verified {
            return Err(Refusal::StopUnverified);
        }
        // Ahead of every state check: an axis with no torque is not busy or unhomed, it is
        // switched off at the safety circuit, and reporting one of those sends an operator
        // looking for a stuck command.
        if self.status.safe_torque_off == Some(true) {
            return Err(Refusal::SafeTorqueOff);
        }
        let inner = &mut self.inner;
        if inner.held_move.is_some() {
            return Err(Refusal::Busy);
        }
        if self.status.state == AxisState::Error
            && (inner.profile_failed.is_none() || self.drive_fault)
        {
            return Err(Refusal::Faulted);
        }
        if inner.pending.is_some() || inner.phase != Phase::Init {
            return Err(Refusal::Busy);
        }
        // Nothing is queued behind a power stage that is still coming on.
        if !inner.operational {
            return Err(Refusal::NotEnabled);
        }
        inner.profile_failed = None;
        inner.pending = Some(Pending::Home);
        // Reflect the accepted command at once, so a client that reads right after it doesn't
        // see a stale Idle/NotHomed and conclude nothing is happening.
        self.status.state = AxisState::Homing;
        Ok(())
    }

    fn accept_move(
        &mut self,
        position_uu: i32,
        speed_uu: u32,
        accel_uu: u32,
        transitions: Option<&[SpeedChange]>,
    ) -> Result<(), Refusal> {
        // After the argument checks, because a request the axis could never accept is a
        // caller's bug whatever the safety circuit is doing.
        if self.status.safe_torque_off == Some(true) {
            return Err(Refusal::SafeTorqueOff);
        }
        let inner = &mut self.inner;
        if inner.held_move.is_some() {
            return Err(Refusal::Busy);
        }
        if inner.profile_failed.is_some() || self.status.state == AxisState::Error {
            return Err(Refusal::Faulted);
        }
        if !inner.homed {
            return Err(Refusal::NotHomed);
        }
        if !inner.operational {
            return Err(Refusal::NotEnabled);
        }
        if !self.halt_option_verified {
            return Err(Refusal::StopUnverified);
        }
        if inner.pending.is_some() || inner.phase != Phase::Init {
            return Err(Refusal::Busy);
        }
        if inner.turn.is_some_and(|turn| !(0..turn).contains(&inner.position_actual)) {
            return Err(Refusal::ModuloInactive);
        }
        let motion_profile = transitions
            .map(|points| {
                validate_profile(
                    inner.position_actual,
                    position_uu,
                    points,
                )
            })
            .transpose()?;
        inner.motion_profile = motion_profile;
        inner.pending = Some(Pending::Move(MoveParams {
            position_uu,
            speed_uu,
            accel_uu,
        }));
        self.status.state = AxisState::Moving;
        Ok(())
    }

    /// Follow a speed or a torque from now on, or replace the one followed. Taken at standstill
    /// and while a setpoint is followed; a move must be stopped first.
    fn follow(&mut self, setpoint: Setpoint) -> Result<(), Refusal> {
        if self.status.safe_torque_off == Some(true) {
            return Err(Refusal::SafeTorqueOff);
        }
        let inner = &mut self.inner;
        if inner.held_move.is_some() {
            return Err(Refusal::Busy);
        }
        if inner.profile_failed.is_some() || self.status.state == AxisState::Error {
            return Err(Refusal::Faulted);
        }
        if !inner.homed {
            return Err(Refusal::NotHomed);
        }
        if !inner.operational {
            return Err(Refusal::NotEnabled);
        }
        if !self.halt_option_verified {
            return Err(Refusal::StopUnverified);
        }
        match (inner.phase, inner.pending) {
            (Phase::FollowArm | Phase::Following, _) => inner.follow = Some(setpoint),
            (Phase::Init, None | Some(Pending::Follow(_))) => {
                inner.pending = Some(Pending::Follow(setpoint));
            }
            _ => return Err(Refusal::Busy),
        }
        self.status.state = AxisState::Moving;
        Ok(())
    }

    /// Abort whatever is in progress: a queued command, a homing run, a move, or a setpoint
    /// that is followed.
    ///
    /// Homing stops because controlword bit 4 (Homing Start) is only asserted while the
    /// homing phases run. A profile move needs more: its setpoint is already latched in the
    /// drive and the trajectory would run to the target regardless, so bit 8 (Halt) is held
    /// until the axis reports standstill.
    ///
    /// An aborted home leaves the position reference undefined, so the axis returns to
    /// NotHomed. An aborted move keeps it. Always succeeds; with nothing in flight it is a
    /// no-op, so a function can call it every period.
    fn stop(&mut self) {
        self.inner.held_move = None;
        self.status.held = false;
        request_halt(&mut self.inner);
    }

    /// Pause a move while retaining its target and the speed changes it has not made yet.
    /// Homing cannot be resumed.
    fn hold(&mut self) -> Result<(), Refusal> {
        let inner = &mut self.inner;
        if inner.profile_failed.is_some() || self.status.state == AxisState::Error {
            return Err(Refusal::Faulted);
        }
        if inner.held_move.is_some() {
            return Ok(());
        }
        if !inner.homed {
            return Err(Refusal::NotHomed);
        }
        let target = match inner.pending {
            Some(Pending::Move(target)) => target,
            None if matches!(
                inner.phase,
                Phase::PpSettle(_)
                    | Phase::PpWaitAckLow
                    | Phase::PpSendSetpoint
                    | Phase::PpDropSetpoint
                    | Phase::PpMoving
            ) =>
            {
                MoveParams {
                    position_uu: inner.target_position,
                    speed_uu: inner.velocity,
                    accel_uu: inner.accel,
                }
            }
            _ => return Err(Refusal::NoMove),
        };
        inner.held_move = Some(HeldMove {
            target,
            profile: inner.motion_profile,
        });
        request_halt(inner);
        self.status.held = true;
        self.status.state = AxisState::Moving;
        Ok(())
    }

    /// Explicitly resume only after the held move reaches standstill.
    fn resume(&mut self) -> Result<(), Refusal> {
        // The held target is already gone if the circuit opened while it was saved, so this
        // is the answer for a circuit that is open right now.
        if self.status.safe_torque_off == Some(true) {
            return Err(Refusal::SafeTorqueOff);
        }
        let inner = &mut self.inner;
        if inner.profile_failed.is_some() || self.status.state == AxisState::Error {
            return Err(Refusal::Faulted);
        }
        if inner.phase != Phase::Init || inner.pending.is_some() {
            return Err(Refusal::Busy);
        }
        if !inner.homed {
            return Err(Refusal::NotHomed);
        }
        let HeldMove {
            mut target,
            mut profile,
        } = inner.held_move.take().ok_or(Refusal::NotHeld)?;
        if let Some(profile) = &mut profile {
            // The axis braked past these, so the move goes on at the speed of the last.
            while let Some(change) = profile.passed(inner.position_actual) {
                target.speed_uu = change.speed_uu;
            }
            profile.handshake_cycles = 0;
        }
        inner.motion_profile = profile;
        inner.pending = Some(Pending::Move(target));
        self.status.held = false;
        self.status.state = AxisState::Moving;
        Ok(())
    }
}

fn request_halt(inner: &mut Inner) {
    inner.motion_profile = None;
    if inner.pending.is_none() && inner.phase == Phase::Init {
        return;
    }
    if matches!(inner.pending, Some(Pending::Home))
        || matches!(
            inner.phase,
            Phase::HomingArm | Phase::HomingStart | Phase::HomingFinish | Phase::SwitchToPp
        )
    {
        inner.homed = false;
    }
    if matches!(inner.phase, Phase::FollowArm | Phase::Following) {
        inner.follow_brake = true;
    }
    inner.follow = None;
    inner.pending = None;
    inner.halt_latched = true;
    if !matches!(inner.phase, Phase::Halting(_)) {
        inner.phase = Phase::Halting(inner.halt_periods);
    }
}

fn validate_profile(
    start: i32,
    target: i32,
    points: &[SpeedChange],
) -> Result<MotionProfile, Refusal> {
    if points.is_empty() || points.len() > MAX_SPEED_CHANGES || start == target {
        return Err(Refusal::InvalidProfile);
    }
    let mut profile = MotionProfile {
        transitions: [EncoderTransition::default(); MAX_SPEED_CHANGES],
        len: points.len(),
        next: 0,
        increasing: target > start,
        handshake_cycles: 0,
    };
    let mut previous = start;
    for (i, point) in points.iter().enumerate() {
        let position = point.position;
        if !(if profile.increasing {
            previous < position && position < target
        } else {
            previous > position && position > target
        }) {
            return Err(Refusal::InvalidProfile);
        }
        profile.transitions[i] = EncoderTransition {
            position_uu: position,
            speed_uu: point.speed,
        };
        previous = position;
    }
    Ok(profile)
}

/// Retains Halt; only an explicit home recovers. `code` is the condition that says why.
fn fail_profile(inner: &mut Inner, code: &'static str) -> Phase {
    inner.profile_failed = Some(code);
    inner.held_move = None;
    request_halt(inner);
    inner.phase
}

/// Advance the PP handshake and trigger velocity changes from this cycle's raw encoder
/// reading. iX7NH V1.7 section 5.4.1, Change Immediately: bit 4 rising with bit 5 starts a
/// replacement PP command while still moving. Every replacement keeps the same final target
/// and changes only 0x6081.
fn advance_pp_phase(
    inner: &mut Inner,
    ack: bool,
    reached: bool,
    position: i32,
    velocity: i32,
    window: u32,
) -> Phase {
    if let Some(mut profile) = inner.motion_profile {
        if profile.crossed(position, inner.target_position) && profile.next < profile.len {
            return fail_profile(inner, "profile_target_before_speed_changes");
        }
        if inner.phase == Phase::PpMoving {
            profile.handshake_cycles = 0;
            if profile.next < profile.len {
                let change = profile.transitions[profile.next];
                if profile.crossed(position, change.position_uu) {
                    if profile.next + 1 < profile.len
                        && profile
                            .crossed(position, profile.transitions[profile.next + 1].position_uu)
                    {
                        return fail_profile(inner, "profile_thresholds_skipped");
                    }
                    inner.velocity = change.speed_uu;
                    profile.next += 1;
                    // Drop bit 4/observe ACK low before generating the next rising edge.
                    inner.phase = Phase::PpWaitAckLow;
                }
            }
        } else {
            profile.handshake_cycles = profile.handshake_cycles.saturating_add(1);
            if profile.handshake_cycles >= inner.handshake_periods {
                return fail_profile(inner, "profile_ack_deadline");
            }
            if profile.next < profile.len
                && profile.crossed(position, profile.transitions[profile.next].position_uu)
            {
                return fail_profile(inner, "profile_threshold_before_ack");
            }
        }
        inner.motion_profile = Some(profile);
    }
    match inner.phase {
        Phase::PpSettle(0) => Phase::PpWaitAckLow,
        Phase::PpSettle(n) => Phase::PpSettle(n - 1),
        Phase::PpWaitAckLow => replacement_start(inner, ack),
        Phase::PpSendSetpoint if ack => Phase::PpDropSetpoint,
        Phase::PpSendSetpoint => Phase::PpSendSetpoint,
        Phase::PpDropSetpoint if !ack => Phase::PpMoving,
        Phase::PpDropSetpoint => Phase::PpDropSetpoint,
        Phase::PpMoving
            if move_complete(reached, velocity, inner.off_target(position), window) =>
        {
            inner.motion_profile = None;
            Phase::Init
        }
        phase => phase,
    }
}

/// Out of Operation Enabled whatever was queued or running is abandoned, and the reference is
/// gone unless the machine states that it holds; an interrupted homing run leaves none either
/// way.
fn lose_operation_enable(inner: &mut Inner) {
    inner.operational = false;
    inner.motion_profile = None;
    inner.held_move = None;
    inner.pending = None;
    let homing = matches!(
        inner.phase,
        Phase::HomingArm | Phase::HomingStart | Phase::HomingFinish | Phase::SwitchToPp
    );
    if homing || !inner.keeps_reference {
        inner.homed = false;
    }
    inner.phase = Phase::Init;
}

/// Bit 31 of Digital Inputs (0x60FD): high while the drive's safe-torque-off input is not
/// made. The statusword is no substitute: with the input open the fault bit stays clear.
const STO_INPUT_OPEN: u32 = 1 << 31;

/// Whether the safety circuit is open, from the drive's input image, or `None` where 0x60FD
/// is not mapped. Bounds-checked, because a drive that refused the seventh mapping entry runs
/// with a shorter image.
fn sto_input_open(inputs: &[u8]) -> Option<bool> {
    let word: [u8; 4] = inputs.get(15..19)?.try_into().ok()?;
    Some(u32::from_le_bytes(word) & STO_INPUT_OPEN != 0)
}

/// Keep Halt during preparation; release it atomically with the replacement edge.
fn replacement_start(inner: &mut Inner, setpoint_ack: bool) -> Phase {
    if setpoint_ack {
        Phase::PpWaitAckLow
    } else {
        inner.halt_latched = false;
        Phase::PpSendSetpoint
    }
}

// Target Reached alone may still describe the previous halted trajectory.
fn move_complete(reached: bool, velocity: i32, off_target: u64, window: u32) -> bool {
    reached && velocity == 0 && off_target <= u64::from(window)
}

fn next_halt_phase(remaining: u16, velocity_actual: i32) -> Phase {
    if velocity_actual == 0 {
        Phase::Init
    } else {
        Phase::Halting(remaining.saturating_sub(1))
    }
}

fn reported_state(drive_fault: bool, inner: &Inner) -> AxisState {
    // A handshake failure requests a controlled Halt; it stays Moving until raw velocity
    // confirms standstill, then exposes the latched Error.
    let profile_fault_at_rest =
        inner.profile_failed.is_some() && !matches!(inner.phase, Phase::Halting(_));
    let fault = drive_fault || profile_fault_at_rest;
    if (inner.disabled || !inner.operational) && !fault {
        return AxisState::Disabled;
    }
    derive_state(fault, inner.homed, inner.phase)
}

fn derive_state(fault: bool, homed: bool, phase: Phase) -> AxisState {
    if fault {
        return AxisState::Error;
    }
    match phase {
        Phase::HomingArm | Phase::HomingStart | Phase::HomingFinish | Phase::SwitchToPp => {
            AxisState::Homing
        }
        Phase::PpSettle(_)
        | Phase::PpWaitAckLow
        | Phase::PpSendSetpoint
        | Phase::PpDropSetpoint
        | Phase::PpMoving
        // Under a setpoint the axis takes no move, also while the setpoint is zero.
        | Phase::FollowArm
        | Phase::Following
        // Still decelerating under Halt, so still Moving.
        | Phase::Halting(_) => AxisState::Moving,
        Phase::Init => {
            if homed {
                AxisState::Idle
            } else {
                AxisState::NotHomed
            }
        }
    }
}

fn sdo<const N: usize>(
    bus: &mut dyn Startup,
    index: u16,
    sub: u8,
    bytes: [u8; N],
) -> Result<(), String> {
    bus.sdo_write(index, sub, &bytes)
        .map_err(|error| format!("SDO write {index:#06x}:{sub:02x}: {error}"))
}

/// An input's selection, written where it reads another value.
fn input_selection(input: u8, value: i64, note: &'static str) -> SdoWrite {
    SdoWrite {
        index: INPUT_SELECTION + u16::from(input - 1),
        subindex: 0,
        kind: SdoKind::U16,
        value,
        persist: false,
        power_cycle: false,
        note,
    }
}

/// Applies a setting the drive keeps. Whether it changed: a changed one is not active before
/// the drive's next power-on.
fn keep(bus: &mut dyn Startup, write: &SdoWrite) -> Result<bool, String> {
    // Do not continue with unknown save-mode state or claim a failed save succeeded.
    let applied = startup::apply(bus, write).map_err(|error| {
        format!(
            "{:#06x} ({}) failed: {error}; persistence/activation is unverified",
            write.index, write.note
        )
    })?;
    match applied {
        ApplyResult::Unchanged => info!(
            "{:#06x} already reports {}; no write/save performed. Live readback cannot verify \
             persistence or power-on activation ({})",
            write.index, write.value, write.note
        ),
        ApplyResult::Changed => warn!(
            "DRIVE POWER CYCLE REQUIRED: saved {:#06x} = {} ({})",
            write.index, write.value, write.note
        ),
    }
    Ok(applied == ApplyResult::Changed)
}

/// A write the start goes on without. A refusal is logged with its object, so that a start-up
/// log names every write the drive did not take.
fn tolerated(bus: &mut dyn Startup, index: u16, sub: u8, bytes: &[u8], what: &str) {
    if let Err(error) = bus.sdo_write(index, sub, bytes) {
        warn!("{what} ({index:#06x}:{sub:02x}) refused by the drive: {error}");
    }
}

impl Ix7nh {
    /// Mapping and parameters, in PRE-OP.
    fn configure(&mut self, bus: &mut dyn Startup) -> Result<(), String> {
        // V1.7 Halt behavior is defined for options 1/2, not the factory value 0. The rig
        // transmitted Halt with option 0 yet ran to target. Option 1 uses the same profile
        // deceleration carried by the cyclic PDO. Never admit motion when writing or reading
        // back this setting fails.
        self.halt_option_verified = false;
        let written = bus.sdo_write(0x605d, 0, &1i16.to_le_bytes());
        let readback = startup::read(bus, 0x605d, 0, SdoKind::I16);
        self.halt_option_verified = written.is_ok() && readback == Ok(1);
        if self.halt_option_verified {
            info!("axis Halt option 0x605D:00 verified as 1 (profile deceleration)");
        } else {
            error!("axis motion blocked: Halt option 0x605D:00 write={written:?}, readback={readback:?}; expected 1");
        }

        // Start in Homing mode. Once homing completes the mode switches to PP via the PDO.
        sdo(bus, 0x6060, 0, 6i8.to_le_bytes())?;

        // Homing method (0x6098), e.g. -3: drive into the negative stopper, hold per torque
        // (0x2409) / time (0x240A), then back off and home on the first index pulse.
        let homing = self.reference.ok_or("the axis was not configured before the start")?;
        sdo(bus, 0x6098, 0, homing.method.to_le_bytes())?;
        if let Some(stopper) = homing.stopper {
            sdo(bus, 0x2409, 0, stopper.torque.to_le_bytes())?;
            sdo(bus, 0x240A, 0, stopper.hold_ms.to_le_bytes())?;
        }
        if let Some(acceleration) = homing.acceleration {
            sdo(bus, 0x609A, 0, acceleration.to_le_bytes())?;
        }
        // A drive that refuses one homes at its stored speed, not the configured one.
        for (sub, speed, what) in [
            (1, homing.switch_speed, "switch"),
            (2, homing.zero_speed, "zero"),
        ] {
            if let Err(error) = bus.sdo_write(0x6099, sub, &speed.to_le_bytes()) {
                warn!(
                    "homing {what} speed (0x6099:{sub:02x}) refused by the drive: {error}. \
                     Homing will use the drive's stored speed, not the configured {speed} UU/s"
                );
            }
        }

        // RxPDO 0x1600 (Master -> Drive).
        const RX_ENTRIES: [u32; 8] = [
            0x6040_0010,
            0x607A_0020,
            0x6081_0020,
            0x6083_0020,
            0x6084_0020,
            0x6060_0008,
            0x60FF_0020,
            0x6071_0010,
        ];
        sdo(bus, 0x1600, 0, 0u8.to_le_bytes())?;
        for (sub, entry) in RX_ENTRIES.into_iter().enumerate() {
            sdo(bus, 0x1600, sub as u8 + 1, entry.to_le_bytes())?;
        }
        sdo(bus, 0x1600, 0, (RX_ENTRIES.len() as u8).to_le_bytes())?;

        // TxPDO 0x1A00 (Drive -> Master): five entries at 13 B, plus the two optional entries
        // written below: Error Code(16) at 15 B and Digital Inputs(32) at 19 B.
        sdo(bus, 0x1A00, 0, 0u8.to_le_bytes())?;
        for (sub, entry) in [
            0x6041_0010u32,
            0x606C_0020,
            0x6061_0008,
            0x6064_0020,
            0x6077_0010,
        ]
        .into_iter()
        .enumerate()
        {
            sdo(bus, 0x1A00, sub as u8 + 1, entry.to_le_bytes())?;
        }
        // Error Code 0x603F, so a fault says which alarm. Tolerated rather than required: a
        // refusal must not take the server down. The decode copes with a 13-byte image and
        // reports no alarm code.
        let alarm_mapped = match bus.sdo_write(0x1A00, 6, &0x603F_0010u32.to_le_bytes()) {
            Ok(()) => true,
            Err(error) => {
                warn!(
                    "the drive refused 0x1A00:06 (Error Code 0x603F): {error}; a drive fault \
                     will be reported without its alarm code"
                );
                false
            }
        };
        // Digital Inputs 0x60FD, whose bit 31 is the safe-torque-off input. Attempted only
        // once the sixth entry is accepted: letting the two share a subindex would make where
        // the alarm code sits depend on which write the drive took.
        let sto_mapped = alarm_mapped
            && match bus.sdo_write(0x1A00, 7, &0x60FD_0020u32.to_le_bytes()) {
                Ok(()) => true,
                Err(error) => {
                    warn!(
                        "the drive refused 0x1A00:07 (Digital Inputs 0x60FD): {error}; the \
                         safe-torque-off state will be reported as unknown"
                    );
                    false
                }
            };

        // The count is raised only over entries the drive accepted. A refused count steps
        // back one entry at a time, so a drive that takes the alarm code but not the input
        // word keeps the alarm code. The five are not optional.
        let mut declared = 5 + u8::from(alarm_mapped) + u8::from(sto_mapped);
        loop {
            match bus.sdo_write(0x1A00, 0, &declared.to_le_bytes()) {
                Ok(()) => break,
                Err(error) if declared > 5 => {
                    warn!("the drive refused a {declared}-entry TxPDO count: {error}; declaring one entry fewer");
                    // The abandoned entry is cleared as well as uncounted.
                    let _ = bus.sdo_write(0x1A00, declared, &0u32.to_le_bytes());
                    declared -= 1;
                }
                Err(error) => {
                    return Err(format!(
                        "the drive refused the five-entry TxPDO count 0x1A00:00: {error}"
                    ));
                }
            }
        }

        // Assign SM2 <- 0x1600, SM3 <- 0x1A00. The manual's default is 0x1601/0x1A01.
        for (assign, pdo) in [(0x1C12, 0x1600u16), (0x1C13, 0x1A00)] {
            sdo(bus, assign, 0, 0u8.to_le_bytes())?;
            sdo(bus, assign, 1, pdo.to_le_bytes())?;
            sdo(bus, assign, 0, 1u8.to_le_bytes())?;
        }

        // Force Free-Run on both process-data SMs. The master drives no DC SYNC0.
        tolerated(bus, 0x1C32, 1, &0u16.to_le_bytes(), "free-run on the output sync manager");
        tolerated(bus, 0x1C33, 1, &0u16.to_le_bytes(), "free-run on the input sync manager");

        self.modulo(bus)?;
        self.assign_inputs(bus)?;
        if let Some(pulses) = self.config.encoder_output_pulses {
            let note = "encoder output pulses per motor revolution";
            keep(bus, &kept(0x2422, SdoKind::U32, pulses.into(), note))?;
        }

        tolerated(bus, 0x6067, 0, &self.position_window.to_le_bytes(), "position window");

        // Software position limits (0x607D), as a backstop in the drive behind the range check
        // on a move command.
        if let Some((min, max)) = self.travel {
            sdo(bus, 0x607D, 1, min.to_le_bytes())?;
            sdo(bus, 0x607D, 2, max.to_le_bytes())?;
        }
        Ok(())
    }

    /// Switches the drive's Modulo function on for a rotary axis, with one
    /// turn as its factor, and off for every other axis. A change stops the start: until the
    /// drive's next power-on its position runs as before.
    fn modulo(&self, bus: &mut dyn Startup) -> Result<(), String> {
        let turn = self.inner.turn;
        let mode = if turn.is_some() { MODULO_ABSOLUTE } else { 0 };
        let mut changed = keep(bus, &kept(0x240B, SdoKind::U16, mode, "Modulo function"))?;
        if let Some(turn) = turn {
            let factor = kept(0x240C, SdoKind::I32, turn.into(), "Modulo factor: one turn");
            changed |= keep(bus, &factor)?;
        }
        if changed {
            return Err(
                "the drive's Modulo function was changed and saved; it is active after the \
                 drive's next power-on. Switch the drive off and on, then start again"
                    .into(),
            );
        }
        Ok(())
    }

    /// Gives each input a limit switch is wired to that switch's function, after taking the
    /// limit functions off every other input: the functions of the other inputs stay.
    fn assign_inputs(&self, bus: &mut dyn Startup) -> Result<(), String> {
        let wired = |input: u8| self.config.limit_switches().find(|(at, _)| *at == input);
        for input in (1..=INPUTS).filter(|input| wired(*input).is_none()) {
            let free = input_selection(input, 0, "no limit switch on this input");
            let limit = |selection: i64| {
                [POSITIVE_LIMIT, NEGATIVE_LIMIT].contains(&(selection & INPUT_FUNCTION))
            };
            let freed = startup::read(bus, free.index, 0, free.kind)
                .and_then(|selection| match limit(selection) {
                    true => startup::apply(bus, &free).map(|_| true),
                    false => Ok(false),
                });
            match freed {
                Ok(true) => info!("DI#{input}: limit function taken off, no switch is wired"),
                Ok(false) => {}
                Err(error) => warn!(
                    "DI#{input} ({:#06x}) could not be freed of a limit function: {error}",
                    free.index
                ),
            }
        }
        for (input, selection) in self.config.limit_switches() {
            let write = input_selection(input, selection, "limit switch");
            let applied = startup::apply(bus, &write);
            applied.map_err(|error| format!("limit switch on DI#{input}: {error}"))?;
        }
        Ok(())
    }
}

/// The commands the axis takes.
static COMMANDS: [AxisCommandKind; 10] = [
    AxisCommandKind::Enable,
    AxisCommandKind::Disable,
    AxisCommandKind::Home,
    AxisCommandKind::MoveTo,
    AxisCommandKind::MoveProfile,
    AxisCommandKind::Speed,
    AxisCommandKind::Torque,
    AxisCommandKind::Hold,
    AxisCommandKind::Resume,
    AxisCommandKind::ResetFault,
];

impl Device for Ix7nh {
    fn configure(&mut self, target: Local, setup: &TargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        if target != AXIS {
            return Ok(capabilities);
        }
        if let Some(turn) = setup.turn {
            if turn.get() > MODULO_FACTOR_MAX {
                return Err(format!(
                    "one turn of {turn} UU is above the drive's Modulo Factor of {MODULO_FACTOR_MAX}"
                ));
            }
            self.inner.turn = Some(turn.get() as i32);
            capabilities.wraps = true;
        }
        self.reference = Some(Reference::of(setup.homing, self.config.stopper)?);
        let window = setup.position_window.filter(|window| *window > 0);
        self.position_window = window.ok_or("the axis needs a position window above 0")?;
        self.travel = travel(setup.limits)?;
        self.highest_speed = highest(setup.limits, Quantity::Speed, "speed")?;
        self.highest_acceleration = highest_acceleration(setup.limits)?;
        self.inner.accel = self.highest_acceleration;
        self.inner.keeps_reference = setup.keeps_reference;
        capabilities.keeps_reference = true;
        capabilities.commands = &COMMANDS;
        Ok(capabilities)
    }

    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::PreOp => self.configure(bus),
            Moment::BeforeSafeOp => {
                // The drive's SII does not advertise the SM2/SM3 enable attribute, so the
                // master leaves the SM Activate byte at 0 and the drive refuses SAFE-OP with
                // an invalid input configuration. Force-enable the process-data SMs: the
                // Activate byte is at offset 6 of each 8-byte sync manager block from 0x0800.
                for sync_manager in [2u16, 3] {
                    bus.register_write(0x0800 + 8 * sync_manager + 6, &[1])
                        .map_err(|error| format!("force-enable SM{sync_manager}: {error}"))?;
                }
                let (inputs, outputs) = bus.image_sizes();
                if !INPUT_BYTES.contains(&inputs) || outputs != OUTPUT_BYTES {
                    return Err(format!(
                        "the ring maps {inputs} input and {outputs} output bytes; this driver \
                         knows inputs of {INPUT_BYTES:?} and outputs of {OUTPUT_BYTES}"
                    ));
                }
                self.input_bytes = inputs;
                Ok(())
            }
            Moment::Op => {
                info!(
                    "axis input image is {} B (13 without the alarm code, 15 without safe \
                     torque off, 19 complete)",
                    self.input_bytes
                );
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        let image = Inputs::unpack_from_slice(inputs);
        let Inputs {
            statusword,
            velocity_actual,
            mode_display,
            position_actual,
            torque_actual,
        } = image.expect("the start refused an image shorter than the mapped entries");
        let alarm = match (inputs.get(13), inputs.get(14)) {
            (Some(low), Some(high)) => Some(u16::from_le_bytes([*low, *high])),
            _ => None,
        };
        let sto_open = sto_input_open(inputs);

        let drive_state = DriveState::from_statusword(statusword);
        let fault = drive_state.is_some_and(DriveState::is_fault);
        let enabled = drive_state == Some(DriveState::OperationEnabled);
        // A fault, or a power stage that went off unasked, leaves the stage off until an
        // `Enable`.
        let lost = self.inner.operational && !enabled;
        self.inner.power_lost |= lost && !fault;
        if fault || lost {
            self.inner.disabled = true;
        }
        self.inner.operational = enabled;
        let target_reached = statusword & TARGET_REACHED != 0;
        // Bit 12 is the setpoint acknowledge in PP and homing attained in HM.
        let setpoint_ack = statusword & ACKNOWLEDGE != 0;
        let homing_attained = setpoint_ack;

        self.drive_fault = fault;
        state(io, DRIVE_FAULT, fault);
        state(io, SAFE_TORQUE_OFF, sto_open == Some(true));
        let inner = &mut self.inner;
        inner.position_actual = position_actual;
        state(io, POWER_LOST, inner.power_lost);

        // Losing the torque does not immediately leave Operation Enabled: for as long as the
        // drive stays there, an interrupted move keeps its latched setpoint and would run to
        // target the moment the circuit is made again. Latching Halt discards the trajectory
        // instead, and it holds until a replacement command, which motion refuses to accept
        // while the circuit is open.
        if sto_open == Some(true) && enabled {
            inner.held_move = None;
            request_halt(inner);
        }

        let followed = matches!(inner.phase, Phase::FollowArm | Phase::Following);
        if fault {
            inner.motion_profile = None;
            inner.held_move = None;
            inner.phase = Phase::Init;
            inner.pending = None;
            inner.homed = false;
        } else if !enabled {
            lose_operation_enable(inner);
        } else {
            if inner.phase == Phase::Init {
                match inner.pending.take() {
                    Some(Pending::Home) => {
                        inner.phase = Phase::HomingArm;
                        inner.homing_cleared = false;
                    }
                    Some(Pending::Move(params)) => {
                        inner.target_position = params.position_uu;
                        inner.velocity = params.speed_uu;
                        inner.accel = params.accel_uu;
                        inner.phase = Phase::PpSettle(5);
                    }
                    Some(Pending::Follow(setpoint)) => {
                        inner.follow = Some(setpoint);
                        inner.phase = Phase::FollowArm;
                    }
                    None => {}
                }
            }

            inner.phase = match inner.phase {
                Phase::HomingArm => {
                    if mode_display == 6 {
                        inner.halt_latched = false;
                        Phase::HomingStart
                    } else {
                        Phase::HomingArm
                    }
                }
                Phase::HomingStart => {
                    // Bit 12 latches high from a previous homing/PP handshake and only clears
                    // once the drive processes this homing operation's start edge. Require
                    // seeing it go low before accepting it going high again.
                    if !homing_attained {
                        inner.homing_cleared = true;
                    }
                    if inner.homing_cleared && homing_attained && target_reached {
                        Phase::HomingFinish
                    } else {
                        Phase::HomingStart
                    }
                }
                // Drop bit 4 for one cycle, then request PP mode.
                Phase::HomingFinish => Phase::SwitchToPp,
                Phase::SwitchToPp => {
                    if mode_display == 1 {
                        inner.homed = true;
                        Phase::Init
                    } else {
                        Phase::SwitchToPp
                    }
                }
                Phase::PpSettle(_)
                | Phase::PpWaitAckLow
                | Phase::PpSendSetpoint
                | Phase::PpDropSetpoint
                | Phase::PpMoving => advance_pp_phase(
                    inner,
                    setpoint_ack,
                    target_reached,
                    position_actual,
                    velocity_actual,
                    self.position_window,
                ),
                // Halt is released only in the setpoint's own mode: there a positioning that
                // was halted earlier has nothing to resume.
                Phase::FollowArm => match inner.follow {
                    Some(setpoint) if mode_display == setpoint.mode() => {
                        inner.halt_latched = false;
                        Phase::Following
                    }
                    _ => Phase::FollowArm,
                },
                Phase::Following => Phase::Following,
                // Reaching the diagnostic deadline must not resume a latched trajectory.
                Phase::Halting(n) => next_halt_phase(n, velocity_actual),
                Phase::Init => Phase::Init,
            };
        }
        let inner = &mut self.inner;
        if !matches!(inner.phase, Phase::Halting(_)) {
            inner.follow_brake = false;
        }
        if followed && !matches!(inner.phase, Phase::FollowArm | Phase::Following) {
            // However the setpoint ended, the drive comes back to positioning under Halt: a
            // positioning that was halted before the setpoint must not resume.
            inner.follow = None;
            inner.halt_latched = true;
        }

        // Past the deadline and still moving: Halt stays, and new motion is refused.
        state(
            io,
            HALT_UNCONFIRMED,
            matches!(inner.phase, Phase::Halting(0)),
        );
        for (index, code) in PROFILE_FAILURES.iter().enumerate() {
            let condition = FIRST_PROFILE_FAILURE + index as Local;
            state(io, condition, inner.profile_failed == Some(*code));
        }

        self.status = AxisReading {
            state: reported_state(fault, inner),
            position: position_actual,
            speed: velocity_actual,
            target: None,
            torque: Some(i32::from(torque_actual)),
            held: inner.held_move.is_some(),
            fault_code: if fault { alarm.map(u32::from) } else { None },
            safe_torque_off: sto_open,
        };
        io.set(AXIS, Value::Axis(self.status));

        self.state = drive_state;
        self.mode_display = mode_display;
        self.seen = true;
        self.decoded = true;
    }

    fn apply(&mut self, _target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        self.command(value.axis_command()?)?;
        io.set(AXIS, Value::Axis(self.status));
        Ok(())
    }

    /// A stop must reach the drive's next image also when it arrives during a bus failure:
    /// the first exchange after the failure then carries Halt, not the interrupted move.
    fn accepts_without_exchange(&self, _target: Local, value: &Value) -> bool {
        matches!(value, Value::AxisCommand(AxisCommand::Stop))
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        if !self.seen {
            return;
        }
        let inner = &mut self.inner;
        // Walk the CiA-402 state machine, or hold the drive off it.
        let mut controlword = match inner.disabled {
            true => DISABLE_VOLTAGE,
            // A drive fault stays latched: only an asked-for reset below sends Fault Reset.
            false => match self.state {
                Some(state) if state.is_fault() => DISABLE_VOLTAGE,
                Some(state) => towards_operation(state).unwrap_or(SHUTDOWN),
                None => SHUTDOWN,
            },
        };
        // The reset pulse goes into an image built on fresh inputs, once.
        let faulted = self.state.is_some_and(DriveState::is_fault);
        if self.decoded && std::mem::take(&mut inner.reset_requested) && faulted {
            controlword |= FAULT_RESET;
        }
        self.decoded = false;
        match inner.phase {
            _ if inner.disabled => {}
            Phase::HomingStart => controlword |= START,
            Phase::PpSendSetpoint => controlword |= START | CHANGE_IMMEDIATELY,
            // Halt: decelerate to standstill per the halt option code, without leaving
            // Operation Enabled the way a Quick Stop would.
            Phase::Halting(_) => controlword |= HALT,
            _ => {}
        }
        if inner.halt_latched && !inner.disabled {
            controlword |= HALT;
        }

        // Mode byte in the PDO: homing while homing, the mode of a followed setpoint, and
        // Profile Position otherwise. A halted homing run stays in its mode.
        let mode_out = match (inner.phase, inner.follow) {
            (Phase::HomingArm | Phase::HomingStart | Phase::HomingFinish, _) => HOMING,
            (Phase::FollowArm | Phase::Following, Some(setpoint)) => setpoint.mode(),
            (Phase::Halting(_), _) if inner.follow_brake => CYCLIC_VELOCITY,
            _ if inner.halt_latched && self.mode_display == HOMING => HOMING,
            _ => PROFILE_POSITION,
        };
        // Zero before the drive shows the setpoint's mode, and while a stop brakes.
        let (target_velocity, target_torque) = match (inner.phase, inner.follow) {
            (Phase::Following, Some(Setpoint::Speed(speed))) => (speed, 0),
            (Phase::Following, Some(Setpoint::Torque(torque))) => (0, torque),
            _ => (0, 0),
        };

        let image = Outputs {
            controlword,
            target_position: inner.target_position,
            profile_velocity: inner.velocity,
            profile_acceleration: inner.accel,
            profile_deceleration: inner.accel,
            mode: mode_out,
            target_velocity,
            target_torque,
        };
        let packed = image.pack_to_slice(outputs);
        packed.expect("the start refused an image of another length");
    }
}

/// The model `iX7NH`.
#[derive(Debug, Clone, Copy)]
pub struct Ix7nhFactory;

/// What wires the drive's one signal to it: nothing beyond its name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct NoWiring {}

impl Factory for Ix7nhFactory {
    type Config = AxisConfig;
    type Wiring = NoWiring;

    fn models(&self) -> Vec<&'static str> {
        vec!["iX7NH"]
    }

    fn is(&self, _model: &str, found: &Identity) -> bool {
        found.name == BUS_NAME
    }

    fn bind(
        &self,
        _model: &str,
        config: AxisConfig,
        binder: &mut Binder<NoWiring>,
    ) -> Result<Box<dyn Device>, String> {
        config.validate()?;
        let entries = binder.entries();
        let [entry] = entries[..] else {
            return Err(format!(
                "the drive is one axis and needs exactly one signal; the configuration wires {}",
                entries.len()
            ));
        };
        let axis = binder.target(
            entry,
            TargetKind::Axis,
            Value::Axis(AxisReading::INITIAL),
        )?;
        // Zero would latch a setpoint the drive can never reach. The highest of each is the
        // machine's to state.
        let above_zero = Limits {
            min: Some(1),
            max: None,
        };
        binder.limit(axis, Quantity::Speed, above_zero);
        binder.limit(axis, Quantity::Acceleration, above_zero);
        binder.fault_codes(axis, &faults::ALARMS);
        for code in CONDITIONS.into_iter().chain(PROFILE_FAILURES) {
            binder.condition_of(axis, code);
        }
        Ok(Box::new(Ix7nh::new(config, binder.period())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_by_a_distance_the_cycle_did_not_work_out_is_refused() {
        let config = AxisConfig {
            stopper: None,
            positive_limit: None,
            negative_limit: None,
            encoder_output_pulses: None,
        };
        let mut drive = Ix7nh::new(config, Duration::from_millis(10));
        drive.inner.disabled = false;
        let by = AxisCommand::MoveBy {
            distance: 10,
            speed: None,
            acceleration: None,
        };
        assert_eq!(drive.command(by), Err(Reason::NoSuchCommand));
    }
}
