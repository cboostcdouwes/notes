//! A simulated ECOMODUL-EtherCAT, written from CiA-402, ETG.1000.6 and the object dictionary
//! manual (20080048-6.92-OBJen-019), not from the driver: the object dictionary with what the
//! module refuses, process data laid out by the mapping and assignment objects (at most 8
//! objects a PDO), and per axis the power state machine with Quick Stop, homing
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
//! - a controlword with the Fault Reset bit carries no command;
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
use crate::cia402_sim::{Command, Homing, Power, Setpoint, SimAxis, mode_bits};
use crate::homing_sim::{HomingRun, Switch, switches_of};
use ethercat_realtime::coe_sim::{
    ABORT_NOT_MAPPABLE, ABORT_RANGE, INPUT_ASSIGNMENT, OUTPUT_ASSIGNMENT, Objects, OwnRule, number,
};
use ethercat_realtime::{Identity, SimDevice, SimulatedFamily};
use std::time::Duration;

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
const MAPPING_ENTRIES: u8 = 8;

/// Axis 1's mappable objects, as entries of a mapping.
const RX_MAPPABLE: [u32; 8] =
    [0x6040_0010, 0x607A_0020, 0x6060_0008, 0x6081_0020, 0x6083_0020, 0x6084_0020, 0x60FF_0020, 0x6071_0010];
const TX_MAPPABLE: [u32; 5] = [0x6041_0010, 0x6061_0008, 0x6064_0020, 0x606C_0020, 0x603F_0010];

/// How long the Fault Reset bit (controlword bit 7) has to stay set before the module clears a
/// fault. Measured on one module, with fault 0x5442 after its safety circuit had opened and
/// closed, at a 10 ms period: the bit set for one period cleared the fault in 2 of 14 tries; set
/// for 20 periods it cleared it in 2 of 2, about 110 ms and 80 ms after the bit was set. This is
/// the longer of the two. Likely, and not proven: the module looks at the bit about every
/// 100 ms.
pub const FAULT_RESET_HELD_FOR: Duration = Duration::from_millis(110);

/// One axis of the module.
#[derive(Debug, Default)]
struct ModuleAxis {
    cia402: SimAxis,
    requested_mode: i8,
    /// How long another mode has been requested of an axis that shows it is homed.
    leaving_homing: Duration,
}

impl ModuleAxis {
    /// Takes the requested mode, after a homing only [`LEAVES_HOMING_AFTER`] it was requested.
    fn change_mode(&mut self, period: Duration) {
        let asks_for_another = matches!(self.requested_mode, 1 | 3 | 4 | 6) && self.cia402.mode != self.requested_mode;
        let shows_homed = self.cia402.mode == 6 && self.cia402.homing_attained;
        if asks_for_another && shows_homed && self.leaving_homing < LEAVES_HOMING_AFTER {
            self.leaving_homing += period;
            return;
        }
        self.leaving_homing = Duration::ZERO;
        if asks_for_another {
            self.cia402.mode = self.requested_mode;
        }
    }
}

pub struct SimEcomodul {
    objects: Objects,
    /// The objects behind the axis switch, per axis.
    switched: [Objects; AXES],
    axes: [ModuleAxis; AXES],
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

impl SimEcomodul {
    pub fn new() -> SimEcomodul {
        let mut objects = Objects::default();
        objects.set(0x3000, 0, AXES as u8);
        objects.read_only(0x3000);
        for axis in 0..AXES as u16 {
            let at = |index: u16| index + axis * OBJECT_STRIDE;
            // Factory values.
            objects.set(at(0x6040), 0, 0u16);
            objects.set(at(0x6060), 0, 0i8);
            objects.set(at(0x607A), 0, 0i32);
            objects.set(at(0x60FF), 0, 0i32);
            objects.set(at(0x6071), 0, 0i16);
            objects.set(at(0x605A), 0, 2i16);
            objects.set(at(0x607D), 1, i32::MIN);
            objects.set(at(0x607D), 2, i32::MAX);
            objects.set(at(0x6081), 0, 640_000u32);
            objects.set(at(0x6083), 0, 10_000u32);
            objects.set(at(0x6084), 0, 10_000u32);
            objects.set(at(0x608F), 1, 4096u32);
            objects.set(at(0x608F), 2, 1u32);
            objects.set(at(0x6098), 0, 34i8);
            objects.set(at(0x6099), 1, 64_000u32);
            objects.set(at(0x6099), 2, 6_400u32);
            objects.set(at(0x609A), 0, 10_000u32);
            // What the axis reports.
            objects.set(at(0x6041), 0, 0u16);
            objects.set(at(0x603F), 0, 0u16);
            objects.set(at(0x6061), 0, 0i8);
            objects.set(at(0x6064), 0, 0i32);
            objects.set(at(0x606C), 0, 0i32);
            for index in [0x6041, 0x603F, 0x6061, 0x6064, 0x606C] {
                objects.read_only(at(index));
            }
        }
        for (assignment, first, mappable) in
            [(OUTPUT_ASSIGNMENT, RX_PDO, &RX_MAPPABLE[..]), (INPUT_ASSIGNMENT, TX_PDO, &TX_MAPPABLE[..])]
        {
            let pdos: [u16; AXES] = std::array::from_fn(|axis| first + axis as u16 * PDO_STRIDE);
            for (axis, pdo) in (0..).zip(pdos) {
                let offset = u32::from(axis * OBJECT_STRIDE) << 16;
                objects.list::<u32>(pdo, MAPPING_ENTRIES, &[], move |entry| {
                    entry == 0 || mappable.iter().any(|object| object + offset == entry)
                });
            }
            objects.list(assignment, AXES as u8, &pdos, move |pdo| pdos.contains(&(pdo as u16)));
            objects.set(assignment, 0, 8u8);
        }
        let switched = std::array::from_fn(|_| {
            let mut objects = Objects::default();
            // Input functions, polarity, end stop current and time.
            objects.set(0x2169, 1, 0u32);
            objects.set(0x2170, 1, 0u32);
            objects.set(0x2699, 1, 0u16);
            objects.set(0x2699, 2, 0u16);
            objects
        });
        let mut module = SimEcomodul {
            objects,
            switched,
            axes: Default::default(),
            homing_periods: 20,
            acceleration_per_current: 100.0,
            answering: true,
            hidden_status_bits: 0,
        };
        module.set_node_ids(NODE_IDS);
        module
    }

    /// Gives the axes other node IDs than [`NODE_IDS`].
    pub fn set_node_ids(&mut self, ids: [u16; AXES]) {
        for (sub, id) in (1..).zip(ids) {
            self.objects.set(0x3000, sub, id);
        }
        self.objects.set(0x3001, 0, ids[0] as u8);
    }

    fn node_ids(&self) -> [u16; AXES] {
        [1, 2].map(|sub| self.object(0x3000, sub) as u16)
    }

    /// A module of another variant, which reports `count` axes in 0x3000:00.
    pub fn set_axis_count(&mut self, count: u8) {
        self.objects.set(0x3000, 0, count);
    }

    /// Makes the module refuse every write to this object.
    pub fn refuse_write(&mut self, index: u16, sub: u8) {
        self.every_copy().for_each(|objects| objects.refuse_write(index, sub, ABORT_NOT_MAPPABLE));
    }

    /// Makes the module accept writes to this object without keeping them. For an object behind
    /// the axis switch, on every axis.
    pub fn forget(&mut self, index: u16, sub: u8) {
        self.every_copy().for_each(|objects| objects.forget(index, sub));
    }

    fn every_copy(&mut self) -> impl Iterator<Item = &mut Objects> {
        std::iter::once(&mut self.objects).chain(&mut self.switched)
    }

    /// Axis `axis` (counted from 1) trips with this error code.
    pub fn inject_fault(&mut self, axis: usize, error_code: u16) {
        self.axes[axis - 1].cia402.trip(error_code);
    }

    /// Whether what caused axis `axis`'s fault is still there, so that no reset clears it.
    pub fn keep_fault(&mut self, axis: usize, lasts: bool) {
        self.axes[axis - 1].cia402.fault_lasts = lasts;
    }

    /// Axis `axis`'s next homing run ends in the homing error.
    pub fn fail_next_homing(&mut self, axis: usize) {
        self.axes[axis - 1].cia402.fail_homing = true;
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
        self.axes[axis - 1].cia402.switch_off();
    }

    /// The module brakes axis `axis` by a Quick Stop of its own, as it can at a limit switch.
    pub fn quick_stop(&mut self, axis: usize) {
        let axis = &mut self.axes[axis - 1].cia402;
        axis.setpoint = None;
        axis.homing_left = None;
        axis.power = Power::QuickStopActive;
    }

    pub fn position(&self, axis: usize) -> i32 {
        self.axes[axis - 1].cia402.position.round() as i32
    }

    /// The speed of the Profile Position setpoint axis `axis` has latched and not reached, in
    /// increments per second.
    pub fn setpoint_speed(&self, axis: usize) -> Option<u32> {
        self.axes[axis - 1].cia402.setpoint.map(|setpoint| setpoint.velocity as u32)
    }

    /// Whether axis `axis`'s power stage is on.
    pub fn powered(&self, axis: usize) -> bool {
        self.axes[axis - 1].cia402.powered()
    }

    /// Axis `axis`'s copy of an object behind the axis switch.
    pub fn switched(&self, axis: usize, index: u16, sub: u8) -> u32 {
        self.switched[axis - 1].number(index, sub)
    }

    fn object(&self, index: u16, sub: u8) -> u32 {
        self.objects.number(index, sub)
    }

    /// The axis the axis switch selects now.
    fn selected(&self) -> usize {
        let node = self.object(0x3001, 0) as u16;
        self.node_ids().iter().position(|id| *id == node).expect("the axis switch takes only node IDs")
    }

    /// Where an SDO to `index` ends, with the index there: at the axis the axis switch selects for
    /// an object behind the switch and for a 0x6000-range object without an offset.
    fn addressed(&mut self, index: u16) -> (&mut Objects, u16) {
        let selected = self.selected();
        match (index, axis_object(index)) {
            (0x2169 | 0x2170 | 0x2699, _) => (&mut self.switched[selected], index),
            (_, Some((0, base))) => (&mut self.objects, base + selected as u16 * OBJECT_STRIDE),
            _ => (&mut self.objects, index),
        }
    }

    /// The setpoint a start edge would latch, from the axis's objects.
    fn offered_setpoint(&self, axis: usize) -> Setpoint {
        let at = |index: u16| index + axis as u16 * OBJECT_STRIDE;
        Setpoint {
            target: self.object(at(0x607A), 0) as i32,
            velocity: f64::from(self.object(at(0x6081), 0)) / 64.0,
            acceleration: f64::from(self.object(at(0x6083), 0)) * 16.0,
            deceleration: f64::from(self.object(at(0x6084), 0)) * 16.0,
        }
    }

    /// The homing as the axis's objects state it. The module's numbers from 32 up are one below
    /// CiA 402's; its own for driving into a stop need the end stop current (0x2699:01).
    fn homing_run(&self, axis: usize) -> HomingRun {
        let at = |index: u16| index + axis as u16 * OBJECT_STRIDE;
        let method = self.object(at(0x6098), 0) as u8 as i8;
        let functions = self.switched[axis].number(0x2169, 1);
        let assigned = |switch: &Switch| {
            let function = match switch {
                Switch::PositiveLimit => 3,
                Switch::NegativeLimit => 4,
                Switch::Home => 5,
            };
            (0..8).any(|input| functions >> (4 * input) & 0xF == function)
        };
        let finds_a_stop = self.switched[axis].number(0x2699, 1) > 0;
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

    /// The module refuses a number outside the range its manual gives the object.
    fn own_rule(&self, index: u16, sub: u8, data: &[u8]) -> OwnRule {
        let raw = number(data);
        let base = axis_object(index).map_or(index, |(_, base)| base);
        let within = match (base, sub) {
            (0x6081, 0) | (0x6099, _) => raw <= (1 << 29) - 1,
            (0x6083 | 0x6084 | 0x609A, 0) => (1..=(1 << 29) - 1).contains(&raw),
            (0x6098, 0) => matches!(raw as i8, 1..=34 | -18..=-1),
            (0x605A, 0) => (0..=8).contains(&(raw as i16)),
            (0x608F, 1) => (1..=i32::MAX as u32).contains(&raw),
            (0x2699, 1) => raw <= 16383,
            (0x2699, 2) => raw <= 1023,
            (0x3001, 0) => self.node_ids().contains(&(raw as u16)),
            _ => true,
        };
        if within { OwnRule::AsTheStandardSays } else { OwnRule::Refuse(ABORT_RANGE) }
    }

    /// The target velocity (0x60FF, in inc/64 s), per second.
    fn target_velocity(&self, axis: usize) -> f64 {
        f64::from(self.object(0x60FF + axis as u16 * OBJECT_STRIDE, 0) as i32) / 64.0
    }

    fn statusword(&self, number: usize) -> u16 {
        let axis = &self.axes[number].cia402;
        let mode = match axis.mode {
            6 => axis.homing_bits(),
            // The velocity setpoint has been reached; velocity zero reached.
            3 => mode_bits((axis.velocity - self.target_velocity(number)).abs() < 0.5, axis.stands()),
            4 => 0,
            _ => mode_bits(axis.stands() && axis.off_target() < 0.5, axis.setpoint_acknowledged),
        };
        // Bit 4, voltage enabled, is always set.
        0x0010 | axis.state_bits() | mode
    }

    /// One axis's period: the power state machine, then the mode's motion.
    fn advance(&mut self, number: usize, period: Duration) {
        let seconds = period.as_secs_f64();
        let offered = self.offered_setpoint(number);
        let homing_run = self.homing_run(number);
        let quick_stop_option = self.object(0x605A + number as u16 * OBJECT_STRIDE, 0) as i16;
        let stays_in_quick_stop = (5..=8).contains(&quick_stop_option);
        let target_velocity = self.target_velocity(number);
        let target_current = self.object(0x6071 + number as u16 * OBJECT_STRIDE, 0) as i16;

        self.axes[number].change_mode(period);
        let axis = &mut self.axes[number].cia402;
        let command = Some(Command::of(axis.controlword)).filter(|_| axis.controlword & 0x80 == 0);
        let enable_asked = command == Some(Command::EnableOperation);
        if axis.power == Power::QuickStopActive && enable_asked && axis.stands() && stays_in_quick_stop {
            axis.power = Power::OperationEnabled;
        }
        axis.change_power(command, FAULT_RESET_HELD_FOR, period);
        if (axis.power, axis.mode) != (Power::OperationEnabled, 1) {
            axis.setpoint = None;
        }
        match (axis.power, axis.mode) {
            (Power::OperationEnabled, 6) => match axis.home(homing_run, self.homing_periods, false, seconds) {
                Homing::Ran => axis.travel(seconds),
                Homing::Interrupted => axis.stand(),
                Homing::NotStarted => {}
            },
            (Power::OperationEnabled, 1) => axis.follow_setpoint(offered, false, seconds),
            (Power::OperationEnabled, 3) => {
                axis.ramp_to(target_velocity, offered.acceleration, offered.deceleration, seconds);
                axis.travel(seconds);
            }
            (Power::OperationEnabled, 4) => {
                axis.velocity += f64::from(target_current) * self.acceleration_per_current * seconds;
                axis.travel(seconds);
            }
            (Power::QuickStopActive, _) => {
                axis.homing_left = None;
                axis.brake(offered.deceleration, seconds);
                axis.travel(seconds);
                if axis.stands() && !stays_in_quick_stop {
                    axis.power = Power::SwitchOnDisabled;
                }
            }
            _ => {}
        }
    }
}

impl SimDevice for SimEcomodul {
    fn identity(&self) -> Identity {
        Identity { name: BUS_NAME.to_owned(), vendor: 0x004A_4154, product: 0x4D4F_44E2, revision: 11 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.objects.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        let (objects, index) = self.addressed(index);
        objects.read(index, sub)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        // A range is one of numbers as wide as the object: any other write is the standard's to refuse.
        let own = match self.sdo_read(index, sub) {
            Ok(held) if held.len() == data.len() => self.own_rule(index, sub, data),
            _ => OwnRule::AsTheStandardSays,
        };
        let (objects, index) = self.addressed(index);
        objects.write(index, sub, data, own)
    }

    /// The power stages go off.
    fn enter_pre_op(&mut self) {
        self.objects.enter_pre_op();
        for axis in &mut self.axes {
            axis.cia402.enter_pre_op();
        }
    }

    /// Every object has its factory value, faults are gone, each position counts from 0 where
    /// the axis stands, and no axis has a reference.
    fn lose_supply(&mut self) {
        let SimEcomodul { objects, switched, axes, .. } = SimEcomodul::new();
        self.objects.lose_supply(objects);
        for (held, at_power_on) in self.switched.iter_mut().zip(switched) {
            held.lose_supply(at_power_on);
        }
        self.axes = axes;
    }

    /// The module refuses to exchange a PDO without entries.
    fn enter_safe_op(&mut self) -> Result<(), String> {
        for assignment in [OUTPUT_ASSIGNMENT, INPUT_ASSIGNMENT] {
            let image = self.objects.image(assignment).unwrap_or_default();
            if let Some(empty) = image.iter().find(|pdo| pdo.entries.is_empty()) {
                return Err(format!("PDO {:#06X} is assigned and empty (AL status code 0x001D)", empty.index));
            }
        }
        self.objects.enter_safe_op()
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        if self.answering {
            self.objects.take_outputs(outputs);
        }
        for number in 0..AXES {
            let at = |index: u16| index + number as u16 * OBJECT_STRIDE;
            let (controlword, mode) = (self.object(at(0x6040), 0) as u16, self.object(at(0x6060), 0) as i8);
            let axis = &mut self.axes[number];
            if self.answering {
                axis.requested_mode = mode;
                axis.cia402.hear(controlword);
            } else {
                axis.cia402.hear_nothing();
            }
            self.advance(number, period);
        }
        let hidden = std::mem::take(&mut self.hidden_status_bits);
        self.objects.give_inputs(inputs, |entry| {
            let Some((number, index)) = axis_object(entry.index) else {
                return 0;
            };
            let axis = &self.axes[number].cia402;
            match index {
                0x6041 => (self.statusword(number) & !hidden).into(),
                0x6061 => axis.mode as u64,
                0x6064 => axis.position.round() as i32 as u64,
                0x606C => (axis.velocity * 64.0).round() as i32 as u64,
                0x603F => axis.error_code.into(),
                _ => 0,
            }
        });
    }

    fn without_a_frame(&mut self, passed: Duration) {
        for number in 0..AXES {
            self.axes[number].cia402.hear_nothing();
            self.advance(number, passed);
        }
    }
}

impl SimulatedFamily for EcomodulFactory {
    fn simulated(&self, _model: &str, _config: &EcomodulConfig) -> Result<Box<dyn SimDevice>, String> {
        Ok(Box::new(SimEcomodul::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_realtime::coe_sim::ABORT_LENGTH;

    /// The ends of a range of the manual, on each axis, and what is no number for the object.
    #[test]
    fn a_number_outside_the_range_of_the_manual_is_refused() {
        let homing_method = |method: i8| (0x6098, method.to_le_bytes().to_vec());
        let acceleration = |number: u32| (0x6083, number.to_le_bytes().to_vec());
        for offset in [0, OBJECT_STRIDE] {
            for ((index, data), answer) in [
                (homing_method(34), Ok(())),
                (homing_method(35), Err(ABORT_RANGE)),
                (homing_method(0), Err(ABORT_RANGE)),
                (acceleration(1), Ok(())),
                (acceleration(0), Err(ABORT_RANGE)),
                ((0x6083, vec![0, 0]), Err(ABORT_LENGTH)),
            ] {
                let given = SimEcomodul::new().sdo_write(index + offset, 0, &data);
                assert_eq!(given, answer, "{:#06X} = {data:?}", index + offset);
            }
        }
    }

    #[test]
    fn an_empty_pdo_that_is_assigned_keeps_the_module_out_of_safe_op() {
        let mut module = SimEcomodul::new();
        for assignment in [OUTPUT_ASSIGNMENT, INPUT_ASSIGNMENT] {
            module.sdo_write(assignment, 0, &[1]).unwrap();
        }
        assert!(module.enter_safe_op().is_err());
        for (pdo, entry) in [(RX_PDO, RX_MAPPABLE[0]), (TX_PDO, TX_MAPPABLE[0])] {
            module.sdo_write(pdo, 1, &entry.to_le_bytes()).unwrap();
            module.sdo_write(pdo, 0, &[1]).unwrap();
        }
        assert_eq!(module.enter_safe_op(), Ok(()));
    }
}
