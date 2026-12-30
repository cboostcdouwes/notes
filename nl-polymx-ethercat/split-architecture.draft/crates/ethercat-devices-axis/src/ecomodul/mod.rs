//! The JAT ECOMODUL-EtherCAT two-axis servo amplifier, whose axes brake by Quick Stop.
//!
//! Each axis is one signal of the device (`axis = 1` or `axis = 2`) and one axis target, in the
//! drive's increments. An axis without a signal is mapped and read but never powered.

mod faults;
#[cfg(feature = "simulated-ring")]
mod sim;

pub use faults::ERRORS;
#[cfg(feature = "simulated-ring")]
pub use sim::{FAULT_RESET_HELD_FOR, LEAVES_HOMING_AFTER, SimEcomodul};

use crate::axis::{Brake, Model};
use crate::cia402::HomingNumbers;
use crate::drive::{Drive, Drives, Setup, Slot};
use crate::objects::{NotTaken, Setting, read, setting, write};
use crate::process_data::Entry;
use ethercat_port::AxisFeature;
use ethercat_realtime::{Binder, Device, Factory, Homing, HomingMethod, Identity, Side, Startup};
use std::collections::BTreeMap;

/// The name the module reports on the ring.
pub(crate) const BUS_NAME: &str = "ECOMODUL";

/// Axes of the 2-axis ECOMODUL, the only variant this driver maps. Startup confirms it against
/// the module's own axis count (0x3000:00) before writing any mapping.
pub const AXES: usize = 2;

pub(crate) static MODEL: Model = Model {
    brake: Brake::QuickStop,
    // Velocity mode with position control and following error tracing, and profile torque mode,
    // whose Target Torque is a current (manual 5.5.4).
    speed_mode: 3,
    torque_mode: 4,
    settle: 0,
    // The drive's unit of a speed is inc/64 s (manual 0x6081: at 8000 inc/rev, 1000 rpm is
    // 8 533 333), and Velocity Actual is taken to be in the same. The objects take up to 2^29 - 1.
    speed_steps: 64,
    highest_speed: ((1 << 29) - 1) / 64,
    // Manual 0x6083.
    acceleration_step: 16,
    highest_torque: MAX_CURRENT,
    homing: HomingNumbers {
        // The drive's numbers from 32 up are one below CiA 402's (manual 5.14.1).
        of_standard: |number| match number {
            1..=30 => Some(number),
            33..=35 => Some(number - 1),
            _ => None,
        },
        of_stops: [-1, -2, -17, -18],
        own: -18..=-1,
    },
    attained_can_stay: false,
    uses_zero_speed,
    features: &[AxisFeature::Positioning, AxisFeature::Speed, AxisFeature::Torque],
    fault_codes: &faults::ERRORS,
};

/// The largest current either way round, in the drive's current scale (0x6078).
const MAX_CURRENT: i16 = 16383;

/// The name of the drive's homing method `number`.
pub fn homing_method(number: i8) -> HomingMethod {
    MODEL.homing.method(number)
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

/// Checks what an axis's table and signal state: every value has to fit the drive's object.
fn check(channel: &AxisChannel, wiring: &AxisWiring) -> Result<(), String> {
    // The manual gives 0x608F:01 a signed range despite its unsigned type.
    let scale = channel.increments_per_revolution;
    if !(1..=i32::MAX as u32).contains(&scale) {
        return Err(format!("increments_per_revolution {scale} is outside 1..={}", i32::MAX));
    }
    if let Some(current) = wiring.rated_current
        && !(1..=MAX_CURRENT as u16).contains(&current)
    {
        return Err(format!("rated_current {current} is outside 1..={MAX_CURRENT}"));
    }
    wiring.end_stop.map_or(Ok(()), |end_stop| end_stop.validate())?;
    wiring.inputs.validate()
}

/// The module, with what is stated of each axis that has a signal.
#[derive(Clone)]
struct Ecomodul([Option<(AxisChannel, AxisWiring)>; AXES]);

impl Ecomodul {
    fn wiring(&self, axis: usize) -> Option<&AxisWiring> {
        self.0[axis].as_ref().map(|(_, wiring)| wiring)
    }

    /// An axis's settings: those in its own copy of the 0x6000 range, and those behind the axis
    /// switch.
    fn settings(&self, axis: usize, setup: &Setup) -> Option<(Vec<Setting>, Vec<Setting>)> {
        let (channel, wiring) = self.0[axis].as_ref()?;
        let mut own = vec![
            // First, because every position and speed is in the increments it defines. Subindex 2
            // (motor revolutions) is not written: the manual (5.11.8) gives subindex 1 as
            // increments per one revolution, and the bench confirmed it on an axis whose
            // subindex 2 reads 2.
            setting(0x608F, 1, channel.increments_per_revolution, "position scale").or(NotTaken::BlocksMotion),
            // Brake on the profile deceleration and keep the power stage on. Every Halt option
            // (0x605D) switches it off.
            setting(0x605A, 0, 5i16, "Quick Stop option").or(NotTaken::BlocksMotion),
        ];
        // An axis without a travel gets both limits at 0, with which the drive uses none (manual
        // 5.12.7): limits left in the drive are another machine's.
        own.extend(setup.settings(&MODEL, NotTaken::StopsTheStart, setup.travel.or(Some((0, 0)))));
        let own = own.into_iter().map(|setting| setting.of_axis(axis)).collect();
        // Written at every start because the drive may not keep the input functions across a power
        // cycle (the manual does not mark 0x2169 as stored).
        let mut switched = vec![
            setting(0x2169, 1, wiring.inputs.functions(), "input functions").or(NotTaken::BlocksMotion),
            setting(0x2170, 1, wiring.inputs.polarity(), "input polarity").or(NotTaken::BlocksMotion),
        ];
        if let Some(end_stop) = wiring.end_stop {
            switched.push(setting(0x2699, 1, end_stop.current, "end stop current"));
            switched.push(setting(0x2699, 2, end_stop.time_ms, "end stop time"));
        }
        Some((own, switched))
    }
}

impl Drive for Ecomodul {
    const MODEL: &'static Model = &MODEL;
    const RECEIVED: &'static [Entry] = &[
        (0x6040, 16),
        (0x607A, 32),
        (0x6060, 8),
        (0x6081, 32),
        (0x6083, 32),
        (0x6084, 32),
        (0x60FF, 32),
        (0x6071, 16),
    ];
    const REPORTED: &'static [Entry] = &[(0x6041, 16), (0x6061, 8), (0x6064, 32), (0x606C, 32), (0x603F, 16)];
    /// The module has a window of its own (0x6067), which the driver leaves as it is.
    const TAKES_A_WINDOW: bool = false;

    fn finds_a_stop(&self, axis: usize) -> bool {
        self.wiring(axis).is_some_and(|wiring| wiring.end_stop.is_some())
    }

    fn rated_torque(&self, axis: usize) -> Option<u16> {
        self.wiring(axis)?.rated_current
    }

    fn check_homing(&self, axis: usize, homing: &Homing<u32>) -> Result<(), String> {
        homing.acceleration.ok_or("the homing needs an acceleration")?;
        match self.wiring(axis).and_then(|wiring| wiring.inputs.missing_for(homing.method)) {
            Some(switch) => Err(format!("{:?} needs a {switch} input", homing.method)),
            None => Ok(()),
        }
    }

    /// The ring name does not tell the 2-, 4- and 8-axis variants apart.
    fn identify(&self, bus: &mut dyn Startup) -> Result<(), String> {
        match read::<u8>(bus, 0x3000, 0)? {
            axes if usize::from(axes) == AXES => Ok(()),
            axes => Err(format!("this ECOMODUL has {axes} axes (0x3000:00); the driver maps {AXES}")),
        }
    }

    /// The axis switch (0x3001) selects, by its node ID from 0x3000, the axis that the objects
    /// without a copy per axis address (manual 5.2.31.2). It redirects the first axis's 0x6000
    /// range too, and may stand on any axis: the per-axis copies are addressed with it on the
    /// first.
    fn set_up(&self, bus: &mut dyn Startup, axes: &[Option<Setup>]) -> Result<Vec<bool>, String> {
        let mut nodes = [0; AXES];
        for (axis, node) in nodes.iter_mut().enumerate() {
            *node = read::<u16>(bus, 0x3000, axis as u8 + 1)? as u8;
        }
        let settings: Vec<_> = (0..AXES).map(|axis| self.settings(axis, axes[axis].as_ref()?)).collect();
        // Read back only once every axis is written: should the module keep one input assignment
        // for all axes rather than one each, a later axis's write shows here as an earlier axis's
        // mismatch, rather than the earlier axis homing on the wrong input.
        let mut hold = vec![true; AXES];
        for writes in [true, false] {
            for (axis, settings) in settings.iter().enumerate() {
                let Some((own, switched)) = settings else { continue };
                for (node, settings) in [(nodes[0], own), (nodes[axis], switched)] {
                    write(bus, 0x3001, 0, node)?;
                    for setting in settings {
                        match writes {
                            true => setting.write(bus)?,
                            false => hold[axis] &= setting.holds(bus),
                        }
                    }
                }
            }
        }
        write(bus, 0x3001, 0, nodes[0])?;
        Ok(hold)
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
        let mut stated = [None; AXES];
        let mut slots = [const { None }; AXES];
        for entry in binder.entries() {
            let wiring = *entry.wiring();
            let number = wiring.axis;
            if !(1..=AXES).contains(&number) {
                return Err(entry.error(format_args!("axis {number} is not one of the ECOMODUL's axes 1..={AXES}")));
            }
            if slots[number - 1].is_some() {
                return Err(entry.error(format_args!("axis {number} already has a signal")));
            }
            let channel = channels[number - 1].take();
            let channel = channel.ok_or_else(|| entry.error(format_args!("axis {number} has no configuration")))?;
            check(&channel, &wiring).map_err(|problem| entry.error(problem))?;
            let (slot, target) = Slot::declare(binder, entry, &MODEL)?;
            binder.unit(target, "inc");
            stated[number - 1] = Some((channel, wiring));
            slots[number - 1] = Some(slot);
        }
        if let Some(axis) = channels.iter().position(Option::is_some) {
            return Err(format!("axis {} has a configuration but no signal", axis + 1));
        }
        let slots = slots.into_iter().zip(1..);
        let slots = slots.map(|(slot, number)| slot.unwrap_or_else(|| Slot::without_signal(binder, number, &MODEL)));
        let slots = slots.collect();
        Ok(Box::new(Drives::new(Ecomodul(stated), slots)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_realtime::SwitchReference;

    const fn switch(input: u8) -> Option<InputSwitch> {
        Some(InputSwitch { input, normally_closed: false })
    }

    const NONE: InputSwitches = InputSwitches { positive_limit: None, negative_limit: None, reference: None };

    fn takes(change: impl Fn(&mut AxisChannel, &mut AxisWiring)) -> bool {
        let mut channel = AxisChannel { increments_per_revolution: 8000 };
        let end_stop = Some(EndStopCurrent { current: 2000, time_ms: 100 });
        let mut wiring = AxisWiring { axis: 1, end_stop, inputs: NONE, rated_current: Some(2000) };
        change(&mut channel, &mut wiring);
        check(&channel, &wiring).is_ok()
    }

    #[test]
    fn a_homing_method_has_the_number_the_drives_manual_gives_it() {
        // Manual 5.14.1.
        let numbered = [
            (HomingMethod::Stop { at: Side::Negative, at_index_pulse: true }, -1),
            (HomingMethod::Stop { at: Side::Positive, at_index_pulse: true }, -2),
            (HomingMethod::Stop { at: Side::Negative, at_index_pulse: false }, -17),
            (HomingMethod::Stop { at: Side::Positive, at_index_pulse: false }, -18),
            (HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false }, 18),
            (HomingMethod::IndexPulse { towards: Side::Negative }, 32),
            (HomingMethod::IndexPulse { towards: Side::Positive }, 33),
            (HomingMethod::Here, 34),
        ];
        for (method, number) in numbered {
            assert_eq!(MODEL.homing.number(method), Ok(number), "{method:?}");
        }
        for lacked in [31, -19] {
            assert!(MODEL.homing.number(HomingMethod::DriveSpecific(lacked)).is_err(), "{lacked}");
        }
    }

    #[test]
    fn homing_at_a_switch_needs_that_switch_to_be_wired() {
        let at_the_limit = HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false };
        assert_eq!(NONE.missing_for(at_the_limit), Some("positive_limit"));
        assert_eq!(InputSwitches { positive_limit: switch(1), ..NONE }.missing_for(at_the_limit), None);
        let passing = SwitchReference::Passing(Side::Negative);
        let at_the_reference = HomingMethod::HomeSwitchToEnd { on_side: Side::Positive, reference: passing };
        assert_eq!(NONE.missing_for(at_the_reference), Some("reference"));
        assert_eq!(InputSwitches { reference: switch(1), ..NONE }.missing_for(at_the_reference), None);
    }

    #[test]
    fn two_switches_are_on_different_inputs_that_the_drive_has() {
        let limits = |positive, negative| {
            takes(|_, wiring| {
                wiring.inputs = InputSwitches { positive_limit: switch(positive), negative_limit: switch(negative), ..NONE };
            })
        };
        assert!(limits(1, INPUTS));
        assert!(!limits(1, 1) && !limits(0, 1) && !limits(1, INPUTS + 1));
    }

    #[test]
    fn a_value_the_drives_object_does_not_hold_is_refused() {
        let end_stop = |current, time_ms| takes(|_, wiring| wiring.end_stop = Some(EndStopCurrent { current, time_ms }));
        assert!(end_stop(16383, 1023) && !end_stop(16384, 1023) && !end_stop(16383, 1024));
        let rated = |current| takes(|_, wiring| wiring.rated_current = Some(current));
        assert!(rated(16383) && !rated(16384) && !rated(0));
        let scale = |increments| takes(|channel, _| channel.increments_per_revolution = increments);
        assert!(scale(i32::MAX as u32) && !scale(i32::MAX as u32 + 1) && !scale(0));
    }
}
