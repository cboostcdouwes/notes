//! The process data structures of the IO-Link Smart Sensor Profile (2nd edition, version 1.2,
//! annex C), and [`ProfileSensor`]: a device that follows the profile, described by what its
//! maker states about it. Clause and table numbers in the comments are that document's.
//!
//! In every structure bit offset 0 is the lowest bit of the octet transmitted last, and an
//! integer is transmitted highest octet first.

use crate::{IoLinkSensor, PortSettings, Signal, SignalKind};
use ethercat_port::Value;

#[cfg(feature = "simulated-ring")]
#[path = "smart_sensor_sim.rs"]
mod sim;
#[cfg(feature = "simulated-ring")]
pub use sim::{Measured, SimChannel, SimProfileSensor};

/// Sensor channels the largest structure carries.
pub const CHANNELS: usize = 4;

/// A process data input structure, by its name in annex C.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// One switching signal (C.2).
    Pdi8Bool1,
    /// Two switching signals (C.3).
    Pdi8Bool2,
    /// A 16-bit measurement (C.4.1).
    Pdi32Int16Int8,
    /// A 32-bit measurement (C.4.2).
    Pdi48Int32Int8,
    /// A 16-bit measurement and two switching signals per sensor channel (C.6.1).
    Pdi32Msdc32_1,
    Pdi64Msdc32_2,
    Pdi96Msdc32_3,
    Pdi128Msdc32_4,
    /// A 32-bit measurement and two switching signals per sensor channel (C.6.2).
    Pdi48Msdc48_1,
    Pdi96Msdc48_2,
    Pdi144Msdc48_3,
    Pdi192Msdc48_4,
    /// A floating point measurement and two switching signals per sensor channel (C.6.3).
    Pdi48Msdcf1,
    Pdi80Msdcf2,
    Pdi112Msdcf3,
    Pdi144Msdcf4,
}

/// A process data output structure, by its name in annex C: control signals in one octet
/// (C.5.1 to C.5.4) or in two (C.5.5 to C.5.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Pdo8Bool1,
    Pdo8Bool2,
    Pdo8Bool3,
    Pdo8Bool4,
    Pdo16Bool1,
    Pdo16Bool2,
    Pdo16Bool3,
    Pdo16Bool4,
}

/// The data type of a measurement value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Int16,
    Int32,
    Float32,
}

/// The highest value a floating point measurement can have, and the lowest with a minus
/// (table B.8).
const FLOAT_LIMIT: f32 = 1.701_411_8e38;

/// What the octets of a measurement say.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sent {
    /// A measurement, in the unit it is given in.
    Measured(f64),
    /// The substitute value for a measurement below the sensor's range (table B.9, "out of
    /// range (-)").
    BelowRange,
    /// The substitute value for one above it ("out of range (+)").
    AboveRange,
    /// The substitute value for no measurement data, or a value that is not permitted.
    Nothing,
}

/// An amount times ten to a power. A power below 0 divides: that gives the nearest number to the
/// decimal value, multiplying by the inverse of a power of ten does not.
fn times_ten_to_the(power: i32, amount: f64) -> f64 {
    let size = 10f64.powi(power.abs());
    match power {
        0.. => amount * size,
        _ => amount / size,
    }
}

impl Kind {
    fn octets(self) -> usize {
        match self {
            Kind::Int16 => 2,
            Kind::Int32 | Kind::Float32 => 4,
        }
    }

    /// The lowest and the highest count an integer measurement can have (table B.8).
    fn limits(self) -> (i32, i32) {
        match self {
            Kind::Int16 => (-32_000, 32_000),
            _ => (-2_147_482_880, 2_147_482_880),
        }
    }

    /// The counts an integer measurement holds for one below and for one above the sensor's
    /// range (table B.9).
    fn out_of_range(self) -> (i32, i32) {
        match self {
            Kind::Int16 => (-32_760, 32_760),
            _ => (-2_147_483_640, 2_147_483_640),
        }
    }

    /// What the octets of a measurement and the scale octet beside it say: an integer is a
    /// count of ten to the power of the scale (B.6.4), a floating point value is the
    /// measurement itself. A value outside the limits of table B.8 is no measurement: one of
    /// the two substitute values of table B.9 that tell on which side of the sensor's range
    /// it lies, or nothing.
    ///
    /// `to_unit` is the [`MeasurementUnit::power_from_device_unit`]. It is added to the scale and
    /// the sum applied once: applied one after the other, two powers of ten round twice.
    fn read(self, octets: &[u8], scale: i8, to_unit: i8) -> Sent {
        let count = match self {
            Kind::Int16 => i32::from(i16::from_be_bytes([octets[0], octets[1]])),
            Kind::Int32 => i32::from_be_bytes([octets[0], octets[1], octets[2], octets[3]]),
            Kind::Float32 => {
                let bits = u32::from_be_bytes([octets[0], octets[1], octets[2], octets[3]]);
                let value = f32::from_bits(bits);
                return match bits {
                    _ if value.abs() <= FLOAT_LIMIT => {
                        Sent::Measured(times_ten_to_the(to_unit.into(), value.into()))
                    }
                    FLOAT_BELOW_RANGE_FIRST..=FLOAT_BELOW_RANGE_LAST => Sent::BelowRange,
                    FLOAT_ABOVE_RANGE_FIRST..=FLOAT_ABOVE_RANGE_LAST => Sent::AboveRange,
                    _ => Sent::Nothing,
                };
            }
        };
        let (lowest, highest) = self.limits();
        let (below, above) = self.out_of_range();
        match count {
            _ if count == below => Sent::BelowRange,
            _ if count == above => Sent::AboveRange,
            _ if !(lowest..=highest).contains(&count) => Sent::Nothing,
            _ => {
                let power = i32::from(scale) + i32::from(to_unit);
                Sent::Measured(times_ten_to_the(power, count.into()))
            }
        }
    }
}

/// The bits a floating point measurement holds for one below and for one above the sensor's
/// range: the first and the last of each (table B.9).
const FLOAT_BELOW_RANGE_FIRST: u32 = 0xFF40_0000;
const FLOAT_BELOW_RANGE_LAST: u32 = 0xFF4F_FFFF;
const FLOAT_ABOVE_RANGE_FIRST: u32 = 0x7F40_0000;
const FLOAT_ABOVE_RANGE_LAST: u32 = 0x7F4F_FFFF;

/// What an input structure is made of. With an integer measurement each sensor channel sends
/// its measurement, a scale octet and an octet of flags, the first channel first. With a
/// floating point measurement the channels' measurements come first and two octets of flags
/// for all of them last. A structure without a measurement is one octet of flags.
#[derive(Debug, Clone, Copy)]
struct Shape {
    channels: usize,
    measurement: Option<Kind>,
    /// Switching signals per channel.
    switching: usize,
}

impl Shape {
    /// Octets a channel takes before the next channel's measurement.
    fn stride(&self) -> usize {
        match self.measurement {
            None => 1,
            Some(Kind::Float32) => 4,
            Some(kind) => kind.octets() + 2,
        }
    }

    fn shared_flags(&self) -> bool {
        self.measurement == Some(Kind::Float32)
    }

    fn octets(&self) -> usize {
        self.channels * self.stride() + if self.shared_flags() { 2 } else { 0 }
    }

    /// The bit offset of a channel's flags where every channel has its own.
    fn base(&self, channel: usize) -> usize {
        (self.channels - 1 - channel) * self.stride() * 8
    }

    /// The bit offset of a channel's switching signal.
    fn switch_bit(&self, channel: usize, switch: usize) -> usize {
        if self.shared_flags() {
            channel * self.switching + switch
        } else {
            self.base(channel) + switch
        }
    }

    /// The bit offset of a channel's option bit: after the switching signals.
    fn option_bit(&self, channel: usize) -> usize {
        if self.shared_flags() {
            self.channels * self.switching + channel
        } else {
            self.base(channel) + self.switching
        }
    }
}

/// The bit at a bit offset of a structure.
fn bit(process_data: &[u8], offset: usize) -> bool {
    process_data[process_data.len() - 1 - offset / 8] >> (offset % 8) & 1 != 0
}

impl Input {
    fn shape(self) -> Shape {
        let (channels, measurement, switching) = match self {
            Input::Pdi8Bool1 => (1, None, 1),
            Input::Pdi8Bool2 => (1, None, 2),
            Input::Pdi32Int16Int8 => (1, Some(Kind::Int16), 0),
            Input::Pdi48Int32Int8 => (1, Some(Kind::Int32), 0),
            Input::Pdi32Msdc32_1 => (1, Some(Kind::Int16), 2),
            Input::Pdi64Msdc32_2 => (2, Some(Kind::Int16), 2),
            Input::Pdi96Msdc32_3 => (3, Some(Kind::Int16), 2),
            Input::Pdi128Msdc32_4 => (4, Some(Kind::Int16), 2),
            Input::Pdi48Msdc48_1 => (1, Some(Kind::Int32), 2),
            Input::Pdi96Msdc48_2 => (2, Some(Kind::Int32), 2),
            Input::Pdi144Msdc48_3 => (3, Some(Kind::Int32), 2),
            Input::Pdi192Msdc48_4 => (4, Some(Kind::Int32), 2),
            Input::Pdi48Msdcf1 => (1, Some(Kind::Float32), 2),
            Input::Pdi80Msdcf2 => (2, Some(Kind::Float32), 2),
            Input::Pdi112Msdcf3 => (3, Some(Kind::Float32), 2),
            Input::Pdi144Msdcf4 => (4, Some(Kind::Float32), 2),
        };
        Shape {
            channels,
            measurement,
            switching,
        }
    }

    /// Octets of the structure.
    pub fn octets(self) -> usize {
        self.shape().octets()
    }
}

impl Output {
    /// Control signals of the structure, from bit 0.
    pub fn signals(self) -> usize {
        match self {
            Output::Pdo8Bool1 | Output::Pdo16Bool1 => 1,
            Output::Pdo8Bool2 | Output::Pdo16Bool2 => 2,
            Output::Pdo8Bool3 | Output::Pdo16Bool3 => 3,
            Output::Pdo8Bool4 | Output::Pdo16Bool4 => 4,
        }
    }

    /// Octets of the structure.
    pub fn octets(self) -> usize {
        match self {
            Output::Pdo8Bool1 | Output::Pdo8Bool2 | Output::Pdo8Bool3 | Output::Pdo8Bool4 => 1,
            _ => 2,
        }
    }
}

/// The length byte of a structure of this many octets: a count of bits up to two octets, a
/// count of octets beyond.
fn pd_length(octets: usize) -> u8 {
    match octets {
        0..=2 => (octets * 8) as u8,
        _ => 0x80 | (octets - 1) as u8,
    }
}

/// The signals' names: the profile's item names, with the sensor channel's number where the
/// structure has several channels.
const MEASUREMENT: &str = "MDC";
const MEASUREMENTS: [&str; CHANNELS] = ["MDC1", "MDC2", "MDC3", "MDC4"];
const SWITCH: &str = "SSC";
const SWITCHES: [&str; 2] = ["SSC.1", "SSC.2"];
const CHANNEL_SWITCHES: [[&str; 2]; CHANNELS] = [
    ["SSC1.1", "SSC1.2"],
    ["SSC2.1", "SSC2.2"],
    ["SSC3.1", "SSC3.2"],
    ["SSC4.1", "SSC4.2"],
];
const UNCERTAINTY: &str = "Uncertainty";
const UNCERTAINTIES: [&str; CHANNELS] =
    ["Uncertainty1", "Uncertainty2", "Uncertainty3", "Uncertainty4"];
/// The conditions of a measurement that lies outside the sensor's range, by its side.
const BELOW_RANGE: &str = "below_range";
const BELOW_RANGES: [&str; CHANNELS] =
    ["below_range_1", "below_range_2", "below_range_3", "below_range_4"];
const ABOVE_RANGE: &str = "above_range";
const ABOVE_RANGES: [&str; CHANNELS] =
    ["above_range_1", "above_range_2", "above_range_3", "above_range_4"];
const CONTROL: &str = "CSC";
const CONTROLS: [&str; 4] = ["CSC1", "CSC2", "CSC3", "CSC4"];

/// The unit a measurement is given in: the device's own, or a power of ten of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasurementUnit {
    pub name: &'static str,
    /// How many of this unit make one of the device's own, as a power of ten: 3 for millimeters
    /// from a device that measures in meters, 0 for the device's own unit.
    pub power_from_device_unit: i8,
}

/// A device that follows the Smart Sensor Profile, as its maker's description states it.
///
/// Its signals, per sensor channel: the measurement, the switching signals, the uncertainty
/// flag where the device has one, and for a measurement the two conditions that tell on which
/// side of the sensor's range a measurement lies that reads as none; then the control signals.
/// A control signal that is set switches its sensor channel off (B.7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileSensor {
    /// The name a machine file writes for this model.
    pub model: &'static str,
    pub vendor_id: u32,
    pub device_id: u32,
    /// The IO-Link revision the master talks to the device with.
    pub version: u8,
    pub min_cycle_time: u8,
    pub input: Input,
    pub output: Option<Output>,
    /// Whether the option bit of each sensor channel is the uncertainty flag (function class
    /// 0x8017, B.9). Without it the bit is the maker's own and no signal.
    pub uncertainty: bool,
    /// The unit each sensor channel's measurement is given in, in the order of the channels. A
    /// channel beyond the list is given in the device's own unit, with none stated.
    pub units: &'static [MeasurementUnit],
}

/// The conditions a measurement comes with: below the range, above it.
const RANGE_CONDITIONS: usize = 2;

impl ProfileSensor {
    fn controls(&self) -> usize {
        self.output.map_or(0, Output::signals)
    }

    /// Signals the device sends.
    fn sent(&self) -> usize {
        let shape = self.input.shape();
        let per_channel = usize::from(shape.measurement.is_some()) * (1 + RANGE_CONDITIONS)
            + shape.switching
            + usize::from(self.uncertainty);
        shape.channels * per_channel
    }
}

impl IoLinkSensor for ProfileSensor {
    fn model(&self) -> &'static str {
        self.model
    }

    fn settings(&self) -> PortSettings {
        PortSettings {
            device_id: self.device_id,
            vendor_id: self.vendor_id,
            version: self.version,
            min_cycle_time: self.min_cycle_time,
            pd_in_length: pd_length(self.input.octets()),
            pd_out_length: pd_length(self.output.map_or(0, Output::octets)),
        }
    }

    fn signals(&self) -> Vec<Signal> {
        let shape = self.input.shape();
        let single = shape.channels == 1;
        let mut signals = Vec::new();
        for channel in 0..shape.channels {
            if shape.measurement.is_some() {
                signals.push(Signal {
                    name: if single { MEASUREMENT } else { MEASUREMENTS[channel] },
                    kind: SignalKind::Measurement,
                    unit: self.units.get(channel).map(|unit| unit.name),
                });
            }
            for switch in 0..shape.switching {
                signals.push(Signal {
                    name: match (single, shape.switching) {
                        (true, 1) => SWITCH,
                        (true, _) => SWITCHES[switch],
                        (false, _) => CHANNEL_SWITCHES[channel][switch],
                    },
                    kind: SignalKind::DigitalIn,
                    unit: None,
                });
            }
            if self.uncertainty {
                signals.push(Signal {
                    name: if single { UNCERTAINTY } else { UNCERTAINTIES[channel] },
                    kind: SignalKind::DigitalIn,
                    unit: None,
                });
            }
            if shape.measurement.is_some() {
                let sides = match single {
                    true => [BELOW_RANGE, ABOVE_RANGE],
                    false => [BELOW_RANGES[channel], ABOVE_RANGES[channel]],
                };
                signals.extend(sides.map(|name| Signal {
                    name,
                    kind: SignalKind::Condition,
                    unit: None,
                }));
            }
        }
        let controls = self.controls();
        for control in 0..controls {
            signals.push(Signal {
                name: if controls == 1 { CONTROL } else { CONTROLS[control] },
                kind: SignalKind::DigitalOut,
                unit: None,
            });
        }
        signals
    }

    fn decode(&self, process_data: &[u8], values: &mut [Value]) {
        let shape = self.input.shape();
        let mut values = values.iter_mut();
        let mut set = |value: Value| {
            if let Some(slot) = values.next() {
                *slot = value;
            }
        };
        for channel in 0..shape.channels {
            let to_unit = self.units.get(channel).map_or(0, |unit| unit.power_from_device_unit);
            let sent = shape.measurement.map(|kind| {
                let octets = &process_data[channel * shape.stride()..];
                // A floating point measurement has no scale octet, and takes none.
                kind.read(octets, octets[kind.octets()] as i8, to_unit)
            });
            if let Some(sent) = sent {
                set(Value::Decimal(match sent {
                    Sent::Measured(measured) => Some(measured),
                    _ => None,
                }));
            }
            for switch in 0..shape.switching {
                set(Value::Digital(bit(process_data, shape.switch_bit(channel, switch))));
            }
            if self.uncertainty {
                set(Value::Digital(bit(process_data, shape.option_bit(channel))));
            }
            if let Some(sent) = sent {
                set(Value::Digital(sent == Sent::BelowRange));
                set(Value::Digital(sent == Sent::AboveRange));
            }
        }
    }

    fn encode(&self, values: &[Value], process_data: &mut [u8]) {
        process_data.fill(0);
        let Some(flags) = process_data.last_mut() else {
            return;
        };
        for (control, value) in values.iter().skip(self.sent()).enumerate() {
            if *value == Value::Digital(true) {
                *flags |= 1 << control;
            }
        }
    }
}
