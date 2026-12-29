//! What a master's driver needs of the device on one of its ports.

use ethercat_port::{TargetKind, Value};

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

/// Octets of process data an IO-Link length byte declares.
///
/// Bit 7 set: the low five bits are the octets less one. Bit 7 clear: they are a number of bits,
/// carried in as many whole octets as hold them.
pub fn pd_octets(pd_length: u8) -> usize {
    let count = usize::from(pd_length & 0x1F);
    if pd_length & 0x80 != 0 {
        count + 1
    } else {
        count.div_ceil(8)
    }
}

/// What one signal of a device is to a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalKind {
    /// A measured quantity: [`Value::Measurement`].
    Measurement,
    /// A number the device sends: [`Value::Number`].
    Number,
    /// A level the device sends: [`Value::Digital`].
    DigitalIn,
    /// A level the device takes: [`Value::Digital`].
    DigitalOut,
    /// A level the device sends that is on while something about its reading is amiss, such
    /// as a measurement outside the sensor's range: [`Value::Digital`]. A master makes it a
    /// condition of the sensor. Never a device's first signal.
    Condition,
}

impl SignalKind {
    pub fn target(self) -> TargetKind {
        match self {
            SignalKind::Measurement => TargetKind::Measurement,
            SignalKind::Number => TargetKind::NumberIn,
            SignalKind::DigitalIn | SignalKind::Condition => TargetKind::DigitalIn,
            SignalKind::DigitalOut => TargetKind::DigitalOut,
        }
    }

    /// What a signal of this kind holds before the device said or was told anything.
    pub fn initial(self) -> Value {
        match self {
            SignalKind::Measurement => Value::Measurement(None),
            SignalKind::Number => Value::Number(0),
            SignalKind::DigitalIn | SignalKind::DigitalOut | SignalKind::Condition => {
                Value::Digital(false)
            }
        }
    }
}

/// One thing a device offers a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signal {
    /// The device's name for it: what its target is named after the sensor, as `<sensor>.<name>`,
    /// unless it is the device's first signal.
    pub name: &'static str,
    pub kind: SignalKind,
    /// The unit of a measurement's value, where a source states one.
    pub unit: Option<&'static str>,
}

/// One IO-Link device model, as a master needs it. Implemented by the crate that knows the
/// device; the master names no model.
pub trait IoLinkSensor: Send + Sync + 'static {
    /// The name a machine file writes for this model.
    fn model(&self) -> &'static str;

    /// What the master is told about a port this model is fitted to.
    fn settings(&self) -> PortSettings;

    /// What a device of this model offers, at least one signal. The first is what the device is
    /// for: its target carries the name a machine gives the sensor, and the others are parts of
    /// it. `values` of [`decode`](Self::decode) and [`encode`](Self::encode) holds one value per
    /// signal, in this order.
    fn signals(&self) -> Vec<Signal>;

    /// The input process data of one exchange with a port in operation: sets the value of
    /// every signal the device sends and leaves the others. Must not allocate or block.
    fn decode(&self, process_data: &[u8], values: &mut [Value]);

    /// The output process data for the next exchange, from the values of the signals the
    /// device takes. Called only for a model with such a signal. Must not allocate or block.
    fn encode(&self, _values: &[Value], _process_data: &mut [u8]) {}
}
