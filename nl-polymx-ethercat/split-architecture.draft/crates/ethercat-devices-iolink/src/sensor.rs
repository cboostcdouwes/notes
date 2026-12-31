//! What a master's driver needs of the device on one of its ports.

use crate::smart_sensor::{Measurement, NoMeasurement};
use ethercat_port::Value;
use ethercat_realtime::coe::Place;

/// What a master is told about the device on a port, each value in IO-Link's own encoding. The
/// master validates the identity against what the device reports and refuses a mismatch, which
/// is how plugging the wrong device into a port becomes an error rather than nonsense readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortSettings {
    pub device_id: u32,
    pub vendor_id: u32,
    /// The IO-Link revision the master talks to the device with.
    pub version: u8,
    pub min_cycle_time: u8,
    /// The device's input process data length; [`pd_octets`] gives the octets.
    pub pd_in_length: u8,
    /// The device's output process data length, in the same encoding.
    pub pd_out_length: u8,
}

/// Octets of the longest process data a length byte can declare.
const MOST_OCTETS: usize = 32;

/// Octets of process data an IO-Link length byte declares.
///
/// Bit 7 set: the low five bits are the octets less one. Bit 7 clear: they are a number of bits,
/// carried in as many whole octets as hold them.
pub fn pd_octets(pd_length: u8) -> usize {
    let count = usize::from(pd_length & 0x1F);
    if pd_length & 0x80 != 0 { count + 1 } else { count.div_ceil(8) }
}

/// What a signal is to a machine, and where it is in the process data. Places count as IO-Link
/// does: bit 0 is the lowest bit of the octet transmitted last, and a number is transmitted
/// highest octet first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalContent {
    /// A measured quantity: a [`Value::Float`] that is absent while there is no measurement.
    Measured(Measurement),
    /// On while this measurement is absent because it lies below the sensor's range. A master
    /// makes it a condition of the sensor. Never a device's first signal.
    BelowRange(Measurement),
    /// The same for one above the range.
    AboveRange(Measurement),
    /// A count or a code the device sends, never below 0: a [`Value::Integer`].
    Number(Place),
    /// A level the device sends: [`Value::Boolean`].
    Level(Place),
    /// A level the device takes, in its output process data: [`Value::Boolean`].
    Control(Place),
}

impl SignalContent {
    /// What the signal reads in the input process data of one exchange with a port in operation.
    /// `None` for a level the device takes.
    pub fn read(&self, process_data: &[u8]) -> Option<Value> {
        Some(match self {
            SignalContent::Measured(measurement) => Value::Float(measurement.read(process_data).ok()),
            SignalContent::BelowRange(measurement) => {
                Value::Boolean(measurement.read(process_data) == Err(NoMeasurement::BelowRange))
            }
            SignalContent::AboveRange(measurement) => {
                Value::Boolean(measurement.read(process_data) == Err(NoMeasurement::AboveRange))
            }
            SignalContent::Number(place) => Value::Integer(number_at(*place, process_data) as i64),
            SignalContent::Level(place) => Value::Boolean(number_at(*place, process_data) != 0),
            SignalContent::Control(_) => return None,
        })
    }

    /// What the signal holds before the device said or was told anything.
    pub fn initial(&self) -> Value {
        match self {
            SignalContent::Measured(_) => Value::Float(None),
            SignalContent::Number(_) => Value::Integer(0),
            _ => Value::Boolean(false),
        }
    }
}

/// The number at a place of process data in the order of its transmission.
pub(crate) fn number_at(place: Place, process_data: &[u8]) -> u64 {
    let mut last_first = [0; MOST_OCTETS];
    let last_first = &mut last_first[..process_data.len()];
    last_first.copy_from_slice(process_data);
    last_first.reverse();
    place.get(last_first)
}

/// Puts a number at a place of process data in the order of its transmission, and leaves every
/// other bit as it was.
pub fn put_number_at(place: Place, process_data: &mut [u8], number: u64) {
    process_data.reverse();
    place.put(process_data, number);
    process_data.reverse();
}

/// One thing a device offers a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signal {
    /// The device's name for it: what its target is named after the sensor, as `<sensor>.<name>`,
    /// unless it is the device's first signal.
    pub name: &'static str,
    /// The unit of a measurement's value, where a source states one.
    pub unit: Option<&'static str>,
    pub content: SignalContent,
}

/// One IO-Link device model, as a master needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensorTable {
    /// The name a machine file writes for this model.
    pub model: &'static str,
    /// What the master is told about a port this model is fitted to.
    pub settings: PortSettings,
    /// What a device of this model offers, at least one signal. The first is what the device is
    /// for: its target carries the name a machine gives the sensor, and the others are parts of
    /// it.
    pub signals: Vec<Signal>,
}

/// A device model a master's driver can be given.
pub trait IoLinkSensor: Send + Sync + 'static {
    fn table(&self) -> SensorTable;

    /// The simulated device a simulated master has on a port this model is fitted to. By itself
    /// it does nothing but send; a device that does more has one of its own.
    #[cfg(feature = "simulated-ring")]
    fn simulated(&self) -> Box<dyn crate::SimIoLinkSensor> {
        Box::new(crate::SimTableSensor::new(&self.table()))
    }
}

impl IoLinkSensor for SensorTable {
    fn table(&self) -> SensorTable {
        self.clone()
    }
}
