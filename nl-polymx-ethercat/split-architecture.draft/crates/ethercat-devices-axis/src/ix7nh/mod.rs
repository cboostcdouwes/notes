//! The iX7NH servo drive as a positioning axis: home once on a stopper, then Profile Position
//! moves. Ported from 0.0.5's `drivers/ix7nh.rs`; the motion logic is that file's, the edges
//! (startup, readings, commands, conditions) are the device interface's.

mod faults;
#[cfg(feature = "simulated-ring")]
mod sim;
mod startup;

pub use faults::ALARMS;
#[cfg(feature = "simulated-ring")]
pub use sim::SimIx7nh;

use crate::cia402::{
    self, ACKNOWLEDGE, HOMING_ERROR, CHANGE_IMMEDIATELY, DISABLE_VOLTAGE, DriveState, FAULT_RESET, HALT, HOMING,
    PROFILE_POSITION, SHUTDOWN, START, TARGET_REACHED, towards_operation, with_motion,
};
use crate::interface::{Refused, accepts_without_exchange, declare_axis, derive_state, state};
use crate::limits::{highest, highest_acceleration, most_torque, travel};
use crate::power::PowerStage;
use crate::given_up::{Deadline, GIVEN_UP, periods, state_given_up};
use startup::{ApplyResult, SdoKind, SdoWrite};
use ethercat_port::{
    AxisFeature, AxisRefusal, AxisState, Limits, Quantity, Reason, Value, axis_condition,
};
use ethercat_realtime::{
    AxisReading, Binder, Capabilities, Device, DeviceIo, DriveCommand, Factory, Homing,
    HomingMethod, Identity, Local, Moment, MoveRates, Side, Startup, TargetSetup, drive_command,
};
use ethercrab_wire::{EtherCrabWireRead, EtherCrabWireSized, EtherCrabWireWrite};
use log::Level;
use std::ops::RangeInclusive;
use std::time::Duration;

/// The name the drive reports on the ring.
pub(crate) const BUS_NAME: &str = "iX7NH - Standard EtherCAT drive";

/// Modulo Mode (0x240B) 4: the drive's position starts over after every Modulo Factor (0x240C),
/// and a move to a position beyond the factor or below zero goes that far on from where the
/// axis stands, the way round the sign says. 0 is the function off.
const MODULO_ABSOLUTE: i64 = 4;
/// The largest Modulo Factor the drive takes.
const MODULO_FACTOR_MAX: u32 = 0x3FFF_FFFF;

/// Maximum Torque (0x6072): the most the motor makes, in 0.1% of rated torque, either way
/// round.
const MAXIMUM_TORQUE: u16 = 0x6072;
/// What Maximum Torque holds after every power-on (manual, 0x6072: initial value 3000, not
/// saved): the torque limit the drive has where the machine states none.
const MAXIMUM_TORQUE_AT_POWER_ON: u16 = 3000;
/// Software Position Limit Function Select (0x2400): which of the two software position limits
/// (0x607D) the drive uses. The drive saves it. 0 is neither and 3 is both (manual, 0x2400).
const SOFTWARE_LIMIT_SELECT: u16 = 0x2400;
const NO_SOFTWARE_LIMIT: u16 = 0;
const BOTH_SOFTWARE_LIMITS: u16 = 3;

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

/// The homing methods of CiA 402 that the drive has, by their numbers there (manual 5.6.1).
const STANDARD_HOMING_METHODS: [i8; 15] = [1, 2, 7, 8, 9, 10, 11, 12, 13, 14, 24, 28, 33, 34, 35];
/// The numbers of the homing methods that are the drive's own (manual 5.6.1).
const OWN_HOMING_METHODS: RangeInclusive<i8> = -6..=-1;

/// The drive's number (0x6098) for a homing method, where it has the method (manual 5.6.1):
/// CiA 402's number for a method of the standard, and the drive's own for driving into a
/// stopper, which the standard has no method for.
fn homing_number(method: HomingMethod) -> Result<i8, String> {
    let number = match method {
        HomingMethod::Stop { at, at_index_pulse } => Some(match (at, at_index_pulse) {
            (Side::Negative, true) => -1,
            (Side::Positive, true) => -2,
            (Side::Negative, false) => -3,
            (Side::Positive, false) => -4,
        }),
        HomingMethod::DriveSpecific(number) => {
            Some(number).filter(|number| OWN_HOMING_METHODS.contains(number))
        }
        standard => {
            let number = cia402::homing_number(standard);
            number.filter(|number| STANDARD_HOMING_METHODS.contains(number))
        }
    };
    number.ok_or_else(|| format!("{method:?} is no homing method the iX7NH has"))
}

/// The name of the drive's homing method `number`.
pub fn homing_method(number: i8) -> HomingMethod {
    cia402::method_numbered(number, |method| homing_number(method).ok())
}

/// When a stopper homing method counts the stopper as found.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Stopper {
    /// Torque limit while driving into the stopper (0x2409), in percent of rated torque like
    /// every torque of the axis, with the decimal the drive resolves.
    pub torque_percent: f64,
    /// How long the torque is held (0x240A), in milliseconds.
    pub hold_ms: u16,
}

impl Stopper {
    fn validate(&self) -> Result<(), String> {
        match self.torque_steps().is_none() || self.hold_ms == 0 {
            true => Err("the stopper's torque_percent and hold_ms must be positive numbers its objects hold".into()),
            false => Ok(()),
        }
    }

    /// The torque limit in the steps of the drive's object, 0.1% of rated torque. `None` for
    /// one that rounds to none or that the object does not hold.
    fn torque_steps(&self) -> Option<u16> {
        let steps = (self.torque_percent * 10.0).round();
        (1.0..=f64::from(u16::MAX)).contains(&steps).then_some(steps as u16)
    }
}

/// What is wired to the drive and how it is set up: the drive's table in the machine file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct AxisConfig {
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

#[derive(Debug, Clone, Copy)]
struct MoveParams {
    position_uu: i32,
    speed_uu: u32,
    accel_uu: u32,
}

/// A move that was paused: where it goes, at the speed and acceleration it had last.
#[derive(Debug, Clone, Copy)]
struct HeldMove {
    target: MoveParams,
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
    Halting(u32),
}

/// Diagnostic deadline only. Expiry must never release Halt while velocity is nonzero.
const HALT_DEADLINE: Duration = Duration::from_secs(3);

/// How long a homing error at the start of a homing run can still be the last run's.
const STALE_HOMING_ERROR: Duration = Duration::from_secs(1);

impl Inner {
    /// Whether the phase ends only when the drive answers what it was sent.
    fn waits_for_drive(&self) -> bool {
        match self.phase {
            Phase::HomingArm
            | Phase::SwitchToPp
            | Phase::PpWaitAckLow
            | Phase::PpSendSetpoint
            | Phase::PpDropSetpoint
            | Phase::FollowArm => true,
            Phase::HomingStart => !self.homing_cleared,
            Phase::Init
            | Phase::HomingFinish
            | Phase::PpSettle(_)
            | Phase::PpMoving
            | Phase::Following
            | Phase::Halting(_) => false,
        }
    }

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

#[derive(Debug, Clone)]
struct Inner {
    phase: Phase,
    /// Off holds the drive in Switch on Disabled. `operational` is whether the drive was in
    /// Operation Enabled at the last exchange.
    power: PowerStage,
    /// Halt goes with every word sent at Operation Enabled, until a homing run, a move or a
    /// followed setpoint starts. Set wherever the drive may still hold the setpoint of a move
    /// that is over: after a stop, after the axis was out of Operation Enabled, and after a
    /// homing run.
    halt_latched: bool,
    held_move: Option<HeldMove>,
    /// The setpoint the axis follows, or is about to.
    follow: Option<Setpoint>,
    /// The stop under way ends a followed setpoint: it brakes at a speed of zero in Cyclic
    /// Synchronous Velocity mode, which needs no Halt function in that mode.
    follow_brake: bool,
    /// A command that was given up stays Error after Halt; only an explicit Home clears it.
    /// Holds the condition code that says why.
    given_up: Option<&'static str>,
    position_actual: i32,
    /// One turn in UU where the machine states the axis as rotary: the drive's
    /// Modulo Factor, after which its position starts over.
    turn: Option<i32>,
    command_deadline: Deadline,
    enable_deadline: Deadline,
    /// [`HALT_DEADLINE`] and [`STALE_HOMING_ERROR`] in periods of the machine's cycle.
    halt_periods: u32,
    stale_homing_error_periods: u32,
    homed: bool,
    /// The machine states that the reference holds while the power stage is off.
    keeps_reference: bool,
    pending: Option<Pending>,
    target_position: i32,
    velocity: u32,
    accel: u32,
    /// Set once `homing_attained` (statusword bit 12) has been observed low during the
    /// current HomingStart, so a stale latched-high value can't look like an instant completion.
    homing_cleared: bool,
    /// Periods left in which a homing error can still be the last run's: the drive clears it
    /// once it processes the start of this one. 0 once the error was seen low.
    stale_homing_error: u32,
    /// The last homing run failed.
    homing_failed: bool,
}

/// The axis is the device's only signal; its conditions are declared after it, in this order.
const AXIS: Local = 0;
/// The drive reports a fault in its statusword.
const DRIVE_FAULT: Local = 1;
/// The power stage went off without a `Disable` and without a fault, until the next `Enable`.
const POWER_LOST: Local = 2;
const HOMING_FAILED: Local = 3;
const HALT_UNCONFIRMED: Local = 4;
/// The first of [`GIVEN_UP`].
const FIRST_GIVEN_UP: Local = 5;
const CONDITIONS: [&str; 4] = [
    axis_condition::DRIVE_FAULT,
    axis_condition::POWER_LOST,
    axis_condition::HOMING_FAILED,
    "halt_unconfirmed",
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
        let method = homing_number(homing.method)?;
        cia402::refuse_unverified(homing.method)?;
        let zero_speed = homing.zero_speed.ok_or("the homing needs a zero_speed")?;
        if homing.switch_speed == 0 || zero_speed == 0 {
            return Err("homing speeds must be positive".into());
        }
        // Driving into a stopper, the drive holds against it per torque and time.
        let named = cia402::by_its_name(homing.method, |method| homing_number(method).ok());
        match (cia402::drives_into_a_stop(named), stopper) {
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

#[derive(Clone)]
struct Ix7nh {
    config: AxisConfig,
    /// From the axis's signal: when a stopper homing method counts the stopper as found.
    stopper: Option<Stopper>,
    /// From the machine's homing, once the axis is configured.
    reference: Option<Reference>,
    /// Position window (0x6067): how close to the target counts as reached, in UU.
    position_window: u32,
    /// The travel limits in UU, as the cycle states them before the start: the drive's own
    /// software limits (0x607D). `None` for an axis without travel limits.
    travel: Option<(i32, i32)>,
    /// The most torque the axis may make either way round, in 0.1% of rated torque: the drive's
    /// Maximum Torque.
    most_torque: u16,
    /// The highest acceleration the machine states for the axis, in UU/s²: what a stop during a
    /// homing run or before the first move brakes at.
    highest_acceleration: u32,
    inner: Inner,
    /// The reading as last published.
    status: AxisReading,
    /// The Halt option read back as written at the start. Without, nothing that moves the axis
    /// is taken.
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
    fn new(config: AxisConfig, stopper: Option<Stopper>, period: Duration) -> Ix7nh {
        Ix7nh {
            stopper,
            reference: None,
            position_window: 0,
            travel: None,
            most_torque: MAXIMUM_TORQUE_AT_POWER_ON,
            highest_acceleration: 0,
            inner: Inner {
                phase: Phase::Init,
                power: PowerStage::new(period),
                halt_latched: false,
                held_move: None,
                follow: None,
                follow_brake: false,
                given_up: None,
                position_actual: 0,
                turn: None,
                command_deadline: Deadline::of_a_command(period),
                enable_deadline: Deadline::of_an_enable(period),
                halt_periods: periods(HALT_DEADLINE, period),
                stale_homing_error_periods: periods(STALE_HOMING_ERROR, period),
                homed: false,
                keeps_reference: false,
                pending: None,
                target_position: 0,
                velocity: 0,
                accel: 0,
                homing_cleared: false,
                stale_homing_error: 0,
                homing_failed: false,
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
    fn command(&mut self, command: DriveCommand, rates: Option<MoveRates>) -> Result<(), Refused> {
        let switches = matches!(
            command,
            DriveCommand::Enable | DriveCommand::Disable | DriveCommand::Stop | DriveCommand::ResetFault
        );
        // With the safety circuit open the stage is off, and the circuit is what says why: "not
        // enabled" sends an operator to a command that is not missing.
        let circuit_open = self.status.safe_torque_off == Some(true);
        if !self.inner.power.enabled && !switches {
            let why = match (self.drive_fault, circuit_open) {
                (true, _) => AxisRefusal::Faulted,
                (false, true) => AxisRefusal::SafeTorqueOff,
                (false, false) => AxisRefusal::NotEnabled,
            };
            return Err(why.into());
        }
        match command {
            // The drive takes no power command while the circuit is open, so an enable would
            // only run into its deadline.
            DriveCommand::Enable if circuit_open && !self.drive_fault => {
                return Err(AxisRefusal::SafeTorqueOff.into());
            }
            DriveCommand::Enable => self.inner.power.enable(self.drive_fault)?,
            DriveCommand::Disable => self.disable(),
            DriveCommand::Home => self.home()?,
            DriveCommand::MoveTo { position, .. } => {
                let rates = rates.ok_or(Reason::NoSuchCommand)?;
                self.accept_move(position, rates.speed, rates.acceleration)?
            }
            DriveCommand::MoveBy { .. } => return Err(Reason::NoSuchCommand.into()),
            DriveCommand::Speed { speed } => self.follow(Setpoint::Speed(speed))?,
            DriveCommand::Torque { torque } => {
                let torque = i16::try_from(torque).map_err(|_| Reason::OutOfRange)?;
                self.follow(Setpoint::Torque(torque))?
            }
            DriveCommand::Stop => self.stop(),
            DriveCommand::Hold => self.hold()?,
            DriveCommand::Resume => self.resume()?,
            DriveCommand::ResetFault => self.reset_fault()?,
        }
        Ok(())
    }

    /// Switch the power stage off at once, abandoning anything queued, running or held. The
    /// axis is not braked first. Its reference goes as on any other way out of Operation
    /// Enabled.
    fn disable(&mut self) {
        let inner = &mut self.inner;
        inner.power.off();
        inner.pending = None;
        inner.follow = None;
        lose_operation_enable(inner);
        self.status.held = false;
        if self.status.state != AxisState::Error {
            self.status.state = AxisState::Disabled;
        }
    }

    /// Request one fault reset only at standstill; never restore an interrupted move.
    ///
    /// Only a fault the drive itself reports qualifies. An Error left by a failed continuous
    /// profile has no drive fault behind it and is recovered by a home, not by a reset.
    fn reset_fault(&mut self) -> Result<(), AxisRefusal> {
        let inner = &mut self.inner;
        inner.power.reset_fault(self.drive_fault, self.status.speed)?;
        inner.pending = None;
        inner.held_move = None;
        inner.homed = false;
        Ok(())
    }

    fn home(&mut self) -> Result<(), AxisRefusal> {
        if !self.halt_option_verified {
            return Err(AxisRefusal::SetupUnverified);
        }
        // Ahead of every state check: an axis with no torque is not busy or unhomed, it is
        // switched off at the safety circuit, and reporting one of those sends an operator
        // looking for a stuck command.
        if self.status.safe_torque_off == Some(true) {
            return Err(AxisRefusal::SafeTorqueOff);
        }
        let inner = &mut self.inner;
        if inner.held_move.is_some() {
            return Err(AxisRefusal::Busy);
        }
        if self.status.state == AxisState::Error
            && (inner.given_up.is_none() || self.drive_fault)
        {
            return Err(AxisRefusal::Faulted);
        }
        if inner.pending.is_some() || inner.phase != Phase::Init {
            return Err(AxisRefusal::Busy);
        }
        // Nothing is queued behind a power stage that is still coming on.
        if !inner.power.operational {
            return Err(AxisRefusal::NotEnabled);
        }
        inner.given_up = None;
        inner.pending = Some(Pending::Home);
        // Reflect the accepted command at once, so a client that reads right after it doesn't
        // see a stale Idle/NotHomed and conclude nothing is happening.
        self.status.state = AxisState::Homing;
        Ok(())
    }

    /// A move from standstill, or one that replaces the move under way: to the same target at
    /// another speed, or to another target. The drive takes the replacement while it moves
    /// (Change Set Immediately, manual 5.4.1). One given before the drive has taken the move
    /// before it is refused as busy; its giver can give it again in a later period.
    fn accept_move(
        &mut self,
        position_uu: i32,
        speed_uu: u32,
        accel_uu: u32,
    ) -> Result<(), Refused> {
        // After the argument checks, because a request the axis could never accept is a
        // caller's bug whatever the safety circuit is doing.
        if self.status.safe_torque_off == Some(true) {
            return Err(AxisRefusal::SafeTorqueOff.into());
        }
        let inner = &mut self.inner;
        if inner.held_move.is_some() {
            return Err(AxisRefusal::Busy.into());
        }
        if inner.given_up.is_some() || self.status.state == AxisState::Error {
            return Err(AxisRefusal::Faulted.into());
        }
        if !inner.power.operational {
            return Err(AxisRefusal::NotEnabled.into());
        }
        if !inner.homed {
            return Err(AxisRefusal::NotHomed.into());
        }
        if !self.halt_option_verified {
            return Err(AxisRefusal::SetupUnverified.into());
        }
        let replaces = inner.phase == Phase::PpMoving;
        if inner.pending.is_some() || !(replaces || inner.phase == Phase::Init) {
            return Err(AxisRefusal::Busy.into());
        }
        // The position of a rotary axis reads outside one turn: the drive's Modulo function is
        // not active.
        if inner.turn.is_some_and(|turn| !(0..turn).contains(&inner.position_actual)) {
            return Err(Reason::Device("modulo_inactive").into());
        }
        let params = MoveParams {
            position_uu,
            speed_uu,
            accel_uu,
        };
        if replaces {
            inner.target_position = params.position_uu;
            inner.velocity = params.speed_uu;
            inner.accel = params.accel_uu;
            // Drop the setpoint bit and see the acknowledge low before the next rising edge.
            inner.phase = Phase::PpWaitAckLow;
        } else {
            inner.pending = Some(Pending::Move(params));
        }
        self.status.state = AxisState::Moving;
        Ok(())
    }

    /// Follow a speed or a torque from now on, or replace the one followed. Taken at standstill
    /// and while a setpoint is followed; a move must be stopped first.
    fn follow(&mut self, setpoint: Setpoint) -> Result<(), AxisRefusal> {
        if self.status.safe_torque_off == Some(true) {
            return Err(AxisRefusal::SafeTorqueOff);
        }
        let inner = &mut self.inner;
        if inner.held_move.is_some() {
            return Err(AxisRefusal::Busy);
        }
        if inner.given_up.is_some() || self.status.state == AxisState::Error {
            return Err(AxisRefusal::Faulted);
        }
        if !inner.power.operational {
            return Err(AxisRefusal::NotEnabled);
        }
        if !inner.homed {
            return Err(AxisRefusal::NotHomed);
        }
        if !self.halt_option_verified {
            return Err(AxisRefusal::SetupUnverified);
        }
        match (inner.phase, inner.pending) {
            (Phase::FollowArm | Phase::Following, _) => inner.follow = Some(setpoint),
            (Phase::Init, None | Some(Pending::Follow(_))) => {
                inner.pending = Some(Pending::Follow(setpoint));
            }
            _ => return Err(AxisRefusal::Busy),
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

    /// Pause a move while retaining its target, speed and acceleration. Homing cannot be
    /// resumed.
    fn hold(&mut self) -> Result<(), AxisRefusal> {
        let inner = &mut self.inner;
        if inner.given_up.is_some() || self.status.state == AxisState::Error {
            return Err(AxisRefusal::Faulted);
        }
        if inner.held_move.is_some() {
            return Ok(());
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
            _ => return Err(AxisRefusal::NoMove),
        };
        inner.held_move = Some(HeldMove { target });
        request_halt(inner);
        self.status.held = true;
        self.status.state = AxisState::Moving;
        Ok(())
    }

    /// Explicitly resume only after the held move reaches standstill.
    fn resume(&mut self) -> Result<(), AxisRefusal> {
        // The held target is already gone if the circuit opened while it was saved, so this
        // is the answer for a circuit that is open right now.
        if self.status.safe_torque_off == Some(true) {
            return Err(AxisRefusal::SafeTorqueOff);
        }
        let inner = &mut self.inner;
        if inner.given_up.is_some() || self.status.state == AxisState::Error {
            return Err(AxisRefusal::Faulted);
        }
        if inner.phase != Phase::Init || inner.pending.is_some() {
            return Err(AxisRefusal::Busy);
        }
        if !inner.homed {
            return Err(AxisRefusal::NotHomed);
        }
        let HeldMove { target } = inner.held_move.take().ok_or(AxisRefusal::NotHeld)?;
        inner.pending = Some(Pending::Move(target));
        self.status.held = false;
        self.status.state = AxisState::Moving;
        Ok(())
    }
}

fn request_halt(inner: &mut Inner) {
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

/// Retains Halt; only an explicit home recovers. `code` is the condition that says why.
fn give_up(inner: &mut Inner, code: &'static str) -> Phase {
    inner.given_up = Some(code);
    inner.held_move = None;
    request_halt(inner);
    inner.phase
}

/// Advance the PP handshake. iX7NH V1.7 section 5.4.1, Change Immediately: bit 4 rising with
/// bit 5 starts a replacement PP command while still moving.
fn advance_pp_phase(
    inner: &mut Inner,
    ack: bool,
    reached: bool,
    position: i32,
    velocity: i32,
    window: u32,
) -> Phase {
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
            Phase::Init
        }
        phase => phase,
    }
}

/// Out of Operation Enabled whatever was queued or running is abandoned, and the reference is
/// gone unless the machine states that it holds; an interrupted homing run leaves none either
/// way. The drive may still hold an abandoned move's setpoint, so Halt is there once the stage
/// is on again.
fn lose_operation_enable(inner: &mut Inner) {
    inner.halt_latched = true;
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

fn next_halt_phase(remaining: u32, velocity_actual: i32) -> Phase {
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
        inner.given_up.is_some() && !matches!(inner.phase, Phase::Halting(_));
    let busy = match inner.phase {
        Phase::HomingArm | Phase::HomingStart | Phase::HomingFinish | Phase::SwitchToPp => {
            Some(AxisState::Homing)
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
        | Phase::Halting(_) => Some(AxisState::Moving),
        Phase::Init => None,
    };
    let powered = inner.power.enabled && inner.power.operational;
    derive_state(drive_fault || profile_fault_at_rest, busy, powered, inner.homed)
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
        ApplyResult::Unchanged => bus.log(Level::Info, format_args!(
            "{:#06x} already reports {}; no write/save performed. Live readback cannot verify \
             persistence or power-on activation ({})",
            write.index, write.value, write.note
        )),
        ApplyResult::Changed => bus.log(Level::Warn, format_args!(
            "DRIVE POWER CYCLE REQUIRED: saved {:#06x} = {} ({})",
            write.index, write.value, write.note
        )),
    }
    Ok(applied == ApplyResult::Changed)
}

/// Procedure Command Code and Argument (0x2700, 0x2701), and the code of Software Reset: a
/// restart of the drive's program, "similar to re-applying the power" (manual 9.9).
const PROCEDURE: (u16, u16) = (0x2700, 0x2701);
const SOFTWARE_RESET: u16 = 9;

/// Tells the drive to restart itself, so that a saved setting becomes active. The start that
/// did this is over: what state the drive's side of the ring is in afterwards is not known.
/// What the start's error says.
fn restarted(bus: &mut dyn Startup, what: &str) -> String {
    let (code, argument) = PROCEDURE;
    let asked = sdo(bus, argument, 0, 1u16.to_le_bytes())
        .and_then(|()| sdo(bus, code, 0, SOFTWARE_RESET.to_le_bytes()));
    match asked {
        Ok(()) => format!(
            "{what} was changed and saved, and the drive was told to restart itself to take it; \
             start again"
        ),
        Err(error) => format!(
            "{what} was changed and saved, and the drive did not take the restart ({error}); \
             switch the drive off and on, then start again"
        ),
    }
}

/// A write the start goes on without. A refusal is logged with its object, so that a start-up
/// log names every write the drive did not take.
fn tolerated(bus: &mut dyn Startup, index: u16, sub: u8, bytes: &[u8], what: &str) {
    if let Err(error) = bus.sdo_write(index, sub, bytes) {
        bus.log(Level::Warn, format_args!("{what} ({index:#06x}:{sub:02x}) refused by the drive: {error}"));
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
            bus.log(Level::Info, format_args!("axis Halt option 0x605D:00 verified as 1 (profile deceleration)"));
        } else {
            bus.log(Level::Error, format_args!("axis motion blocked: Halt option 0x605D:00 write={written:?}, readback={readback:?}; expected 1"));
        }

        // Start in Homing mode. Once homing completes the mode switches to PP via the PDO.
        sdo(bus, 0x6060, 0, 6i8.to_le_bytes())?;

        // Homing method (0x6098), e.g. -3: drive into the negative stopper, hold per torque
        // (0x2409) / time (0x240A), then back off and home on the first index pulse.
        let homing = self.reference.ok_or("the axis was not configured before the start")?;
        sdo(bus, 0x6098, 0, homing.method.to_le_bytes())?;
        if let Some(stopper) = homing.stopper {
            let torque = stopper.torque_steps().ok_or("the stopper has no torque")?;
            sdo(bus, 0x2409, 0, torque.to_le_bytes())?;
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
                bus.log(Level::Warn, format_args!(
                    "homing {what} speed (0x6099:{sub:02x}) refused by the drive: {error}. \
                     Homing will use the drive's stored speed, not the configured {speed} UU/s"
                ));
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
                bus.log(Level::Warn, format_args!(
                    "the drive refused 0x1A00:06 (Error Code 0x603F): {error}; a drive fault \
                     will be reported without its alarm code"
                ));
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
                    bus.log(Level::Warn, format_args!(
                        "the drive refused 0x1A00:07 (Digital Inputs 0x60FD): {error}; the \
                         safe-torque-off state will be reported as unknown"
                    ));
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
                    bus.log(Level::Warn, format_args!("the drive refused a {declared}-entry TxPDO count: {error}; declaring one entry fewer"));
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
            // Something is wired to that output, so the old pulse count must not go on.
            if keep(bus, &kept(0x2422, SdoKind::U32, pulses.into(), note))? {
                return Err(restarted(bus, "the encoder output's pulse count"));
            }
        }

        tolerated(bus, 0x6067, 0, &self.position_window.to_le_bytes(), "position window");

        // Software position limits (0x607D), behind the range check on a move command, and
        // the select that makes the drive use both. By the manual (0x2400) the drive uses them
        // only once it is homed, so a homing run is not held to them.
        //
        // Not seen on a drive. To be seen on a machine whose travel ends on its stoppers, as
        // PolyMX's sled's does: that the axis standing on a limit after homing into the stopper
        // takes a move away from it, and that the drive raises no warning there (the manual
        // lists SW_POS_LMT for a setting it finds wrong).
        match self.travel {
            Some((min, max)) => {
                sdo(bus, 0x607D, 1, min.to_le_bytes())?;
                sdo(bus, 0x607D, 2, max.to_le_bytes())?;
                sdo(bus, SOFTWARE_LIMIT_SELECT, 0, BOTH_SOFTWARE_LIMITS.to_le_bytes())?;
            }
            // An axis without a travel: limits the drive has stored are another machine's.
            None => sdo(bus, SOFTWARE_LIMIT_SELECT, 0, NO_SOFTWARE_LIMIT.to_le_bytes())?,
        }
        // Behind the range check on a torque command. The manual states Maximum Torque as the
        // limit where Torque Limit Function Select (0x2110) is 0 or 1; that select is left as
        // the drive has it stored.
        sdo(bus, MAXIMUM_TORQUE, 0, self.most_torque.to_le_bytes())?;
        Ok(())
    }

    /// Switches the drive's Modulo function on for a rotary axis, with one
    /// turn as its factor, and off for every other axis. A change restarts the drive and stops
    /// the start: until the drive has restarted its position runs as before.
    fn modulo(&self, bus: &mut dyn Startup) -> Result<(), String> {
        let turn = self.inner.turn;
        let mode = if turn.is_some() { MODULO_ABSOLUTE } else { 0 };
        let mut changed = keep(bus, &kept(0x240B, SdoKind::U16, mode, "Modulo function"))?;
        if let Some(turn) = turn {
            let factor = kept(0x240C, SdoKind::I32, turn.into(), "Modulo factor: one turn");
            changed |= keep(bus, &factor)?;
        }
        if changed {
            return Err(restarted(bus, "the drive's Modulo function"));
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
                Ok(true) => bus.log(Level::Info, format_args!("DI#{input}: limit function taken off, no switch is wired")),
                Ok(false) => {}
                Err(error) => bus.log(Level::Warn, format_args!(
                    "DI#{input} ({:#06x}) could not be freed of a limit function: {error}",
                    free.index
                )),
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

/// What the axis can be used for.
static FEATURES: [AxisFeature; 3] = [
    AxisFeature::Positioning,
    AxisFeature::Speed,
    AxisFeature::Torque,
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
        self.reference = Some(Reference::of(setup.homing, self.stopper)?);
        let window = setup.position_window.filter(|window| *window > 0);
        self.position_window = window.ok_or("the axis needs a position window above 0")?;
        self.travel = travel(setup.limits, "UU")?;
        let most = most_torque(setup.limits)?;
        self.most_torque = most.ok_or("the axis has no torque limits")?;
        // Refused where it is not a 32-bit speed.
        highest(setup.limits, Quantity::Speed, "speed")?;
        self.highest_acceleration = highest_acceleration(setup.limits)?;
        self.inner.accel = self.highest_acceleration;
        self.inner.keeps_reference = setup.keeps_reference;
        capabilities.keeps_reference = true;
        capabilities.features = &FEATURES;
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
                bus.log(Level::Info, format_args!(
                    "axis input image is {} B (13 without the alarm code, 15 without safe \
                     torque off, 19 complete)",
                    self.input_bytes
                ));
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
        self.inner.power.observe(fault, enabled);
        // Only a stage that is to be on has come on: a drive that still shows Operation Enabled
        // after a `Disable` is on its way down.
        self.inner.power.operational = self.inner.power.to_be_on() && enabled;
        let target_reached = statusword & TARGET_REACHED != 0;
        // Bit 12 is the setpoint acknowledge in PP and homing attained in HM.
        let setpoint_ack = statusword & ACKNOWLEDGE != 0;
        let homing_attained = setpoint_ack;

        self.drive_fault = fault;
        state(io, DRIVE_FAULT, fault);
        let inner = &mut self.inner;
        inner.position_actual = position_actual;
        state(io, POWER_LOST, inner.power.power_lost);

        // An open circuit ends whatever ran, as a stop does: the latch is what halts the axis
        // again once its stage is back on, until a home or a move replaces what was stopped.
        // `encode` takes the stage off for as long as the circuit is open.
        if sto_open == Some(true) && enabled {
            inner.held_move = None;
            request_halt(inner);
        }

        let followed = matches!(inner.phase, Phase::FollowArm | Phase::Following);
        if !enabled {
            lose_operation_enable(inner);
            inner.homed &= !fault;
        } else {
            if inner.phase == Phase::Init {
                match inner.pending.take() {
                    Some(Pending::Home) => {
                        // What a stop of the homing run brakes at.
                        inner.accel = self.highest_acceleration;
                        inner.phase = Phase::HomingArm;
                        inner.homing_cleared = false;
                        inner.stale_homing_error = inner.stale_homing_error_periods;
                        inner.homing_failed = false;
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
                    let homing_error = statusword & HOMING_ERROR != 0;
                    inner.stale_homing_error = match homing_error {
                        true => inner.stale_homing_error.saturating_sub(1),
                        false => 0,
                    };
                    if homing_error && inner.stale_homing_error == 0 {
                        inner.homing_failed = true;
                        // Leaves the axis unhomed, and in Halt until it stands.
                        request_halt(inner);
                        inner.phase
                    } else if inner.homing_cleared && homing_attained && target_reached {
                        Phase::HomingFinish
                    } else {
                        Phase::HomingStart
                    }
                }
                // Drop bit 4 for one cycle, then request PP mode.
                Phase::HomingFinish => {
                    inner.halt_latched = true;
                    Phase::SwitchToPp
                }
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
        if inner.enable_deadline.passed(inner.power.coming_on()) {
            inner.power.give_up_enable();
        }
        if inner.command_deadline.passed(inner.waits_for_drive()) {
            inner.phase = give_up(inner, axis_condition::COMMAND_NOT_TAKEN);
        }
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
        state(io, HOMING_FAILED, inner.homing_failed);
        state_given_up(io, FIRST_GIVEN_UP, inner.given_up, inner.power.command_not_taken());

        self.status = AxisReading {
            state: reported_state(fault, inner),
            position: position_actual,
            speed: velocity_actual,
            target: None,
            torque: Some(i32::from(torque_actual)),
            held: inner.held_move.is_some(),
            fault_code: alarm.filter(|code| fault && *code != 0).map(u32::from),
            safe_torque_off: sto_open,
            referenced: inner.homed,
        };
        io.set_axis(AXIS, self.status);

        self.state = drive_state;
        self.mode_display = mode_display;
        self.seen = true;
        self.decoded = true;
    }

    fn apply(&mut self, _target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        self.command(drive_command(value)?, io.move_rates())?;
        io.set_axis(AXIS, self.status);
        Ok(())
    }

    fn accepts_without_exchange(&self, _target: Local, value: &Value) -> bool {
        accepts_without_exchange(value)
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        if !self.seen {
            return;
        }
        let inner = &mut self.inner;
        let circuit_open = self.status.safe_torque_off == Some(true);
        // Walk the CiA-402 state machine, or hold the drive off it.
        let mut controlword = match inner.power.to_be_on() {
            false => DISABLE_VOLTAGE,
            // A drive fault stays latched: only an asked-for reset below sends Fault Reset.
            true => match self.state {
                Some(state) if state.is_fault() => DISABLE_VOLTAGE,
                // The stage must be off when the safety circuit closes: a drive that still
                // shows Operation Enabled then falls to Switched On at its next homing start
                // and takes no Enable Operation there. Measured on one drive; `sim` names the
                // record.
                Some(_) if circuit_open => SHUTDOWN,
                Some(state) => towards_operation(state).unwrap_or(SHUTDOWN),
                None => SHUTDOWN,
            },
        };
        // A reset is judged on fresh inputs; a period without them repeats the bit as it last
        // went out.
        let reset = match self.decoded {
            true => inner.power.send_reset(self.state),
            false => inner.power.reset_under_way(),
        };
        if reset {
            controlword |= FAULT_RESET;
        }
        self.decoded = false;
        let mut motion = match inner.phase {
            Phase::HomingStart => START,
            Phase::PpSendSetpoint => START | CHANGE_IMMEDIATELY,
            // Halt: decelerate to standstill per the halt option code, without leaving
            // Operation Enabled the way a Quick Stop would.
            Phase::Halting(_) => HALT,
            _ => 0,
        };
        // The latch outlasts a stay outside Operation Enabled: Halt is back once the stage is
        // on again with the safety circuit closed, and stays until the next motion starts.
        if inner.halt_latched {
            motion |= HALT;
        }
        if inner.power.to_be_on() {
            controlword = with_motion(controlword, motion, self.state, self.status.safe_torque_off);
        }

        // Mode byte in the PDO: homing while homing, the mode of a followed setpoint, and
        // Profile Position otherwise. A halted homing run stays in its mode.
        let mode_out = match (inner.phase, inner.follow) {
            (Phase::HomingArm | Phase::HomingStart | Phase::HomingFinish, _) => HOMING,
            (Phase::SwitchToPp, _) => PROFILE_POSITION,
            (Phase::FollowArm | Phase::Following, Some(setpoint)) => setpoint.mode(),
            (Phase::Halting(_), _) if inner.follow_brake => CYCLIC_VELOCITY,
            // Halt goes out only once the drive shows Operation Enabled, an exchange after it
            // got there. In homing mode it goes to no position meanwhile.
            _ if self.state != Some(DriveState::OperationEnabled) => HOMING,
            _ if inner.halt_latched && !inner.homed && self.mode_display == HOMING => HOMING,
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

/// What the table of the drive's one signal states of the axis, beside what every axis's does.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct AxisWiring {
    /// When a homing method that drives into a stopper counts the stopper as found. Required
    /// by those methods, refused by the others.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub stopper: Option<Stopper>,
}

impl Factory for Ix7nhFactory {
    type Config = AxisConfig;
    type Wiring = AxisWiring;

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
        binder: &mut Binder<AxisWiring>,
    ) -> Result<Box<dyn Device>, String> {
        config.validate()?;
        let entries = binder.entries();
        let [entry] = entries[..] else {
            return Err(format!(
                "the drive is one axis and needs exactly one signal; the configuration wires {}",
                entries.len()
            ));
        };
        let AxisWiring { stopper } = *entry.wiring();
        if let Some(stopper) = stopper {
            stopper.validate().map_err(|problem| entry.error(problem))?;
        }
        let axis = declare_axis(binder, entry, 1, &faults::ALARMS)?;
        let most = f64::from(MAXIMUM_TORQUE_AT_POWER_ON);
        binder.limit(axis, Quantity::Torque, Limits::between(-most, most));
        for code in CONDITIONS.into_iter().chain(GIVEN_UP) {
            binder.condition_of(axis, code);
        }
        Ok(Box::new(Ix7nh::new(config, stopper, binder.period())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_realtime::SwitchReference;

    #[test]
    fn a_homing_method_the_drive_lacks_has_no_number() {
        let on_a_home_switch_to_the_end = HomingMethod::HomeSwitchToEnd {
            on_side: Side::Positive,
            reference: SwitchReference::IndexPulse(Side::Negative),
        };
        let lacks = [
            on_a_home_switch_to_the_end,
            HomingMethod::DriveSpecific(-7),
            HomingMethod::DriveSpecific(35),
        ];
        for lacked in lacks {
            assert!(homing_number(lacked).is_err(), "{lacked:?}");
        }
    }

    #[test]
    fn a_move_by_a_distance_is_no_command_of_this_drive() {
        let config = AxisConfig {
            positive_limit: None,
            negative_limit: None,
            encoder_output_pulses: None,
        };
        let mut drive = Ix7nh::new(config, None, Duration::from_millis(10));
        drive.inner.power.enabled = true;
        let by = DriveCommand::MoveBy { distance: 10 };
        assert_eq!(drive.command(by, None), Err(Reason::NoSuchCommand.into()));
    }
}
