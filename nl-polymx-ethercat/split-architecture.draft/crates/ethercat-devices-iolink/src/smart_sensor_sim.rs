//! A simulated device that follows the IO-Link Smart Sensor Profile, for a simulated master's
//! port.

use super::{CHANNELS, Input, MeasurementType, Output, ProfileSensor};
use crate::SimIoLinkSensor;
use crate::sensor::put_number_at;
use ethercat_realtime::coe::Place;
use std::time::Duration;

impl MeasurementType {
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
            MeasurementType::Int16 => count(-32_760, 32_760, 32_764) as u32,
            MeasurementType::Int32 => count(-2_147_483_640, 2_147_483_640, 2_147_483_644) as u32,
            MeasurementType::Float32 => match measured {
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

/// A simulated device that follows the profile. Where each item is it takes from the structure,
/// as the driver does; what the device does is written from the profile's annex B: it sends the
/// substitute values of table B.9, and switches a sensor channel off while its control signal is
/// set (B.7.2).
///
/// Assumed, not read from the profile, which leaves it to the profile type: control signal
/// `n` belongs to sensor channel `n`, and the last control signal to every channel after it.
pub struct SimProfileSensor {
    identity: (u32, u32),
    input: Input,
    output: Option<Output>,
    uncertainty: bool,
    pub channels: [SimChannel; CHANNELS],
    /// What the device sends of the maker's own numbers, in the order the sensor states them.
    pub own_numbers: Vec<u64>,
    places_of_own_numbers: Vec<Place>,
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
                scale: sensor.sent_scale,
            }; CHANNELS],
            own_numbers: vec![0; sensor.own_numbers.len()],
            places_of_own_numbers: sensor.own_numbers.iter().map(|(_, place)| *place).collect(),
            controls: [false; 4],
        }
    }

    /// Whether a sensor channel is switched off by its control signal.
    pub fn disabled(&self, channel: usize) -> bool {
        match self.output.map(Output::signals) {
            None | Some(0) => false,
            Some(controls) => self.controls[channel.min(controls - 1)],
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
            if let Some((coded_as, at, scale)) = shape.measurement(number) {
                let measured = if disabled { Measured::Nothing } else { channel.measured };
                put_number_at(at, process_data, coded_as.bits(measured, channel.scale).into());
                if let Some(scale) = scale {
                    put_number_at(scale, process_data, channel.scale as u64);
                }
            }
            for switch in 0..shape.switching {
                let level = !disabled && channel.switching[switch];
                put_number_at(shape.switch(number, switch), process_data, level.into());
            }
            if self.uncertainty {
                put_number_at(shape.option(number), process_data, channel.uncertain.into());
            }
        }
        for (place, number) in self.places_of_own_numbers.iter().zip(&self.own_numbers) {
            put_number_at(*place, process_data, *number);
        }
    }
}
