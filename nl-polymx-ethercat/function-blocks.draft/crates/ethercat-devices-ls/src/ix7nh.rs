//! The iX7NH servo drive as a positioning axis: home once on a stopper, then Profile Position
//! moves. Ported from 0.0.5's `drivers/ix7nh.rs`; the motion logic is that file's, the edges
//! (startup, readings, commands, conditions) are the device interface's.

use crate::ix7nh_startup::{self, ApplyResult, SdoKind, SdoWrite};
use ethercat_port::{
    AxisCommand, AxisReading, AxisState, Limits, MAX_SPEED_CHANGES, Quantity, Reason, SpeedChange,
    TargetKind, Value,
};
use ethercat_realtime::{
    Binder, Device, Factory, Identity, DeviceIo, Local, Moment, Startup,
};
use log::{error, info, warn};
use serde::Deserialize;
use std::sync::OnceLock;

/// The model's profile, read from the 0.0.5 server's source so it is stated once.
const PROFILE: &str =
    include_str!("/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/ix7nh.toml");

#[derive(Deserialize)]
struct Profile {
    identity: ProfileIdentity,
    #[serde(default)]
    init_sdo: Vec<SdoWrite>,
}

#[derive(Deserialize)]
struct ProfileIdentity {
    name: String,
}

fn profile() -> &'static Profile {
    static PROFILE_ROWS: OnceLock<Profile> = OnceLock::new();
    PROFILE_ROWS.get_or_init(|| toml::from_str(PROFILE).expect("the iX7NH profile parses"))
}

/// The name the drive reports on the ring.
pub(crate) fn bus_name() -> &'static str {
    &profile().identity.name
}

/// Tuning for a stopper-based CiA-402 homing method (-1..-4): drive into the stopper, hold per
/// torque/time, then back off and home on the next index pulse or switch edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct HomingConfig {
    /// CiA-402 homing method (0x6098).
    pub method: i8,
    /// Homing switch/zero search speeds (0x6099), in UU/s.
    pub switch_speed_uu: u32,
    pub zero_speed_uu: u32,
    /// Stopper torque limit during homing (0x2409), unit 0.1% of rated torque.
    pub stopper_torque: u16,
    /// Stopper hold time during homing (0x240A), in milliseconds.
    pub stopper_hold_ms: u16,
}

/// Axis-specific calibration and travel limits: the drive's configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct AxisConfig {
    /// Encoder pulses (UU) per millimetre of travel.
    pub uu_per_mm: i64,
    /// Hard cap on commanded profile velocity (0x6081), in UU/s.
    pub speed_max_uu: u32,
    /// Hard cap on commanded profile accel/decel (0x6083/0x6084), in UU/s^2.
    pub accel_max_uu: u32,
    /// Position window (0x6067): how close to the target counts as "reached", in UU.
    pub pos_window_uu: u32,
    /// Total mechanical travel of the axis, end stop to end stop, in mm.
    pub axis_length_mm: i32,
    /// Kept clear of both end stops, in mm. Also the lowest position a move may target.
    pub safety_margin_mm: i32,
    /// Operational cap on travel measured from the homing side, in mm. Also the highest
    /// position a move may target.
    pub max_travel_mm: i32,
    pub homing: HomingConfig,
}

impl AxisConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.uu_per_mm <= 0 {
            return Err("uu_per_mm must be positive".into());
        }
        if self.speed_max_uu == 0 || self.accel_max_uu == 0 || self.pos_window_uu == 0 {
            return Err("speed_max_uu, accel_max_uu and pos_window_uu must be positive".into());
        }
        if self.axis_length_mm <= 0 || self.safety_margin_mm < 0 {
            return Err("axis_length_mm must be positive and safety_margin_mm nonnegative".into());
        }
        if self.safety_margin_mm > self.max_travel_mm
            || self.max_travel_mm > self.axis_length_mm - self.safety_margin_mm
        {
            return Err("travel bounds must satisfy safety_margin_mm <= max_travel_mm <= axis_length_mm - safety_margin_mm".into());
        }
        for mm in [self.safety_margin_mm, self.max_travel_mm] {
            let uu = i64::from(mm)
                .checked_mul(self.uu_per_mm)
                .ok_or("configured position overflows encoder units")?;
            i32::try_from(uu)
                .map_err(|_| "configured position does not fit signed 32-bit encoder units")?;
        }
        if !(-4..=-1).contains(&self.homing.method) {
            return Err("this driver supports stopper homing methods -1 through -4".into());
        }
        if self.homing.switch_speed_uu == 0
            || self.homing.zero_speed_uu == 0
            || self.homing.stopper_torque == 0
            || self.homing.stopper_hold_ms == 0
        {
            return Err(
                "homing speeds, stopper_torque and stopper_hold_ms must be positive".into(),
            );
        }
        Ok(())
    }

    fn min_position_mm(&self) -> i32 {
        self.safety_margin_mm
    }

    fn max_position_mm(&self) -> i32 {
        self.max_travel_mm
    }

    /// The highest speed a move may name, in mm/s: at most the drive's cap.
    fn max_speed_mm_s(&self) -> i64 {
        i64::from(self.speed_max_uu) / self.uu_per_mm
    }

    /// The highest acceleration a move may name, in mm/s².
    fn max_acceleration_mm_s2(&self) -> i64 {
        i64::from(self.accel_max_uu) / self.uu_per_mm
    }

    fn mm_to_uu(&self, mm: i32) -> Option<i32> {
        i32::try_from(i64::from(mm) * self.uu_per_mm).ok()
    }

    fn uu_to_mm(&self, uu: i32) -> i32 {
        (i64::from(uu) / self.uu_per_mm) as i32
    }
}

/// Why the axis refuses a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    NotHomed,
    Busy,
    OutOfRange,
    /// A zero speed or acceleration would latch a setpoint the drive can never reach.
    InvalidSpeed,
    /// Thresholds must lie strictly between start and target, in travel order.
    InvalidProfile,
    /// A hold would have to discard the remaining speed changes on resume.
    ProfileHoldUnsupported,
    Faulted,
    NotFaulted,
    /// The Halt option has not been written and read back.
    StopUnverified,
    NotHeld,
    SafeTorqueOff,
}

impl From<Refusal> for Reason {
    fn from(refusal: Refusal) -> Reason {
        match refusal {
            Refusal::OutOfRange => Reason::OutOfRange,
            Refusal::NotHomed => Reason::Device("not_homed"),
            Refusal::Busy => Reason::Device("busy"),
            Refusal::InvalidSpeed => Reason::Device("invalid_speed"),
            Refusal::InvalidProfile => Reason::Device("invalid_profile"),
            Refusal::ProfileHoldUnsupported => Reason::Device("profile_hold_unsupported"),
            Refusal::Faulted => Reason::Device("faulted"),
            Refusal::NotFaulted => Reason::Device("not_faulted"),
            Refusal::StopUnverified => Reason::Device("stop_unverified"),
            Refusal::NotHeld => Reason::Device("not_held"),
            Refusal::SafeTorqueOff => Reason::Device("safe_torque_off"),
        }
    }
}

/// 100 process cycles = 1 s at a 10 ms bus period. A missing PP acknowledgement must halt
/// instead of silently continuing at the previous speed.
const PROFILE_HANDSHAKE_MAX_CYCLES: u16 = 100;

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

#[derive(Debug, Clone, Copy)]
enum Pending {
    Home,
    Move(MoveParams),
}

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
    /// Ramping to a stop, holding controlword bit 8 (Halt). The counter is only a backstop;
    /// the phase normally ends as soon as the axis reports standstill.
    Halting(u16),
}

/// Diagnostic deadline only. Expiry must never release Halt while velocity is nonzero.
const HALT_MAX_CYCLES: u16 = 300;

#[derive(Debug)]
struct Inner {
    phase: Phase,
    /// Hold the stopped trajectory until an explicit replacement command is accepted.
    halt_latched: bool,
    held_target: Option<MoveParams>,
    motion_profile: Option<MotionProfile>,
    /// A failed profile stays Error after Halt; only an explicit Home clears it. Holds the
    /// condition code that says why.
    profile_failed: Option<&'static str>,
    position_actual: i32,
    homed: bool,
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
/// Motion stopped without a fault, so the axis needs re-homing.
const MOTION_INTERRUPTED: Local = 2;
/// The safety circuit has removed the drive's torque. Its own condition because this drive
/// leaves the statusword's fault bit clear under STO.
const SAFE_TORQUE_OFF: Local = 3;
const HALT_UNCONFIRMED: Local = 4;
const FIRST_PROFILE_FAILURE: Local = 5;
const CONDITIONS: [&str; 4] = [
    "drive_fault",
    "motion_interrupted",
    "safe_torque_off",
    "halt_unconfirmed",
];
/// Why a motion profile was given up; at most one lasts at a time.
const PROFILE_FAILURES: [&str; 4] = [
    "profile_target_before_speed_changes",
    "profile_thresholds_skipped",
    "profile_ack_deadline",
    "profile_threshold_before_ack",
];
/// RxPDO 0x1600: Controlword(2) + TargetPosition(4) + ProfileVelocity(4) + ProfileAccel(4)
/// + ProfileDecel(4) + Mode(1), little-endian.
const OUTPUT_BYTES: usize = 19;
/// TxPDO 0x1A00: Statusword(2) + VelocityActual(4) + ModeDisplay(1) + PositionActual(4)
/// + TorqueActual(2), then the optional ErrorCode(2) and DigitalInputs(4).
const INPUT_BYTES: [usize; 3] = [13, 15, 19];

struct Ix7nh {
    config: AxisConfig,
    inner: Inner,
    /// The reading as last published.
    status: AxisReading,
    halt_option_verified: bool,
    /// The drive reported a fault in the last decoded statusword.
    drive_fault: bool,
    input_bytes: usize,
    /// From the last decoded statusword; the encode step walks the CiA-402 states from it.
    state_bits: u16,
    mode_display: i8,
    /// Inputs were decoded at least once: before that the drive's state is unknown and the
    /// image stays zero.
    seen: bool,
    /// Inputs were decoded since the last encode.
    decoded: bool,
}

impl Ix7nh {
    fn new(config: AxisConfig) -> Ix7nh {
        Ix7nh {
            inner: Inner {
                phase: Phase::Init,
                halt_latched: false,
                held_target: None,
                motion_profile: None,
                profile_failed: None,
                position_actual: 0,
                homed: false,
                pending: None,
                target_position: 0,
                velocity: 0,
                accel: config.accel_max_uu,
                homing_cleared: false,
                reset_requested: false,
            },
            config,
            status: AxisReading::INITIAL,
            halt_option_verified: false,
            drive_fault: false,
            input_bytes: INPUT_BYTES[0],
            state_bits: 0,
            mode_display: 0,
            seen: false,
            decoded: false,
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
        inner.held_target = None;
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
        if inner.held_target.is_some() {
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
        inner.profile_failed = None;
        inner.pending = Some(Pending::Home);
        // Reflect the accepted command at once, so a client that reads right after it doesn't
        // see a stale Idle/NotHomed and conclude nothing is happening.
        self.status.state = AxisState::Homing;
        Ok(())
    }

    fn accept_move(
        &mut self,
        position_mm: i32,
        speed_mm_s: u32,
        acceleration_mm_s2: u32,
        transitions: Option<&[SpeedChange]>,
    ) -> Result<(), Refusal> {
        let position_uu = self
            .config
            .mm_to_uu(position_mm)
            .ok_or(Refusal::OutOfRange)?;
        // Within the caps: the axis's limits state them, in mm.
        let speed_uu = (i64::from(speed_mm_s) * self.config.uu_per_mm) as u32;
        let accel_uu = (i64::from(acceleration_mm_s2) * self.config.uu_per_mm) as u32;

        // After the argument checks, because a request the axis could never accept is a
        // caller's bug whatever the safety circuit is doing.
        if self.status.safe_torque_off == Some(true) {
            return Err(Refusal::SafeTorqueOff);
        }
        let inner = &mut self.inner;
        if inner.held_target.is_some() {
            return Err(Refusal::Busy);
        }
        if inner.profile_failed.is_some() || self.status.state == AxisState::Error {
            return Err(Refusal::Faulted);
        }
        if !inner.homed {
            return Err(Refusal::NotHomed);
        }
        if !self.halt_option_verified {
            return Err(Refusal::StopUnverified);
        }
        if inner.pending.is_some() || inner.phase != Phase::Init {
            return Err(Refusal::Busy);
        }
        let motion_profile = transitions
            .map(|points| {
                validate_profile(
                    &self.config,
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

    /// Abort whatever is in progress: a queued command, a homing run, or a move.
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
        self.inner.held_target = None;
        self.status.held = false;
        request_halt(&mut self.inner);
    }

    /// Pause a profile move while retaining its target. Homing cannot be resumed.
    fn hold(&mut self) -> Result<(), Refusal> {
        let inner = &mut self.inner;
        if inner.profile_failed.is_some() || self.status.state == AxisState::Error {
            return Err(Refusal::Faulted);
        }
        if inner.motion_profile.is_some() {
            return Err(Refusal::ProfileHoldUnsupported);
        }
        if inner.held_target.is_some() {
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
            _ => return Err(Refusal::Busy),
        };
        inner.held_target = Some(target);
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
        let target = inner.held_target.take().ok_or(Refusal::NotHeld)?;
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
    inner.pending = None;
    inner.halt_latched = true;
    if !matches!(inner.phase, Phase::Halting(_)) {
        inner.phase = Phase::Halting(HALT_MAX_CYCLES);
    }
}

fn validate_profile(
    config: &AxisConfig,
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
        let position = config
            .mm_to_uu(point.position)
            .ok_or(Refusal::OutOfRange)?;
        if !(if profile.increasing {
            previous < position && position < target
        } else {
            previous > position && position > target
        }) {
            return Err(Refusal::InvalidProfile);
        }
        profile.transitions[i] = EncoderTransition {
            position_uu: position,
            speed_uu: (i64::from(point.speed) * config.uu_per_mm) as u32,
        };
        previous = position;
    }
    Ok(profile)
}

/// Retains Halt; only an explicit home recovers. `code` is the condition that says why.
fn fail_profile(inner: &mut Inner, code: &'static str) -> Phase {
    inner.profile_failed = Some(code);
    inner.held_target = None;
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
            if profile.handshake_cycles >= PROFILE_HANDSHAKE_MAX_CYCLES {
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
            if move_complete(reached, velocity, position, inner.target_position, window) =>
        {
            inner.motion_profile = None;
            Phase::Init
        }
        phase => phase,
    }
}

/// Losing enable invalidates a known reference even without an in-flight command.
/// Preserve queued startup homing while the controller walks into Operation Enabled.
fn lose_operation_enable(inner: &mut Inner) {
    inner.motion_profile = None;
    inner.held_target = None;
    if inner.phase != Phase::Init || inner.homed {
        inner.pending = None;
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

fn interrupted_motion(fault: bool, state_bits: u16, phase: Phase, homed: bool) -> bool {
    !fault && state_bits != 0x27 && (phase != Phase::Init || homed)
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
fn move_complete(reached: bool, velocity: i32, position: i32, target: i32, window: u32) -> bool {
    reached
        && velocity == 0
        && (i64::from(position) - i64::from(target)).unsigned_abs() <= u64::from(window)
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
    derive_state(
        drive_fault || profile_fault_at_rest,
        inner.homed,
        inner.phase,
    )
}

fn is_fault(state_bits: u16) -> bool {
    matches!(state_bits, 0x08 | 0x28 | 0x48 | 0x68)
}

fn controlword_for_state(state_bits: u16) -> u16 {
    match state_bits {
        // Leave a drive fault latched. The application owns recovery; ordinary cycle updates
        // must never send controlword bit 7 (Fault Reset).
        0x08 | 0x28 | 0x48 | 0x68 => 0x0000,
        0x40 | 0x60 => 0x0006, // Switch on Disabled -> Shutdown
        0x21 => 0x0007,        // Ready to Switch on -> Switch on
        0x23 => 0x000F,        // Switched on -> Enable Operation
        0x27 => 0x000F,        // Operation Enabled (mode-specific bits added by the caller)
        _ => 0x0006,
    }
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

impl Ix7nh {
    /// Mapping and parameters, in PRE-OP.
    fn configure(&mut self, bus: &mut dyn Startup) -> Result<(), String> {
        // V1.7 Halt behavior is defined for options 1/2, not the factory value 0. The rig
        // transmitted Halt with option 0 yet ran to target. Option 1 uses the same profile
        // deceleration carried by the cyclic PDO. Never admit motion when writing or reading
        // back this setting fails.
        self.halt_option_verified = false;
        let written = bus.sdo_write(0x605d, 0, &1i16.to_le_bytes());
        let readback = ix7nh_startup::read(bus, 0x605d, 0, SdoKind::I16);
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
        let homing = self.config.homing;
        sdo(bus, 0x6098, 0, homing.method.to_le_bytes())?;
        sdo(bus, 0x2409, 0, homing.stopper_torque.to_le_bytes())?;
        // 0x6099 is read-only on this drive, which rejects both writes, so homing runs at the
        // speeds stored in the drive, not the ones in the axis config. Logged rather than
        // swallowed.
        for (sub, speed, what) in [
            (1, homing.switch_speed_uu, "switch"),
            (2, homing.zero_speed_uu, "zero"),
        ] {
            if let Err(error) = bus.sdo_write(0x6099, sub, &speed.to_le_bytes()) {
                warn!(
                    "homing {what} speed (0x6099:{sub:02x}) refused by the drive: {error}. \
                     Homing will use the drive's stored speed, not the configured {speed} UU/s"
                );
            }
        }
        sdo(bus, 0x240A, 0, homing.stopper_hold_ms.to_le_bytes())?;

        // RxPDO 0x1600 (Master -> Drive), 19 B.
        sdo(bus, 0x1600, 0, 0u8.to_le_bytes())?;
        for (sub, entry) in [
            0x6040_0010u32,
            0x607A_0020,
            0x6081_0020,
            0x6083_0020,
            0x6084_0020,
            0x6060_0008,
        ]
        .into_iter()
        .enumerate()
        {
            sdo(bus, 0x1600, sub as u8 + 1, entry.to_le_bytes())?;
        }
        sdo(bus, 0x1600, 0, 6u8.to_le_bytes())?;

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
        let _ = bus.sdo_write(0x1C32, 1, &0u16.to_le_bytes());
        let _ = bus.sdo_write(0x1C33, 1, &0u16.to_le_bytes());

        // Reads precede writes; persistent rows use individual saving, never a bulk save.
        for write in &profile().init_sdo {
            match ix7nh_startup::apply(bus, write) {
                Ok(ApplyResult::Unchanged) if write.power_cycle => warn!(
                    "{:#06x}:{:02x} already reports {}; no write/save performed. Live readback \
                     cannot verify persistence or power-on activation ({})",
                    write.index, write.subindex, write.value, write.note
                ),
                Ok(ApplyResult::Unchanged) => {}
                Ok(ApplyResult::Changed) if write.power_cycle => warn!(
                    "DRIVE POWER CYCLE REQUIRED: saved {:#06x}:{:02x} = {} ({})",
                    write.index, write.subindex, write.value, write.note
                ),
                Ok(ApplyResult::Changed) => info!(
                    "configured {:#06x}:{:02x} = {} ({})",
                    write.index, write.subindex, write.value, write.note
                ),
                // Do not continue with unknown save-mode state or claim a failed save succeeded.
                Err(error) if write.persist => {
                    return Err(format!(
                        "persistent startup setting {:#06x}:{:02x} failed: {error}; \
                         persistence/activation is unverified",
                        write.index, write.subindex
                    ));
                }
                Err(error) => warn!(
                    "{:#06x}:{:02x} ({}) could not be configured: {error}",
                    write.index, write.subindex, write.note
                ),
            }
        }

        let _ = bus.sdo_write(0x6067, 0, &self.config.pos_window_uu.to_le_bytes());

        // Software position limits (0x607D), as a backstop in the drive behind the range check
        // on a move command.
        let limit = |mm: i32| {
            self.config
                .mm_to_uu(mm)
                .expect("validated: the travel bounds fit in i32 UU")
        };
        sdo(bus, 0x607D, 1, limit(self.config.min_position_mm()).to_le_bytes())?;
        sdo(bus, 0x607D, 2, limit(self.config.max_position_mm()).to_le_bytes())?;
        Ok(())
    }
}

impl Device for Ix7nh {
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
        let statusword = u16::from_le_bytes([inputs[0], inputs[1]]);
        let velocity_actual = i32::from_le_bytes([inputs[2], inputs[3], inputs[4], inputs[5]]);
        let mode_display = inputs[6] as i8;
        let position_actual = i32::from_le_bytes([inputs[7], inputs[8], inputs[9], inputs[10]]);
        let torque_actual = i16::from_le_bytes([inputs[11], inputs[12]]);
        let alarm = match (inputs.get(13), inputs.get(14)) {
            (Some(low), Some(high)) => Some(u16::from_le_bytes([*low, *high])),
            _ => None,
        };
        let sto_open = sto_input_open(inputs);

        let state_bits = statusword & 0x6F;
        let fault = is_fault(state_bits);
        let target_reached = (statusword & (1 << 10)) != 0;
        // Bit 12 is the setpoint acknowledge in PP and homing attained in HM.
        let setpoint_ack = (statusword & (1 << 12)) != 0;
        let homing_attained = setpoint_ack;

        self.drive_fault = fault;
        state(io, DRIVE_FAULT, fault);
        state(io, SAFE_TORQUE_OFF, sto_open == Some(true));
        let inner = &mut self.inner;
        inner.position_actual = position_actual;
        state(
            io,
            MOTION_INTERRUPTED,
            interrupted_motion(fault, state_bits, inner.phase, inner.homed),
        );

        // Losing the torque does not immediately leave Operation Enabled: for as long as the
        // drive stays there, an interrupted move keeps its latched setpoint and would run to
        // target the moment the circuit is made again. Latching Halt discards the trajectory
        // instead, and it holds until a replacement command, which motion refuses to accept
        // while the circuit is open.
        if sto_open == Some(true) && state_bits == 0x27 {
            inner.held_target = None;
            request_halt(inner);
        }

        if fault {
            inner.motion_profile = None;
            inner.held_target = None;
            inner.phase = Phase::Init;
            inner.pending = None;
            inner.homed = false;
        } else if state_bits != 0x27 {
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
                    self.config.pos_window_uu,
                ),
                // Reaching the diagnostic deadline must not resume a latched trajectory.
                Phase::Halting(n) => next_halt_phase(n, velocity_actual),
                Phase::Init => Phase::Init,
            };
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
            position: self.config.uu_to_mm(position_actual),
            speed: self.config.uu_to_mm(velocity_actual),
            torque: Some(i32::from(torque_actual)),
            held: inner.held_target.is_some(),
            fault_code: if fault { alarm.map(u32::from) } else { None },
            safe_torque_off: sto_open,
        };
        io.set(AXIS, Value::Axis(self.status));

        self.state_bits = state_bits;
        self.mode_display = mode_display;
        self.seen = true;
        self.decoded = true;
    }

    fn apply(&mut self, _target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        match value.axis_command()? {
            AxisCommand::Home => self.home()?,
            // This drive has no configured speed or acceleration to fall back on.
            AxisCommand::MoveTo {
                position,
                speed,
                acceleration,
            } => self.accept_move(
                position,
                speed.ok_or(Refusal::InvalidSpeed)?,
                acceleration.ok_or(Refusal::InvalidSpeed)?,
                None,
            )?,
            // The drive powers its stage by itself once the ring runs.
            AxisCommand::Enable | AxisCommand::Disable => return Err(Reason::Device("unsupported")),
            AxisCommand::MoveProfile {
                position: position_mm,
                speed: speed_mm_s,
                acceleration: acceleration_mm_s2,
                changes,
                changes_len,
            } => {
                let changes = changes
                    .get(..usize::from(changes_len))
                    .ok_or(Reason::Device("invalid_profile"))?;
                self.accept_move(position_mm, speed_mm_s, acceleration_mm_s2, Some(changes))?
            }
            AxisCommand::Stop => self.stop(),
            AxisCommand::Hold => self.hold()?,
            AxisCommand::Resume => self.resume()?,
            AxisCommand::ResetFault => self.reset_fault()?,
        }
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
        // Walk the CiA-402 state machine.
        let mut controlword = controlword_for_state(self.state_bits);
        // The reset pulse goes into an image built on fresh inputs, once.
        if self.decoded && std::mem::take(&mut inner.reset_requested) && is_fault(self.state_bits)
        {
            controlword |= 1 << 7;
        }
        self.decoded = false;
        match inner.phase {
            Phase::HomingStart => controlword |= 1 << 4,
            Phase::PpSendSetpoint => controlword |= (1 << 4) | (1 << 5),
            // Halt: decelerate to standstill per the halt option code, without leaving
            // Operation Enabled the way a Quick Stop would.
            Phase::Halting(_) => controlword |= 1 << 8,
            _ => {}
        }
        if inner.halt_latched {
            controlword |= 1 << 8;
        }

        // Mode byte in the PDO: 6 (HM) while homing, 1 (PP) otherwise.
        let mode_out: u8 = match inner.phase {
            Phase::HomingArm | Phase::HomingStart | Phase::HomingFinish => 6,
            _ if inner.halt_latched => self.mode_display as u8,
            _ => 1,
        };

        outputs[0..2].copy_from_slice(&controlword.to_le_bytes());
        outputs[2..6].copy_from_slice(&inner.target_position.to_le_bytes());
        outputs[6..10].copy_from_slice(&inner.velocity.to_le_bytes());
        outputs[10..14].copy_from_slice(&inner.accel.to_le_bytes());
        outputs[14..18].copy_from_slice(&inner.accel.to_le_bytes()); // decel = accel
        outputs[18] = mode_out;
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
        found.name == bus_name()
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
        binder.unit(axis, "mm");
        let travel = Limits::between(
            config.min_position_mm().into(),
            config.max_position_mm().into(),
        );
        binder.limit(axis, Quantity::Position, travel);
        // Zero would latch a setpoint the drive can never reach.
        let speed = Limits::between(1, config.max_speed_mm_s());
        let acceleration = Limits::between(1, config.max_acceleration_mm_s2());
        binder.limit(axis, Quantity::Speed, speed);
        binder.limit(axis, Quantity::Acceleration, acceleration);
        for code in CONDITIONS.into_iter().chain(PROFILE_FAILURES) {
            binder.condition_of(axis, code);
        }
        Ok(Box::new(Ix7nh::new(config)))
    }
}
