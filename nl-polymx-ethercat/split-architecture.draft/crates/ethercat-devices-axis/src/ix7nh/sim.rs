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
//! Not modelled: the Quick Stop command, which leaves the drive in the state it is in.
//!
//! Assumed, because the manual names no abort code and the recorded start-up holds one refusal, of
//! 0x1C33:01: every other refusal is the standard's (ETG.1000.6, `coe_sim`), for the PDOs and the
//! number of entries that the manual gives. An entry of a mapping or an assignment is writable only
//! while the count is 0, and a PDO takes only the objects this model does something with, where the
//! drive takes more.
//!
//! Assumed, not read from the manual: a homing run takes [`SimIx7nh::homing_periods`] exchanges,
//! ramps on the homing acceleration only where that is not 0 and ends at position 0, the software
//! position limits (0x607D), their function select (0x2400) and the torque limits are stored but not enforced,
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
use crate::cia402_sim::{Command, HALT, Homing, Power, START, Setpoint, SimAxis, mode_bits};
use crate::homing_sim::{HomingRun, Switch, switches_of};
use ethercat_realtime::coe_sim::{
    ABORT_NOT_MAPPABLE, ABORT_PDO_LENGTH, INPUT_ASSIGNMENT, OUTPUT_ASSIGNMENT, Objects, OwnRule,
};
use ethercat_realtime::{Identity, SimDevice, SimulatedFamily};
use std::collections::BTreeMap;
use std::time::Duration;

/// The first of the four PDOs in each direction (manual, 0x1600 to 0x1603 and 0x1A00 to 0x1A03).
const RX_MAPPING: u16 = 0x1600;
const TX_MAPPING: u16 = 0x1A00;
const MAPPINGS: u16 = 4;
const MAPPING_ENTRIES: u8 = 10;

/// The Activate byte of sync manager 2 (outputs) and 3 (inputs).
const SM2_ACTIVATE: u16 = 0x0816;
const SM3_ACTIVATE: u16 = 0x081E;

pub struct SimIx7nh {
    objects: Objects,
    /// What the objects written since power-on without saving them hold again after the next.
    at_power_on: BTreeMap<(u16, u8), Vec<u8>>,
    /// The highest TxPDO count the drive accepts.
    pub max_tx_entries: u8,
    /// Objects written while individual saving (0x240E) was on.
    saved: Vec<(u16, u8)>,
    /// How often the drive was told to restart itself (Software Reset, manual 9.9).
    restarts: u32,
    sm2_active: bool,
    sm3_active: bool,
    axis: SimAxis,
    /// Bit 12 stayed high at the change to Profile Position mode.
    homing_attained_kept: bool,
    /// At how many further changes to Profile Position mode it does.
    keeps_homing_attained: u32,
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

/// The objects a PDO takes, as entries of its mapping.
const RX_MAPPABLE: [u32; 8] =
    [0x6040_0010, 0x607A_0020, 0x6081_0020, 0x6083_0020, 0x6084_0020, 0x6060_0008, 0x60FF_0020, 0x6071_0010];
const TX_MAPPABLE: [u32; 7] =
    [0x6041_0010, 0x606C_0020, 0x6061_0008, 0x6064_0020, 0x6077_0010, 0x603F_0010, 0x60FD_0020];

impl Default for SimIx7nh {
    fn default() -> SimIx7nh {
        SimIx7nh::new()
    }
}

impl SimIx7nh {
    pub fn new() -> SimIx7nh {
        let mut objects = Objects::default();
        // What the process data carries to the drive.
        objects.set(0x6040, 0, 0u16);
        objects.set(0x6060, 0, 0i8);
        objects.set(0x607A, 0, 0i32);
        objects.set(0x6081, 0, 0u32);
        objects.set(0x6083, 0, 0u32);
        objects.set(0x6084, 0, 0u32);
        objects.set(0x60FF, 0, 0i32);
        objects.set(0x6071, 0, 0i16);
        // Factory values.
        objects.set(0x605D, 0, 0i16);
        objects.set(0x6098, 0, 34i8);
        objects.set(0x6099, 1, 500_000u32);
        objects.set(0x6099, 2, 100_000u32);
        objects.set(0x609A, 0, 0u32);
        objects.set(0x6067, 0, 100u32);
        objects.set(0x607D, 1, i32::MIN);
        objects.set(0x607D, 2, i32::MAX);
        // Software Position Limit Function Select, and Maximum Torque.
        objects.set(0x2400, 0, 0u16);
        objects.set(0x6072, 0, 3000u16);
        // Torque Limit Function Select, and the external limits it selects.
        objects.set(0x2110, 0, 2u16);
        objects.set(0x2111, 0, 3000u16);
        objects.set(0x2112, 0, 3000u16);
        // Digital inputs 1 to 6: POT and NOT on contact B, HOME, STOP, PCON, GAIN2.
        for (index, selection) in (0x2200..).zip([0x8001u16, 0x8002, 0x0003, 0x0004, 0x0005, 0x0006]) {
            objects.set(index, 0, selection);
        }
        objects.set(0x2409, 0, 250u16);
        objects.set(0x240A, 0, 50u16);
        objects.set(0x240B, 0, 0u16);
        objects.set(0x240E, 0, 0u16);
        objects.set(0x2422, 0, 10_000u32);
        // Procedure Command Code and Argument.
        objects.set(0x2700, 0, 0u16);
        objects.set(0x2701, 0, 0u16);
        objects.set(0x1C32, 1, 1u16);
        objects.set(0x1C33, 1, 1u16);
        objects.read_only(0x1C33);
        // The default assignment is the second mapping pair, which this model leaves empty.
        for (assignment, first, mappable) in
            [(OUTPUT_ASSIGNMENT, RX_MAPPING, &RX_MAPPABLE[..]), (INPUT_ASSIGNMENT, TX_MAPPING, &TX_MAPPABLE[..])]
        {
            let mappings = first..first + MAPPINGS;
            for mapping in mappings.clone() {
                objects.list::<u32>(mapping, MAPPING_ENTRIES, &[], |entry| entry == 0 || mappable.contains(&entry));
            }
            objects.list(assignment, 1, &[first + 1], move |mapping| mappings.contains(&(mapping as u16)));
        }
        SimIx7nh {
            objects,
            at_power_on: BTreeMap::new(),
            max_tx_entries: MAPPING_ENTRIES,
            saved: Vec::new(),
            restarts: 0,
            sm2_active: false,
            sm3_active: false,
            axis: SimAxis::default(),
            homing_attained_kept: false,
            keeps_homing_attained: 0,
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

    /// The torque limits that count, forwards and in reverse, in 0.1% of rated torque (manual 6.9).
    /// Panics at a select other than 1 and 2, which this model lacks.
    pub fn torque_limits(&self) -> [u32; 2] {
        match self.u32_object(0x2110, 0) {
            1 => [self.u32_object(0x6072, 0); 2],
            2 => [0x2111, 0x2112].map(|limit| self.u32_object(limit, 0)),
            select => panic!("no torque limit function {select}"),
        }
    }

    /// Makes the drive refuse every write to this object.
    pub fn refuse_write(&mut self, index: u16, sub: u8) {
        self.objects.refuse_write(index, sub, ABORT_NOT_MAPPABLE);
    }

    /// The drive trips with this alarm code.
    pub fn inject_fault(&mut self, alarm: u16) {
        self.axis.trip(alarm);
    }

    /// The drive stands and still reacts to a fault, until [`inject_fault`](Self::inject_fault)
    /// ends that in the fault state.
    pub fn react_to_fault(&mut self, alarm: u16) {
        self.axis.trip(alarm);
        self.axis.power = Power::FaultReaction;
    }

    /// The next homing run ends in the homing error.
    pub fn fail_next_homing(&mut self) {
        self.axis.fail_homing = true;
    }

    /// Homing Attained stays high at the next `times` changes from homing to Profile Position mode.
    pub fn keep_homing_attained(&mut self, times: u32) {
        self.keeps_homing_attained = times;
    }

    /// The power stage goes off without a fault and without being asked: the drive falls back
    /// to Switch on Disabled. Assumed for a drive that loses its main supply and keeps its
    /// control supply; not read from the manual.
    pub fn drop_power(&mut self) {
        self.axis.switch_off();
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
        if self.sto_open && !open && self.axis.powered() {
            self.circuit_closed_while_enabled = true;
        }
        self.sto_open = open;
    }

    /// Whether the last controlword asked for a halt (bit 8).
    pub fn halt_asked(&self) -> bool {
        self.axis.controlword & HALT != 0
    }

    /// Whether the power stage is on.
    pub fn powered(&self) -> bool {
        self.axis.powered()
    }

    /// The position the drive reports.
    pub fn position_uu(&self) -> i32 {
        self.axis.position.round() as i32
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
        self.objects.set_bytes(index, sub, value);
    }

    /// Places the axis, as moving it by hand would.
    pub fn set_position_uu(&mut self, position: i32) {
        self.axis.position = f64::from(position);
    }

    /// Latches a Profile Position setpoint the axis has not reached, as a program that ended
    /// during a move leaves one.
    pub fn leave_setpoint(&mut self, target: i32, velocity: u32, acceleration: u32) {
        self.axis.setpoint = Some(Setpoint {
            target,
            velocity: velocity.into(),
            acceleration: acceleration.into(),
            deceleration: acceleration.into(),
        });
    }

    /// The speed of the Profile Position setpoint the drive has latched and the axis has not
    /// reached, in UU/s.
    pub fn setpoint_speed_uu(&self) -> Option<u32> {
        self.axis.setpoint.map(|setpoint| setpoint.velocity as u32)
    }

    pub fn velocity_uu(&self) -> i32 {
        self.axis.velocity.round() as i32
    }

    /// Objects written while individual saving was on.
    pub fn saved(&self) -> &[(u16, u8)] {
        &self.saved
    }

    /// The torque the motor makes, in the drive's steps of 0.1% of rated torque.
    pub fn torque_steps(&self) -> i64 {
        self.torque.into()
    }

    /// What an object of up to 32 bits holds.
    pub fn u32_object(&self, index: u16, sub: u8) -> u32 {
        self.objects.number(index, sub)
    }

    /// What the drive refuses beside what the standard does.
    fn own_rule(&self, index: u16, sub: u8, data: &[u8]) -> OwnRule {
        match (index, sub, data) {
            (TX_MAPPING, 0, [count]) if *count > self.max_tx_entries => OwnRule::Refuse(ABORT_PDO_LENGTH),
            _ => OwnRule::AsTheStandardSays,
        }
    }

    /// The setpoint a start edge would latch.
    fn offered_setpoint(&self) -> Setpoint {
        Setpoint {
            target: self.u32_object(0x607A, 0) as i32,
            velocity: self.u32_object(0x6081, 0).into(),
            acceleration: self.u32_object(0x6083, 0).into(),
            deceleration: self.u32_object(0x6084, 0).into(),
        }
    }

    fn statusword(&self) -> u16 {
        // Bit 9 remote and bit 4 voltage enabled are always set.
        let word = 0x0210 | self.axis.state_bits();
        if self.axis.mode == 6 {
            return word | self.axis.homing_bits();
        }
        let window = f64::from(self.u32_object(0x6067, 0));
        // Under Halt the bit says only that the axis stands.
        let reached = self.axis.stands() && (self.axis.off_target() <= window || self.halted());
        word | mode_bits(reached, self.axis.setpoint_acknowledged || self.homing_attained_kept)
    }

    /// Halt is defined for option codes 1 and 2 only.
    fn halted(&self) -> bool {
        self.halt_asked() && matches!(self.u32_object(0x605D, 0), 1 | 2)
    }

    fn take_mode(&mut self, mode: i8) {
        if matches!(mode, 1 | 6 | 9 | 10) && mode != self.axis.mode {
            self.axis.homing_attained = false;
            self.homing_attained_kept = (self.axis.mode, mode) == (6, 1) && self.keeps_homing_attained > 0;
            self.keeps_homing_attained -= u32::from(self.homing_attained_kept);
            self.axis.mode = mode;
        }
    }

    fn change_power(&mut self, period: Duration) {
        let command = match Command::of(self.axis.controlword) {
            // With the safe-torque-off input open, Halt holds the state against every command,
            // and without Halt the drive goes to Switch on Disabled.
            _ if self.sto_open && self.halt_asked() => None,
            _ if self.sto_open => Some(Command::DisableVoltage),
            Command::QuickStop => None,
            Command::EnableOperation if self.held_in_switched_on => None,
            command => Some(command),
        };
        self.axis.change_power(command, Duration::ZERO, period);
        if !self.axis.powered() {
            self.circuit_closed_while_enabled = false;
            self.homing_attained_kept = false;
        }
        if self.axis.power != Power::SwitchedOn {
            self.held_in_switched_on = false;
        }
    }

    /// So much time on what the drive was last told.
    fn advance(&mut self, period: Duration) {
        self.change_power(period);
        let seconds = period.as_secs_f64();
        let halted = self.halted();
        let offered = self.offered_setpoint();
        match self.axis.mode {
            _ if !self.axis.powered() => {}
            // No torque: the axis stands, the latched setpoint stays.
            _ if self.sto_open => self.axis.stand(),
            6 => self.homing(halted, offered.deceleration, seconds),
            1 => self.axis.follow_setpoint(offered, halted, seconds),
            mode => {
                self.torque = 0;
                if halted {
                    self.axis.brake(offered.deceleration, seconds);
                } else if mode == 9 {
                    self.axis.velocity = f64::from(self.u32_object(0x60FF, 0) as i32);
                } else {
                    self.torque = self.u32_object(0x6071, 0) as i16;
                    self.axis.velocity += f64::from(self.torque) * self.acceleration_per_torque * seconds;
                }
                self.axis.travel(seconds);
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
            switch_speed: -f64::from(self.u32_object(0x6099, 1)),
            zero_speed: -f64::from(self.u32_object(0x6099, 2)),
            acceleration: Some(f64::from(self.u32_object(0x609A, 0))).filter(|acceleration| *acceleration > 0.0),
            stands: method == 35,
            possible: switches_of(method).iter().all(assigned),
        }
    }

    fn homing(&mut self, halted: bool, deceleration: f64, seconds: f64) {
        if self.axis.rising & START != 0 && std::mem::take(&mut self.circuit_closed_while_enabled) {
            self.axis.power = Power::SwitchedOn;
            self.held_in_switched_on = true;
            self.axis.stand();
            return;
        }
        if self.axis.home(self.homing_run(), self.homing_periods, halted, seconds) != Homing::Ran {
            self.axis.brake(deceleration, seconds);
        }
    }
}

impl SimDevice for SimIx7nh {
    fn identity(&self) -> Identity {
        Identity { name: BUS_NAME.to_owned(), vendor: 0, product: 0, revision: 0 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.objects.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.objects.read(index, sub)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        let before = self.objects.read(index, sub);
        self.objects.write(index, sub, data, self.own_rule(index, sub, data))?;
        let key = (index, sub);
        if index != 0x240E && self.u32_object(0x240E, 0) == 1 {
            self.saved.push(key);
            self.at_power_on.remove(&key);
        } else if let Ok(before) = before {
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
        self.objects.enter_pre_op();
        self.axis.enter_pre_op();
    }

    /// A fault is gone, the position counts from 0 where the axis stands, and there is no
    /// reference.
    fn lose_supply(&mut self) {
        for ((index, sub), value) in std::mem::take(&mut self.at_power_on) {
            self.objects.set_bytes(index, sub, &value);
        }
        let before = std::mem::take(&mut self.axis);
        // What a test asked for stays.
        self.axis.fail_homing = before.fail_homing;
        self.enter_pre_op();
        self.homing_attained_kept = false;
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
        self.objects.enter_safe_op()
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        if self.answering {
            self.objects.take_outputs(outputs);
            self.axis.hear(self.u32_object(0x6040, 0) as u16);
            self.take_mode(self.u32_object(0x6060, 0) as i8);
        } else {
            self.axis.hear_nothing();
        }
        self.advance(period);

        let statusword = self.statusword() & !std::mem::take(&mut self.hidden_status_bits);
        self.objects.give_inputs(inputs, |entry| match entry.index {
            0x6041 => statusword.into(),
            0x606C => self.velocity_uu() as u64,
            0x6061 => self.axis.mode as u64,
            0x6064 => self.position_uu() as u64,
            0x6077 if self.axis.mode == 10 => self.torque as u64,
            0x6077 => u64::from(!self.axis.stands()) * 100,
            0x603F => self.axis.error_code.into(),
            0x60FD => u64::from(self.sto_open) << 31,
            _ => 0,
        });
    }

    fn without_a_frame(&mut self, passed: Duration) {
        self.axis.hear_nothing();
        self.advance(passed);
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
