//! A simulated device that follows the IO-Link Smart Sensor Profile, for a simulated master's
//! port.

use super::{CHANNELS, Input, Kind, Output, ProfileSensor};
use crate::{SimIoLinkSensor, SimulatedSensor};
use std::time::Duration;

impl Kind {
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

/// What a simulated sensor channel measures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measured {
    /// A measurement, in the device's own unit.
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

impl SimulatedSensor for ProfileSensor {
    fn simulated(&self) -> Box<dyn SimIoLinkSensor> {
        Box::new(SimProfileSensor::new(self))
    }
}
