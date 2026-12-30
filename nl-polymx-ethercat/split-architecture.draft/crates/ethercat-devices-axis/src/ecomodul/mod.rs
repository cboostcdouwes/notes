//! The JAT ECOMODUL-EtherCAT two-axis servo amplifier. Ported from 0.0.5's
//! `drivers/ecomodul.rs`; the motion logic is that file's, the edges (startup, readings,
//! commands, conditions) are the device interface's.
//!
//! Each axis is one signal of the device (`axis = 1` or `axis = 2`) and one axis target, in the
//! drive's increments. An axis without a signal is mapped and read but never powered.

mod faults;
#[cfg(feature = "simulated-ring")]
mod sim;

pub use faults::ERRORS;
#[cfg(feature = "simulated-ring")]
pub use sim::{FAULT_RESET_HELD_FOR, SimEcomodul};

use ethercrab_wire::{EtherCrabWireRead, EtherCrabWireSized, EtherCrabWireWrite};
use crate::interface::{Refused, accepts_without_exchange, declare_axis, derive_state, state};
use crate::limits;
use crate::power::PowerStage;
use crate::given_up::{COMMAND_DEADLINE, Deadline, GIVEN_UP, periods, state_given_up};
use crate::cia402::{
    self,
    ACKNOWLEDGE, CHANGE_IMMEDIATELY, DISABLE_VOLTAGE, DriveState, ENABLE_OPERATION, FAULT_RESET,
    HOMING, HOMING_ERROR, PROFILE_POSITION, QUICK_STOP, START, TARGET_REACHED, towards_operation,
};
use ethercat_port::{
    AxisFeature, AxisRefusal, AxisState, Limits, Quantity, Reason, Value, axis_condition,
};
use ethercat_realtime::{
    AxisReading, Binder, Capabilities, Device, DeviceIo, DriveCommand, Factory, Homing,
    HomingMethod, Identity, Local, Moment, MoveRates, Side, Startup, TargetSetup, drive_command,
};
use log::Level;
use std::collections::BTreeMap;
use std::time::Duration;

/// The name the module reports on the ring.
pub(crate) const BUS_NAME: &str = "ECOMODUL";

/// Axes of the 2-axis ECOMODUL, the only variant this driver maps. Startup confirms it against
/// the module's own axis count (0x3000:00) before writing any mapping.
pub const AXES: usize = 2;

/// Axis n uses the CiA-402 objects at 0x6000 + (n - 1) * 0x800 (manual 5.2.31.2).
const AXIS_OBJECT_OFFSET: u16 = 0x800;

/// Axis n uses RxPDO 0x1600 + (n - 1) * 0x10 and TxPDO 0x1A00 + (n - 1) * 0x10, one synchronous
/// PDO each per axis (manual 5.2.31.5 and 5.2.31.6).
const AXIS_PDO_OFFSET: u16 = 0x10;

/// One PDO mapping entry as axis 1 sees it: object index, subindex and width in bits.
type MappingEntry = (u16, u8, u8);

/// Master -> drive, per axis: Controlword(2) + Target Position(4) + Modes of Operation(1)
/// + Profile Velocity(4) + Profile Acceleration(4) + Profile Deceleration(4) + Target
/// Velocity(4) + Target Current(2), little-endian. The most one RxPDO holds: 8 objects, within
/// its 32 bytes (manual 0x1600).
const RX_ENTRIES: [MappingEntry; 8] = [
    (0x6040, 0, 16),
    (0x607A, 0, 32),
    (0x6060, 0, 8),
    (0x6081, 0, 32),
    (0x6083, 0, 32),
    (0x6084, 0, 32),
    (0x60FF, 0, 32),
    (0x6071, 0, 16),
];
const RX_BYTES: usize = mapped_bytes(&RX_ENTRIES);

/// Drive -> master, per axis: Statusword(2) + Mode Display(1) + Position Actual(4) + Velocity
/// Actual(4) + Error Code(2), little-endian. The error code is cyclic so a fault says which
/// fault an axis has without a mailbox read inside the cycle.
const TX_ENTRIES: [MappingEntry; 5] = [
    (0x6041, 0, 16),
    (0x6061, 0, 8),
    (0x6064, 0, 32),
    (0x606C, 0, 32),
    (0x603F, 0, 16),
];
const TX_BYTES: usize = mapped_bytes(&TX_ENTRIES);

/// The bytes a mapping's entries take in the process image.
const fn mapped_bytes(entries: &[MappingEntry]) -> usize {
    let mut bytes = 0;
    let mut at = 0;
    while at < entries.len() {
        bytes += entries[at].2 as usize / 8;
        at += 1;
    }
    bytes
}

/// Modes of Operation (0x6060), of those the ECOMODUL has (manual 5.5.4). Velocity mode with
/// position control and following error tracing: follows Target Velocity (0x60FF).
const VELOCITY: i8 = 3;
/// Profile torque mode: follows Target Current (0x6071).
const CURRENT: i8 = 4;

/// Quick Stop Option Code (0x605A) 5: brake on the profile deceleration (0x6084) and keep the
/// power stage on. Every Halt option (0x605D) switches it off, so `stop` and `hold` use Quick
/// Stop.
const QUICK_STOP_STAYS_ENABLED: i16 = 5;

/// Largest velocity value 0x6081, 0x60FF and 0x6099 all take (the last one's range is the
/// smallest), in the drive's unit of inc/64 s. Accelerations need no ceiling: any u32 divided by
/// 16 is below the 2^29 - 1 that 0x6083, 0x6084 and 0x609A take.
const MAX_VELOCITY_VALUE: u32 = (1 << 29) - 1;

/// The lowest acceleration value 0x6083 and 0x6084 take, in the drive's unit of 16 inc/s².
const MIN_ACCELERATION_VALUE: u32 = 1;

/// The largest Target Current (0x6071) either way round, in the drive's current scale.
const MAX_CURRENT_VALUE: i64 = 16383;

/// The drive's value for a velocity in increments per second: its unit is inc/64 s (manual
/// 0x6081: at 8000 inc/rev, 1000 rpm is 8 533 333).
fn velocity_value(increments_per_second: u32) -> u32 {
    increments_per_second * 64
}

/// A velocity the drive reports (0x606C) in increments per second. Taken to be in the same
/// inc/64 s as the profile velocity, the CiA-402 velocity unit both objects share.
fn increments_per_second(velocity: i32) -> i32 {
    velocity / 64
}

/// The drive's value for an acceleration in increments per second²: its unit is 16 inc/s²
/// (manual 0x6083).
fn acceleration_value(increments_per_second2: u32) -> u32 {
    increments_per_second2 / 16
}

/// When an end stop homing method counts the end stop as found (0x2699).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct EndStopCurrent {
    /// Motor current (0x2699:01), in the drive's current scale (0..=16383, see 0x6078 in the
    /// manual).
    pub current: u16,
    /// How long that current must flow (0x2699:02), in ms.
    pub time_ms: u16,
}

impl EndStopCurrent {
    /// Both values must fit the drive's object.
    fn validate(&self) -> Result<(), String> {
        if self.current > 16383 {
            return Err(format!(
                "homing end stop current {} is outside 0..=16383",
                self.current
            ));
        }
        if self.time_ms > 1023 {
            return Err(format!(
                "homing end stop time_ms {} is outside 0..=1023",
                self.time_ms
            ));
        }
        Ok(())
    }
}

/// The drive's number (0x6098) for a homing method, where it has the method (manual 5.14.1).
/// Its numbers from 32 up are one below CiA 402's.
fn homing_number(method: HomingMethod) -> Result<i8, String> {
    let number = match method {
        HomingMethod::Stop { at, at_index_pulse } => Some(match (at, at_index_pulse) {
            (Side::Negative, true) => -1,
            (Side::Positive, true) => -2,
            (Side::Negative, false) => -17,
            (Side::Positive, false) => -18,
        }),
        HomingMethod::DriveSpecific(number) => Some(number).filter(|number| (-18..=-1).contains(number)),
        standard => match cia402::homing_number(standard) {
            Some(number @ 1..=30) => Some(number),
            Some(number @ 33..=35) => Some(number - 1),
            _ => None,
        },
    };
    number.ok_or_else(|| format!("{method:?} is no homing method the ECOMODUL has"))
}

/// The name of the drive's homing method `number`.
pub fn homing_method(number: i8) -> HomingMethod {
    cia402::method_numbered(number, |method| homing_number(method).ok())
}

/// A homing method under its name, also where it is stated by the drive's number.
fn by_its_name(method: HomingMethod) -> HomingMethod {
    cia402::by_its_name(method, |method| homing_number(method).ok())
}

/// Whether a homing method moves at the reference point search speed (0x6099:02). Every
/// method does except homing on the end stop without index pulse and on the actual position
/// (manual 5.14.1). The manual names no speed for the methods on the index pulse alone; they
/// count as using it, so the speed is never left to chance.
fn uses_zero_speed(method: HomingMethod) -> bool {
    let on_the_stop_itself = matches!(method, HomingMethod::Stop { at_index_pulse: false, .. });
    !(on_the_stop_itself || method == HomingMethod::Here)
}

/// The digital inputs 0x2169 assigns functions to: one nibble each in its 32 bits.
const INPUTS: u8 = 8;

/// A switch wired to one of the drive's digital inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct InputSwitch {
    /// The input, numbered across the whole module as the drive and ECOSTUDIO number them
    /// (1..=8), not per axis: the bench's axis 2 has its first input at 3.
    pub input: u8,
    /// Normally closed rather than normally open (0x2170).
    pub normally_closed: bool,
}

/// The switches wired to one axis's inputs. Startup writes them to the axis's input functions
/// (0x2169:01) and polarity (0x2170:01) and reads them back, because the drive may not keep
/// the input functions across a power cycle (the manual does not mark 0x2169 as stored). Every
/// input not named here gets no function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct InputSwitches {
    pub positive_limit: Option<InputSwitch>,
    pub negative_limit: Option<InputSwitch>,
    /// The reference (home) switch.
    pub reference: Option<InputSwitch>,
}

impl InputSwitches {
    /// Each configured switch with its name and its function code in 0x2169 (manual 5.3.8).
    fn assigned(&self) -> impl Iterator<Item = (&'static str, u32, InputSwitch)> {
        [
            ("positive_limit", 3, self.positive_limit),
            ("negative_limit", 4, self.negative_limit),
            ("reference", 5, self.reference),
        ]
        .into_iter()
        .filter_map(|(name, function, switch)| Some((name, function, switch?)))
    }

    /// The input functions value (0x2169:01): input n's function in nibble n - 1.
    fn functions(&self) -> u32 {
        self.assigned()
            .map(|(_, function, switch)| function << ((u32::from(switch.input) - 1) * 4))
            .fold(0, |value, nibble| value | nibble)
    }

    /// The input polarity value (0x2170:01): bit n - 1 set for a normally closed input n.
    fn polarity(&self) -> u32 {
        self.assigned()
            .filter(|(_, _, switch)| switch.normally_closed)
            .map(|(_, _, switch)| 1 << (switch.input - 1))
            .fold(0, |value, bit| value | bit)
    }

    fn validate(&self) -> Result<(), String> {
        let mut used: Vec<(u8, &str)> = Vec::new();
        for (name, _, switch) in self.assigned() {
            if !(1..=INPUTS).contains(&switch.input) {
                return Err(format!(
                    "{name} input {} is outside 1..={INPUTS}",
                    switch.input
                ));
            }
            if let Some((_, other)) = used.iter().find(|(input, _)| *input == switch.input) {
                return Err(format!(
                    "{name} and {other} are both on input {}",
                    switch.input
                ));
            }
            used.push((switch.input, name));
        }
        Ok(())
    }

    /// A switch a homing method uses that is not configured, by name (manual 5.14.1): a
    /// method on a limit switch uses that switch, one on a home switch the reference switch,
    /// and one that searches a home switch in the travel also the limit switch it turns
    /// around at.
    fn missing_for(&self, method: HomingMethod) -> Option<&'static str> {
        let reference = ("reference", self.reference);
        let positive_limit = ("positive_limit", self.positive_limit);
        let negative_limit = ("negative_limit", self.negative_limit);
        let limit_at = |side: Side| match side {
            Side::Negative => negative_limit,
            Side::Positive => positive_limit,
        };
        let used = match method {
            HomingMethod::LimitSwitch { at, .. } => vec![limit_at(at)],
            HomingMethod::HomeSwitchToEnd { .. } => vec![reference],
            HomingMethod::HomeSwitchInTravel { search_towards, .. } => {
                vec![reference, limit_at(search_towards)]
            }
            _ => vec![],
        };
        used.into_iter()
            .find(|(_, switch)| switch.is_none())
            .map(|(name, _)| name)
    }
}

/// What the module's table states of one of its axes: how the axis's channel of the drive is
/// set. Its entry in [`EcomodulConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct AxisChannel {
    /// The drive's position scale: increments per motor revolution (0x608F:01), written at
    /// startup and read back. Every position of the axis is in the increments it defines.
    pub increments_per_revolution: u32,
}

/// What one axis needs to move: its channel's setting from the module's table, and what is
/// wired to it and its motor from the axis's signal ([`AxisWiring`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AxisConfig {
    increments_per_revolution: u32,
    inputs: InputSwitches,
    rated_current: Option<u16>,
}

impl AxisConfig {
    /// Every value must fit the drive's object, after unit conversion, and be one it acts on.
    fn validate(&self) -> Result<(), String> {
        // The manual gives 0x608F:01 a signed range despite its unsigned type.
        if self.increments_per_revolution == 0 || self.increments_per_revolution > i32::MAX as u32 {
            return Err(format!(
                "increments_per_revolution {} is outside 1..={}",
                self.increments_per_revolution,
                i32::MAX
            ));
        }
        if let Some(current) = self.rated_current
            && !(1..=MAX_CURRENT_VALUE).contains(&i64::from(current))
        {
            return Err(format!(
                "rated_current {current} is outside 1..={MAX_CURRENT_VALUE}"
            ));
        }
        self.inputs.validate()
    }
}

/// How one axis finds its reference, as the machine states it and this drive takes it:
/// written to the drive at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reference {
    /// Homing method (0x6098): 1..=34, or JAT's -18..=-1. -1/-2 and -17/-18 home on a
    /// mechanical end stop by motor current.
    method: i8,
    /// Speed while searching the switch or end stop (0x6099:01), in increments/s.
    switch_speed: u32,
    /// Speed while searching the reference point after the switch (0x6099:02), in
    /// increments/s; see [`uses_zero_speed`].
    zero_speed: Option<u32>,
    /// Homing acceleration and deceleration (0x609A), in increments/s².
    acceleration: u32,
}

impl Reference {
    /// The machine's homing for an axis with this table and this end stop current, where every
    /// value fits the drive's object after unit conversion and is one it acts on.
    fn of(
        homing: Option<Homing>,
        config: &AxisConfig,
        end_stop: Option<EndStopCurrent>,
    ) -> Result<Reference, String> {
        let velocity = |name: &str, value: u32| {
            if value == 0 || value > MAX_VELOCITY_VALUE / 64 {
                Err(format!(
                    "{name} {value} inc/s is outside 1..={}",
                    MAX_VELOCITY_VALUE / 64
                ))
            } else {
                Ok(())
            }
        };
        let acceleration = |name: &str, value: u32| {
            // Below 16 the drive's value would be 0, which it does not take.
            if value < 16 {
                Err(format!("{name} {value} inc/s² is below 16"))
            } else {
                Ok(())
            }
        };
        let homing = homing.ok_or("the machine states no homing for the axis")?;
        let method = homing_number(homing.method)?;
        cia402::refuse_unverified(homing.method)?;
        let named = by_its_name(homing.method);
        velocity("homing switch_speed", homing.switch_speed)?;
        match (uses_zero_speed(named), homing.zero_speed) {
            (true, Some(speed)) => velocity("homing zero_speed", speed)?,
            (true, None) => return Err(format!("homing method {method} needs zero_speed")),
            (false, Some(_)) => {
                return Err(format!("homing method {method} does not use zero_speed"));
            }
            (false, None) => {}
        }
        let stated = homing.acceleration.ok_or("the homing needs an acceleration")?;
        acceleration("homing acceleration", stated)?;
        // An end stop is found by the motor's current (manual 5.14.5).
        match (cia402::drives_into_a_stop(named), end_stop) {
            (true, None) => {
                return Err(format!("homing method {method} needs an end stop current"));
            }
            (false, Some(_)) => {
                return Err(format!("homing method {method} does not use an end stop current"));
            }
            _ => {}
        }
        if let Some(switch) = config.inputs.missing_for(named) {
            return Err(format!("homing method {method} needs a {switch} input"));
        }
        Ok(Reference {
            method,
            switch_speed: homing.switch_speed,
            zero_speed: homing.zero_speed,
            acceleration: stated,
        })
    }
}

/// What one axis reported in the last exchange: its slice of the input image, in the order of
/// [`TX_ENTRIES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, EtherCrabWireRead)]
#[wire(bytes = 13)]
struct AxisStatus {
    /// Statusword (0x6041), kept raw beside the decoded state: its mode-specific bits (Target
    /// Reached, Setpoint Acknowledge, Following Error) are not part of the state.
    #[wire(bytes = 2)]
    statusword: u16,
    /// Modes of Operation Display (0x6061).
    #[wire(bytes = 1)]
    mode: i8,
    /// Position Actual Value (0x6064), in encoder increments.
    #[wire(bytes = 4)]
    position: i32,
    /// Velocity Actual Value (0x606C), in the drive's raw unit.
    #[wire(bytes = 4)]
    velocity: i32,
    /// Error Code (0x603F): the DS402 code of the axis's fault, which the profile's fault rows
    /// explain.
    #[wire(bytes = 2)]
    error_code: u16,
}
const _: () = assert!(AxisStatus::PACKED_LEN == TX_BYTES);

impl AxisStatus {
    /// The CiA-402 state, or `None` for a statusword that does not encode one.
    fn state(&self) -> Option<DriveState> {
        DriveState::from_statusword(self.statusword)
    }

    /// Whether the axis is in Fault or Fault Reaction Active.
    fn is_faulted(&self) -> bool {
        self.state().is_some_and(DriveState::is_fault)
    }
}

/// Decode one axis's slice of the input image, or `None` if the image is too short to hold
/// it, so a short image cannot panic inside the cycle.
fn decode_axis(image: &[u8]) -> Option<AxisStatus> {
    AxisStatus::unpack_from_slice(image).ok()
}

/// What the master sends one axis in a cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Command {
    controlword: u16,
    target: i32,
    mode: i8,
    /// Profile Velocity (0x6081), in inc/64 s.
    velocity: u32,
    /// Profile Acceleration and Profile Deceleration (0x6083, 0x6084), in 16 inc/s².
    ramp: u32,
    /// Target Velocity (0x60FF), in inc/64 s.
    target_velocity: i32,
    /// Target Current (0x6071), in the drive's current scale.
    target_current: i16,
}

/// One axis's slice of the output image, in the order of [`RX_ENTRIES`].
#[derive(EtherCrabWireWrite)]
#[wire(bytes = 25)]
struct AxisOutputs {
    #[wire(bytes = 2)]
    controlword: u16,
    #[wire(bytes = 4)]
    target: i32,
    #[wire(bytes = 1)]
    mode: i8,
    #[wire(bytes = 4)]
    velocity: u32,
    #[wire(bytes = 4)]
    acceleration: u32,
    #[wire(bytes = 4)]
    deceleration: u32,
    #[wire(bytes = 4)]
    target_velocity: i32,
    #[wire(bytes = 2)]
    target_current: i16,
}
const _: () = assert!(AxisOutputs::PACKED_LEN == RX_BYTES);

impl Command {
    /// Power stage off, for an axis without motion control. Every value is one its object
    /// takes; the drive acts on none of them outside Operation Enabled.
    const UNPOWERED: Command = Command {
        controlword: DISABLE_VOLTAGE,
        target: 0,
        mode: PROFILE_POSITION,
        velocity: 0,
        ramp: MIN_ACCELERATION_VALUE,
        target_velocity: 0,
        target_current: 0,
    };

    /// Write this axis's slice of the output image. An image too short to hold it is left as
    /// it is.
    fn encode(&self, image: &mut [u8]) {
        let outputs = AxisOutputs {
            controlword: self.controlword,
            target: self.target,
            mode: self.mode,
            velocity: self.velocity,
            acceleration: self.ramp,
            deceleration: self.ramp,
            target_velocity: self.target_velocity,
            target_current: self.target_current,
        };
        let _ = outputs.pack_to_slice(image);
    }
}

/// A mapping entry as the drive takes it: index, subindex and width packed into one u32,
/// with the index moved to the given axis's copy of the object.
fn mapping_value((index, subindex, bits): MappingEntry, axis: usize) -> u32 {
    let index = index + axis as u16 * AXIS_OBJECT_OFFSET;
    (u32::from(index) << 16) | (u32::from(subindex) << 8) | u32::from(bits)
}

/// What an axis is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activity {
    Idle,
    Homing,
    Moving,
    Stopping,
}

/// The motion state of one axis, beside what the drive reports in [`AxisStatus`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Motion {
    /// Whether the power stage has been requested on.
    enabled: bool,
    /// Whether the requested power stage has reached Operation Enabled, so a move is
    /// accepted.
    powered: bool,
    homed: bool,
    activity: Activity,
    /// The last homing run ended in the drive's homing error (statusword bit 13).
    homing_failed: bool,
    /// A move is held for `resume`.
    held: bool,
    /// The last move was given up, and the axis was not homed since.
    given_up: bool,
}

/// A move as the drive takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Move {
    /// Target Position (0x607A), in increments.
    position: i32,
    /// Profile Velocity (0x6081), in inc/64 s.
    velocity: u32,
    /// Profile Acceleration and Profile Deceleration (0x6083, 0x6084), in 16 inc/s².
    ramp: u32,
}

/// The drive's Profile Velocity for a speed in increments per second. A speed of zero would
/// never arrive, and the object takes no value above its highest.
fn profile_velocity(speed: u32) -> Result<u32, Reason> {
    if speed == 0 || speed > MAX_VELOCITY_VALUE / 64 {
        return Err(Reason::OutOfRange);
    }
    Ok(velocity_value(speed))
}

/// What an axis follows from period to period, in the drive's values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setpoint {
    /// Target Velocity (0x60FF), in inc/64 s.
    Velocity(i32),
    /// Target Current (0x6071), in the drive's current scale.
    Current(i16),
}

impl Setpoint {
    /// The mode of operation (0x6060) that follows it.
    fn mode(self) -> i8 {
        match self {
            Setpoint::Velocity(_) => VELOCITY,
            Setpoint::Current(_) => CURRENT,
        }
    }
}

/// A move to `position` (increments) at `rates` (increments/s, increments/s²), as the drive
/// takes it.
fn a_move(position: i32, rates: MoveRates) -> Result<Move, Reason> {
    let ramp = acceleration_value(rates.acceleration);
    if ramp < MIN_ACCELERATION_VALUE {
        return Err(Reason::OutOfRange);
    }
    Ok(Move {
        position,
        velocity: profile_velocity(rates.speed)?,
        ramp,
    })
}

/// The drive's value for a speed to follow, in increments per second with its sign.
fn target_velocity(speed: i32) -> Result<i32, Reason> {
    if speed.unsigned_abs() > MAX_VELOCITY_VALUE / 64 {
        return Err(Reason::OutOfRange);
    }
    Ok(speed * 64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Home,
    Move(Move),
    Follow(Setpoint),
}

/// One step of a homing run, a move or a followed setpoint per cycle; each waits on what the
/// drive reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    /// Homing mode requested; waiting for the mode display to show it.
    HomingArm,
    /// Homing Start held high. `started` is set once Homing Attained has read low, so an
    /// attained bit left high by an earlier run cannot end this one at once.
    HomingRun {
        started: bool,
    },
    /// Homing Start dropped for one cycle before the mode goes back to profile position.
    HomingRelease,
    /// Profile position mode requested; waiting for it and for Setpoint Acknowledge low.
    MoveArm,
    /// New Setpoint held high until the drive acknowledges it.
    MoveSetpoint,
    MoveRunning,
    /// The mode of the setpoint to follow requested, at a setpoint of zero; waiting for the
    /// mode display to show it.
    FollowArm,
    /// Following `Control::follow`, given anew by commands.
    Following,
    /// Quick Stop held until the axis stands still.
    Stopping,
}

impl Phase {
    fn is_homing(self) -> bool {
        matches!(
            self,
            Phase::HomingArm | Phase::HomingRun { .. } | Phase::HomingRelease
        )
    }

    /// Whether the phase ends only when the drive answers what it was sent.
    fn waits_for_drive(self) -> bool {
        match self {
            Phase::HomingArm
            | Phase::HomingRun { started: false }
            | Phase::MoveArm
            | Phase::MoveSetpoint
            | Phase::FollowArm => true,
            Phase::Idle
            | Phase::HomingRun { started: true }
            | Phase::HomingRelease
            | Phase::MoveRunning
            | Phase::Following
            | Phase::Stopping => false,
        }
    }

    fn is_following(self) -> bool {
        matches!(self, Phase::FollowArm | Phase::Following)
    }

    fn activity(self) -> Activity {
        match self {
            Phase::Idle => Activity::Idle,
            Phase::HomingArm | Phase::HomingRun { .. } | Phase::HomingRelease => Activity::Homing,
            Phase::MoveArm | Phase::MoveSetpoint | Phase::MoveRunning => Activity::Moving,
            // Under a setpoint the axis takes no move, also while the setpoint is zero.
            Phase::FollowArm | Phase::Following => Activity::Moving,
            Phase::Stopping => Activity::Stopping,
        }
    }
}

/// Motion control of one configured axis. Commands only queue a request; `step` carries it
/// out over the following cycles, one handshake step per cycle.
#[derive(Debug, Clone, Copy)]
struct Control {
    config: AxisConfig,
    /// Set at startup once the Quick Stop option, the position scale and the inputs read back
    /// as written; the log names one that did not. Without, nothing that moves the axis is
    /// taken: `stop` would not be known to brake while keeping the axis powered, every position
    /// would be off by an unknown factor, or homing would search for a switch the drive does not
    /// read.
    setup_verified: bool,
    /// `operational` is whether Operation Enabled has been reached since `enable`.
    power: PowerStage,
    /// A fault reset discards it, so the axis is homed again before it moves.
    homed: bool,
    /// The machine states that the reference holds while the power stage is off.
    keeps_reference: bool,
    homing_failed: bool,
    /// The highest acceleration the machine states for the axis, as the drive's value: the
    /// ramps of a followed speed, and of a Quick Stop during a homing run or before any motion.
    highest_ramp: u32,
    pending: Option<Request>,
    phase: Phase,
    /// The target and the speed of the move under way or last made.
    target: i32,
    velocity: u32,
    command_deadline: Deadline,
    enable_deadline: Deadline,
    /// How long the axis may go without slowing down while it is stopped.
    stop_deadline: Deadline,
    /// The lowest speed the axis had since the stop, either way round, in inc/64 s.
    slowest: u32,
    /// Periods left in which a homing error can still be the last run's: the drive clears it
    /// once it has seen the start of this one. 0 once the error was seen low.
    stale_homing_error: u32,
    /// How many that are at a homing's start.
    stale_homing_error_periods: u32,
    /// Why the last motion was given up, one of [`GIVEN_UP`]. Only a home recovers.
    given_up: Option<&'static str>,
    /// The ramps of the move or the followed setpoint under way or last made. A Quick Stop
    /// brakes on them.
    ramp: u32,
    /// A move braked by `hold`, for `resume` to make.
    held: Option<Move>,
    /// The setpoint the axis follows, or is about to.
    follow: Option<Setpoint>,
    /// The mode a Quick Stop is held in: that of a followed setpoint it brakes, so the mode
    /// does not change under a moving axis, and profile position otherwise.
    stop_mode: i8,
}

impl Control {
    fn new(config: AxisConfig, period: Duration) -> Control {
        Control {
            config,
            setup_verified: false,
            power: PowerStage::new(period),
            homed: false,
            keeps_reference: false,
            homing_failed: false,
            highest_ramp: MIN_ACCELERATION_VALUE,
            pending: None,
            phase: Phase::Idle,
            target: 0,
            velocity: 0,
            command_deadline: Deadline::of_a_command(period),
            enable_deadline: Deadline::of_an_enable(period),
            stop_deadline: Deadline::of_a_command(period),
            slowest: u32::MAX,
            stale_homing_error: 0,
            stale_homing_error_periods: periods(COMMAND_DEADLINE, period),
            given_up: None,
            ramp: MIN_ACCELERATION_VALUE,
            held: None,
            follow: None,
            stop_mode: PROFILE_POSITION,
        }
    }

    /// Takes the highest acceleration (increments/s²) the machine states for the axis, before
    /// the start.
    fn state_highest_acceleration(&mut self, acceleration: u32) {
        self.highest_ramp = acceleration_value(acceleration);
        self.ramp = self.highest_ramp;
    }

    fn motion(&self) -> Motion {
        let activity = match self.pending {
            Some(Request::Home) if self.phase == Phase::Idle => Activity::Homing,
            Some(Request::Move(_) | Request::Follow(_)) if self.phase == Phase::Idle => {
                Activity::Moving
            }
            _ => self.phase.activity(),
        };
        Motion {
            enabled: self.power.enabled,
            powered: self.power.operational,
            homed: self.homed,
            activity,
            homing_failed: self.homing_failed,
            held: self.held.is_some(),
            given_up: self.given_up.is_some(),
        }
    }

    /// Something is queued or in progress.
    fn is_running(&self) -> bool {
        self.pending.is_some() || self.phase != Phase::Idle
    }

    /// Abandon whatever is queued, in progress or held. An interrupted homing run leaves no
    /// reference.
    fn cancel(&mut self) {
        if self.phase.is_homing() {
            self.homed = false;
        }
        self.pending = None;
        self.held = None;
        self.follow = None;
        self.phase = Phase::Idle;
    }

    /// The power stage is off, requested or not; it comes back on only through `enable`. The
    /// reference goes with it unless the machine states that it holds.
    fn drop_enable(&mut self) {
        self.cancel();
        self.power.off();
        if !self.keeps_reference {
            self.homed = false;
        }
    }

    /// One command of the port: done, or refused with why. Every command has its own answer.
    fn apply(
        &mut self,
        status: Option<AxisStatus>,
        command: DriveCommand,
        rates: Option<MoveRates>,
    ) -> Result<(), Refused> {
        match command {
            DriveCommand::Enable => self.enable(status)?,
            DriveCommand::Disable => self.disable(),
            DriveCommand::Home => self.home(status)?,
            DriveCommand::MoveTo { position, .. } => {
                let moved = a_move(position, rates.ok_or(Reason::NoSuchCommand)?)?;
                self.move_to(status, moved)?
            }
            DriveCommand::Speed { speed } => {
                self.follow(status, Setpoint::Velocity(target_velocity(speed)?))?
            }
            DriveCommand::Torque { torque } => {
                let current = self.current(torque)?;
                self.follow(status, Setpoint::Current(current))?
            }
            DriveCommand::Stop => self.stop(),
            DriveCommand::Hold => self.hold(status)?,
            DriveCommand::Resume => self.resume(status)?,
            DriveCommand::ResetFault => self.reset_fault(status)?,
            DriveCommand::MoveBy { .. } => return Err(Reason::NoSuchCommand.into()),
        }
        Ok(())
    }

    /// The current that makes `torque`, in 0.1% of the motor's rated torque: that share of its
    /// rated current. An axis whose configuration does not state that does not have the command.
    fn current(&self, torque: i32) -> Result<i16, Reason> {
        let rated = self.config.rated_current.ok_or(Reason::NoSuchCommand)?;
        let current = i64::from(torque) * i64::from(rated) / 1000;
        if current.abs() > MAX_CURRENT_VALUE {
            return Err(Reason::OutOfRange);
        }
        Ok(current as i16)
    }

    /// Switch the power stage on. The drive is walked up to Operation Enabled over the next
    /// cycles; a faulted axis must be reset with `reset_fault` first.
    fn enable(&mut self, status: Option<AxisStatus>) -> Result<(), AxisRefusal> {
        self.power.enable(status.is_some_and(|status| status.is_faulted()))
    }

    /// Switch the power stage off at once, abandoning anything queued, running or held. The
    /// axis is not braked first.
    fn disable(&mut self) {
        self.drop_enable();
    }

    /// Find the axis's reference with its configured homing method. Like every motion it
    /// needs the power stage on.
    fn home(&mut self, status: Option<AxisStatus>) -> Result<(), AxisRefusal> {
        if !self.setup_verified {
            return Err(AxisRefusal::SetupUnverified);
        }
        if status.is_some_and(|status| status.is_faulted()) {
            return Err(AxisRefusal::Faulted);
        }
        if !self.power.enabled || !self.power.operational {
            return Err(AxisRefusal::NotEnabled);
        }
        if self.is_running() || self.held.is_some() {
            return Err(AxisRefusal::Busy);
        }
        self.given_up = None;
        self.pending = Some(Request::Home);
        Ok(())
    }

    /// Whether the axis takes motion from a reference: set up, fault-free, powered and homed.
    fn ready(&self, status: Option<AxisStatus>) -> Result<(), AxisRefusal> {
        if !self.setup_verified {
            return Err(AxisRefusal::SetupUnverified);
        }
        if status.is_some_and(|status| status.is_faulted()) || self.given_up.is_some() {
            return Err(AxisRefusal::Faulted);
        }
        if !self.power.enabled || !self.power.operational {
            return Err(AxisRefusal::NotEnabled);
        }
        if !self.homed {
            return Err(AxisRefusal::NotHomed);
        }
        Ok(())
    }

    /// A move from standstill, or one that replaces the move under way: to the same target at
    /// another speed, or to another target. The drive takes the replacement while it moves
    /// (Change Set Immediately). One given before the drive has taken the move before it is
    /// refused as busy; its giver can give it again in a later period.
    fn move_to(&mut self, status: Option<AxisStatus>, moved: Move) -> Result<(), AxisRefusal> {
        self.ready(status)?;
        if self.held.is_some() || self.pending.is_some() {
            return Err(AxisRefusal::Busy);
        }
        match self.phase {
            Phase::Idle => self.pending = Some(Request::Move(moved)),
            // The same steps as a move from standstill: the new target and speed a cycle
            // before the setpoint that acts on them.
            Phase::MoveRunning => {
                self.target = moved.position;
                self.velocity = moved.velocity;
                self.ramp = moved.ramp;
                self.phase = Phase::MoveArm;
                self.command_deadline.restart();
            }
            _ => return Err(AxisRefusal::Busy),
        }
        Ok(())
    }

    /// Follow a speed or a current from now on, or replace the one followed. Taken at standstill
    /// and while a setpoint is followed; a move must be stopped first. One of the other kind is
    /// sent once the drive shows its mode.
    fn follow(&mut self, status: Option<AxisStatus>, setpoint: Setpoint) -> Result<(), AxisRefusal> {
        self.ready(status)?;
        if self.held.is_some() {
            return Err(AxisRefusal::Busy);
        }
        let same_kind = |other: Setpoint| other.mode() == setpoint.mode();
        match (self.phase, self.pending) {
            (Phase::FollowArm | Phase::Following, _) => {
                if !self.follow.is_some_and(same_kind) {
                    self.phase = Phase::FollowArm;
                    self.command_deadline.restart();
                }
                self.follow = Some(setpoint);
            }
            (Phase::Idle, None | Some(Request::Follow(_))) => {
                self.pending = Some(Request::Follow(setpoint));
            }
            _ => return Err(AxisRefusal::Busy),
        }
        Ok(())
    }

    /// Ask for one fault reset at standstill. The axis loses its reference and anything queued or
    /// interrupted, and is never resumed: enable and home it before it moves again. Only a fault
    /// the drive itself reports qualifies.
    fn reset_fault(&mut self, status: Option<AxisStatus>) -> Result<(), AxisRefusal> {
        let faulted = status.is_some_and(|status| status.is_faulted());
        let velocity = status.map_or(0, |status| status.velocity);
        self.power.reset_fault(faulted, velocity)?;
        self.drop_enable();
        self.homed = false;
        Ok(())
    }

    /// Brake on the ramp of what is running and stay powered. Abandons a queued request and a
    /// held move; an interrupted homing run leaves the axis unhomed. With nothing running it
    /// does nothing.
    fn stop(&mut self) {
        let running = self.phase != Phase::Idle;
        // A stop under way goes on braking as it does.
        if self.phase != Phase::Stopping {
            self.slowest = u32::MAX;
            self.stop_mode = match self.follow {
                Some(setpoint) if self.phase.is_following() => setpoint.mode(),
                _ => PROFILE_POSITION,
            };
        }
        self.cancel();
        if running {
            self.phase = Phase::Stopping;
        }
    }

    /// Brake a move as `stop` does and keep it for `resume`. The drive's own Halt switches the
    /// power stage off (0x605D), so the hold is a Quick Stop and the resume a new setpoint.
    fn hold(&mut self, status: Option<AxisStatus>) -> Result<(), AxisRefusal> {
        if status.is_some_and(|status| status.is_faulted()) || self.given_up.is_some() {
            return Err(AxisRefusal::Faulted);
        }
        if self.held.is_some() {
            return Ok(());
        }
        let moved = match (self.pending, self.phase) {
            (Some(Request::Move(moved)), Phase::Idle) => moved,
            (None, Phase::MoveArm | Phase::MoveSetpoint | Phase::MoveRunning) => Move {
                position: self.target,
                velocity: self.velocity,
                ramp: self.ramp,
            },
            _ => return Err(AxisRefusal::NoMove),
        };
        self.stop();
        self.held = Some(moved);
        Ok(())
    }

    /// Make the held move, once the axis stands.
    fn resume(&mut self, status: Option<AxisStatus>) -> Result<(), AxisRefusal> {
        if status.is_some_and(|status| status.is_faulted()) || self.given_up.is_some() {
            return Err(AxisRefusal::Faulted);
        }
        let moved = self.held.ok_or(AxisRefusal::NotHeld)?;
        if self.is_running() {
            return Err(AxisRefusal::Busy);
        }
        self.held = None;
        self.pending = Some(Request::Move(moved));
        Ok(())
    }

    /// One cycle: what the drive reported in, what it is sent out.
    fn step(&mut self, status: AxisStatus) -> Command {
        let controlword = self.controlword(status);
        self.command(controlword)
    }

    /// One cycle in which the drive reported nothing: what it was `sent` last, except that a
    /// stop or a disable given since takes the place of what it ends.
    fn repeat(&self, sent: Command) -> Command {
        let controlword = match self.phase {
            // A Fault Reset under way goes on.
            _ if !self.power.to_be_on() => sent.controlword & FAULT_RESET,
            // Only what ran at Operation Enabled is stopped, so the drive takes a Quick Stop.
            Phase::Stopping => QUICK_STOP,
            _ => sent.controlword,
        };
        self.command(controlword)
    }

    /// What the drive is sent beside a controlword, by what the axis is doing.
    fn command(&self, controlword: u16) -> Command {
        let mode = match (self.phase, self.follow) {
            (phase, _) if phase.is_homing() => HOMING,
            (phase, Some(setpoint)) if phase.is_following() => setpoint.mode(),
            (Phase::Stopping, _) => self.stop_mode,
            _ => PROFILE_POSITION,
        };
        // Zero before the drive shows the setpoint's mode, and while a stop brakes.
        let (target_velocity, target_current) = match (self.phase, self.follow) {
            (Phase::Following, Some(Setpoint::Velocity(velocity))) => (velocity, 0),
            (Phase::Following, Some(Setpoint::Current(current))) => (0, current),
            _ => (0, 0),
        };
        Command {
            controlword,
            target: self.target,
            mode,
            velocity: self.velocity,
            ramp: self.ramp,
            target_velocity,
            target_current,
        }
    }

    /// The controlword of one cycle: the walk up to Operation Enabled, and there the step of
    /// what is queued or running.
    fn controlword(&mut self, status: AxisStatus) -> u16 {
        let state = status.state();
        let reset = self.power.send_reset(state);
        let powered = matches!(
            state,
            Some(DriveState::OperationEnabled | DriveState::QuickStopActive)
        );
        if status.is_faulted() {
            self.homed = false;
        }
        if self.power.observe(status.is_faulted(), powered) {
            self.drop_enable();
            // A fault stays latched until the application asks for a reset; a lost stage is
            // enabled again to continue.
            return if reset {
                FAULT_RESET
            } else {
                DISABLE_VOLTAGE
            };
        }
        self.power.operational |=
            self.power.to_be_on() && state == Some(DriveState::OperationEnabled);
        if self.enable_deadline.passed(self.power.coming_on()) {
            self.drop_enable();
            self.power.give_up_enable();
        }
        if self.command_deadline.passed(self.phase.waits_for_drive()) {
            return self.give_up(axis_condition::COMMAND_NOT_TAKEN);
        }
        self.watch_the_stop(status);
        if !self.power.to_be_on() {
            return DISABLE_VOLTAGE;
        }
        match state {
            Some(DriveState::OperationEnabled) => self.operate(status),
            Some(DriveState::QuickStopActive) => {
                // The drive brakes by itself, as it can at a limit switch: what ran is over.
                if self.phase != Phase::Stopping {
                    self.stop();
                }
                self.leave_quick_stop(status)
            }
            Some(state) => towards_operation(state).unwrap_or(DISABLE_VOLTAGE),
            None => DISABLE_VOLTAGE,
        }
    }

    /// A stop during which the axis does not slow down for as long as a step of a command may
    /// take is one the drive did not take. It is asked for all the same until the axis stands,
    /// is switched off or faults.
    fn watch_the_stop(&mut self, status: AxisStatus) {
        let speed = status.velocity.unsigned_abs();
        let slows_down = speed < self.slowest;
        self.slowest = self.slowest.min(speed);
        if self.stop_deadline.passed(self.phase == Phase::Stopping && !slows_down) {
            self.given_up = Some(axis_condition::COMMAND_NOT_TAKEN);
            self.held = None;
        }
    }

    /// Stop and take no motion until a home; `why` is one of [`GIVEN_UP`].
    fn give_up(&mut self, why: &'static str) -> u16 {
        self.stop();
        self.given_up = Some(why);
        QUICK_STOP
    }

    /// One cycle at Operation Enabled: start a queued request, or advance the one running.
    fn operate(&mut self, status: AxisStatus) -> u16 {
        // A request's first cycle only arms it: the mode, the target and the setpoint's ramps
        // reach the drive a cycle before the start edge or the setpoint that acts on them.
        if self.phase == Phase::Idle {
            match self.pending.take() {
                Some(Request::Home) => {
                    self.homing_failed = false;
                    self.ramp = self.highest_ramp;
                    self.phase = Phase::HomingArm;
                    return ENABLE_OPERATION;
                }
                Some(Request::Move(moved)) => {
                    self.target = moved.position;
                    self.velocity = moved.velocity;
                    self.ramp = moved.ramp;
                    self.phase = Phase::MoveArm;
                    return ENABLE_OPERATION;
                }
                Some(Request::Follow(setpoint)) => {
                    self.follow = Some(setpoint);
                    self.ramp = self.highest_ramp;
                    self.phase = Phase::FollowArm;
                    return ENABLE_OPERATION;
                }
                None => {}
            }
        }
        let statusword = status.statusword;
        let acknowledged = statusword & ACKNOWLEDGE != 0;
        let reached = statusword & TARGET_REACHED != 0;
        let homing_error = statusword & HOMING_ERROR != 0;
        self.stale_homing_error = match (self.phase, homing_error) {
            (Phase::HomingArm, true) => self.stale_homing_error_periods,
            (_, true) => self.stale_homing_error.saturating_sub(1),
            (_, false) => 0,
        };
        let (phase, controlword) = match self.phase {
            Phase::Idle => (Phase::Idle, ENABLE_OPERATION),
            Phase::HomingArm if status.mode == HOMING => (
                Phase::HomingRun { started: false },
                ENABLE_OPERATION | START,
            ),
            Phase::HomingArm => (Phase::HomingArm, ENABLE_OPERATION),
            Phase::HomingRun { .. } if homing_error && self.stale_homing_error == 0 => {
                self.homing_failed = true;
                self.homed = false;
                (Phase::HomingRelease, ENABLE_OPERATION)
            }
            Phase::HomingRun { started } => {
                let started = started || !acknowledged;
                if started && acknowledged && reached {
                    self.homed = true;
                    (Phase::HomingRelease, ENABLE_OPERATION)
                } else {
                    (Phase::HomingRun { started }, ENABLE_OPERATION | START)
                }
            }
            Phase::HomingRelease => (Phase::Idle, ENABLE_OPERATION),
            Phase::MoveArm if status.mode == PROFILE_POSITION && !acknowledged => (
                Phase::MoveSetpoint,
                ENABLE_OPERATION | START | CHANGE_IMMEDIATELY,
            ),
            Phase::MoveArm => (Phase::MoveArm, ENABLE_OPERATION),
            Phase::MoveSetpoint if acknowledged => (Phase::MoveRunning, ENABLE_OPERATION),
            Phase::MoveSetpoint => (
                Phase::MoveSetpoint,
                ENABLE_OPERATION | START | CHANGE_IMMEDIATELY,
            ),
            // Target Reached is cleared when the drive takes a new setpoint, which it has
            // acknowledged by now, so it cannot be left over from the previous move.
            Phase::MoveRunning if reached => (Phase::Idle, ENABLE_OPERATION),
            Phase::MoveRunning => (Phase::MoveRunning, ENABLE_OPERATION),
            // At Enable Operation the drive acts on the setpoint of the mode it shows.
            Phase::FollowArm if self.follow.is_some_and(|to| status.mode == to.mode()) => {
                (Phase::Following, ENABLE_OPERATION)
            }
            Phase::FollowArm => (Phase::FollowArm, ENABLE_OPERATION),
            Phase::Following => (Phase::Following, ENABLE_OPERATION),
            Phase::Stopping => (Phase::Stopping, QUICK_STOP),
        };
        self.phase = phase;
        controlword
    }

    /// Hold Quick Stop until the axis stands still, then return to Operation Enabled, which
    /// option 5 allows without switching the power stage off.
    fn leave_quick_stop(&mut self, status: AxisStatus) -> u16 {
        if self.phase == Phase::Stopping && status.velocity != 0 {
            return QUICK_STOP;
        }
        self.phase = Phase::Idle;
        ENABLE_OPERATION
    }
}

/// An axis's reading from what it reported and what its motion control is doing.
fn reading(status: AxisStatus, motion: Motion) -> AxisReading {
    let faulted = status.is_faulted();
    let busy = match motion.activity {
        Activity::Homing => Some(AxisState::Homing),
        Activity::Moving | Activity::Stopping => Some(AxisState::Moving),
        Activity::Idle => None,
    };
    AxisReading {
        // Given up, the axis reads Moving until it stands, also where the drive does not show
        // the stop.
        state: derive_state(
            faulted || (motion.given_up && (busy.is_none() || status.velocity == 0)),
            busy,
            motion.powered,
            motion.homed,
        ),
        position: status.position,
        speed: increments_per_second(status.velocity),
        target: None,
        torque: None,
        held: motion.held,
        fault_code: (faulted && status.error_code != 0).then_some(u32::from(status.error_code)),
        safe_torque_off: None,
        referenced: motion.homed,
    }
}

/// The conditions of an axis with a signal, declared on its target.
#[derive(Debug, Clone, Copy)]
struct Conditions {
    drive_fault: Local,
    homing_failed: Local,
    power_lost: Local,
    /// The first of [`GIVEN_UP`].
    first_given_up: Local,
}

/// What the driver keeps of an axis's signal: its target, the conditions declared on it, and
/// what its table states of the axis.
#[derive(Debug, Clone, Copy)]
struct Wired {
    target: Local,
    conditions: Conditions,
    end_stop: Option<EndStopCurrent>,
}

/// One axis: what it reported, its motion control if it has a signal, and its target.
#[derive(Debug, Clone)]
struct Axis {
    /// `None` until the axis's process data has been read at least once, and while the image
    /// is too short to hold it.
    status: Option<AxisStatus>,
    /// `None` for an axis without a signal, which is never powered.
    control: Option<Control>,
    target: Option<Local>,
    /// `None` for an axis without a signal.
    conditions: Option<Conditions>,
    /// The drive fault of an axis without a signal, declared on the module under the axis's
    /// number.
    unwired_fault: Option<Local>,
    /// The travel limits in increments, as the cycle states them before the start. They become
    /// the drive's own software limits (0x607D) as a backstop. `None` for an axis without
    /// travel limits.
    travel: Option<(i32, i32)>,
    /// From the axis's signal: when a homing method that drives into an end stop counts it as
    /// found.
    end_stop: Option<EndStopCurrent>,
    /// How the axis finds its reference, once the machine's homing is taken. `None` for an
    /// axis without a signal.
    reference: Option<Reference>,
    /// What the next exchange carries.
    command: Command,
}

#[derive(Clone)]
struct Ecomodul {
    axes: [Axis; AXES],
    /// Process data bytes `(inputs, outputs)` the ring granted. The driver works with any
    /// size: an axis whose slice the inputs don't hold is unread, one whose slice the outputs
    /// don't hold is not commanded.
    image: (usize, usize),
    /// Inputs were decoded at least once: before that the image stays zero.
    seen: bool,
    /// Inputs were decoded since the last encode. Without, the outputs repeat but for a stop or
    /// a disable: the motion control steps only on what the drive reported.
    decoded: bool,
}

impl Ecomodul {
    fn new(period: Duration, axes: [(Option<AxisConfig>, Option<Wired>, Option<Local>); AXES]) -> Ecomodul {
        Ecomodul {
            axes: axes.map(|(config, wired, unwired_fault)| Axis {
                status: None,
                control: config.map(|config| Control::new(config, period)),
                target: wired.map(|wired| wired.target),
                conditions: wired.map(|wired| wired.conditions),
                unwired_fault,
                end_stop: wired.and_then(|wired| wired.end_stop),
                travel: None,
                reference: None,
                command: Command::UNPOWERED,
            }),
            image: (AXES * TX_BYTES, AXES * RX_BYTES),
            seen: false,
            decoded: false,
        }
    }

    /// Mapping, assignment and the configured axes' parameters, in PRE-OP.
    fn init(&mut self, bus: &mut dyn Startup) -> Result<(), String> {
        // The ring name does not tell the 2-, 4- and 8-axis variants apart (see the profile),
        // and the mapping below is laid out for exactly AXES axes, so the count is confirmed
        // before anything is written.
        let axes: u8 = read(bus, 0x3000, 0)
            .map_err(|error| format!("reading the axis count 0x3000:00: {error}"))?;
        if usize::from(axes) != AXES {
            return Err(format!(
                "this ECOMODUL has {axes} axes (0x3000:00); the driver maps {AXES}"
            ));
        }

        // The bench unit shipped with both mappings empty (0x1600:00 = 0x1A00:00 = 0), and
        // the manual gives them no default, so every entry is written here.
        for axis in 0..AXES {
            let pdo_offset = axis as u16 * AXIS_PDO_OFFSET;
            write_mapping(bus, 0x1600 + pdo_offset, &RX_ENTRIES, axis)?;
            write_mapping(bus, 0x1A00 + pdo_offset, &TX_ENTRIES, axis)?;
        }
        // The bench unit listed 0x1600/0x1610 and 0x1A00/0x1A10 already, but with a count of
        // 8 over two existing subindices, so the count is rewritten rather than trusted.
        write_assignment(bus, 0x1C12, 0x1600)?;
        write_assignment(bus, 0x1C13, 0x1A00)?;
        bus.log(Level::Info, format_args!(
            "ECOMODUL: mapped {AXES} axes, {} B out and {} B in",
            AXES * RX_BYTES,
            AXES * TX_BYTES
        ));

        let configs = self
            .axes
            .each_ref()
            .map(|axis| axis.control.map(|control| control.config));
        if configs.iter().all(Option::is_none) {
            return Ok(());
        }
        // The homing current (0x2699) and the input functions and polarity (0x2169, 0x2170)
        // lie outside the 0x6000 range, so they have no per-axis copy: the axis switch
        // (0x3001) selects which axis they address, by the axis's node ID from 0x3000 (manual
        // 5.2.31.2).
        let mut nodes = [0_u8; AXES];
        for (axis, node) in nodes.iter_mut().enumerate() {
            let subindex = axis as u8 + 1;
            let id: u16 = read(bus, 0x3000, subindex).map_err(|error| {
                format!("reading axis {subindex}'s node ID 0x3000:{subindex:02X}: {error}")
            })?;
            *node = id as u8;
        }
        let mut verified = [false; AXES];
        for (axis, config) in configs.iter().enumerate() {
            let Some(config) = config else { continue };
            let stated = &self.axes[axis];
            // The switch redirects the first axis's 0x6000 range too, and may stand on any axis:
            // the per-axis copies are addressed with it on the first.
            write(bus, 0x3001, 0, nodes[0])?;
            verified[axis] = configure_axis(bus, axis, config, stated.travel, stated.reference)?;
            write(bus, 0x3001, 0, nodes[axis])?;
            if let Some(end_stop) = stated.end_stop {
                write(bus, 0x2699, 1, end_stop.current)?;
                write(bus, 0x2699, 2, end_stop.time_ms)?;
            }
            write_inputs(bus, axis, &config.inputs);
        }
        // Read back only once every axis is written: should the module keep one input
        // assignment for all axes rather than one each, a later axis's write shows here as
        // an earlier axis's mismatch, rather than the earlier axis homing on the wrong input.
        for (axis, config) in configs.iter().enumerate() {
            let Some(config) = config else { continue };
            write(bus, 0x3001, 0, nodes[axis])?;
            verified[axis] &= inputs_verified(bus, axis, &config.inputs);
        }
        write(bus, 0x3001, 0, nodes[0])?;
        for (axis, verified) in self.axes.iter_mut().zip(verified) {
            if let Some(control) = axis.control.as_mut() {
                control.setup_verified = verified;
            }
        }
        Ok(())
    }

    /// The reading of axis `number` from its last status, if it has a target and has reported.
    fn publish(&self, number: usize, io: &mut DeviceIo) {
        let axis = &self.axes[number];
        if let (Some(target), Some(status), Some(control)) = (axis.target, axis.status, axis.control)
        {
            io.set_axis(target, reading(status, control.motion()));
        }
    }
}

/// An SDO value as the drive takes it: little-endian, of its object's width.
trait Wire: Copy + std::fmt::Debug {
    fn bytes(self) -> Vec<u8>;
    fn from_bytes(bytes: &[u8]) -> Option<Self>;
}

macro_rules! wire {
    ($($type:ty),*) => {$(
        impl Wire for $type {
            fn bytes(self) -> Vec<u8> {
                self.to_le_bytes().to_vec()
            }
            fn from_bytes(bytes: &[u8]) -> Option<Self> {
                Some(<$type>::from_le_bytes(bytes.try_into().ok()?))
            }
        }
    )*};
}

wire!(u8, i8, u16, i16, u32, i32);

fn write<T: Wire>(bus: &mut dyn Startup, index: u16, subindex: u8, value: T) -> Result<(), String> {
    bus.sdo_write(index, subindex, &value.bytes())
        .map_err(|error| format!("writing {index:#06X}:{subindex:02X} = {value:?}: {error}"))
}

fn read<T: Wire>(bus: &mut dyn Startup, index: u16, subindex: u8) -> Result<T, String> {
    let bytes = bus
        .sdo_read(index, subindex)
        .map_err(|error| error.to_string())?;
    T::from_bytes(&bytes).ok_or_else(|| {
        format!(
            "{} bytes where a {} was expected",
            bytes.len(),
            std::any::type_name::<T>()
        )
    })
}

/// Map `entries` into the PDO at `pdo` for `axis`. The count goes to 0 first, because a
/// mapping object takes entry writes only while it declares none.
fn write_mapping(
    bus: &mut dyn Startup,
    pdo: u16,
    entries: &[MappingEntry],
    axis: usize,
) -> Result<(), String> {
    write(bus, pdo, 0, 0_u8)?;
    for (subindex, entry) in (1_u8..).zip(entries) {
        write(bus, pdo, subindex, mapping_value(*entry, axis))?;
    }
    write(bus, pdo, 0, entries.len() as u8)
}

/// Assign one PDO per axis, starting at `first_pdo`, to the sync manager whose assignment
/// object is `assign`.
fn write_assignment(bus: &mut dyn Startup, assign: u16, first_pdo: u16) -> Result<(), String> {
    write(bus, assign, 0, 0_u8)?;
    for axis in 0..AXES {
        let pdo = first_pdo + axis as u16 * AXIS_PDO_OFFSET;
        write(bus, assign, axis as u8 + 1, pdo)?;
    }
    write(bus, assign, 0, AXES as u8)
}

/// Write `config`'s 0x6000-range objects into `axis`'s copy of them, and set and verify the
/// position scale and the Quick Stop option `stop` relies on. Returns whether both are
/// verified, or the first of the other writes the drive refused.
fn configure_axis(
    bus: &mut dyn Startup,
    axis: usize,
    config: &AxisConfig,
    travel: Option<(i32, i32)>,
    reference: Option<Reference>,
) -> Result<bool, String> {
    let offset = axis as u16 * AXIS_OBJECT_OFFSET;
    // First, because every position and speed below is in the increments it defines.
    let scale_verified = set_scale(bus, axis, config.increments_per_revolution);
    // An axis without a travel gets both at 0, with which the drive uses none (manual 5.12.7):
    // limits left in the drive are another machine's.
    let (min, max) = travel.unwrap_or((0, 0));
    write(bus, 0x607D + offset, 1, min)?;
    write(bus, 0x607D + offset, 2, max)?;
    if let Some(homing) = reference {
        write(bus, 0x6098 + offset, 0, homing.method)?;
        write(bus, 0x6099 + offset, 1, velocity_value(homing.switch_speed))?;
        if let Some(zero_speed) = homing.zero_speed {
            write(bus, 0x6099 + offset, 2, velocity_value(zero_speed))?;
        }
        write(bus, 0x609A + offset, 0, acceleration_value(homing.acceleration))?;
    }

    // Tolerated rather than failing the start, as for the iX7NH's Halt option: the axis stays
    // readable, and `home` and `move_to` refuse until this is verified.
    let written = bus.sdo_write(0x605A + offset, 0, &QUICK_STOP_STAYS_ENABLED.to_le_bytes());
    let readback = read::<i16>(bus, 0x605A + offset, 0);
    let stop_verified = written.is_ok() && readback == Ok(QUICK_STOP_STAYS_ENABLED);
    if !stop_verified {
        bus.log(Level::Error, format_args!(
            "ECOMODUL axis {} motion blocked: Quick Stop option 0x605A write={written:?}, \
             readback={readback:?}; expected {QUICK_STOP_STAYS_ENABLED}",
            axis + 1
        ));
    }
    Ok(scale_verified && stop_verified)
}

/// Set `axis`'s position scale (0x608F) to `increments_per_revolution` and verify it.
/// Subindex 2 (motor revolutions) is not checked: the manual (§5.11.8) gives subindex 1 on the
/// ECOMODUL as increments per one revolution, and the bench confirmed it on an axis whose
/// subindex 2 reads 2. Tolerated like the Quick Stop option rather than failing the start.
fn set_scale(bus: &mut dyn Startup, axis: usize, increments_per_revolution: u32) -> bool {
    let index = 0x608F + axis as u16 * AXIS_OBJECT_OFFSET;
    let written = bus.sdo_write(index, 1, &increments_per_revolution.to_le_bytes());
    let increments = read::<u32>(bus, index, 1);
    let verified = written.is_ok() && increments == Ok(increments_per_revolution);
    if !verified {
        bus.log(Level::Error, format_args!(
            "ECOMODUL axis {} motion blocked: position scale 0x{index:04X} write={written:?}, \
             increments={increments:?}; expected {increments_per_revolution} increments per \
             revolution",
            axis + 1
        ));
    }
    verified
}

/// Write `inputs` to the input functions (0x2169:01) and polarity (0x2170:01) of the axis the
/// axis switch selects. A refusal is logged and left to `inputs_verified` to block motion,
/// like the position scale, so the axis stays readable.
fn write_inputs(bus: &mut dyn Startup, axis: usize, inputs: &InputSwitches) {
    for (index, value) in [(0x2169, inputs.functions()), (0x2170, inputs.polarity())] {
        if let Err(error) = bus.sdo_write(index, 1, &value.to_le_bytes()) {
            bus.log(Level::Error, format_args!(
                "ECOMODUL axis {}: writing 0x{index:04X}:01 = {value:#010x} failed: {error:?}",
                axis + 1
            ));
        }
    }
}

/// Whether the axis the axis switch selects reads back `inputs`' functions and polarity.
fn inputs_verified(bus: &mut dyn Startup, axis: usize, inputs: &InputSwitches) -> bool {
    let functions = read::<u32>(bus, 0x2169, 1);
    let polarity = read::<u32>(bus, 0x2170, 1);
    let verified = functions == Ok(inputs.functions()) && polarity == Ok(inputs.polarity());
    if !verified {
        bus.log(Level::Error, format_args!(
            "ECOMODUL axis {} motion blocked: input functions 0x2169:01={functions:?}, \
             polarity 0x2170:01={polarity:?}; expected {:#010x} and {:#010x}",
            axis + 1,
            inputs.functions(),
            inputs.polarity()
        ));
    }
    verified
}

/// Refuses a highest speed of the machine for an axis, in increments/s, that the drive's
/// objects do not take.
fn speed_the_drive_takes(limits: &[(Quantity, Limits)]) -> Result<(), String> {
    let speed = limits::highest(limits, Quantity::Speed, "speed")?;
    match speed.filter(|speed| *speed > MAX_VELOCITY_VALUE / 64) {
        Some(speed) => Err(format!(
            "the highest speed {speed} inc/s is above the drive's {}",
            MAX_VELOCITY_VALUE / 64
        )),
        None => Ok(()),
    }
}

/// What an axis can be used for, a torque last: it is made as a share of the motor's rated
/// current, so only an axis with that stated has it.
static FEATURES: [AxisFeature; 3] = [
    AxisFeature::Positioning,
    AxisFeature::Speed,
    AxisFeature::Torque,
];

impl Device for Ecomodul {
    fn configure(&mut self, target: Local, setup: &TargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        if let Some(axis) = self.axes.iter_mut().find(|axis| axis.target == Some(target)) {
            // The module has a window of its own (0x6067), which the driver leaves as it is.
            if setup.position_window.is_some() {
                return Err("a position window is stated, which this driver does not give the module".into());
            }
            axis.travel = limits::travel(setup.limits, "inc")?;
            speed_the_drive_takes(setup.limits)?;
            let acceleration = limits::highest_acceleration(setup.limits)?;
            if let Some(control) = axis.control.as_mut() {
                axis.reference = Some(Reference::of(setup.homing, &control.config, axis.end_stop)?);
                control.state_highest_acceleration(acceleration);
                control.keeps_reference = setup.keeps_reference;
                capabilities.features = match control.config.rated_current {
                    Some(_) => &FEATURES,
                    None => &FEATURES[..FEATURES.len() - 1],
                };
            }
            capabilities.keeps_reference = true;
        }
        Ok(capabilities)
    }

    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::PreOp => self.init(bus),
            // Any granted size is taken; see `image`.
            Moment::BeforeSafeOp => {
                self.image = bus.image_sizes();
                Ok(())
            }
            Moment::Op => {
                // The image the module actually granted; a short one leaves an axis unread
                // rather than panicking, so say so where it can be seen.
                bus.log(Level::Info, format_args!(
                    "ECOMODUL in OP: {} B out, {} B in",
                    self.image.1, self.image.0
                ));
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        for number in 0..AXES {
            let axis = &mut self.axes[number];
            let status = inputs.get(number * TX_BYTES..).and_then(decode_axis);
            axis.status = status;
            if let (Some(conditions), Some(control)) = (axis.conditions, axis.control) {
                // An axis without process data keeps its last level: unknown is not
                // fault-free.
                if let Some(status) = status {
                    state(io, conditions.drive_fault, status.is_faulted());
                }
                // What the motion control's last step left.
                state(io, conditions.homing_failed, control.homing_failed);
                state(io, conditions.power_lost, control.power.power_lost);
                state_given_up(
                    io,
                    conditions.first_given_up,
                    control.given_up,
                    control.power.command_not_taken(),
                );
            }
            if let (Some(fault), Some(status)) = (axis.unwired_fault, status) {
                state(io, fault, status.is_faulted());
            }
            self.publish(number, io);
        }
        self.seen = true;
        self.decoded = true;
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let number = self
            .axes
            .iter()
            .position(|axis| axis.target == Some(target))
            .expect("the cycle applies only to declared targets");
        let axis = &mut self.axes[number];
        let status = axis.status;
        let control = axis
            .control
            .as_mut()
            .expect("an axis with a target has motion control");
        control.apply(status, drive_command(value)?, io.move_rates())?;
        // A queued request shows before the cycle takes it.
        self.publish(number, io);
        Ok(())
    }

    fn accepts_without_exchange(&self, _target: Local, value: &Value) -> bool {
        accepts_without_exchange(value)
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        if !self.seen {
            return;
        }
        let stepping = std::mem::take(&mut self.decoded);
        for (number, axis) in self.axes.iter_mut().enumerate() {
            axis.command = match (axis.control.as_mut(), axis.status) {
                (Some(control), Some(status)) if stepping => control.step(status),
                (Some(control), Some(_)) => control.repeat(axis.command),
                _ => Command::UNPOWERED,
            };
            if let Some(image) = outputs.get_mut(number * RX_BYTES..) {
                axis.command.encode(image);
            }
        }
    }
}

/// The model `ECOMODUL`.
#[derive(Debug, Clone, Copy)]
pub struct EcomodulFactory;

/// The module's configuration: one [`AxisChannel`] per axis that has a signal, under the
/// axis's number. In a machine file a `[device.axis.<n>]` table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct EcomodulConfig {
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub axis: BTreeMap<String, AxisChannel>,
}

/// What wires a signal to the module: which axis it is, and what its table states of that
/// axis beside what every axis's does: what is wired to the axis, and its motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct AxisWiring {
    pub axis: usize,
    /// When a homing method that drives into an end stop counts it as found. Required by those
    /// methods, refused by the others.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub end_stop: Option<EndStopCurrent>,
    /// The axis's switches, by the module's inputs they are wired to.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub inputs: InputSwitches,
    /// The motor's rated current, in the drive's current scale (1..=16383, see 0x6078 in the
    /// manual): the current that makes its rated torque. The drive takes a current to follow,
    /// not a torque, and has no object for the motor's rated current, so an axis follows a
    /// torque only where this is stated.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub rated_current: Option<u16>,
}

impl Factory for EcomodulFactory {
    type Config = EcomodulConfig;
    type Wiring = AxisWiring;

    fn models(&self) -> Vec<&'static str> {
        vec!["ECOMODUL"]
    }

    fn is(&self, _model: &str, found: &Identity) -> bool {
        found.name == BUS_NAME
    }

    fn bind(
        &self,
        _model: &str,
        table: EcomodulConfig,
        binder: &mut Binder<AxisWiring>,
    ) -> Result<Box<dyn Device>, String> {
        let mut channels: [Option<AxisChannel>; AXES] = [None; AXES];
        for (key, channel) in table.axis {
            let number = key
                .parse::<usize>()
                .ok()
                .filter(|number| (1..=AXES).contains(number))
                .ok_or_else(|| format!("axis.{key}: the ECOMODUL has axes 1..={AXES}"))?;
            channels[number - 1] = Some(channel);
        }
        let mut configs: [Option<AxisConfig>; AXES] = [None; AXES];
        let mut wired: [Option<Wired>; AXES] = [None; AXES];
        for entry in binder.entries() {
            let AxisWiring { axis: number, end_stop, inputs, rated_current } = *entry.wiring();
            if !(1..=AXES).contains(&number) {
                return Err(entry.error(format_args!(
                    "axis {number} is not one of the ECOMODUL's axes 1..={AXES}"
                )));
            }
            if wired[number - 1].is_some() {
                return Err(entry.error(format_args!("axis {number} already has a signal")));
            }
            let Some(channel) = channels[number - 1] else {
                return Err(entry.error(format_args!(
                    "axis {number} has no configuration"
                )));
            };
            let config = AxisConfig {
                increments_per_revolution: channel.increments_per_revolution,
                inputs,
                rated_current,
            };
            config.validate().map_err(|problem| entry.error(problem))?;
            configs[number - 1] = Some(config);
            if let Some(end_stop) = end_stop {
                end_stop.validate().map_err(|problem| entry.error(problem))?;
            }
            // Below an acceleration of 16 the drive's value would be 0, which it does not take.
            let target = declare_axis(binder, entry, 16, &faults::ERRORS)?;
            binder.unit(target, "inc");
            let conditions = Conditions {
                drive_fault: binder.condition_of(target, axis_condition::DRIVE_FAULT),
                homing_failed: binder.condition_of(target, axis_condition::HOMING_FAILED),
                power_lost: binder.condition_of(target, axis_condition::POWER_LOST),
                first_given_up: GIVEN_UP.map(|code| binder.condition_of(target, code))[0],
            };
            wired[number - 1] = Some(Wired { target, conditions, end_stop });
        }
        for number in 1..=AXES {
            if channels[number - 1].is_some() && wired[number - 1].is_none() {
                return Err(format!(
                    "axis {number} has a configuration but no signal"
                ));
            }
        }
        let unwired: [Option<Local>; AXES] = std::array::from_fn(|axis| {
            wired[axis]
                .is_none()
                .then(|| binder.condition(&format!("axis_{}.{}", axis + 1, axis_condition::DRIVE_FAULT)))
        });
        Ok(Box::new(Ecomodul::new(binder.period(), std::array::from_fn(|axis| {
            (configs[axis], wired[axis], unwired[axis])
        }))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cia402::{SHUTDOWN, SWITCH_ON};
    use ethercat_realtime::SwitchReference;

    const PERIOD: Duration = Duration::from_millis(10);

    /// An axis's table, its signal's end stop current and the homing its machine states, checked
    /// as the start checks them.
    #[derive(Debug, Clone, Copy)]
    struct Stated {
        table: AxisConfig,
        end_stop: Option<EndStopCurrent>,
        homing: Homing,
    }

    impl Stated {
        fn validate(&self) -> Result<(), String> {
            self.table.validate()?;
            self.end_stop.map_or(Ok(()), |end_stop| end_stop.validate())?;
            Reference::of(Some(self.homing), &self.table, self.end_stop).map(drop)
        }
    }

    #[test]
    fn a_homing_method_the_drive_lacks_has_no_number() {
        for lacked in [HomingMethod::DriveSpecific(31), HomingMethod::DriveSpecific(-19)] {
            assert!(homing_number(lacked).is_err(), "{lacked:?}");
        }
    }

    const ON_THE_NEGATIVE_LIMIT_SWITCH: HomingMethod = HomingMethod::LimitSwitch {
        at: Side::Negative,
        at_index_pulse: false,
    };

    fn stated() -> Stated {
        Stated {
            table: config(),
            end_stop: Some(EndStopCurrent {
                current: 2000,
                time_ms: 100,
            }),
            homing: Homing::new(
                HomingMethod::Stop {
                    at: Side::Negative,
                    at_index_pulse: false,
                },
                4000,
            )
            .acceleration(80_000),
        }
    }

    fn config() -> AxisConfig {
        AxisConfig {
            increments_per_revolution: 8000,
            inputs: InputSwitches::default(),
            rated_current: None,
        }
    }

    // -- input switches --

    const fn switch(input: u8, normally_closed: bool) -> Option<InputSwitch> {
        Some(InputSwitch {
            input,
            normally_closed,
        })
    }

    /// Every switch wired, so a homing method is never refused for a missing one.
    const EVERY_SWITCH: InputSwitches = InputSwitches {
        positive_limit: switch(1, false),
        negative_limit: switch(2, false),
        reference: switch(3, false),
    };

    /// Homing on the positive limit switch, wired to `input`.
    fn homing_on_positive_limit(input: u8) -> Stated {
        with_inputs(
            Stated {
                table: config(),
                end_stop: None,
                homing: Homing::new(
                    HomingMethod::LimitSwitch {
                        at: Side::Positive,
                        at_index_pulse: false,
                    },
                    stated().homing.switch_speed,
                )
                .zero_speed(800)
                .acceleration(stated().homing.acceleration.unwrap()),
            },
            InputSwitches {
                positive_limit: switch(input, false),
                ..InputSwitches::default()
            },
        )
    }

    fn with_inputs(mut stated: Stated, inputs: InputSwitches) -> Stated {
        stated.table.inputs = inputs;
        stated
    }

    #[test]
    fn each_switch_puts_its_function_in_its_inputs_nibble() {
        let inputs = InputSwitches {
            positive_limit: switch(1, false),
            negative_limit: switch(2, false),
            reference: switch(8, false),
        };
        assert_eq!(inputs.functions(), 0x5000_0043);
        // The bench's axis 2: its positive limit switch on the module's input 3.
        let axis_2 = InputSwitches {
            positive_limit: switch(3, false),
            ..InputSwitches::default()
        };
        assert_eq!(axis_2.functions(), 0x0000_0300);
    }

    #[test]
    fn only_normally_closed_switches_set_their_polarity_bit() {
        let inputs = InputSwitches {
            positive_limit: switch(1, false),
            negative_limit: switch(2, true),
            reference: switch(5, true),
        };
        assert_eq!(inputs.polarity(), 0b1_0010);
    }

    #[test]
    fn inputs_nobody_names_get_no_function() {
        assert_eq!(InputSwitches::default().functions(), 0);
        assert_eq!(InputSwitches::default().polarity(), 0);
    }

    #[test]
    fn homing_on_a_limit_switch_needs_that_switch() {
        assert!(homing_on_positive_limit(1).validate().is_ok());
        let unwired = with_inputs(homing_on_positive_limit(1), InputSwitches::default());
        let error = unwired.validate().unwrap_err();
        assert!(error.contains("positive_limit"), "{error}");
    }

    #[test]
    fn homing_on_the_reference_switch_needs_it_and_not_a_limit_switch() {
        let mut on_reference = homing_on_positive_limit(1);
        on_reference.homing.method = HomingMethod::HomeSwitchToEnd {
            on_side: Side::Positive,
            reference: SwitchReference::Passing(Side::Negative),
        };
        let error = on_reference.validate().unwrap_err();
        assert!(error.contains("reference"), "{error}");
        let wired = with_inputs(
            on_reference,
            InputSwitches {
                reference: switch(2, false),
                ..InputSwitches::default()
            },
        );
        assert!(wired.validate().is_ok());
    }

    #[test]
    fn an_input_the_drive_does_not_have_is_refused() {
        for input in [0, INPUTS + 1] {
            let error = homing_on_positive_limit(input).validate().unwrap_err();
            assert!(error.contains("input"), "input {input}: {error}");
        }
    }

    #[test]
    fn two_switches_on_one_input_are_refused() {
        let shared = with_inputs(
            homing_on_positive_limit(1),
            InputSwitches {
                positive_limit: switch(1, false),
                reference: switch(1, false),
                ..InputSwitches::default()
            },
        );
        let error = shared.validate().unwrap_err();
        assert!(
            error.contains("positive_limit") && error.contains("reference"),
            "{error}"
        );
    }

    // -- configuration --

    #[test]
    fn speeds_and_accelerations_convert_to_the_drives_units() {
        // Manual 0x6081: at 8000 inc/rev, 1000 rpm (133 333 inc/s) is about 8 533 333.
        assert_eq!(velocity_value(133_333), 8_533_312);
        // Manual 0x6083: 80 000 is about 1000 rad/s² at 8000 inc/rev, i.e. 1 273 239 inc/s².
        assert_eq!(acceleration_value(1_280_000), 80_000);
    }

    #[test]
    fn a_configuration_the_drive_cannot_take_is_refused() {
        let cases: [(&str, fn(&mut Stated)); 9] = [
            ("scale", |c| c.table.increments_per_revolution = 0),
            ("scale", |c| {
                c.table.increments_per_revolution = i32::MAX as u32 + 1
            }),
            ("acceleration left out", |c| c.homing.acceleration = None),
            ("method", |c| c.homing.method = HomingMethod::DriveSpecific(31)),
            ("end stop current", |c| {
                c.end_stop.as_mut().unwrap().current = 16384
            }),
            ("end stop time", |c| {
                c.end_stop.as_mut().unwrap().time_ms = 1024
            }),
            ("zero_speed set for an end stop method", |c| {
                c.homing.zero_speed = Some(1000)
            }),
            ("zero_speed missing for a switch method", |c| {
                c.homing.method = ON_THE_NEGATIVE_LIMIT_SWITCH;
                c.end_stop = None
            }),
            ("zero_speed", |c| {
                c.homing.method = ON_THE_NEGATIVE_LIMIT_SWITCH;
                c.end_stop = None;
                c.homing.zero_speed = Some(0)
            }),
        ];
        for (what, break_it) in cases {
            let mut broken = stated();
            break_it(&mut broken);
            assert!(broken.validate().is_err(), "a bad {what} was accepted");
        }
        assert!(stated().validate().is_ok());
    }

    #[test]
    fn only_homing_methods_that_search_the_reference_point_take_a_zero_speed() {
        let with_zero_speed = |method| {
            let mut stated = with_inputs(stated(), EVERY_SWITCH);
            stated.homing.method = homing_method(method);
            stated.homing.zero_speed = Some(1000);
            if !cia402::drives_into_a_stop(homing_method(method)) {
                stated.end_stop = None;
            }
            stated.validate().is_ok()
        };
        for method in [1, 17, 32, -1] {
            assert!(
                with_zero_speed(method),
                "method {method} refused zero_speed"
            );
        }
        for method in [-17, -18, 34] {
            assert!(!with_zero_speed(method), "method {method} took zero_speed");
        }
    }

    #[test]
    fn only_end_stop_homing_methods_take_an_end_stop_current() {
        let with_end_stop = |method, end_stop| {
            let mut stated = with_inputs(stated(), EVERY_SWITCH);
            stated.homing.method = homing_method(method);
            stated.homing.zero_speed = uses_zero_speed(homing_method(method)).then_some(1000);
            stated.end_stop = end_stop;
            stated.validate().is_ok()
        };
        let current = Some(EndStopCurrent {
            current: 2000,
            time_ms: 100,
        });
        for method in [-1, -2, -17, -18] {
            assert!(with_end_stop(method, current), "method {method} refused it");
            assert!(
                !with_end_stop(method, None),
                "method {method} ran without it"
            );
        }
        for method in [1, 18, 34] {
            assert!(with_end_stop(method, None), "method {method} needed it");
            assert!(!with_end_stop(method, current), "method {method} took it");
        }
    }

    // -- process data --

    /// One axis's input image: statusword, mode display, position, velocity, error code.
    fn image(statusword: u16, mode: i8, position: i32, velocity: i32, error_code: u16) -> Vec<u8> {
        let mut bytes = statusword.to_le_bytes().to_vec();
        bytes.push(mode as u8);
        bytes.extend(position.to_le_bytes());
        bytes.extend(velocity.to_le_bytes());
        bytes.extend(error_code.to_le_bytes());
        bytes
    }

    #[test]
    fn each_axis_reads_its_own_slice_of_the_input_image() {
        let mut inputs = image(0x0027, 1, -1234, 64, 0);
        inputs.extend(image(0x0031, 0, 8000, 0, ENCODER_A));
        let first = decode_axis(&inputs).unwrap();
        assert_eq!(first.state(), Some(DriveState::OperationEnabled));
        assert_eq!((first.mode, first.position, first.velocity), (1, -1234, 64));
        let second = decode_axis(&inputs[TX_BYTES..]).unwrap();
        assert_eq!(second.state(), Some(DriveState::ReadyToSwitchOn));
        assert_eq!((second.position, second.error_code), (8000, ENCODER_A));
        assert_eq!(first.error_code, 0);
    }

    #[test]
    fn an_axis_the_image_is_too_short_for_reads_nothing_rather_than_panicking() {
        let inputs = image(0x0031, 0, 0, 0, 0);
        assert!(decode_axis(&inputs).is_some());
        assert!(decode_axis(&inputs[TX_BYTES..]).is_none());
        assert!(decode_axis(&inputs[..TX_BYTES - 1]).is_none());
    }

    #[test]
    fn the_second_axis_maps_its_own_copy_of_each_object() {
        assert_eq!(mapping_value((0x6041, 0, 16), 0), 0x6041_0010);
        assert_eq!(mapping_value((0x6064, 0, 32), 1), 0x6864_0020);
    }

    const ENCODER_A: u16 = 0x7305;

    #[test]
    fn a_code_without_a_fault_is_not_a_fault_code() {
        let status = decode_axis(&image(SWITCH_ON_DISABLED, 0, 0, 0, ENCODER_A)).unwrap();
        let reading = reading(status, Control::new(config(), PERIOD).motion());
        assert_eq!(reading.fault_code, None);
    }

    // -- motion control, one axis --

    const OPERATION_ENABLED: u16 = 0x0027;
    const FAULT: u16 = 0x0018;
    const SWITCH_ON_DISABLED: u16 = 0x0040;

    /// One axis's motion control and the status it last read, as the driver holds them.
    struct TestAxis {
        control: Control,
        status: Option<AxisStatus>,
    }

    impl TestAxis {
        /// A cycle in which the axis reports `statusword`; returns what the driver sends it.
        fn cycle(&mut self, statusword: u16, mode: i8, velocity: i32) -> Command {
            let status = decode_axis(&image(statusword, mode, 0, velocity, 0)).unwrap();
            self.status = Some(status);
            self.control.step(status)
        }

        fn enable(&mut self) -> Result<(), AxisRefusal> {
            self.control.enable(self.status)
        }

        fn home(&mut self) -> Result<(), AxisRefusal> {
            self.control.home(self.status)
        }

        /// A command that is no move to a position.
        fn command(&mut self, command: DriveCommand) -> Result<(), Reason> {
            Ok(self.control.apply(self.status, command, None)?)
        }

        /// A move at a speed (increments/s) and an acceleration (increments/s²).
        fn move_at(&mut self, position: i32, speed: u32, acceleration: u32) -> Result<(), Reason> {
            let to = DriveCommand::MoveTo {
                position,
                direction: None,
            };
            let rates = MoveRates { speed, acceleration };
            Ok(self.control.apply(self.status, to, Some(rates))?)
        }

        fn move_to(&mut self, position: i32) -> Result<(), Reason> {
            self.move_at(position, MOVE_SPEED, MOVE_ACCELERATION)
        }

        fn reset_fault(&mut self) -> Result<(), AxisRefusal> {
            self.control.reset_fault(self.status)
        }

        fn motion(&self) -> Motion {
            self.control.motion()
        }
    }

    /// The speed and the acceleration `move_to` moves at, in increments/s and increments/s².
    const MOVE_SPEED: u32 = 40_000;
    const MOVE_ACCELERATION: u32 = 3200;
    /// The highest acceleration the test's machine states, in increments/s².
    const HIGHEST_ACCELERATION: u32 = 400_000;

    /// An axis whose setup startup has verified.
    fn movable() -> TestAxis {
        let mut control = Control::new(config(), PERIOD);
        control.state_highest_acceleration(HIGHEST_ACCELERATION);
        control.setup_verified = true;
        TestAxis {
            control,
            status: None,
        }
    }

    /// Enabled and walked to Operation Enabled.
    fn enabled() -> TestAxis {
        let mut axis = movable();
        axis.enable().unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis
    }

    /// Homed, on a machine that states the reference to hold while the power stage is off.
    fn keeping() -> TestAxis {
        let mut axis = homed();
        axis.control.keeps_reference = true;
        axis
    }

    /// Enabled and homed, idle.
    fn homed() -> TestAxis {
        let mut axis = enabled();
        axis.home().unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.cycle(OPERATION_ENABLED, HOMING, 0);
        axis.cycle(OPERATION_ENABLED, HOMING, 0);
        axis.cycle(OPERATION_ENABLED | TARGET_REACHED | ACKNOWLEDGE, HOMING, 0);
        axis.cycle(OPERATION_ENABLED | TARGET_REACHED | ACKNOWLEDGE, HOMING, 0);
        axis
    }

    #[test]
    fn the_power_stage_stays_off_until_enabled() {
        let mut axis = movable();
        assert_eq!(axis.cycle(0x0040, 0, 0).controlword, DISABLE_VOLTAGE);
    }

    #[test]
    fn enable_walks_the_drive_up_to_operation_enabled() {
        let mut axis = movable();
        axis.enable().unwrap();
        assert_eq!(axis.cycle(0x0040, 0, 0).controlword, SHUTDOWN);
        assert_eq!(axis.cycle(0x0021, 0, 0).controlword, SWITCH_ON);
        assert_eq!(axis.cycle(0x0023, 0, 0).controlword, ENABLE_OPERATION);
        assert!(!axis.motion().powered, "powered before Operation Enabled");
        assert_eq!(
            axis.cycle(OPERATION_ENABLED, 0, 0).controlword,
            ENABLE_OPERATION
        );
        assert!(axis.motion().powered);
    }

    #[test]
    fn motion_is_refused_until_the_setup_is_verified() {
        let mut axis = movable();
        axis.control.setup_verified = false;
        assert_eq!(axis.home(), Err(AxisRefusal::SetupUnverified));
        assert_eq!(axis.move_to(10), Err(Reason::Axis(AxisRefusal::SetupUnverified)));
    }

    #[test]
    fn a_home_before_the_power_stage_is_on_is_refused() {
        let mut axis = movable();
        assert_eq!(axis.home(), Err(AxisRefusal::NotEnabled));
        axis.enable().unwrap();
        assert_eq!(axis.home(), Err(AxisRefusal::NotEnabled));
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!(axis.home(), Ok(()));
    }

    #[test]
    fn homing_starts_once_the_drive_shows_homing_mode_and_ends_homed() {
        let mut axis = enabled();
        axis.home().unwrap();
        let arm = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!((arm.mode, arm.controlword & START), (HOMING, 0));
        let start = axis.cycle(OPERATION_ENABLED, HOMING, 0);
        assert_eq!(start.controlword & START, START);
        let running = axis.cycle(OPERATION_ENABLED, HOMING, 0);
        assert_eq!(running.controlword & START, START);
        let done = axis.cycle(OPERATION_ENABLED | TARGET_REACHED | ACKNOWLEDGE, HOMING, 0);
        assert_eq!(done.controlword & START, 0, "Homing Start was not dropped");
        let after = axis.cycle(OPERATION_ENABLED | TARGET_REACHED | ACKNOWLEDGE, HOMING, 0);
        assert_eq!(after.mode, PROFILE_POSITION);
        let motion = axis.motion();
        assert!(motion.homed);
        assert_eq!(motion.activity, Activity::Idle);
    }

    #[test]
    fn a_homing_attained_bit_left_high_does_not_end_a_new_homing_run_at_once() {
        let mut axis = enabled();
        axis.home().unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        let stale = OPERATION_ENABLED | TARGET_REACHED | ACKNOWLEDGE;
        axis.cycle(stale, HOMING, 0);
        axis.cycle(stale, HOMING, 0);
        assert!(!axis.motion().homed, "a stale Homing Attained ended the run");
    }

    #[test]
    fn a_homing_error_leaves_the_axis_unhomed_and_says_so() {
        let mut axis = enabled();
        axis.home().unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.cycle(OPERATION_ENABLED, HOMING, 0);
        axis.cycle(OPERATION_ENABLED | HOMING_ERROR, HOMING, 0);
        let motion = axis.motion();
        assert!(!motion.homed);
        assert!(motion.homing_failed);
    }

    #[test]
    fn a_fault_takes_the_reference_at_once_also_where_the_machine_states_it_as_kept() {
        let mut axis = keeping();
        axis.cycle(FAULT, PROFILE_POSITION, 0);
        assert!(!axis.motion().homed);
    }

    #[test]
    fn a_move_is_refused_until_the_axis_is_enabled_and_homed() {
        assert_eq!(movable().move_to(10), Err(Reason::Axis(AxisRefusal::NotEnabled)));
        assert_eq!(enabled().move_to(10), Err(Reason::Axis(AxisRefusal::NotHomed)));
        assert_eq!(homed().move_to(10), Ok(()));
    }

    #[test]
    fn a_second_command_while_one_is_queued_is_refused() {
        let mut axis = homed();
        axis.move_to(10).unwrap();
        assert_eq!(axis.move_to(20), Err(Reason::Axis(AxisRefusal::Busy)));
        assert_eq!(axis.home(), Err(AxisRefusal::Busy));
    }

    #[test]
    fn a_move_sends_its_setpoint_once_and_ends_at_target_reached() {
        let mut axis = homed();
        axis.move_to(5000).unwrap();
        let arm = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!(arm.target, 5000);
        assert_eq!(arm.controlword & START, 0, "setpoint sent before arming");
        let send = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!(send.controlword & START, START);
        let acked = axis.cycle(OPERATION_ENABLED | ACKNOWLEDGE, PROFILE_POSITION, 100);
        assert_eq!(
            acked.controlword & START,
            0,
            "New Setpoint not dropped after the acknowledge"
        );
        assert_eq!(axis.motion().activity, Activity::Moving);
        axis.cycle(OPERATION_ENABLED | TARGET_REACHED, PROFILE_POSITION, 0);
        assert_eq!(axis.motion().activity, Activity::Idle);
    }

    #[test]
    fn stop_brakes_with_quick_stop_and_returns_to_operation_enabled_still_homed() {
        let mut axis = homed();
        axis.move_to(5000).unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.cycle(OPERATION_ENABLED | ACKNOWLEDGE, PROFILE_POSITION, 100);
        axis.control.stop();
        assert_eq!(
            axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 100).controlword,
            QUICK_STOP
        );
        assert_eq!(
            axis.cycle(0x0007, PROFILE_POSITION, 50).controlword,
            QUICK_STOP
        );
        assert_eq!(
            axis.cycle(0x0007, PROFILE_POSITION, 0).controlword,
            ENABLE_OPERATION
        );
        let motion = axis.motion();
        assert!(motion.enabled && motion.homed);
        assert_eq!(motion.activity, Activity::Idle);
    }

    #[test]
    fn stopping_an_idle_axis_does_nothing() {
        let mut axis = homed();
        axis.control.stop();
        assert_eq!(
            axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0).controlword,
            ENABLE_OPERATION
        );
    }

    #[test]
    fn stopping_a_homing_run_leaves_the_axis_unhomed() {
        let mut axis = enabled();
        axis.home().unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.control.stop();
        assert!(!axis.motion().homed);
    }

    #[test]
    fn a_fault_stays_latched_and_needs_a_new_enable() {
        let mut axis = homed();
        let controlwords: Vec<u16> = (0..4).map(|_| axis.cycle(FAULT, 0, 0).controlword).collect();
        assert_eq!(controlwords, [DISABLE_VOLTAGE; 4]);
        assert!(!axis.motion().enabled, "a fault left the axis enabled");
        assert_eq!(axis.enable(), Err(AxisRefusal::Faulted), "enabled while faulted");
    }

    #[test]
    fn a_reset_during_the_fault_reaction_is_sent_from_when_the_drive_is_in_the_fault_state() {
        const FAULT_REACTION_ACTIVE: u16 = 0x000F;
        let mut axis = enabled();
        axis.cycle(FAULT_REACTION_ACTIVE, PROFILE_POSITION, 0);
        axis.reset_fault().unwrap();
        let states = [FAULT_REACTION_ACTIVE, FAULT, FAULT];
        let controlwords = states.map(|state| axis.cycle(state, PROFILE_POSITION, 0).controlword);
        assert_eq!(controlwords, [DISABLE_VOLTAGE, FAULT_RESET, FAULT_RESET]);
    }

    #[test]
    fn an_explicit_reset_is_sent_until_the_drive_has_left_its_fault_and_discards_the_reference() {
        const SWITCH_ON_DISABLED: u16 = 0x0040;
        let mut axis = keeping();
        axis.cycle(FAULT, 0, 0);
        axis.reset_fault().unwrap();
        assert_eq!(axis.reset_fault(), Err(AxisRefusal::Busy));
        let states = [FAULT, FAULT, FAULT, SWITCH_ON_DISABLED, SWITCH_ON_DISABLED];
        let controlwords = states.map(|state| axis.cycle(state, 0, 0).controlword);
        let held = [FAULT_RESET, FAULT_RESET, FAULT_RESET, DISABLE_VOLTAGE, DISABLE_VOLTAGE];
        assert_eq!(controlwords, held);
        let motion = axis.motion();
        assert!(!motion.homed, "a reset kept the reference");
        assert_eq!(motion.activity, Activity::Idle);
    }

    #[test]
    fn a_reset_without_a_drive_fault_is_refused_and_keeps_the_reference() {
        let mut axis = homed();
        assert_eq!(axis.reset_fault(), Err(AxisRefusal::NotFaulted));
        assert!(axis.motion().homed);
        assert_eq!(movable().reset_fault(), Err(AxisRefusal::NotFaulted));
    }

    #[test]
    fn a_reset_is_refused_while_the_axis_still_moves() {
        let mut axis = homed();
        axis.cycle(FAULT, 0, 120);
        assert_eq!(axis.reset_fault(), Err(AxisRefusal::Busy));
    }

    #[test]
    fn a_reset_the_drive_no_longer_needs_is_not_sent_later() {
        let mut axis = homed();
        axis.cycle(FAULT, 0, 0);
        axis.reset_fault().unwrap();
        assert_eq!(axis.cycle(0x0040, 0, 0).controlword, DISABLE_VOLTAGE);
        assert_eq!(axis.cycle(FAULT, 0, 0).controlword, DISABLE_VOLTAGE);
    }

    #[test]
    fn losing_the_power_stage_unasked_disables_the_axis_and_takes_its_reference() {
        let mut axis = homed();
        axis.cycle(0x0040, 0, 0);
        let motion = axis.motion();
        assert!(!motion.enabled);
        assert!(!motion.homed);
        assert!(axis.control.power.power_lost);
        assert_eq!(axis.cycle(0x0040, 0, 0).controlword, DISABLE_VOLTAGE);
    }

    #[test]
    fn disable_switches_off_at_once_and_takes_the_reference() {
        let mut axis = homed();
        axis.move_to(5000).unwrap();
        axis.control.disable();
        assert_eq!(
            axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0).controlword,
            DISABLE_VOLTAGE
        );
        let motion = axis.motion();
        assert!(!motion.homed);
        assert!(!motion.powered);
        assert_eq!(motion.activity, Activity::Idle);
    }

    #[test]
    fn a_reference_stated_as_kept_outlasts_a_power_stage_lost_unasked() {
        let mut axis = keeping();
        axis.cycle(0x0040, 0, 0);
        let motion = axis.motion();
        assert!(!motion.enabled);
        assert!(motion.homed);
    }

    #[test]
    fn a_reference_stated_as_kept_outlasts_a_disable() {
        let mut axis = keeping();
        axis.control.disable();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        let motion = axis.motion();
        assert!(!motion.powered);
        assert!(motion.homed);
    }

    // -- what each command of the port does --

    #[test]
    fn each_output_goes_to_its_objects_place_in_the_axis_slice() {
        let command = Command {
            controlword: 0x1122,
            target: 0x3344_5566,
            mode: 0x77,
            velocity: 0x8899_AABB,
            ramp: 0x0102_0304,
            target_velocity: 0x0506_0708,
            target_current: 0x090A,
        };
        let mut image = [0; RX_BYTES];
        command.encode(&mut image);
        let values = [
            u64::from(command.controlword),
            u64::from(command.target as u32),
            u64::from(command.mode as u8),
            u64::from(command.velocity),
            u64::from(command.ramp),
            u64::from(command.ramp),
            u64::from(command.target_velocity as u32),
            u64::from(command.target_current as u16),
        ];
        let mut at = 0;
        for ((_, _, bits), value) in RX_ENTRIES.into_iter().zip(values) {
            let bytes = usize::from(bits) / 8;
            assert_eq!(image[at..at + bytes], value.to_le_bytes()[..bytes], "byte {at}");
            at += bytes;
        }
    }

    #[test]
    fn a_move_carries_the_speed_and_acceleration_it_is_given_with_in_the_drives_units() {
        let mut axis = homed();
        axis.move_at(5000, 1000, 3200).unwrap();
        let arm = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!(
            (arm.target, arm.velocity, arm.ramp),
            (5000, velocity_value(1000), acceleration_value(3200))
        );
    }

    #[test]
    fn a_move_the_cycle_gave_no_speed_and_acceleration_for_is_refused() {
        let to = DriveCommand::MoveTo {
            position: 5000,
            direction: None,
        };
        assert_eq!(homed().command(to), Err(Reason::NoSuchCommand));
    }

    #[test]
    fn a_speed_or_an_acceleration_the_drives_objects_do_not_take_is_out_of_range() {
        let highest = MAX_VELOCITY_VALUE / 64;
        for (speed, acceleration) in [(0, 3200), (highest + 1, 3200), (1000, 15)] {
            let refused = homed().move_at(10, speed, acceleration);
            assert_eq!(refused, Err(Reason::OutOfRange), "{speed} {acceleration}");
        }
        assert_eq!(homed().move_at(10, highest, 16), Ok(()));
        let beyond = i32::try_from(highest).unwrap() + 1;
        for speed in [beyond, -beyond] {
            let refused = homed().command(DriveCommand::Speed { speed });
            assert_eq!(refused, Err(Reason::OutOfRange), "{speed}");
        }
    }

    #[test]
    fn before_any_move_the_ramps_are_the_highest_acceleration_the_machine_states() {
        let mut axis = movable();
        let sent = axis.cycle(SWITCH_ON_DISABLED, 0, 0);
        assert_eq!(sent.ramp, acceleration_value(HIGHEST_ACCELERATION));
    }

    /// Homed and following a speed of 1000 increments/s.
    fn following() -> TestAxis {
        let mut axis = homed();
        axis.command(DriveCommand::Speed { speed: 1000 }).unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.cycle(OPERATION_ENABLED, VELOCITY, 0);
        axis
    }

    #[test]
    fn a_speed_is_sent_once_the_drive_shows_the_velocity_mode_with_the_highest_ramps() {
        let mut axis = moving();
        axis.cycle(OPERATION_ENABLED | TARGET_REACHED, PROFILE_POSITION, 0);
        axis.command(DriveCommand::Speed { speed: -1000 }).unwrap();
        let arm = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!((arm.mode, arm.target_velocity), (VELOCITY, 0));
        assert_eq!(arm.ramp, acceleration_value(HIGHEST_ACCELERATION));
        let waiting = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!((waiting.mode, waiting.target_velocity), (VELOCITY, 0));
        let shown = axis.cycle(OPERATION_ENABLED, VELOCITY, 0);
        assert_eq!((shown.mode, shown.target_velocity), (VELOCITY, -1000 * 64));
        assert_eq!(shown.controlword, ENABLE_OPERATION);
        assert_eq!(axis.motion().activity, Activity::Moving);
    }

    #[test]
    fn a_followed_speed_is_replaced_by_the_next_one_given() {
        let mut axis = following();
        axis.command(DriveCommand::Speed { speed: 250 }).unwrap();
        assert_eq!(axis.cycle(OPERATION_ENABLED, VELOCITY, 64_000).target_velocity, 250 * 64);
        axis.command(DriveCommand::Speed { speed: 0 }).unwrap();
        assert_eq!(axis.cycle(OPERATION_ENABLED, VELOCITY, 16_000).target_velocity, 0);
        assert_eq!(axis.motion().activity, Activity::Moving, "a speed of zero ended it");
    }

    #[test]
    fn a_stop_brakes_a_followed_speed_in_its_mode_at_zero_and_ends_it() {
        let mut axis = following();
        axis.command(DriveCommand::Stop).unwrap();
        let braking = axis.cycle(OPERATION_ENABLED, VELOCITY, 64_000);
        assert_eq!(
            (braking.controlword, braking.mode, braking.target_velocity),
            (QUICK_STOP, VELOCITY, 0)
        );
        let standing = axis.cycle(0x0007, VELOCITY, 0);
        assert_eq!((standing.controlword, standing.mode), (ENABLE_OPERATION, PROFILE_POSITION));
        assert_eq!(axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0).target_velocity, 0);
        assert_eq!(axis.motion().activity, Activity::Idle);
    }

    #[test]
    fn a_stop_given_again_while_a_followed_speed_brakes_leaves_the_mode_as_it_is() {
        let mut axis = following();
        for _ in 0..3 {
            axis.command(DriveCommand::Stop).unwrap();
            assert_eq!(axis.cycle(OPERATION_ENABLED, VELOCITY, 64_000).mode, VELOCITY);
        }
    }

    /// The periods the drive gets to answer a step of a command.
    fn command_periods() -> u32 {
        crate::given_up::periods(crate::given_up::COMMAND_DEADLINE, PERIOD)
    }

    #[test]
    fn a_stop_the_drive_does_not_slow_down_for_is_not_taken_and_goes_on_being_asked() {
        let mut axis = moving();
        axis.command(DriveCommand::Stop).unwrap();
        for _ in 0..=command_periods() {
            assert_eq!(axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 64_000).controlword, QUICK_STOP);
        }
        assert!(axis.motion().given_up);
        assert_eq!(axis.motion().activity, Activity::Stopping);
    }

    #[test]
    fn a_stop_may_take_as_long_as_the_axis_slows_down() {
        let mut axis = moving();
        axis.command(DriveCommand::Stop).unwrap();
        for left in (1..3 * command_periods() as i32).rev() {
            axis.cycle(0x0007, PROFILE_POSITION, -left);
        }
        assert!(!axis.motion().given_up);
    }

    /// Homing asked for, with Homing Start sent once.
    fn homing_started() -> TestAxis {
        let mut axis = enabled();
        axis.home().unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.cycle(OPERATION_ENABLED | HOMING_ERROR, HOMING, 0);
        axis
    }

    #[test]
    fn a_homing_error_left_from_the_last_run_does_not_end_the_next_one() {
        let mut axis = homing_started();
        let sent = axis.cycle(OPERATION_ENABLED | HOMING_ERROR, HOMING, 0);
        assert_eq!(sent.controlword & START, START);
        axis.cycle(OPERATION_ENABLED, HOMING, 100);
        axis.cycle(OPERATION_ENABLED | TARGET_REACHED | ACKNOWLEDGE, HOMING, 0);
        axis.cycle(OPERATION_ENABLED | TARGET_REACHED | ACKNOWLEDGE, HOMING, 0);
        assert!(axis.motion().homed && !axis.motion().homing_failed);
    }

    #[test]
    fn a_homing_error_that_stays_from_the_start_on_ends_the_run() {
        let mut axis = homing_started();
        for _ in 0..command_periods() {
            axis.cycle(OPERATION_ENABLED | HOMING_ERROR, HOMING, 0);
        }
        axis.cycle(OPERATION_ENABLED | HOMING_ERROR, HOMING, 0);
        assert!(axis.motion().homing_failed && !axis.motion().given_up);
        assert_eq!(axis.motion().activity, Activity::Idle);
    }

    /// Homed, with a motor whose rated current is 2000 in the drive's current scale.
    fn with_rated_current() -> TestAxis {
        let mut axis = homed();
        axis.control.config.rated_current = Some(2000);
        axis
    }

    #[test]
    fn a_torque_is_sent_as_its_share_of_the_rated_current_once_the_drive_shows_the_current_mode() {
        let mut axis = with_rated_current();
        axis.command(DriveCommand::Torque { torque: -250 }).unwrap();
        let arm = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!((arm.mode, arm.target_current), (CURRENT, 0));
        let shown = axis.cycle(OPERATION_ENABLED, CURRENT, 0);
        assert_eq!((shown.mode, shown.target_current), (CURRENT, -500));
    }

    #[test]
    fn a_torque_is_refused_where_the_motors_rated_current_is_not_stated() {
        let refused = homed().command(DriveCommand::Torque { torque: 100 });
        assert_eq!(refused, Err(Reason::NoSuchCommand));
    }

    #[test]
    fn a_torque_whose_current_the_drive_does_not_take_is_out_of_range() {
        // 16383 is the most the object takes: 8191 thousandths of a rated current of 2000.
        let most = 8191;
        for torque in [most + 1, -most - 1] {
            let refused = with_rated_current().command(DriveCommand::Torque { torque });
            assert_eq!(refused, Err(Reason::OutOfRange), "{torque}");
        }
        assert_eq!(with_rated_current().command(DriveCommand::Torque { torque: most }), Ok(()));
    }

    #[test]
    fn a_setpoint_of_the_other_kind_is_taken_while_one_is_followed_and_sent_once_its_mode_shows() {
        let mut axis = following();
        axis.control.config.rated_current = Some(2000);
        axis.command(DriveCommand::Torque { torque: 100 }).unwrap();
        let waiting = axis.cycle(OPERATION_ENABLED, VELOCITY, 64_000);
        assert_eq!((waiting.mode, waiting.target_velocity, waiting.target_current), (CURRENT, 0, 0));
        let shown = axis.cycle(OPERATION_ENABLED, CURRENT, 64_000);
        assert_eq!((shown.mode, shown.target_current), (CURRENT, 200));
        assert_eq!(axis.motion().activity, Activity::Moving);
    }

    #[test]
    fn a_setpoint_is_refused_until_the_axis_is_enabled_and_homed_and_during_a_move() {
        let speed = DriveCommand::Speed { speed: 100 };
        assert_eq!(movable().command(speed), Err(Reason::Axis(AxisRefusal::NotEnabled)));
        assert_eq!(enabled().command(speed), Err(Reason::Axis(AxisRefusal::NotHomed)));
        let mut axis = homed();
        axis.move_to(5000).unwrap();
        assert_eq!(axis.command(speed), Err(Reason::Axis(AxisRefusal::Busy)));
    }

    #[test]
    fn a_move_is_refused_while_a_setpoint_is_followed() {
        assert_eq!(following().move_to(10), Err(Reason::Axis(AxisRefusal::Busy)));
    }

    /// Homed, with a move to 5000 acknowledged and under way.
    fn moving() -> TestAxis {
        let mut axis = homed();
        axis.move_at(5000, 1000, 3200).unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        axis.cycle(OPERATION_ENABLED | ACKNOWLEDGE, PROFILE_POSITION, 100);
        axis
    }

    #[test]
    fn a_resume_waits_for_the_held_move_to_stand_and_sends_it_with_its_speed_and_ramps() {
        let mut axis = moving();
        axis.command(DriveCommand::Hold).unwrap();
        assert_eq!(axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 100).controlword, QUICK_STOP);
        assert_eq!(axis.command(DriveCommand::Resume), Err(Reason::Axis(AxisRefusal::Busy)));
        axis.cycle(0x0007, PROFILE_POSITION, 0);
        axis.command(DriveCommand::Resume).unwrap();
        let arm = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!(
            (arm.target, arm.velocity, arm.ramp),
            (5000, velocity_value(1000), acceleration_value(3200))
        );
        let send = axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 0);
        assert_eq!(send.controlword & START, START);
    }

    #[test]
    fn a_hold_without_a_move_is_refused() {
        assert_eq!(homed().command(DriveCommand::Hold), Err(Reason::Axis(AxisRefusal::NoMove)));
        assert_eq!(following().command(DriveCommand::Hold), Err(Reason::Axis(AxisRefusal::NoMove)));
    }

    #[test]
    fn a_resume_without_a_held_move_is_refused() {
        assert_eq!(homed().command(DriveCommand::Resume), Err(Reason::Axis(AxisRefusal::NotHeld)));
    }

    #[test]
    fn a_held_move_keeps_the_axis_from_other_motion_until_a_stop_drops_it() {
        let mut axis = moving();
        axis.command(DriveCommand::Hold).unwrap();
        axis.cycle(OPERATION_ENABLED, PROFILE_POSITION, 100);
        axis.cycle(0x0007, PROFILE_POSITION, 0);
        assert_eq!(axis.move_to(10), Err(Reason::Axis(AxisRefusal::Busy)));
        assert_eq!(axis.home(), Err(AxisRefusal::Busy));
        let speed = DriveCommand::Speed { speed: 100 };
        assert_eq!(axis.command(speed), Err(Reason::Axis(AxisRefusal::Busy)));
        axis.command(DriveCommand::Stop).unwrap();
        assert_eq!(axis.command(DriveCommand::Resume), Err(Reason::Axis(AxisRefusal::NotHeld)));
        assert_eq!(axis.move_to(10), Ok(()));
    }

    #[test]
    fn a_move_by_a_distance_is_no_command_of_this_drive() {
        let by = DriveCommand::MoveBy { distance: 10 };
        assert_eq!(homed().command(by), Err(Reason::NoSuchCommand));
    }
}
