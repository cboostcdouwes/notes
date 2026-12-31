//! A simulated iX7NH, written from CiA-402 and the drive manual's behaviour, not from the
//! driver: the object dictionary with what the drive refuses, process data laid out by the
//! mapping objects, the power state machine, homing, Profile Position with its setpoint
//! handshake, Halt, the two cyclic synchronous modes for a speed and a torque, safe torque off
//! and alarms.
//!
//! Measured on one drive (firmware 1.25) on 2026-12-29 and not in the manual, whose command
//! table covers bits 0 to 3 and 7 of the controlword; the record is DSH-03 and DSH-19 of the
//! 0.0.5 server's `docs/knowledge/drive-sto-and-homing.md`:
//! - While the safe-torque-off input is open, Halt (bit 8) keeps the drive in the power state it
//!   is in, whatever the rest of the word commands: Operation Enabled held under Enable
//!   Operation and under Shutdown, Switched On under Enable Operation. Without Halt the drive
//!   goes to Switch on Disabled.
//! - A drive that still shows Operation Enabled when the input closes falls to Switched On at
//!   its next homing start, and stays there under Enable Operation. Shutdown takes it to Ready
//!   to Switch On, from where it is enabled as usual.
//!
//! Not measured, and modelled as CiA-402 states it: what a command other than Shutdown does to
//! a drive that stays in Switched On that way (here any command that takes it below Switched On
//! ends it), a Profile Position start after the input closed on an enabled drive, and Halt with the input
//! open in the states below Switched On (held here like the two that were measured). The drive
//! does not always leave Operation Enabled in the same exchange in which the input opens; here
//! it does.
//!
//! Measured on one drive on 2026-12-30, for one alarm: one period of 10 ms of the Fault Reset bit
//! clears a fault, two periods after the bit is set. Here it clears in the exchange in which the
//! bit rises.
//!
//! Measured on one drive on 2026-12-30: Homing Attained (statusword bit 12) falls in the exchange in
//! which the drive shows another mode. In about one of 17 homings it stays high in Profile Position
//! mode, where it reads as a setpoint acknowledge; bit 4 low and Halt do not lower it, a change of the
//! mode and a power stage that goes off do. Here [`SimIx7nh::keep_homing_attained`] asks for it. What a
//! setpoint does meanwhile was not measured; here the drive takes it and the bit stays high.
//!
//! Measured on the machine's drive on 2026-12-30: the inputs' synchronization type (0x1C33:01) is
//! read-only, the outputs' (0x1C32:01) is not.
//!
//! Assumed, not read from the manual: mapping entries are writable only while the mapping's
//! count is 0 (ETG.1000.6), a homing run takes [`SimIx7nh::homing_periods`] exchanges,
//! ramps on the homing acceleration only where that is not 0 and ends at position 0, the software position limits (0x607D), their function select
//! (0x2400) and the Maximum Torque (0x6072) are stored but not enforced,
//! a target velocity is reached within one exchange, a target torque accelerates the axis by
//! [`SimIx7nh::acceleration_per_torque`], Halt brakes on the profile deceleration in every mode, and a
//! latched Profile Position setpoint the axis has not reached outlasts everything but the next
//! setpoint: a stay in another mode, homing among them, and a stay outside Operation Enabled,
//! also after a fault. Back in Profile Position at Operation Enabled the axis goes on to it
//! unless Halt is set. What the drive does is not known; this is the case a driver has to be
//! safe in.
//!
//! Assumed as the worse case, not known of the drive: while no frame reaches it, it stays in its
//! power state and goes on with what the last frame told it, a move to its end included.

use super::{AxisConfig, BUS_NAME, Ix7nhFactory};
use crate::homing_sim::{HomingRun, Switch, switches_of, towards};
use ethercat_realtime::{ABORT_NO_OBJECT, ABORT_READ_ONLY, Identity, SimDevice, SimulatedFamily};
use std::collections::BTreeMap;
use std::time::Duration;

/// Data type does not match, length of service parameter does not match.
const ABORT_LENGTH: u32 = 0x0607_0010;
/// The object cannot be mapped to the PDO.
const ABORT_NOT_MAPPABLE: u32 = 0x0604_0041;
/// The number and length of the mapped objects exceed the PDO length.
const ABORT_PDO_LENGTH: u32 = 0x0604_0042;
/// Data cannot be transferred in the present device state.
const ABORT_DEVICE_STATE: u32 = 0x0800_0022;

const RX_MAPPING: u16 = 0x1600;
const TX_MAPPING: u16 = 0x1A00;
const MAPPING_ENTRIES: u8 = 10;

/// The Activate byte of sync manager 2 (outputs) and 3 (inputs).
const SM2_ACTIVATE: u16 = 0x0816;
const SM3_ACTIVATE: u16 = 0x081E;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Power {
    SwitchOnDisabled,
    ReadyToSwitchOn,
    SwitchedOn,
    OperationEnabled,
    FaultReaction,
    Fault,
}

/// A latched Profile Position setpoint.
#[derive(Debug, Clone, Copy)]
struct Trajectory {
    target: i32,
    velocity: f64,
    acceleration: f64,
    deceleration: f64,
}

pub struct SimIx7nh {
    objects: BTreeMap<(u16, u8), Vec<u8>>,
    /// What the objects written since power-on without saving them hold again after the next.
    at_power_on: BTreeMap<(u16, u8), Vec<u8>>,
    /// Writes a test makes the drive refuse, with the abort code.
    refused: BTreeMap<(u16, u8), u32>,
    /// The highest TxPDO count the drive accepts.
    pub max_tx_entries: u8,
    /// Objects written while individual saving (0x240E) was on.
    saved: Vec<(u16, u8)>,
    /// How often the drive was told to restart itself (Software Reset, manual 9.9).
    restarts: u32,
    sm2_active: bool,
    sm3_active: bool,
    /// The process data layout `(outputs, inputs)`, fixed when the drive enters SAFE-OP.
    layout: (Vec<(u16, usize)>, Vec<(u16, usize)>),

    power: Power,
    controlword: u16,
    mode_display: i8,
    /// What the last frame carried beside them.
    setpoint: Trajectory,
    target_velocity: i32,
    target_torque: i16,
    position: f64,
    velocity: f64,
    trajectory: Option<Trajectory>,
    setpoint_ack: bool,
    homing_left: Option<u32>,
    homing_attained: bool,
    /// Bit 12 stayed high at the change to Profile Position mode.
    homing_attained_kept: bool,
    /// At how many further changes to Profile Position mode it does.
    keeps_homing_attained: u32,
    /// Stays until the drive starts the next homing run.
    homing_error: bool,
    fail_homing: bool,
    alarm: u16,
    sto_open: bool,
    /// The safe-torque-off input closed while the drive showed Operation Enabled, which it has
    /// not left since: its next homing start takes it to Switched On.
    circuit_closed_while_enabled: bool,
    /// The drive fell to Switched On at a homing start and was not taken below it since: it
    /// ignores Enable Operation.
    held_in_switched_on: bool,
    /// How many exchanges a homing run takes.
    pub homing_periods: u32,
    /// The torque the motor makes, in 0.1% of rated torque.
    torque: i16,
    /// The acceleration, in UU/s², that 0.1% of rated torque gives the axis.
    pub acceleration_per_torque: f64,
    answering: bool,
    /// Bits the next statusword lacks.
    hidden_status_bits: u16,
}

fn mappable(mapping: u16, entry: u32) -> bool {
    let known: &[u32] = if mapping == RX_MAPPING {
        &[0x6040_0010, 0x607A_0020, 0x6081_0020, 0x6083_0020, 0x6084_0020, 0x6060_0008, 0x60FF_0020, 0x6071_0010]
    } else {
        &[0x6041_0010, 0x606C_0020, 0x6061_0008, 0x6064_0020, 0x6077_0010, 0x603F_0010, 0x60FD_0020]
    };
    entry == 0 || known.contains(&entry)
}

impl Default for SimIx7nh {
    fn default() -> SimIx7nh {
        SimIx7nh::new()
    }
}

impl SimIx7nh {
    pub fn new() -> SimIx7nh {
        let mut objects = BTreeMap::new();
        let mut object = |index: u16, sub: u8, value: &[u8]| {
            objects.insert((index, sub), value.to_vec());
        };
        // Factory values.
        object(0x605D, 0, &0i16.to_le_bytes());
        object(0x6060, 0, &0i8.to_le_bytes());
        object(0x6098, 0, &34i8.to_le_bytes());
        object(0x6099, 1, &500_000u32.to_le_bytes());
        object(0x609A, 0, &0u32.to_le_bytes());
        object(0x6099, 2, &100_000u32.to_le_bytes());
        object(0x6067, 0, &100u32.to_le_bytes());
        object(0x607D, 1, &i32::MIN.to_le_bytes());
        object(0x607D, 2, &i32::MAX.to_le_bytes());
        // Software Position Limit Function Select, and Maximum Torque.
        object(0x2400, 0, &0u16.to_le_bytes());
        object(0x6072, 0, &3000u16.to_le_bytes());
        // Digital inputs 1 to 6: POT and NOT on contact B, HOME, STOP, PCON, GAIN2.
        for (input, selection) in [0x8001u16, 0x8002, 0x0003, 0x0004, 0x0005, 0x0006].into_iter().enumerate() {
            object(0x2200 + input as u16, 0, &selection.to_le_bytes());
        }
        object(0x2409, 0, &250u16.to_le_bytes());
        object(0x240A, 0, &50u16.to_le_bytes());
        object(0x240B, 0, &0u16.to_le_bytes());
        object(0x240E, 0, &0u16.to_le_bytes());
        object(0x2422, 0, &10_000u32.to_le_bytes());
        // Procedure Command Code and Argument.
        object(0x2700, 0, &0u16.to_le_bytes());
        object(0x2701, 0, &0u16.to_le_bytes());
        object(0x1C32, 1, &1u16.to_le_bytes());
        object(0x1C33, 1, &1u16.to_le_bytes());
        // The default assignment is the second mapping pair, which this model leaves empty.
        for (assign, pdo) in [(0x1C12, 0x1601u16), (0x1C13, 0x1A01)] {
            object(assign, 0, &[1]);
            object(assign, 1, &pdo.to_le_bytes());
        }
        for mapping in [RX_MAPPING, TX_MAPPING, 0x1601, 0x1A01] {
            object(mapping, 0, &[0]);
            for sub in 1..=MAPPING_ENTRIES {
                object(mapping, sub, &0u32.to_le_bytes());
            }
        }
        SimIx7nh {
            objects,
            at_power_on: BTreeMap::new(),
            refused: BTreeMap::new(),
            max_tx_entries: MAPPING_ENTRIES,
            saved: Vec::new(),
            restarts: 0,
            sm2_active: false,
            sm3_active: false,
            layout: (Vec::new(), Vec::new()),
            power: Power::SwitchOnDisabled,
            controlword: 0,
            mode_display: 0,
            setpoint: Trajectory { target: 0, velocity: 0.0, acceleration: 0.0, deceleration: 0.0 },
            target_velocity: 0,
            target_torque: 0,
            position: 0.0,
            velocity: 0.0,
            trajectory: None,
            setpoint_ack: false,
            homing_left: None,
            homing_attained: false,
            homing_attained_kept: false,
            keeps_homing_attained: 0,
            homing_error: false,
            fail_homing: false,
            alarm: 0,
            sto_open: false,
            circuit_closed_while_enabled: false,
            held_in_switched_on: false,
            homing_periods: 20,
            torque: 0,
            acceleration_per_torque: 1000.0,
            answering: true,
            hidden_status_bits: 0,
        }
    }

    /// Makes the drive refuse every write to this object.
    pub fn refuse_write(&mut self, index: u16, sub: u8) {
        self.refused.insert((index, sub), ABORT_NOT_MAPPABLE);
    }

    /// The drive trips with this alarm code.
    pub fn inject_fault(&mut self, alarm: u16) {
        self.alarm = alarm;
        self.power = Power::Fault;
        self.stop_dead();
    }

    /// The drive stands and still reacts to a fault, until [`inject_fault`](Self::inject_fault)
    /// ends that in the fault state.
    pub fn react_to_fault(&mut self, alarm: u16) {
        self.inject_fault(alarm);
        self.power = Power::FaultReaction;
    }

    /// The next homing run ends in the homing error.
    pub fn fail_next_homing(&mut self) {
        self.fail_homing = true;
    }

    /// Homing Attained stays high at the next `times` changes from homing to Profile Position mode.
    pub fn keep_homing_attained(&mut self, times: u32) {
        self.keeps_homing_attained = times;
    }

    /// The power stage goes off without a fault and without being asked: the drive falls back
    /// to Switch on Disabled. Assumed for a drive that loses its main supply and keeps its
    /// control supply; not read from the manual.
    pub fn drop_power(&mut self) {
        self.power = Power::SwitchOnDisabled;
        self.stop_dead();
    }

    /// The next statusword lacks these bits.
    pub fn hide_status_bits(&mut self, bits: u16) {
        self.hidden_status_bits = bits;
    }

    /// Whether the drive acts on what the ring sends it. While it does not, it goes on with
    /// what it was last told and still reports.
    pub fn set_answering(&mut self, answering: bool) {
        self.answering = answering;
    }

    /// Opens or closes the safe-torque-off input.
    pub fn set_sto_open(&mut self, open: bool) {
        if self.sto_open && !open && self.power == Power::OperationEnabled {
            self.circuit_closed_while_enabled = true;
        }
        self.sto_open = open;
    }

    /// Whether the last controlword asked for a halt (bit 8).
    pub fn halt_asked(&self) -> bool {
        self.controlword & (1 << 8) != 0
    }

    /// Whether the power stage is on.
    pub fn powered(&self) -> bool {
        self.power == Power::OperationEnabled
    }

    /// The position the drive reports.
    pub fn position_uu(&self) -> i32 {
        self.position.round() as i32
    }

    /// Stores an encoder output pulse count in the drive, as a machine that ran before has it.
    pub fn store_encoder_output(&mut self, pulses: u32) {
        self.store(0x2422, 0, &pulses.to_le_bytes());
    }

    /// How often the drive was told to restart itself.
    pub fn restarts(&self) -> u32 {
        self.restarts
    }

    /// Sets an object as the drive's own tool would, outside the ring.
    pub fn store(&mut self, index: u16, sub: u8, value: &[u8]) {
        self.objects.insert((index, sub), value.to_vec());
    }

    /// Places the axis, as moving it by hand would.
    pub fn set_position_uu(&mut self, position: i32) {
        self.position = f64::from(position);
    }

    /// Latches a Profile Position setpoint the axis has not reached, as a program that ended
    /// during a move leaves one.
    pub fn leave_setpoint(&mut self, target: i32, velocity: u32, acceleration: u32) {
        self.trajectory = Some(Trajectory {
            target,
            velocity: velocity.into(),
            acceleration: acceleration.into(),
            deceleration: acceleration.into(),
        });
    }

    /// The speed of the Profile Position setpoint the drive has latched and the axis has not
    /// reached, in UU/s.
    pub fn setpoint_speed_uu(&self) -> Option<u32> {
        self.trajectory.map(|trajectory| trajectory.velocity as u32)
    }

    pub fn velocity_uu(&self) -> i32 {
        self.velocity.round() as i32
    }

    /// Objects written while individual saving was on.
    pub fn saved(&self) -> &[(u16, u8)] {
        &self.saved
    }

    fn stop_dead(&mut self) {
        self.velocity = 0.0;
        self.homing_left = None;
    }

    /// The torque the motor makes, in the drive's steps of 0.1% of rated torque.
    pub fn torque_steps(&self) -> i64 {
        self.torque.into()
    }

    /// What an object of up to 32 bits holds.
    pub fn u32_object(&self, index: u16, sub: u8) -> u32 {
        let bytes = &self.objects[&(index, sub)];
        let mut word = [0; 4];
        word[..bytes.len()].copy_from_slice(bytes);
        u32::from_le_bytes(word)
    }

    /// The entries of the mapping a sync manager is assigned, as `(object index, bytes)`.
    fn mapped(&self, assign: u16) -> Vec<(u16, usize)> {
        if self.u32_object(assign, 0) == 0 {
            return Vec::new();
        }
        let mapping = self.u32_object(assign, 1) as u16;
        let count = self.u32_object(mapping, 0) as u8;
        (1..=count)
            .map(|sub| {
                let entry = self.u32_object(mapping, sub);
                ((entry >> 16) as u16, (entry & 0xFF) as usize / 8)
            })
            .collect()
    }

    fn statusword(&self) -> u16 {
        // Bit 9 remote and bit 4 voltage enabled are always set.
        let mut word = 0x0210
            | match self.power {
                Power::SwitchOnDisabled => 0x0040,
                Power::ReadyToSwitchOn => 0x0021,
                Power::SwitchedOn => 0x0023,
                Power::OperationEnabled => 0x0027,
                Power::FaultReaction => 0x000F,
                Power::Fault => 0x0008,
            };
        let standing = self.velocity == 0.0;
        let halted = self.controlword & (1 << 8) != 0 && self.halt_effective();
        let (reached, bit12) = match self.mode_display {
            6 => (self.homing_left.is_none() && standing, self.homing_attained),
            _ => {
                let window = f64::from(self.u32_object(0x6067, 0));
                let at_target = match self.trajectory {
                    Some(trajectory) => (self.position - f64::from(trajectory.target)).abs() <= window,
                    None => true,
                };
                // Under Halt the bit says only that the axis stands.
                (standing && (at_target || halted), self.setpoint_ack || self.homing_attained_kept)
            }
        };
        if reached {
            word |= 1 << 10;
        }
        if bit12 {
            word |= 1 << 12;
        }
        if self.mode_display == 6 && self.homing_error {
            word |= 1 << 13;
        }
        word
    }

    /// Halt is defined for option codes 1 and 2 only.
    fn halt_effective(&self) -> bool {
        matches!(self.u32_object(0x605D, 0), 1 | 2)
    }

    fn power_transition(&mut self, controlword: u16, rising: u16) {
        let command = controlword & 0x0F;
        let halt = controlword & (1 << 8) != 0;
        self.power = match self.power {
            Power::Fault if rising & (1 << 7) != 0 => {
                self.alarm = 0;
                Power::SwitchOnDisabled
            }
            Power::FaultReaction => Power::FaultReaction,
            Power::Fault => Power::Fault,
            // With the safe-torque-off input open, Halt holds the state against every command,
            // and without Halt the drive goes to Switch on Disabled.
            power if self.sto_open && halt => power,
            _ if self.sto_open => Power::SwitchOnDisabled,
            _ if command & 0x02 == 0 => Power::SwitchOnDisabled,
            Power::SwitchOnDisabled if command == 0x06 => Power::ReadyToSwitchOn,
            Power::ReadyToSwitchOn if command == 0x07 => Power::SwitchedOn,
            Power::SwitchedOn if command == 0x0F && !self.held_in_switched_on => Power::OperationEnabled,
            Power::SwitchedOn | Power::OperationEnabled if command == 0x06 => Power::ReadyToSwitchOn,
            Power::OperationEnabled if command == 0x07 => Power::SwitchedOn,
            power => power,
        };
        if self.power != Power::OperationEnabled {
            self.stop_dead();
            self.circuit_closed_while_enabled = false;
            self.homing_attained_kept = false;
        }
        if self.power != Power::SwitchedOn {
            self.held_in_switched_on = false;
        }
    }

    /// So much time on what the drive was last told; `rising` are the controlword's bits that
    /// the frame at its start set.
    fn advance(&mut self, rising: u16, seconds: f64) {
        let controlword = self.controlword;
        self.power_transition(controlword, rising);
        if self.power == Power::OperationEnabled {
            if self.sto_open {
                // No torque: the axis stands, the latched setpoint stays.
                self.velocity = 0.0;
                self.homing_left = None;
            } else if self.mode_display == 6 {
                self.homing(controlword, rising, seconds);
            } else if self.mode_display == 1 {
                self.profile_position(controlword, rising, self.setpoint, seconds);
            } else {
                let halted = controlword & (1 << 8) != 0 && self.halt_effective();
                self.torque = 0;
                self.velocity = match self.mode_display {
                    _ if halted => towards(self.velocity, 0.0, self.setpoint.deceleration * seconds),
                    9 => f64::from(self.target_velocity),
                    _ => {
                        self.torque = self.target_torque;
                        let acceleration = f64::from(self.target_torque) * self.acceleration_per_torque;
                        self.velocity + acceleration * seconds
                    }
                };
                self.position += self.velocity * seconds;
            }
        }
    }

    /// The homing as the objects state it.
    fn homing_run(&self) -> HomingRun {
        let method = self.u32_object(0x6098, 0) as u8 as i8;
        let assigned = |switch: &Switch| {
            let function = match switch {
                Switch::PositiveLimit => 1,
                Switch::NegativeLimit => 2,
                Switch::Home => 3,
            };
            (0..6).any(|input| self.u32_object(0x2200 + input, 0) & 0xFF == function)
        };
        HomingRun {
            switch_speed: f64::from(self.u32_object(0x6099, 1)),
            zero_speed: f64::from(self.u32_object(0x6099, 2)),
            acceleration: Some(f64::from(self.u32_object(0x609A, 0))).filter(|acceleration| *acceleration > 0.0),
            stands: method == 35,
            possible: switches_of(method).iter().all(assigned),
        }
    }

    fn homing(&mut self, controlword: u16, rising: u16, seconds: f64) {
        if rising & (1 << 4) != 0 && std::mem::take(&mut self.circuit_closed_while_enabled) {
            self.power = Power::SwitchedOn;
            self.held_in_switched_on = true;
            self.stop_dead();
            return;
        }
        if rising & (1 << 4) != 0 {
            self.homing_attained = false;
            self.homing_error = false;
            self.homing_left = Some(self.homing_periods);
        }
        let Some(left) = self.homing_left else {
            self.velocity = towards(self.velocity, 0.0, self.setpoint.deceleration * seconds);
            return;
        };
        let halted = controlword & (1 << 8) != 0 && self.halt_effective();
        if controlword & (1 << 4) == 0 || halted {
            // Interrupted: no reference.
            self.homing_left = None;
            self.velocity = towards(self.velocity, 0.0, self.setpoint.deceleration * seconds);
        } else if left == 0 {
            self.homing_left = None;
            self.velocity = 0.0;
            if std::mem::take(&mut self.fail_homing) || !self.homing_run().possible {
                self.homing_error = true;
                return;
            }
            self.position = 0.0;
            self.homing_attained = true;
        } else {
            self.homing_left = Some(left - 1);
            self.velocity = -self.homing_run().speed(-self.velocity, left, self.homing_periods, seconds);
        }
    }

    fn profile_position(&mut self, controlword: u16, rising: u16, setpoint: Trajectory, seconds: f64) {
        if rising & (1 << 4) != 0 {
            // Without Change Set Immediately a setpoint waits for the running one; this model
            // acts on it once the axis stands.
            if controlword & (1 << 5) != 0 || self.velocity == 0.0 {
                self.trajectory = Some(setpoint);
            }
            self.setpoint_ack = true;
        } else if controlword & (1 << 4) == 0 {
            self.setpoint_ack = false;
        }

        let halted = controlword & (1 << 8) != 0 && self.halt_effective();
        let Some(trajectory) = self.trajectory else {
            self.velocity = 0.0;
            return;
        };
        let remaining = f64::from(trajectory.target) - self.position;
        let direction = if remaining < 0.0 { -1.0 } else { 1.0 };
        // The speed from which the deceleration ramp still ends on the target.
        let braking = (2.0 * trajectory.deceleration * remaining.abs()).sqrt();
        let wanted = if halted { 0.0 } else { direction * trajectory.velocity.min(braking) };
        let step = if wanted.abs() < self.velocity.abs() || wanted * self.velocity < 0.0 {
            trajectory.deceleration
        } else {
            trajectory.acceleration
        } * seconds;
        self.velocity += (wanted - self.velocity).clamp(-step, step);
        let travel = self.velocity * seconds;
        if !halted && travel.abs() >= remaining.abs() {
            self.position = f64::from(trajectory.target);
            self.velocity = 0.0;
            self.trajectory = None;
        } else {
            self.position += travel;
        }
    }
}

impl SimDevice for SimIx7nh {
    fn identity(&self) -> Identity {
        Identity { name: BUS_NAME.to_owned(), vendor: 0, product: 0, revision: 0 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        let bytes = |assign| self.mapped(assign).iter().map(|(_, bytes)| bytes).sum();
        (bytes(0x1C13), bytes(0x1C12))
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.objects.get(&(index, sub)).cloned().ok_or(ABORT_NO_OBJECT)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        let key = (index, sub);
        let Some(current) = self.objects.get(&key) else {
            return Err(ABORT_NO_OBJECT);
        };
        if let Some(abort) = self.refused.get(&key) {
            return Err(*abort);
        }
        if key == (0x1C33, 1) {
            return Err(ABORT_READ_ONLY);
        }
        if current.len() != data.len() {
            return Err(ABORT_LENGTH);
        }
        if matches!(index, RX_MAPPING | TX_MAPPING) {
            if sub == 0 {
                let limit = if index == TX_MAPPING { self.max_tx_entries } else { MAPPING_ENTRIES };
                if data[0] > limit {
                    return Err(ABORT_PDO_LENGTH);
                }
            } else {
                if self.u32_object(index, 0) != 0 {
                    return Err(ABORT_DEVICE_STATE);
                }
                let entry = u32::from_le_bytes(data.try_into().expect("length checked"));
                if !mappable(index, entry) {
                    return Err(ABORT_NOT_MAPPABLE);
                }
            }
        }
        let saves = index != 0x240E && self.u32_object(0x240E, 0) == 1;
        let before = self.objects.insert(key, data.to_vec());
        if saves {
            self.saved.push(key);
            self.at_power_on.remove(&key);
        } else if let Some(before) = before {
            self.at_power_on.entry(key).or_insert(before);
        }
        if index == 0x2700 && (self.u32_object(0x2700, 0), self.u32_object(0x2701, 0)) == (9, 1) {
            self.restarts += 1;
        }
        Ok(())
    }

    fn register_write(&mut self, address: u16, data: &[u8]) {
        let active = data.first().is_some_and(|byte| byte & 1 != 0);
        match address {
            SM2_ACTIVATE => self.sm2_active = active,
            SM3_ACTIVATE => self.sm3_active = active,
            _ => {}
        }
    }

    /// The reset clears the sync managers, and the power stage goes off.
    fn enter_pre_op(&mut self) {
        self.sm2_active = false;
        self.sm3_active = false;
        self.controlword = 0;
        if !matches!(self.power, Power::Fault | Power::FaultReaction) {
            self.drop_power();
        }
    }

    /// A fault is gone, the position counts from 0 where the axis stands, and there is no
    /// reference.
    fn lose_supply(&mut self) {
        self.objects.append(&mut self.at_power_on);
        self.drop_power();
        self.enter_pre_op();
        self.alarm = 0;
        self.position = 0.0;
        self.trajectory = None;
        self.setpoint_ack = false;
        self.mode_display = 0;
        self.homing_attained = false;
        self.homing_attained_kept = false;
        self.homing_error = false;
        self.circuit_closed_while_enabled = false;
        self.held_in_switched_on = false;
        self.torque = 0;
    }

    /// The SII doesn't enable the process data sync managers, so a master that doesn't
    /// activate them itself is refused.
    fn enter_safe_op(&mut self) -> Result<(), String> {
        if !self.sm2_active {
            return Err("invalid output configuration (AL status code 0x001D)".into());
        }
        if !self.sm3_active {
            return Err("invalid input configuration (AL status code 0x001E)".into());
        }
        self.layout = (self.mapped(0x1C12), self.mapped(0x1C13));
        Ok(())
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        let mut controlword = self.controlword;
        let mut mode = self.mode_display;
        let mut at = 0;
        for &(index, bytes) in self.layout.0.iter().filter(|_| self.answering) {
            let mut word = [0; 4];
            word[..bytes].copy_from_slice(&outputs[at..at + bytes]);
            let value = u32::from_le_bytes(word);
            match index {
                0x6040 => controlword = value as u16,
                0x607A => self.setpoint.target = value as i32,
                0x6081 => self.setpoint.velocity = f64::from(value),
                0x6083 => self.setpoint.acceleration = f64::from(value),
                0x6084 => self.setpoint.deceleration = f64::from(value),
                0x6060 => mode = value as u8 as i8,
                0x60FF => self.target_velocity = value as i32,
                0x6071 => self.target_torque = value as u16 as i16,
                _ => {}
            }
            at += bytes;
        }
        let rising = controlword & !self.controlword;
        self.controlword = controlword;
        if matches!(mode, 1 | 6 | 9 | 10) && mode != self.mode_display {
            self.homing_attained = false;
            self.homing_attained_kept = (self.mode_display, mode) == (6, 1) && self.keeps_homing_attained > 0;
            self.keeps_homing_attained -= u32::from(self.homing_attained_kept);
            self.mode_display = mode;
        }
        self.advance(rising, period.as_secs_f64());

        let statusword = self.statusword() & !std::mem::take(&mut self.hidden_status_bits);
        let mut at = 0;
        for &(index, bytes) in &self.layout.1 {
            let value: u32 = match index {
                0x6041 => u32::from(statusword),
                0x606C => self.velocity_uu() as u32,
                0x6061 => self.mode_display as u8 as u32,
                0x6064 => self.position_uu() as u32,
                0x6077 if self.mode_display == 10 => self.torque as u16 as u32,
                0x6077 => u32::from(self.velocity != 0.0) * 100,
                0x603F => u32::from(self.alarm),
                0x60FD => u32::from(self.sto_open) << 31,
                _ => 0,
            };
            inputs[at..at + bytes].copy_from_slice(&value.to_le_bytes()[..bytes]);
            at += bytes;
        }
    }

    fn without_a_frame(&mut self, passed: Duration) {
        self.advance(0, passed.as_secs_f64());
    }
}

/// As on a machine that ran before: the drive holds the encoder output its table states.
impl SimulatedFamily for Ix7nhFactory {
    fn simulated(&self, _model: &str, config: &AxisConfig) -> Result<Box<dyn SimDevice>, String> {
        let mut drive = SimIx7nh::new();
        if let Some(pulses) = config.encoder_output_pulses {
            drive.store_encoder_output(pulses);
        }
        Ok(Box::new(drive))
    }
}
