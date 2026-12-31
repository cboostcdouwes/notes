//! The iX7NH servo drive: one axis, which brakes by Halt.

mod faults;
#[cfg(feature = "simulated-ring")]
mod sim;

pub use faults::ALARMS;
#[cfg(feature = "simulated-ring")]
pub use sim::SimIx7nh;

use crate::axis::{Brake, Model};
use crate::cia402::{HomingNumbers, Switches};
use crate::drive::{Drive, Drives, Setup, Slot};
use crate::objects::{IfRefused, Setting, setting, write_all};
use crate::process_data::Entry;
use ethercat_port::{AxisFeature, Limits, Quantity};
use ethercat_realtime::coe::{read, write};
use ethercat_realtime::{Binder, Device, Factory, Homing, Identity, Startup};
use tracing::Level;

/// The name the drive reports on the ring.
pub(crate) const BUS_NAME: &str = "iX7NH - Standard EtherCAT drive";

pub(crate) static MODEL: Model = Model {
    brake: Brake::Halt,
    // Cyclic Synchronous Velocity and Torque mode.
    speed_mode: 9,
    torque_mode: 10,
    settle: 5,
    speed_steps: 1,
    highest_speed: u32::MAX,
    acceleration_step: 1,
    highest_torque: i16::MAX,
    homing: HomingNumbers {
        // The methods of CiA 402 that the drive has (manual 5.6.1).
        of_standard: |number| matches!(number, 1 | 2 | 7..=14 | 24 | 28 | 33..=35).then_some(number),
        of_stops: [-1, -2, -3, -4],
        own: -6..=-1,
    },
    attained_can_stay: true,
    uses_zero_speed: |_| true,
    features: &[AxisFeature::Positioning, AxisFeature::Hold, AxisFeature::Speed, AxisFeature::Torque],
    fault_codes: &faults::ALARMS,
};

/// What Maximum Torque (0x6072) holds after every power-on (manual: initial value 3000, not
/// saved): the torque limit the drive has where the machine states none, in 0.1% of rated torque.
const MAXIMUM_TORQUE_AT_POWER_ON: u16 = 3000;

/// The drive's digital inputs, DI#1 onwards.
const INPUTS: u8 = 6;
/// Digital Input Signal Selection of DI#1; the further inputs follow it.
const INPUT_SELECTION: u16 = 0x2200;
/// The function an input has, in its selection.
const INPUT_FUNCTION: u16 = 0x00FF;
/// In an input's selection: contact B, which reads asserted while the contact is open.
const CONTACT_B: u16 = 0x8000;
/// The input functions POT and NOT: rotation prohibited while the input is asserted.
const POSITIVE_LIMIT: u16 = 0x01;
const NEGATIVE_LIMIT: u16 = 0x02;

/// A limit switch wired to one of the drive's digital inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct LimitSwitch {
    /// The input as the drive numbers it: DI#1 is 1.
    pub input: u8,
    /// Normally closed (the drive's contact B) rather than normally open.
    pub normally_closed: bool,
}

impl LimitSwitch {
    fn selection(self, function: u16) -> u16 {
        function | if self.normally_closed { CONTACT_B } else { 0 }
    }
}

/// When a stopper homing method counts the stopper as found.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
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
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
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
    fn limit_switches(&self) -> impl Iterator<Item = (u8, u16)> {
        [(self.positive_limit, POSITIVE_LIMIT), (self.negative_limit, NEGATIVE_LIMIT)]
            .into_iter()
            .filter_map(|(switch, function)| Some((switch?.input, switch?.selection(function))))
    }
}

/// Saves settings the drive keeps, each individually (0x240E) and only where the drive holds
/// another value: whether one changed. A changed one is active only after the drive's next
/// power-on; a read cannot tell a saved and active value from a pending one.
fn keep(bus: &mut dyn Startup, settings: &[Setting]) -> Result<bool, String> {
    let kept: Vec<_> = settings.iter().cloned().map(|setting| setting.or(IfRefused::BlocksMotion)).collect();
    let mut changed = false;
    for setting in &kept {
        if setting.held(bus)? {
            continue;
        }
        let save = |bus: &mut dyn Startup, on: u16| {
            write(bus, 0x240E, 0, on)?;
            let held: u16 = read(bus, 0x240E, 0)?;
            (held == on).then_some(()).ok_or_else(|| format!("individual saving reads {held}, expected {on}"))
        };
        // Saving is always turned off again: nothing else may be saved with it.
        let saved = save(bus, 1).and_then(|()| setting.write(bus)).map(|()| setting.holds(bus));
        save(bus, 0)?;
        if !saved? {
            return Err("the drive did not keep a setting; whether it is saved is not known".into());
        }
        changed = true;
    }
    Ok(changed)
}

/// Tells the drive to restart itself, so that a saved setting becomes active: Software Reset
/// (0x2700, 0x2701), "similar to re-applying the power" (manual 9.9). The start that did this is
/// over: what state the drive's side of the ring is in afterwards is not known.
fn restarted(bus: &mut dyn Startup, what: &str) -> String {
    let asked = write(bus, 0x2701, 0, 1u16).and_then(|()| write(bus, 0x2700, 0, 9u16));
    match asked {
        Ok(()) => {
            format!("{what} was changed and saved, and the drive was told to restart itself to take it; start again")
        }
        Err(error) => format!(
            "{what} was changed and saved, and the drive refused the restart ({error}); switch the drive off and on, then start again"
        ),
    }
}

#[derive(Clone)]
struct Ix7nh {
    config: AxisConfig,
    /// From the axis's signal: when a stopper homing method counts the stopper as found.
    stopper: Option<Stopper>,
}

impl Ix7nh {
    /// Gives each input a limit switch is wired to that switch's function, after taking the limit
    /// functions off every other input: the functions of the other inputs stay.
    fn assign_inputs(&self, bus: &mut dyn Startup) -> Result<(), String> {
        let selection = |input: u8| INPUT_SELECTION + u16::from(input - 1);
        let wired = |input: u8| self.config.limit_switches().any(|(at, _)| at == input);
        for input in (1..=INPUTS).filter(|input| !wired(*input)) {
            let holds: Result<u16, String> = read(bus, selection(input), 0);
            let limit = |holds: u16| [POSITIVE_LIMIT, NEGATIVE_LIMIT].contains(&(holds & INPUT_FUNCTION));
            match holds {
                Ok(holds) if limit(holds) => {
                    bus.log(Level::INFO, format_args!("DI#{input}: limit function taken off, no switch is wired"));
                    setting(selection(input), 0, 0u16, "no limit switch").or(IfRefused::IsLogged).write(bus)?;
                }
                Ok(_) => {}
                Err(error) => {
                    bus.log(Level::WARN, format_args!("DI#{input} could not be freed of a limit function: {error}"))
                }
            }
        }
        for (input, function) in self.config.limit_switches() {
            write(bus, selection(input), 0, function)
                .map_err(|error| format!("limit switch on DI#{input}: {error}"))?;
        }
        Ok(())
    }
}

impl Drive for Ix7nh {
    const MODEL: &'static Model = &MODEL;
    const RECEIVED: &'static [Entry] = &[
        (0x6040, 16),
        (0x607A, 32),
        (0x6081, 32),
        (0x6083, 32),
        (0x6084, 32),
        (0x6060, 8),
        (0x60FF, 32),
        (0x6071, 16),
    ];
    /// Without the last a drive reports no safe torque off, and without the one before no alarm
    /// code either.
    const REPORTED: &'static [Entry] =
        &[(0x6041, 16), (0x606C, 32), (0x6061, 8), (0x6064, 32), (0x6077, 16), (0x603F, 16), (0x60FD, 32)];
    const OPTIONAL: usize = 2;
    const TAKES_A_WINDOW: bool = true;
    const STOP_KEY: &'static str = "stopper";

    fn finds_a_stop(&self, _axis: usize) -> bool {
        self.stopper.is_some()
    }

    /// The drive takes a torque in 0.1% of rated torque.
    fn rated_torque(&self, _axis: usize) -> Option<u16> {
        Some(1000)
    }

    /// Whether an input has the home switch is the drive's to know: its stored assignment stays.
    fn check_homing(&self, _axis: usize, homing: &Homing<u32>) -> Result<(), String> {
        Switches {
            positive_limit: self.config.positive_limit.is_some(),
            negative_limit: self.config.negative_limit.is_some(),
            reference: true,
        }
        .check(homing.method)
    }

    fn set_up(&self, bus: &mut dyn Startup, axes: &[Option<Setup>]) -> Result<Vec<bool>, String> {
        let [Some(setup)] = axes else {
            return Err("the axis was not configured before the start".into());
        };
        // The drive's software limits work only once it is homed (manual, 0x2400), so a homing run
        // is not held to them. On PolyMX's sled the drive accepts a move away from a limit, and one
        // into the limits from outside of them, where the axis stands after homing into a stopper
        // that the limits keep it off. It raises no warning there.
        let limits: u16 = if setup.travel.is_some() { 3 } else { 0 };
        let mut settings = vec![
            // Halt is defined for options 1 and 2, not the factory value 0: the rig transmitted
            // Halt with option 0 yet ran to target. 1 brakes on the profile deceleration.
            setting(0x605D, 0, 1i16, "Halt option").or(IfRefused::BlocksMotion),
            setting(0x6060, 0, 6i8, "homing mode"),
            // The master drives no DC SYNC0. The type of the inputs (0x1C33:01) is read-only.
            setting(0x1C32, 1, 0u16, "free run of the outputs").or(IfRefused::IsLogged),
            setting(0x6067, 0, setup.window.unwrap_or(0), "position window").or(IfRefused::IsLogged),
            setting(0x2400, 0, limits, "which software position limits are used"),
            setting(0x6072, 0, setup.most_torque.ok_or("the axis has no torque limits")?, "maximum torque"),
            // By Torque Limit Function Select's factory value, 2, the drive goes by two limits of
            // its own instead (manual 6.9).
            setting(0x2110, 0, 1u16, "maximum torque as the torque limit"),
        ];
        settings.extend(setup.settings(&MODEL, IfRefused::IsLogged, setup.travel));
        if let Some(stopper) = self.stopper {
            settings.push(setting(
                0x2409,
                0,
                stopper.torque_steps().ok_or("the stopper has no torque")?,
                "stopper torque",
            ));
            settings.push(setting(0x240A, 0, stopper.hold_ms, "stopper time"));
        }
        let holds = write_all(bus, &settings)?;

        self.assign_inputs(bus)?;
        // With its Modulo function on, the drive's position starts over after a stored number of
        // UU. The drive keeps the setting, so an earlier use of the drive may have left it on, and
        // until the drive has restarted its position runs as before.
        if keep(bus, &[setting(0x240B, 0, 0u16, "Modulo function off")])? {
            return Err(restarted(bus, "the drive's Modulo function"));
        }
        let pulses =
            self.config.encoder_output_pulses.map(|pulses| setting(0x2422, 0, pulses, "encoder output pulses"));
        // Something is wired to that output, so the old pulse count must not go on.
        if keep(bus, pulses.as_slice())? {
            return Err(restarted(bus, "the encoder output's pulse count"));
        }
        Ok(vec![holds])
    }

    /// The drive's SII does not advertise the SM2/SM3 enable attribute, so the master leaves the
    /// Activate byte at 0 and the drive refuses SAFE-OP with an invalid input configuration. The
    /// byte is at offset 6 of each 8-byte sync manager block from 0x0800.
    fn before_safe_op(&self, bus: &mut dyn Startup) -> Result<(), String> {
        for sync_manager in [2u16, 3] {
            let activated = bus.register_write(0x0800 + 8 * sync_manager + 6, &[1]);
            activated.map_err(|error| format!("force-enable SM{sync_manager}: {error}"))?;
        }
        Ok(())
    }
}

/// The model `iX7NH`.
#[derive(Debug, Clone, Copy)]
pub struct Ix7nhFactory;

/// What the table of the drive's one signal states of the axis, beside what every axis's does.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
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
        let (slot, axis) = Slot::declare(binder, entry, &MODEL)?;
        let most = f64::from(MAXIMUM_TORQUE_AT_POWER_ON);
        binder.limit(axis, Quantity::Torque, Limits::between(-most, most));
        Ok(Box::new(Drives::new(Ix7nh { config, stopper }, vec![slot])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_realtime::HomingMethod;
    use ethercat_realtime::Side::{Negative, Positive};

    #[test]
    fn a_homing_method_has_the_number_the_drives_manual_gives_it() {
        // Manual 5.6.1 and 0x6098.
        let numbered = [
            (HomingMethod::Stop { at: Negative, at_index_pulse: true }, -1),
            (HomingMethod::Stop { at: Positive, at_index_pulse: true }, -2),
            (HomingMethod::Stop { at: Negative, at_index_pulse: false }, -3),
            (HomingMethod::Stop { at: Positive, at_index_pulse: false }, -4),
            (HomingMethod::LimitSwitch { at: Negative, at_index_pulse: true }, 1),
            (HomingMethod::LimitSwitch { at: Positive, at_index_pulse: true }, 2),
            (HomingMethod::IndexPulse { towards: Negative }, 33),
            (HomingMethod::IndexPulse { towards: Positive }, 34),
            (HomingMethod::Here, 35),
        ];
        for (method, number) in numbered {
            assert_eq!(MODEL.homing.number(method), Ok(number), "{method:?}");
        }
        let lacked = HomingMethod::LimitSwitch { at: Negative, at_index_pulse: false };
        assert!(MODEL.homing.number(lacked).is_err());
    }
}
