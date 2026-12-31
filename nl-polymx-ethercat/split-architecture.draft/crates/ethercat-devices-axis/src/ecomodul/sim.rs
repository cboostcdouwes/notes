//! A simulated ECOMODUL-EtherCAT, written from CiA-402, ETG.1000.6 and the object dictionary
//! manual (20080048-6.92-OBJen-019), not from the driver: the object dictionary with what the
//! module refuses, process data laid out by the mapping and assignment objects (at most 8
//! objects and 32 bytes a PDO), and per axis the power state machine with Quick Stop, homing
//! with its error bit, Profile Position with its setpoint handshake, whose speed and ramps count
//! from the start edge on, the velocity mode, the current mode, and faults.
//!
//! Measured on one module on 2026-12-29 and not in the manual: a fault is cleared only by a Fault
//! Reset bit that stays set for a time, [`FAULT_RESET_HELD_FOR`].
//!
//! Assumed, not read from a document:
//! - mapping entries are writable only while the mapping's count is 0 (ETG.1000.6), assignment
//!   entries only while the assignment's count is 0, and a PDO of axis n maps only axis n's
//!   objects;
//! - the module ships with empty mappings and assignments that count 8 over the two existing
//!   subindices (the bench unit), and refuses SAFE-OP while an assignment counts more PDOs than
//!   it has or names an empty one;
//! - the node IDs in 0x3000:01/02 are [`NODE_IDS`] until a test sets others, and the axis switch 0x3001 refuses any other;
//! - while the axis switch selects axis 2, an SDO to axis 1's copy of a 0x6000-range object
//!   reaches axis 2's (manual 5.2.31.2: the switched axis is addressed with the normal object
//!   set), and axis 2's own copy stays where it is;
//! - the Quick Stop option takes 0..=8; 5..=8 stay in Quick Stop Active at standstill and take
//!   Enable Operation back to Operation Enabled, every other option switches the power stage off
//!   at standstill; a Quick Stop discards the running setpoint;
//! - Velocity Actual (0x606C) is in the profile velocity's unit, inc/64 s;
//! - the velocity mode (3) goes to its target velocity on the profile acceleration and
//!   deceleration (0x6083, 0x6084): the manual's flowchart of the mode (6.1.5) is a figure;
//! - in the current mode (4) the axis accelerates by [`SimEcomodul::acceleration_per_current`]
//!   for each unit of target current, without friction, and statusword bits 10 and 12 stay
//!   clear: the manual gives the mode its setpoint object and nothing more;
//! - a Quick Stop brakes on the profile deceleration in every mode;
//! - a mode is taken in the exchange that requests it, and a change of mode discards the
//!   Profile Position setpoint. Not after a homing: the machine's module went on showing homing
//!   mode with Homing Attained for 40 to 80 ms (2026-12-30), here for [`LEAVES_HOMING_AFTER`];
//! - a homing run takes [`SimEcomodul::homing_periods`] exchanges, ramps on the homing
//!   acceleration and ends at position 0; a failing run ends with the homing error bit after the
//!   same time;
//! - the software position limits (0x607D) are stored but not enforced;
//! - a fault whose cause is still there ([`SimEcomodul::keep_fault`]) outlasts every reset, and
//!   the Fault Reset bit counts from when it is set in the fault state, not from before;
//! - a write the module accepts is kept unless a test says otherwise ([`SimEcomodul::forget`]);
//! - as the worse case, not known of the module: while no frame reaches it, an axis stays in its
//!   power state and goes on with what the last frame told it, a move to its end included. The
//!   object 0x6007 states what it does after a lost connection, reads 0 on the machine, and
//!   whether it covers a silent ring is not known.

use super::{BUS_NAME, EcomodulConfig, EcomodulFactory};
use crate::homing_sim::{HomingRun, Switch, switches_of};
use ethercat_realtime::{ABORT_NO_OBJECT, ABORT_READ_ONLY, Identity, SimDevice, SimulatedFamily};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// Data type does not match, length of service parameter does not match.
const ABORT_LENGTH: u32 = 0x0607_0010;
/// The object cannot be mapped to the PDO.
const ABORT_NOT_MAPPABLE: u32 = 0x0604_0041;
/// The number and length of the mapped objects exceed the PDO length.
const ABORT_PDO_LENGTH: u32 = 0x0604_0042;
/// Value range of parameter exceeded.
const ABORT_RANGE: u32 = 0x0609_0030;
/// Data cannot be transferred in the present device state.
const ABORT_DEVICE_STATE: u32 = 0x0800_0022;

/// The module's axis count, as the 2-axis variant reports it in 0x3000:00.
const AXES: usize = 2;
/// How long the module still shows homing mode, with its axis homed, once another is requested.
pub const LEAVES_HOMING_AFTER: Duration = Duration::from_millis(80);
/// Axis n's node ID, which the axis switch 0x3001 takes.
pub const NODE_IDS: [u16; AXES] = [0x11, 0x12];
/// Axis n's CiA-402 objects lie at 0x6000 + (n - 1) * 0x800, its PDOs at 0x1600/0x1A00 +
/// (n - 1) * 0x10.
const OBJECT_STRIDE: u16 = 0x800;
const PDO_STRIDE: u16 = 0x10;
const RX_PDO: u16 = 0x1600;
const TX_PDO: u16 = 0x1A00;
const RX_ASSIGN: u16 = 0x1C12;
const TX_ASSIGN: u16 = 0x1C13;
const MAPPING_ENTRIES: u8 = 8;
/// The most bytes one PDO holds.
const MAPPING_BYTES: u32 = 32;
/// The objects behind the axis switch: input functions, polarity, end stop current and time.
const SWITCHED: [(u16, u8); 4] = [(0x2169, 1), (0x2170, 1), (0x2699, 1), (0x2699, 2)];

/// Axis 1's mappable objects, with their width in bytes.
const RX_MAPPABLE: [(u16, usize); 8] =
    [(0x6040, 2), (0x607A, 4), (0x6060, 1), (0x6081, 4), (0x6083, 4), (0x6084, 4), (0x60FF, 4), (0x6071, 2)];
const TX_MAPPABLE: [(u16, usize); 5] = [(0x6041, 2), (0x6061, 1), (0x6064, 4), (0x606C, 4), (0x603F, 2)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Power {
    SwitchOnDisabled,
    ReadyToSwitchOn,
    SwitchedOn,
    OperationEnabled,
    QuickStopActive,
    Fault,
}

/// How long the Fault Reset bit (controlword bit 7) has to stay set before the module clears a
/// fault. Measured on one module, with fault 0x5442 after its safety circuit had opened and
/// closed, at a 10 ms period: the bit set for one period cleared the fault in 2 of 14 tries; set
/// for 20 periods it cleared it in 2 of 2, about 110 ms and 80 ms after the bit was set. This is
/// the longer of the two. Likely, and not proven: the module looks at the bit about every
/// 100 ms.
pub const FAULT_RESET_HELD_FOR: Duration = Duration::from_millis(110);

/// A Profile Position setpoint as the start edge latched it, in increments, increments per
/// second and per second squared.
#[derive(Debug, Clone, Copy)]
struct Trajectory {
    target: i32,
    velocity: f64,
    acceleration: f64,
    deceleration: f64,
}

/// One axis of the module.
#[derive(Debug)]
struct SimAxis {
    power: Power,
    /// The controlword of the last exchange, and the one this exchange carries.
    controlword: u16,
    received: u16,
    target_position: i32,
    /// Target Velocity (0x60FF), in inc/64 s.
    target_velocity: i32,
    /// Target Current (0x6071), in the drive's current scale.
    target_current: i16,
    requested_mode: i8,
    mode: i8,
    /// How long another mode has been requested of an axis that shows it is homed.
    leaving_homing: Duration,
    position: f64,
    /// In increments per second.
    velocity: f64,
    /// The latched Profile Position setpoint.
    trajectory: Option<Trajectory>,
    setpoint_ack: bool,
    homing_left: Option<u32>,
    homing_attained: bool,
    homing_error: bool,
    fail_homing: bool,
    error_code: u16,
    /// How long the Fault Reset bit has stayed set since it was set in the fault state; `None`
    /// while it is clear, and while it was set before the fault.
    reset_held: Option<Duration>,
    /// What caused the fault is still there: no reset clears it.
    fault_lasts: bool,
}

impl SimAxis {
    fn new() -> SimAxis {
        SimAxis {
            power: Power::SwitchOnDisabled,
            controlword: 0,
            received: 0,
            target_position: 0,
            target_velocity: 0,
            target_current: 0,
            requested_mode: 0,
            mode: 0,
            leaving_homing: Duration::ZERO,
            position: 0.0,
            velocity: 0.0,
            trajectory: None,
            setpoint_ack: false,
            homing_left: None,
            homing_attained: false,
            homing_error: false,
            fail_homing: false,
            error_code: 0,
            reset_held: None,
            fault_lasts: false,
        }
    }

    fn stop_dead(&mut self) {
        self.velocity = 0.0;
        self.trajectory = None;
        self.homing_left = None;
    }

    fn statusword(&self) -> u16 {
        // Bit 4, voltage enabled, is always set; bit 5 is clear only in Quick Stop Active.
        let mut word = match self.power {
            Power::SwitchOnDisabled => 0x0050,
            Power::ReadyToSwitchOn => 0x0031,
            Power::SwitchedOn => 0x0033,
            Power::OperationEnabled => 0x0037,
            Power::QuickStopActive => 0x0017,
            Power::Fault => 0x0018,
        };
        let standing = self.velocity == 0.0;
        let (reached, bit12) = match self.mode {
            6 => {
                if self.homing_error {
                    word |= 1 << 13;
                }
                (self.homing_left.is_none() && standing, self.homing_attained)
            }
            // The velocity setpoint has been reached; velocity zero reached.
            3 => {
                let off = self.velocity - f64::from(self.target_velocity) / 64.0;
                (off.abs() < 0.5, standing)
            }
            4 => (false, false),
            _ => {
                let at_target =
                    self.trajectory.is_none_or(|trajectory| (self.position - f64::from(trajectory.target)).abs() < 0.5);
                (standing && at_target, self.setpoint_ack)
            }
        };
        if reached {
            word |= 1 << 10;
        }
        if bit12 {
            word |= 1 << 12;
        }
        word
    }
}

/// The parameters an axis moves with, read from its objects, in increments per second and per
/// second squared.
#[derive(Debug, Clone, Copy)]
struct Ramp {
    velocity: f64,
    acceleration: f64,
    deceleration: f64,
    homing: HomingRun,
    quick_stop_option: i16,
}

pub struct SimEcomodul {
    objects: BTreeMap<(u16, u8), Vec<u8>>,
    /// The objects behind the axis switch, per axis.
    switched: [BTreeMap<(u16, u8), Vec<u8>>; AXES],
    read_only: BTreeSet<(u16, u8)>,
    /// Writes a test makes the module refuse, with the abort code.
    refused: BTreeMap<(u16, u8), u32>,
    /// Writes a test makes the module accept without keeping.
    forgotten: BTreeSet<(u16, u8)>,
    /// The process data layout `(outputs, inputs)` as `(object index, bytes)`, fixed when the
    /// module enters SAFE-OP.
    layout: (Vec<(u16, usize)>, Vec<(u16, usize)>),
    axes: [SimAxis; AXES],
    /// How many exchanges a homing run takes.
    pub homing_periods: u32,
    /// The acceleration, in increments/s², that one unit of target current gives an axis in the
    /// current mode.
    pub acceleration_per_current: f64,
    answering: bool,
    /// Bits the next statusword lacks.
    hidden_status_bits: u16,
}

impl Default for SimEcomodul {
    fn default() -> SimEcomodul {
        SimEcomodul::new()
    }
}

/// The axis whose copy of a 0x6000-range object `index` is, and axis 1's index for it.
fn axis_object(index: u16) -> Option<(usize, u16)> {
    if !(0x6000..0x6000 + OBJECT_STRIDE * AXES as u16).contains(&index) {
        return None;
    }
    let axis = usize::from((index - 0x6000) / OBJECT_STRIDE);
    Some((axis, index - axis as u16 * OBJECT_STRIDE))
}

/// The axis and direction of a mapping object: `Some((axis, receive))`.
fn mapping_object(index: u16) -> Option<(usize, bool)> {
    (0..AXES).find_map(|axis| {
        let offset = axis as u16 * PDO_STRIDE;
        if index == RX_PDO + offset {
            Some((axis, true))
        } else if index == TX_PDO + offset {
            Some((axis, false))
        } else {
            None
        }
    })
}

fn value(bytes: &[u8]) -> u32 {
    let mut word = [0; 4];
    word[..bytes.len()].copy_from_slice(bytes);
    u32::from_le_bytes(word)
}

impl SimEcomodul {
    pub fn new() -> SimEcomodul {
        let mut objects = BTreeMap::new();
        let mut object = |index: u16, sub: u8, value: &[u8]| {
            objects.insert((index, sub), value.to_vec());
        };
        object(0x3000, 0, &[AXES as u8]);
        for (axis, id) in NODE_IDS.iter().enumerate() {
            object(0x3000, axis as u8 + 1, &id.to_le_bytes());
        }
        object(0x3001, 0, &[NODE_IDS[0] as u8]);
        for axis in 0..AXES as u16 {
            let at = |index: u16| index + axis * OBJECT_STRIDE;
            // Factory values.
            object(at(0x6040), 0, &0u16.to_le_bytes());
            object(at(0x6041), 0, &0u16.to_le_bytes());
            object(at(0x603F), 0, &0u16.to_le_bytes());
            object(at(0x6060), 0, &0i8.to_le_bytes());
            object(at(0x6061), 0, &0i8.to_le_bytes());
            object(at(0x6064), 0, &0i32.to_le_bytes());
            object(at(0x606C), 0, &0i32.to_le_bytes());
            object(at(0x607A), 0, &0i32.to_le_bytes());
            object(at(0x60FF), 0, &0i32.to_le_bytes());
            object(at(0x6071), 0, &0i16.to_le_bytes());
            object(at(0x605A), 0, &2i16.to_le_bytes());
            object(at(0x607D), 1, &i32::MIN.to_le_bytes());
            object(at(0x607D), 2, &i32::MAX.to_le_bytes());
            object(at(0x6081), 0, &640_000u32.to_le_bytes());
            object(at(0x6083), 0, &10_000u32.to_le_bytes());
            object(at(0x6084), 0, &10_000u32.to_le_bytes());
            object(at(0x608F), 1, &4096u32.to_le_bytes());
            object(at(0x608F), 2, &1u32.to_le_bytes());
            object(at(0x6098), 0, &34i8.to_le_bytes());
            object(at(0x6099), 1, &64_000u32.to_le_bytes());
            object(at(0x6099), 2, &6_400u32.to_le_bytes());
            object(at(0x609A), 0, &10_000u32.to_le_bytes());
            for pdo in [RX_PDO, TX_PDO] {
                let pdo = pdo + axis * PDO_STRIDE;
                object(pdo, 0, &[0]);
                for sub in 1..=MAPPING_ENTRIES {
                    object(pdo, sub, &0u32.to_le_bytes());
                }
            }
        }
        for (assign, pdo) in [(RX_ASSIGN, RX_PDO), (TX_ASSIGN, TX_PDO)] {
            object(assign, 0, &[8]);
            for axis in 0..AXES as u16 {
                object(assign, axis as u8 + 1, &(pdo + axis * PDO_STRIDE).to_le_bytes());
            }
        }
        let switched = std::array::from_fn(|_| {
            SWITCHED
                .iter()
                .map(|&(index, sub)| {
                    let width = if index == 0x2699 { 2 } else { 4 };
                    ((index, sub), vec![0; width])
                })
                .collect()
        });
        let mut read_only = BTreeSet::from([(0x3000, 0), (0x3000, 1), (0x3000, 2)]);
        for axis in 0..AXES as u16 {
            for index in [0x6041, 0x6061, 0x6064, 0x606C, 0x603F] {
                read_only.insert((index + axis * OBJECT_STRIDE, 0));
            }
        }
        SimEcomodul {
            objects,
            switched,
            read_only,
            refused: BTreeMap::new(),
            forgotten: BTreeSet::new(),
            layout: (Vec::new(), Vec::new()),
            axes: std::array::from_fn(|_| SimAxis::new()),
            homing_periods: 20,
            acceleration_per_current: 100.0,
            answering: true,
            hidden_status_bits: 0,
        }
    }

    /// Gives the axes other node IDs than [`NODE_IDS`].
    pub fn set_node_ids(&mut self, ids: [u16; AXES]) {
        for (sub, id) in (1..).zip(ids) {
            self.objects.insert((0x3000, sub), id.to_le_bytes().to_vec());
        }
        self.objects.insert((0x3001, 0), vec![ids[0] as u8]);
    }

    fn node_ids(&self) -> [u16; AXES] {
        [1, 2].map(|sub| self.object(0x3000, sub) as u16)
    }

    /// A module of another variant, which reports `count` axes in 0x3000:00.
    pub fn set_axis_count(&mut self, count: u8) {
        self.objects.insert((0x3000, 0), vec![count]);
    }

    /// Makes the module refuse every write to this object.
    pub fn refuse_write(&mut self, index: u16, sub: u8) {
        self.refused.insert((index, sub), ABORT_NOT_MAPPABLE);
    }

    /// Makes the module accept writes to this object without keeping them. For an object behind
    /// the axis switch, on every axis.
    pub fn forget(&mut self, index: u16, sub: u8) {
        self.forgotten.insert((index, sub));
    }

    /// Axis `axis` (counted from 1) trips with this error code.
    pub fn inject_fault(&mut self, axis: usize, error_code: u16) {
        let axis = &mut self.axes[axis - 1];
        axis.error_code = error_code;
        axis.power = Power::Fault;
        axis.stop_dead();
    }

    /// Whether what caused axis `axis`'s fault is still there, so that no reset clears it.
    pub fn keep_fault(&mut self, axis: usize, lasts: bool) {
        self.axes[axis - 1].fault_lasts = lasts;
    }

    /// Axis `axis`'s next homing run ends in the homing error.
    pub fn fail_next_homing(&mut self, axis: usize) {
        self.axes[axis - 1].fail_homing = true;
    }

    /// The next statusword lacks these bits.
    pub fn hide_status_bits(&mut self, bits: u16) {
        self.hidden_status_bits = bits;
    }

    /// Whether the module acts on what the ring sends it. While it does not, it goes on with
    /// what it was last told and still reports.
    pub fn set_answering(&mut self, answering: bool) {
        self.answering = answering;
    }

    /// Takes axis `axis`'s power stage off, as a lost enable signal would.
    pub fn drop_power(&mut self, axis: usize) {
        let axis = &mut self.axes[axis - 1];
        axis.power = Power::SwitchOnDisabled;
        axis.stop_dead();
    }

    /// The module brakes axis `axis` by a Quick Stop of its own, as it can at a limit switch.
    pub fn quick_stop(&mut self, axis: usize) {
        let axis = &mut self.axes[axis - 1];
        axis.trajectory = None;
        axis.homing_left = None;
        axis.power = Power::QuickStopActive;
    }

    pub fn position(&self, axis: usize) -> i32 {
        self.axes[axis - 1].position.round() as i32
    }

    /// The speed of the Profile Position setpoint axis `axis` has latched, in increments per
    /// second.
    pub fn setpoint_speed(&self, axis: usize) -> Option<u32> {
        self.axes[axis - 1].trajectory.map(|trajectory| trajectory.velocity as u32)
    }

    /// Whether axis `axis`'s power stage is on.
    pub fn powered(&self, axis: usize) -> bool {
        matches!(self.axes[axis - 1].power, Power::OperationEnabled | Power::QuickStopActive)
    }

    /// Axis `axis`'s copy of an object behind the axis switch.
    pub fn switched(&self, axis: usize, index: u16, sub: u8) -> u32 {
        value(&self.switched[axis - 1][&(index, sub)])
    }

    fn object(&self, index: u16, sub: u8) -> u32 {
        value(&self.objects[&(index, sub)])
    }

    /// The axis the axis switch selects now.
    fn selected(&self) -> usize {
        let node = self.object(0x3001, 0) as u16;
        self.node_ids().iter().position(|id| *id == node).expect("the axis switch takes only node IDs")
    }

    /// The object an SDO to `index` reaches: of the 0x6000-range objects without an offset, the
    /// copy of the axis the axis switch selects.
    fn addressed(&self, index: u16) -> u16 {
        match axis_object(index) {
            Some((0, base)) => base + self.selected() as u16 * OBJECT_STRIDE,
            _ => index,
        }
    }

    /// The entries of the PDOs assigned to a sync manager, as `(object index, bytes)`, or
    /// `None` for an assignment the module cannot lay out.
    fn mapped(&self, assign: u16) -> Option<Vec<(u16, usize)>> {
        let count = self.object(assign, 0) as u8;
        let mut entries = Vec::new();
        for sub in 1..=count {
            let pdo = self.objects.get(&(assign, sub))?;
            let pdo = value(pdo) as u16;
            let mapped = self.object(pdo, 0) as u8;
            if mapped == 0 {
                return None;
            }
            for sub in 1..=mapped {
                let entry = self.object(pdo, sub);
                entries.push(((entry >> 16) as u16, (entry & 0xFF) as usize / 8));
            }
        }
        Some(entries)
    }

    fn ramp(&self, axis: usize) -> Ramp {
        let at = |index: u16| index + axis as u16 * OBJECT_STRIDE;
        Ramp {
            velocity: f64::from(self.object(at(0x6081), 0)) / 64.0,
            acceleration: f64::from(self.object(at(0x6083), 0)) * 16.0,
            deceleration: f64::from(self.object(at(0x6084), 0)) * 16.0,
            homing: self.homing_run(axis),
            quick_stop_option: self.object(at(0x605A), 0) as u16 as i16,
        }
    }

    /// The homing as the axis's objects state it. The module's numbers from 32 up are one below
    /// CiA 402's; its own for driving into a stop need the end stop current (0x2699:01).
    fn homing_run(&self, axis: usize) -> HomingRun {
        let at = |index: u16| index + axis as u16 * OBJECT_STRIDE;
        let method = self.object(at(0x6098), 0) as u8 as i8;
        let functions = value(&self.switched[axis][&(0x2169, 1)]);
        let assigned = |switch: &Switch| {
            let function = match switch {
                Switch::PositiveLimit => 3,
                Switch::NegativeLimit => 4,
                Switch::Home => 5,
            };
            (0..8).any(|input| functions >> (4 * input) & 0xF == function)
        };
        let finds_a_stop = value(&self.switched[axis][&(0x2699, 1)]) > 0;
        HomingRun {
            switch_speed: f64::from(self.object(at(0x6099), 1)) / 64.0,
            zero_speed: f64::from(self.object(at(0x6099), 2)) / 64.0,
            acceleration: Some(f64::from(self.object(at(0x609A), 0)) * 16.0),
            stands: method == 34,
            possible: match method {
                -1 | -2 | -17 | -18 => finds_a_stop,
                method => switches_of(method).iter().all(assigned),
            },
        }
    }

    /// A write the module refuses for its value, with the abort code.
    fn check_range(&self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        let raw = value(data);
        let base = axis_object(index).map_or(index, |(_, base)| base);
        let within = match (base, sub) {
            (0x6081, 0) | (0x6099, _) => raw <= (1 << 29) - 1,
            (0x6083 | 0x6084 | 0x609A, 0) => (1..=(1 << 29) - 1).contains(&raw),
            (0x6098, 0) => matches!(raw as u8 as i8, 1..=34 | -18..=-1),
            (0x605A, 0) => (0..=8).contains(&(raw as u16 as i16)),
            (0x608F, 1) => (1..=i32::MAX as u32).contains(&raw),
            (0x2699, 1) => raw <= 16383,
            (0x2699, 2) => raw <= 1023,
            (0x3001, 0) => self.node_ids().contains(&(raw as u16)),
            _ => true,
        };
        if within { Ok(()) } else { Err(ABORT_RANGE) }
    }

    fn write_mapping(&self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        let (axis, receive) = mapping_object(index).expect("a mapping object");
        if sub == 0 {
            let bits: u32 = (1..=data[0].min(MAPPING_ENTRIES)).map(|entry| self.object(index, entry) & 0xFF).sum();
            if data[0] > MAPPING_ENTRIES || bits > MAPPING_BYTES * 8 {
                return Err(ABORT_PDO_LENGTH);
            }
            return Ok(());
        }
        if self.object(index, 0) != 0 {
            return Err(ABORT_DEVICE_STATE);
        }
        let entry = value(data);
        if entry == 0 {
            return Ok(());
        }
        let (object, entry_sub, bits) = ((entry >> 16) as u16, (entry >> 8) as u8, (entry & 0xFF) as usize);
        let mappable: &[(u16, usize)] = if receive { &RX_MAPPABLE } else { &TX_MAPPABLE };
        let fits = axis_object(object).is_some_and(|(owner, base)| {
            owner == axis && entry_sub == 0 && mappable.iter().any(|&(index, bytes)| index == base && bytes * 8 == bits)
        });
        if fits { Ok(()) } else { Err(ABORT_NOT_MAPPABLE) }
    }

    fn write_assignment(&self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        if sub == 0 {
            if usize::from(data[0]) > AXES {
                return Err(ABORT_PDO_LENGTH);
            }
            return Ok(());
        }
        if self.object(index, 0) != 0 {
            return Err(ABORT_DEVICE_STATE);
        }
        let first = if index == RX_ASSIGN { RX_PDO } else { TX_PDO };
        let pdo = value(data) as u16;
        let known = (0..AXES as u16).any(|axis| pdo == first + axis * PDO_STRIDE);
        if known { Ok(()) } else { Err(ABORT_RANGE) }
    }

    /// One axis's period: the power state machine, then the mode's motion.
    fn advance(&mut self, number: usize, period: Duration) {
        let seconds = period.as_secs_f64();
        let ramp = self.ramp(number);
        let homing_periods = self.homing_periods;
        let per_current = self.acceleration_per_current;
        let axis = &mut self.axes[number];
        let controlword = axis.received;
        let rising = controlword & !axis.controlword;
        axis.controlword = controlword;
        let asks_for_another = matches!(axis.requested_mode, 1 | 3 | 4 | 6) && axis.mode != axis.requested_mode;
        let shows_homed = axis.mode == 6 && axis.homing_attained;
        if asks_for_another && shows_homed && axis.leaving_homing < LEAVES_HOMING_AFTER {
            axis.leaving_homing += period;
        } else {
            axis.leaving_homing = Duration::ZERO;
            if asks_for_another {
                axis.mode = axis.requested_mode;
                axis.trajectory = None;
            }
        }
        power_transition(axis, controlword, rising, ramp, period);
        match axis.power {
            Power::OperationEnabled if axis.mode == 6 => {
                axis.trajectory = None;
                homing(axis, controlword, rising, ramp, homing_periods, seconds);
            }
            Power::OperationEnabled if axis.mode == 1 => {
                profile_position(axis, controlword, rising, ramp, seconds);
            }
            Power::OperationEnabled if axis.mode == 3 => velocity_mode(axis, ramp, seconds),
            Power::OperationEnabled if axis.mode == 4 => {
                axis.velocity += f64::from(axis.target_current) * per_current * seconds;
                axis.position += axis.velocity * seconds;
            }
            Power::QuickStopActive => {
                axis.homing_left = None;
                brake(axis, ramp.deceleration, seconds);
                if axis.velocity == 0.0 && !(5..=8).contains(&ramp.quick_stop_option) {
                    axis.power = Power::SwitchOnDisabled;
                }
            }
            _ => {}
        }
    }
}

/// CiA-402 power state transitions on the controlword's command bits, in an exchange that
/// stands for `period`. A fault is left once the Fault Reset bit has stayed set for
/// [`FAULT_RESET_HELD_FOR`].
fn power_transition(axis: &mut SimAxis, controlword: u16, rising: u16, ramp: Ramp, period: Duration) {
    axis.reset_held = match (axis.power, controlword & 0x80 != 0) {
        (Power::Fault, true) if rising & 0x80 != 0 => Some(period),
        (Power::Fault, true) => axis.reset_held.map(|held| held + period),
        _ => None,
    };
    let shutdown = controlword & 0x87 == 0x06;
    let switch_on = controlword & 0x8F == 0x07;
    let enable_operation = controlword & 0x8F == 0x0F;
    let disable_voltage = controlword & 0x82 == 0x00;
    let quick_stop = controlword & 0x86 == 0x02;
    axis.power = match axis.power {
        Power::Fault if !axis.fault_lasts && axis.reset_held.is_some_and(|held| held >= FAULT_RESET_HELD_FOR) => {
            axis.error_code = 0;
            axis.reset_held = None;
            Power::SwitchOnDisabled
        }
        Power::Fault => Power::Fault,
        _ if disable_voltage => Power::SwitchOnDisabled,
        Power::ReadyToSwitchOn | Power::SwitchedOn if quick_stop => Power::SwitchOnDisabled,
        Power::OperationEnabled if quick_stop => {
            axis.trajectory = None;
            Power::QuickStopActive
        }
        Power::QuickStopActive
            if enable_operation && axis.velocity == 0.0 && (5..=8).contains(&ramp.quick_stop_option) =>
        {
            Power::OperationEnabled
        }
        Power::SwitchOnDisabled if shutdown => Power::ReadyToSwitchOn,
        Power::ReadyToSwitchOn if switch_on => Power::SwitchedOn,
        Power::SwitchedOn if enable_operation => Power::OperationEnabled,
        Power::SwitchedOn | Power::OperationEnabled if shutdown => Power::ReadyToSwitchOn,
        Power::OperationEnabled if switch_on => Power::SwitchedOn,
        power => power,
    };
    if !matches!(axis.power, Power::OperationEnabled | Power::QuickStopActive) {
        axis.stop_dead();
    }
}

fn homing(axis: &mut SimAxis, controlword: u16, rising: u16, ramp: Ramp, homing_periods: u32, seconds: f64) {
    if rising & (1 << 4) != 0 {
        axis.homing_attained = false;
        axis.homing_error = false;
        axis.homing_left = Some(homing_periods);
    }
    let Some(left) = axis.homing_left else {
        return;
    };
    if controlword & (1 << 4) == 0 {
        // Interrupted: no reference.
        axis.homing_left = None;
        axis.velocity = 0.0;
    } else if left == 0 {
        axis.homing_left = None;
        axis.velocity = 0.0;
        if std::mem::take(&mut axis.fail_homing) || !ramp.homing.possible {
            axis.homing_error = true;
        } else {
            axis.position = 0.0;
            axis.homing_attained = true;
        }
    } else {
        axis.homing_left = Some(left - 1);
        axis.velocity = ramp.homing.speed(axis.velocity, left, homing_periods, seconds);
        axis.position += axis.velocity * seconds;
    }
}

fn profile_position(axis: &mut SimAxis, controlword: u16, rising: u16, ramp: Ramp, seconds: f64) {
    if rising & (1 << 4) != 0 {
        // Without Change Set Immediately a setpoint waits for the running one; this model
        // acts on it once the axis stands.
        if controlword & (1 << 5) != 0 || axis.velocity == 0.0 {
            axis.trajectory = Some(Trajectory {
                target: axis.target_position,
                velocity: ramp.velocity,
                acceleration: ramp.acceleration,
                deceleration: ramp.deceleration,
            });
        }
        axis.setpoint_ack = true;
    } else if controlword & (1 << 4) == 0 {
        axis.setpoint_ack = false;
    }
    let Some(trajectory) = axis.trajectory else {
        axis.velocity = 0.0;
        return;
    };
    let remaining = f64::from(trajectory.target) - axis.position;
    let direction = if remaining < 0.0 { -1.0 } else { 1.0 };
    // The speed from which the deceleration ramp still ends on the target.
    let braking = (2.0 * trajectory.deceleration * remaining.abs()).sqrt();
    let wanted = direction * trajectory.velocity.min(braking);
    ramp_towards(axis, wanted, trajectory.acceleration, trajectory.deceleration, seconds);
    let travel = axis.velocity * seconds;
    if travel.abs() >= remaining.abs() {
        axis.position = f64::from(trajectory.target);
        axis.velocity = 0.0;
    } else {
        axis.position += travel;
    }
}

/// One period of the velocity mode: towards the target velocity on the profile ramps.
fn velocity_mode(axis: &mut SimAxis, ramp: Ramp, seconds: f64) {
    let wanted = f64::from(axis.target_velocity) / 64.0;
    ramp_towards(axis, wanted, ramp.acceleration, ramp.deceleration, seconds);
    axis.position += axis.velocity * seconds;
}

/// Changes the axis's velocity towards `wanted` by one period of the ramp that applies: the
/// deceleration where it slows down or turns around, the acceleration otherwise.
fn ramp_towards(axis: &mut SimAxis, wanted: f64, acceleration: f64, deceleration: f64, seconds: f64) {
    let slowing = wanted.abs() < axis.velocity.abs() || wanted * axis.velocity < 0.0;
    let step = if slowing { deceleration } else { acceleration } * seconds;
    axis.velocity += (wanted - axis.velocity).clamp(-step, step);
}

/// Decelerate to standstill.
fn brake(axis: &mut SimAxis, deceleration: f64, seconds: f64) {
    let step = deceleration * seconds;
    if axis.velocity.abs() <= step {
        axis.velocity = 0.0;
    } else {
        axis.velocity -= axis.velocity.signum() * step;
    }
    axis.position += axis.velocity * seconds;
}

impl SimDevice for SimEcomodul {
    fn identity(&self) -> Identity {
        Identity { name: BUS_NAME.to_owned(), vendor: 0x004A_4154, product: 0x4D4F_44E2, revision: 11 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        let bytes = |assign| self.mapped(assign).map_or(0, |entries| entries.iter().map(|(_, bytes)| bytes).sum());
        (bytes(TX_ASSIGN), bytes(RX_ASSIGN))
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        if SWITCHED.contains(&(index, sub)) {
            return Ok(self.switched[self.selected()][&(index, sub)].clone());
        }
        self.objects.get(&(self.addressed(index), sub)).cloned().ok_or(ABORT_NO_OBJECT)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        let index = self.addressed(index);
        let key = (index, sub);
        let switched = SWITCHED.contains(&key);
        let current = if switched {
            &self.switched[self.selected()][&key]
        } else {
            self.objects.get(&key).ok_or(ABORT_NO_OBJECT)?
        };
        if let Some(abort) = self.refused.get(&key) {
            return Err(*abort);
        }
        if self.read_only.contains(&key) {
            return Err(ABORT_READ_ONLY);
        }
        if current.len() != data.len() {
            return Err(ABORT_LENGTH);
        }
        self.check_range(index, sub, data)?;
        if mapping_object(index).is_some() {
            self.write_mapping(index, sub, data)?;
        }
        if matches!(index, RX_ASSIGN | TX_ASSIGN) {
            self.write_assignment(index, sub, data)?;
        }
        if self.forgotten.contains(&key) {
            return Ok(());
        }
        if switched {
            let selected = self.selected();
            self.switched[selected].insert(key, data.to_vec());
        } else {
            self.objects.insert(key, data.to_vec());
        }
        Ok(())
    }

    /// The power stages go off.
    fn enter_pre_op(&mut self) {
        for axis in &mut self.axes {
            axis.controlword = 0;
            axis.received = 0;
            if axis.power != Power::Fault {
                axis.power = Power::SwitchOnDisabled;
                axis.stop_dead();
            }
        }
    }

    /// Every object has its factory value, faults are gone, each position counts from 0 where
    /// the axis stands, and no axis has a reference.
    fn lose_supply(&mut self) {
        let SimEcomodul { objects, switched, axes, .. } = SimEcomodul::new();
        self.objects = objects;
        self.switched = switched;
        self.axes = axes;
    }

    /// An assignment the module cannot lay out is refused.
    fn enter_safe_op(&mut self) -> Result<(), String> {
        let (Some(outputs), Some(inputs)) = (self.mapped(RX_ASSIGN), self.mapped(TX_ASSIGN)) else {
            return Err("invalid output or input configuration (AL status code 0x001D)".into());
        };
        self.layout = (outputs, inputs);
        Ok(())
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        let mut at = 0;
        for &(index, bytes) in self.layout.0.iter().filter(|_| self.answering) {
            let received = &outputs[at..at + bytes];
            let raw = value(received);
            // Process data writes its object, which is where the ramps are read from.
            if let Some(object) = self.objects.get_mut(&(index, 0)) {
                object.copy_from_slice(received);
            }
            if let Some((number, base)) = axis_object(index) {
                let axis = &mut self.axes[number];
                match base {
                    0x6040 => axis.received = raw as u16,
                    0x607A => axis.target_position = raw as i32,
                    0x6060 => axis.requested_mode = raw as u8 as i8,
                    0x60FF => axis.target_velocity = raw as i32,
                    0x6071 => axis.target_current = raw as u16 as i16,
                    _ => {}
                }
            }
            at += bytes;
        }
        for number in 0..AXES {
            self.advance(number, period);
        }
        let hidden = std::mem::take(&mut self.hidden_status_bits);
        let mut at = 0;
        for &(index, bytes) in &self.layout.1 {
            let raw: u32 = match axis_object(index) {
                Some((number, base)) => {
                    let axis = &self.axes[number];
                    match base {
                        0x6041 => u32::from(axis.statusword() & !hidden),
                        0x6061 => axis.mode as u8 as u32,
                        0x6064 => axis.position.round() as i32 as u32,
                        0x606C => (axis.velocity * 64.0).round() as i32 as u32,
                        0x603F => u32::from(axis.error_code),
                        _ => 0,
                    }
                }
                None => 0,
            };
            inputs[at..at + bytes].copy_from_slice(&raw.to_le_bytes()[..bytes]);
            at += bytes;
        }
    }

    fn without_a_frame(&mut self, passed: Duration) {
        for number in 0..AXES {
            self.advance(number, passed);
        }
    }
}

impl SimulatedFamily for EcomodulFactory {
    fn simulated(&self, _model: &str, _config: &EcomodulConfig) -> Result<Box<dyn SimDevice>, String> {
        Ok(Box::new(SimEcomodul::new()))
    }
}
