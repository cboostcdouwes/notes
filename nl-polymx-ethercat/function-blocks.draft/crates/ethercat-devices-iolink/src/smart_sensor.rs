//! The process data structures of the IO-Link Smart Sensor Profile (2nd edition, version 1.2,
//! annex C), and [`ProfileSensor`]: a device that follows the profile, described by what its
//! maker states about it. Clause and table numbers in the comments are that document's.
//!
//! In every structure bit offset 0 is the lowest bit of the octet transmitted last, and an
//! integer is transmitted highest octet first.

use crate::{IoLinkSensor, PortSettings, Signal, SignalKind, SimIoLinkSensor};
use ethercat_port::{Measurement, Quality, Value};
use std::time::Duration;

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

    /// The measurement in its unit, from its octets and the scale octet beside it: an integer
    /// is a count of ten to the power of the scale (B.6.4), a floating point value is the
    /// measurement itself. `None` for every value outside the limits of table B.8: a
    /// substitute value of table B.9 or one that is not permitted.
    fn read(self, octets: &[u8], scale: i8) -> Option<f64> {
        let count = match self {
            Kind::Int16 => i32::from(i16::from_be_bytes([octets[0], octets[1]])),
            Kind::Int32 => i32::from_be_bytes([octets[0], octets[1], octets[2], octets[3]]),
            Kind::Float32 => {
                let value = f32::from_be_bytes([octets[0], octets[1], octets[2], octets[3]]);
                return (value.abs() <= FLOAT_LIMIT).then_some(f64::from(value));
            }
        };
        let (lowest, highest) = self.limits();
        let power = 10f64.powi(i32::from(scale.unsigned_abs()));
        (lowest..=highest).contains(&count).then(|| {
            // Dividing by a power of ten gives the nearest number to the decimal value;
            // multiplying by its inverse does not.
            if scale < 0 {
                f64::from(count) / power
            } else {
                f64::from(count) * power
            }
        })
    }

    /// What a device sends for this measurement (table B.9 for what is no value), as the bits
    /// of the measurement's octets.
    fn bits(self, measured: Measured, scale: i8) -> u32 {
        let count = |below: i32, above: i32, nothing: i32| match measured {
            Measured::Value(value) => (value / 10f64.powi(scale.into())).round() as i32,
            Measured::BelowRange => below,
            Measured::AboveRange => above,
            Measured::Nothing => nothing,
        };
        match self {
            Kind::Int16 => count(-32_760, 32_760, 32_764) as u32,
            Kind::Int32 => count(-2_147_483_640, 2_147_483_640, 2_147_483_644) as u32,
            Kind::Float32 => match measured {
                Measured::Value(value) => (value as f32).to_bits(),
                Measured::BelowRange => (-2.65e38f32).to_bits(),
                Measured::AboveRange => 2.65e38f32.to_bits(),
                Measured::Nothing => 3.3e38f32.to_bits(),
            },
        }
    }
}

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
const CONTROL: &str = "CSC";
const CONTROLS: [&str; 4] = ["CSC1", "CSC2", "CSC3", "CSC4"];

/// A device that follows the Smart Sensor Profile, as its maker's description states it.
///
/// Its signals, per sensor channel: the measurement, the switching signals, and the
/// uncertainty flag where the device has one; then the control signals. A control signal that
/// is set switches its sensor channel off (B.7.2).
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
    /// The unit of each sensor channel's measurement, in the order of the channels. A channel
    /// beyond the list has none.
    pub units: &'static [&'static str],
}

impl ProfileSensor {
    fn controls(&self) -> usize {
        self.output.map_or(0, Output::signals)
    }

    /// Signals the device sends.
    fn sent(&self) -> usize {
        let shape = self.input.shape();
        let per_channel = usize::from(shape.measurement.is_some())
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
                    unit: self.units.get(channel).copied(),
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
            if let Some(kind) = shape.measurement {
                let octets = &process_data[channel * shape.stride()..];
                // A floating point measurement has no scale octet, and takes none.
                let scale = octets[kind.octets()] as i8;
                // The option bit is a signal of its own, so the measurement carries no grade.
                set(Value::Measurement(kind.read(octets, scale).map(|value| Measurement {
                    value,
                    quality: Quality::Unknown,
                })));
            }
            for switch in 0..shape.switching {
                set(Value::Digital(bit(process_data, shape.switch_bit(channel, switch))));
            }
            if self.uncertainty {
                set(Value::Digital(bit(process_data, shape.option_bit(channel))));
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

/// What a simulated sensor channel measures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measured {
    /// A measurement, in the channel's unit.
    Value(f64),
    /// Outside the detection range, below it.
    BelowRange,
    /// Outside the detection range, above it.
    AboveRange,
    /// No measurement, for any reason.
    Nothing,
}

/// One sensor channel of a simulated profile sensor, set by a test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimChannel {
    pub measured: Measured,
    pub switching: [bool; 2],
    pub uncertain: bool,
    /// The scale octet the channel sends beside an integer measurement: the measurement is
    /// sent as a count of ten to this power.
    pub scale: i8,
}

/// A simulated device that follows the profile, written from the profile's annexes B and C: it
/// places every item at its bit offset, sends the substitute values of table B.9, and switches
/// a sensor channel off while its control signal is set (B.7.2).
///
/// Assumed, not read from the profile, which leaves it to the profile type: control signal
/// `n` belongs to sensor channel `n`, and the last control signal to every channel after it.
pub struct SimProfileSensor {
    identity: (u32, u32),
    input: Input,
    output: Option<Output>,
    uncertainty: bool,
    pub channels: [SimChannel; CHANNELS],
    /// The control signals of the last valid output process data.
    controls: [bool; 4],
}

impl SimProfileSensor {
    pub fn new(sensor: &ProfileSensor) -> SimProfileSensor {
        SimProfileSensor {
            identity: (sensor.device_id, sensor.vendor_id),
            input: sensor.input,
            output: sensor.output,
            uncertainty: sensor.uncertainty,
            channels: [SimChannel {
                measured: Measured::Value(0.0),
                switching: [false; 2],
                uncertain: false,
                scale: 0,
            }; CHANNELS],
            controls: [false; 4],
        }
    }

    /// Whether a sensor channel is switched off by its control signal.
    pub fn disabled(&self, channel: usize) -> bool {
        match self.output.map(Output::signals) {
            Some(controls) => self.controls[channel.min(controls - 1)],
            None => false,
        }
    }
}

/// Writes the low `bits` of `value` at a bit offset of a structure.
fn put(process_data: &mut [u8], offset: usize, bits: usize, value: u32) {
    for bit in 0..bits {
        let at = offset + bit;
        let octet = process_data.len() - 1 - at / 8;
        if value >> bit & 1 != 0 {
            process_data[octet] |= 1 << (at % 8);
        }
    }
}

impl SimIoLinkSensor for SimProfileSensor {
    fn identity(&self) -> (u32, u32) {
        self.identity
    }

    fn process_data_bytes(&self) -> usize {
        self.input.octets()
    }

    fn exchange(&mut self, _period: Duration, outputs: &[u8], process_data: &mut [u8]) {
        // Without valid output process data a channel stays as it was (B.7.2).
        if let (Some(output), Some(flags)) = (self.output, outputs.last()) {
            for control in 0..output.signals() {
                self.controls[control] = flags >> control & 1 != 0;
            }
        }
        let shape = self.input.shape();
        process_data.fill(0);
        for number in 0..shape.channels {
            let channel = self.channels[number];
            let disabled = self.disabled(number);
            if let Some(kind) = shape.measurement {
                let measured = if disabled { Measured::Nothing } else { channel.measured };
                // The measurement ends where the next channel's octets, or the flags, begin.
                let after = (shape.channels - 1 - number) * shape.stride() * 8
                    + if shape.shared_flags() { 16 } else { 0 };
                let bits = kind.bits(measured, channel.scale);
                if shape.shared_flags() {
                    put(process_data, after, 32, bits);
                } else {
                    put(process_data, after + 16, kind.octets() * 8, bits);
                    put(process_data, after + 8, 8, u32::from(channel.scale as u8));
                }
            }
            for switch in 0..shape.switching {
                let level = !disabled && channel.switching[switch];
                put(process_data, shape.switch_bit(number, switch), 1, u32::from(level));
            }
            if self.uncertainty {
                put(process_data, shape.option_bit(number), 1, u32::from(channel.uncertain));
            }
        }
    }
}
