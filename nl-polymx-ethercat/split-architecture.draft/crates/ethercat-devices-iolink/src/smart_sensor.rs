//! The process data structures of the IO-Link Smart Sensor Profile (2nd edition, version 1.2,
//! annex C), and [`ProfileSensor`]: a device that follows the profile, described by what its
//! maker states about it. Clause and table numbers in the comments are that document's.
//!
//! In every structure bit offset 0 is the lowest bit of the octet transmitted last, and an
//! integer is transmitted highest octet first.

#[cfg(feature = "simulated-ring")]
use crate::SimIoLinkSensor;
use crate::sensor::number_at;
use crate::{IoLinkSensor, PortSettings, SensorTable, Signal, SignalContent, pd_octets};
use ethercat_realtime::coe::Place;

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
    /// Output process data that is no structure of the profile, by its length byte. No signal
    /// sets any of it.
    Undescribed {
        length: u8,
    },
}

/// The data type of a measurement value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeasurementType {
    Int16,
    Int32,
    Float32,
}

/// The highest value a floating point measurement can have, and the lowest with a minus
/// (table B.8).
const FLOAT_LIMIT: f32 = 1.701_411_8e38;

/// Why a measurement is absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoMeasurement {
    /// The substitute value for a measurement below the sensor's range (table B.9, "out of
    /// range (-)").
    BelowRange,
    /// The substitute value for one above it ("out of range (+)").
    AboveRange,
    /// The substitute value for no measurement data, or a value that is not permitted.
    NoData,
}

/// A measurement in the process data, coded as the profile codes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measurement {
    pub number: MeasurementType,
    pub at: Place,
    /// The octet that makes an integer a count of ten to its power (B.6.4). Without one the
    /// count is the measurement.
    pub scale: Option<Place>,
    /// See [`MeasurementUnit::power_from_device_unit`].
    pub power_from_device_unit: i8,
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

impl MeasurementType {
    fn octets(self) -> usize {
        match self {
            MeasurementType::Int16 => 2,
            MeasurementType::Int32 | MeasurementType::Float32 => 4,
        }
    }

    /// The highest count an integer measurement can have (table B.8), and the count it holds for
    /// one above the sensor's range (table B.9). The lowest, and the one for below the range, are
    /// the same with a minus.
    fn limits(self) -> (i32, i32) {
        match self {
            MeasurementType::Int16 => (32_000, 32_760),
            _ => (2_147_482_880, 2_147_483_640),
        }
    }
}

impl Measurement {
    /// The measurement in the unit it is given in: of an integer a count of ten to the power of
    /// its scale (B.6.4), of a floating point value the value itself. A value outside the limits
    /// of table B.8 is no measurement: one of the two substitute values of table B.9 that tell
    /// on which side of the sensor's range it lies, or nothing.
    pub fn read(&self, process_data: &[u8]) -> Result<f64, NoMeasurement> {
        let bits = number_at(self.at, process_data) as u32;
        let to_unit = i32::from(self.power_from_device_unit);
        let count = match self.number {
            MeasurementType::Int16 => i32::from(bits as i16),
            MeasurementType::Int32 => bits as i32,
            MeasurementType::Float32 => {
                let value = f32::from_bits(bits);
                return match bits {
                    _ if value.abs() <= FLOAT_LIMIT => Ok(times_ten_to_the(to_unit, value.into())),
                    FLOAT_BELOW_RANGE_FIRST..=FLOAT_BELOW_RANGE_LAST => Err(NoMeasurement::BelowRange),
                    FLOAT_ABOVE_RANGE_FIRST..=FLOAT_ABOVE_RANGE_LAST => Err(NoMeasurement::AboveRange),
                    _ => Err(NoMeasurement::NoData),
                };
            }
        };
        let (highest, above) = self.number.limits();
        match count {
            _ if count == -above => Err(NoMeasurement::BelowRange),
            _ if count == above => Err(NoMeasurement::AboveRange),
            _ if !(-highest..=highest).contains(&count) => Err(NoMeasurement::NoData),
            _ => {
                let scale = self.scale.map_or(0, |scale| number_at(scale, process_data) as i8);
                // The two powers are applied as one: applied one after the other they round twice.
                Ok(times_ten_to_the(i32::from(scale) + to_unit, count.into()))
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
    measurement: Option<MeasurementType>,
    /// Switching signals per channel.
    switching: usize,
}

impl Shape {
    /// Octets a channel takes before the next channel's measurement.
    fn stride(&self) -> usize {
        match self.measurement {
            None => 1,
            Some(MeasurementType::Float32) => 4,
            Some(kind) => kind.octets() + 2,
        }
    }

    fn shared_flags(&self) -> bool {
        self.measurement == Some(MeasurementType::Float32)
    }

    fn octets(&self) -> usize {
        self.channels * self.stride() + if self.shared_flags() { 2 } else { 0 }
    }

    /// The bit offset of what a channel sends, within that of all channels.
    fn base(&self, channel: usize) -> usize {
        (self.channels - 1 - channel) * self.stride() * 8
    }

    /// Where a channel's measurement is, and the scale octet beside an integer: before the
    /// octets of flags.
    fn measurement(&self, channel: usize) -> Option<(MeasurementType, Place, Option<Place>)> {
        let number = self.measurement?;
        let bits = number.octets() * 8;
        Some(match self.shared_flags() {
            true => (number, Place { bit_offset: self.base(channel) + 16, bits }, None),
            false => {
                let scale = Place { bit_offset: self.base(channel) + 8, bits: 8 };
                (number, Place { bit_offset: self.base(channel) + 16, bits }, Some(scale))
            }
        })
    }

    /// Where a channel's switching signal is.
    fn switch(&self, channel: usize, switch: usize) -> Place {
        let first = if self.shared_flags() { channel * self.switching } else { self.base(channel) };
        Place { bit_offset: first + switch, bits: 1 }
    }

    /// Where a channel's option bit is: after the switching signals.
    fn option(&self, channel: usize) -> Place {
        let after = if self.shared_flags() {
            self.channels * self.switching + channel
        } else {
            self.base(channel) + self.switching
        };
        Place { bit_offset: after, bits: 1 }
    }
}

impl Input {
    fn shape(self) -> Shape {
        let (channels, measurement, switching) = match self {
            Input::Pdi8Bool1 => (1, None, 1),
            Input::Pdi8Bool2 => (1, None, 2),
            Input::Pdi32Int16Int8 => (1, Some(MeasurementType::Int16), 0),
            Input::Pdi48Int32Int8 => (1, Some(MeasurementType::Int32), 0),
            Input::Pdi32Msdc32_1 => (1, Some(MeasurementType::Int16), 2),
            Input::Pdi64Msdc32_2 => (2, Some(MeasurementType::Int16), 2),
            Input::Pdi96Msdc32_3 => (3, Some(MeasurementType::Int16), 2),
            Input::Pdi128Msdc32_4 => (4, Some(MeasurementType::Int16), 2),
            Input::Pdi48Msdc48_1 => (1, Some(MeasurementType::Int32), 2),
            Input::Pdi96Msdc48_2 => (2, Some(MeasurementType::Int32), 2),
            Input::Pdi144Msdc48_3 => (3, Some(MeasurementType::Int32), 2),
            Input::Pdi192Msdc48_4 => (4, Some(MeasurementType::Int32), 2),
            Input::Pdi48Msdcf1 => (1, Some(MeasurementType::Float32), 2),
            Input::Pdi80Msdcf2 => (2, Some(MeasurementType::Float32), 2),
            Input::Pdi112Msdcf3 => (3, Some(MeasurementType::Float32), 2),
            Input::Pdi144Msdcf4 => (4, Some(MeasurementType::Float32), 2),
        };
        Shape { channels, measurement, switching }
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
            Output::Undescribed { .. } => 0,
        }
    }

    /// The length byte of the structure.
    fn length(self) -> u8 {
        match self {
            Output::Undescribed { length } => length,
            Output::Pdo8Bool1 | Output::Pdo8Bool2 | Output::Pdo8Bool3 | Output::Pdo8Bool4 => pd_length(1),
            _ => pd_length(2),
        }
    }

    /// Octets of the structure.
    pub fn octets(self) -> usize {
        pd_octets(self.length())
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
const CHANNEL_SWITCHES: [[&str; 2]; CHANNELS] =
    [["SSC1.1", "SSC1.2"], ["SSC2.1", "SSC2.2"], ["SSC3.1", "SSC3.2"], ["SSC4.1", "SSC4.2"]];
const UNCERTAINTY: &str = "Uncertainty";
const UNCERTAINTIES: [&str; CHANNELS] = ["Uncertainty1", "Uncertainty2", "Uncertainty3", "Uncertainty4"];
/// The conditions of a measurement that lies outside the sensor's range, by its side.
const BELOW_RANGE: &str = "below_range";
const BELOW_RANGES: [&str; CHANNELS] = ["below_range_1", "below_range_2", "below_range_3", "below_range_4"];
const ABOVE_RANGE: &str = "above_range";
const ABOVE_RANGES: [&str; CHANNELS] = ["above_range_1", "above_range_2", "above_range_3", "above_range_4"];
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
/// side of the sensor's range a measurement lies that reads as none; then the maker's own numbers
/// and the control signals.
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
    /// The scale octet the device sends beside an integer measurement. Its driver takes the scale
    /// from the process data; this is what the simulated device starts with.
    pub sent_scale: i8,
    /// Numbers the maker has in bits the profile leaves to it, by name.
    pub own_numbers: &'static [(&'static str, Place)],
}

impl IoLinkSensor for ProfileSensor {
    fn table(&self) -> SensorTable {
        let shape = self.input.shape();
        let single = shape.channels == 1;
        let signal = |name, content| Signal { name, unit: None, content };
        let mut signals = Vec::new();
        for channel in 0..shape.channels {
            let unit = self.units.get(channel);
            let measurement = shape.measurement(channel).map(|(number, at, scale)| Measurement {
                number,
                at,
                scale,
                power_from_device_unit: unit.map_or(0, |unit| unit.power_from_device_unit),
            });
            if let Some(measurement) = measurement {
                let name = if single { MEASUREMENT } else { MEASUREMENTS[channel] };
                let unit = unit.map(|unit| unit.name);
                signals.push(Signal { name, unit, content: SignalContent::Measured(measurement) });
            }
            for switch in 0..shape.switching {
                let name = match (single, shape.switching) {
                    (true, 1) => SWITCH,
                    (true, _) => SWITCHES[switch],
                    (false, _) => CHANNEL_SWITCHES[channel][switch],
                };
                signals.push(signal(name, SignalContent::Level(shape.switch(channel, switch))));
            }
            if self.uncertainty {
                let name = if single { UNCERTAINTY } else { UNCERTAINTIES[channel] };
                signals.push(signal(name, SignalContent::Level(shape.option(channel))));
            }
            if let Some(measurement) = measurement {
                let [below, above] = match single {
                    true => [BELOW_RANGE, ABOVE_RANGE],
                    false => [BELOW_RANGES[channel], ABOVE_RANGES[channel]],
                };
                signals.push(signal(below, SignalContent::BelowRange(measurement)));
                signals.push(signal(above, SignalContent::AboveRange(measurement)));
            }
        }
        signals.extend(self.own_numbers.iter().map(|(name, place)| signal(name, SignalContent::Number(*place))));
        let controls = self.output.map_or(0, Output::signals);
        for control in 0..controls {
            let name = if controls == 1 { CONTROL } else { CONTROLS[control] };
            signals.push(signal(name, SignalContent::Control(Place { bit_offset: control, bits: 1 })));
        }
        SensorTable {
            model: self.model,
            settings: PortSettings {
                device_id: self.device_id,
                vendor_id: self.vendor_id,
                version: self.version,
                min_cycle_time: self.min_cycle_time,
                pd_in_length: pd_length(self.input.octets()),
                pd_out_length: self.output.map_or(0, Output::length),
            },
            signals,
        }
    }

    #[cfg(feature = "simulated-ring")]
    fn simulated(&self) -> Box<dyn SimIoLinkSensor> {
        Box::new(SimProfileSensor::new(self))
    }
}
