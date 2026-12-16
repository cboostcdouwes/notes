//! A simulated EL6224, with simulated IO-Link sensors on its ports: the object dictionary the
//! start-up touches (each port's TxPDO 0x1A00 + n, the input assignment 0x1C13, each port's
//! settings block 0x8000 + 0x10 * n, the port status F100), what the master refuses, the input
//! image as the assignment lays it out, and each port's state.
//!
//! No EL6224 manual is among the sources. Read from the sources: the port status byte holds the
//! port mode in its low bits (0 disabled, 3 operate, 4 COMSTOP), bit 3 marks invalid process
//! data, errors sit in the high nibble (`docs/DIAGNOSTIC_CODES.md`); 0x1A80 carries F100:01-04;
//! the master validates a port's configured identity against the sensor's.
//!
//! Assumed, not read from a document:
//! - Each port's input object 0x60n0 holds the sensor's process data and a status byte after it,
//!   with subindex 1 the first 32 bits, 2 the next 8 and 3 the status byte, as the 0.0.5
//!   driver's mapping comments name them; it exists only for 5 bytes of process data.
//! - A TxPDO 0x1A0n carries port n's data whichever input object 0x60k0 its entries name. The
//!   0.0.5 driver maps 0x6000 into every port's TxPDO and reads each port's own sensor on the
//!   rig, so the real master either does this or ignores the entries.
//! - Mapping and assignment entries are writable only while their count is 0 and only in PRE-OP
//!   (ETG.1000.6); at most 3 entries per port TxPDO.
//! - At power-on 0x1C13 assigns 0x1A80 alone and each 0x1A0n maps its own 0x60n0:01-03; no
//!   output PDO is assigned.
//! - A port takes its settings when 0x80n0:28 is written: mode 3 with a plugged sensor whose
//!   identity and process data length match goes to operate (3), otherwise COMSTOP (4); any
//!   other mode leaves the port disabled (0). An unplugged sensor puts its port in COMSTOP, and
//!   plugging it back returns the port to operate.
//! - A port out of operation keeps its last process data bytes in the image.

use crate::el6224::{bus_name, pd_bytes, ports};
use ethercat_realtime::{ABORT_NO_OBJECT, ABORT_READ_ONLY, Identity, SimDevice};
use std::any::Any;
use std::collections::BTreeMap;
use std::time::Duration;

/// A sensor plugged into a simulated master's port. Written from the sensor's documented
/// behaviour.
pub trait SimIoLinkSensor: Send + Any {
    /// `(device_id, vendor_id)` the sensor reports to the master.
    fn identity(&self) -> (u32, u32);

    /// Bytes of input process data the sensor sends.
    fn process_data_bytes(&self) -> usize;

    /// One exchange while its port is in operation: fills the process data and returns the
    /// status byte that follows it. Must not allocate.
    fn exchange(&mut self, period: Duration, process_data: &mut [u8]) -> u8;
}

const BECKHOFF: u32 = 0x0000_0002;
/// The EL6224's product code; nothing in the cycle reads it.
const PRODUCT: u32 = 0x1850_3052;

/// Data type does not match, length of service parameter does not match.
const ABORT_LENGTH: u32 = 0x0607_0010;
/// Subindex does not exist.
const ABORT_NO_SUB: u32 = 0x0609_0011;
/// Subindex cannot be written, SI0 must be 0 for write access.
const ABORT_COUNT_NOT_ZERO: u32 = 0x0601_0003;
/// The object cannot be mapped to the PDO.
const ABORT_NOT_MAPPABLE: u32 = 0x0604_0041;
/// Value range of parameter exceeded.
const ABORT_VALUE_RANGE: u32 = 0x0609_0030;
/// Data cannot be transferred in the present device state.
const ABORT_DEVICE_STATE: u32 = 0x0800_0022;
/// The general refusal a test can inject.
const ABORT_GENERAL: u32 = 0x0800_0000;

const STATUS_PDO: u16 = 0x1A80;
const PORT_PDO: u16 = 0x1A00;
const PORT_INPUTS: u16 = 0x6000;
const PORT_SETTINGS: u16 = 0x8000;
const PORT_STATUS: u16 = 0xF100;
/// Entries a port's TxPDO takes.
const PORT_PDO_ENTRIES: usize = 3;
/// Process data bytes of the largest IO-Link frame a length byte can declare.
const MAX_PROCESS_DATA: usize = 31;

const DISABLED: u8 = 0;
const OPERATE: u8 = 3;
const COMSTOP: u8 = 4;
/// The settings mode that runs a port as IO-Link.
const IO_LINK_MODE: u16 = 3;

/// What a port's settings block holds.
#[derive(Debug, Clone, Copy, Default)]
struct Settings {
    device_id: u32,
    vendor_id: u32,
    version: u8,
    min_cycle_time: u8,
    pd_in_length: u8,
    pd_out_length: u8,
    start: u16,
}

struct Port {
    sensor: Option<Box<dyn SimIoLinkSensor>>,
    plugged: bool,
    settings: Settings,
    status: u8,
    process_data: [u8; MAX_PROCESS_DATA],
    sensor_status: u8,
    mapping_count: u8,
    mapping: [u32; PORT_PDO_ENTRIES],
}

/// Where one run of input bytes comes from.
#[derive(Debug, Clone, Copy)]
enum Segment {
    /// Every port's status byte.
    Status,
    /// Bytes of a port's process data.
    ProcessData { port: usize, from: usize, len: usize },
    /// A port's status byte after its process data.
    SensorStatus { port: usize },
}

pub struct SimEl6224 {
    ports: Vec<Port>,
    assignment_count: u8,
    assignment: Vec<u16>,
    safe_op: bool,
    /// The input image, fixed when the master enters SAFE-OP.
    layout: Vec<Segment>,
    /// Writes a test makes the master refuse.
    refused: BTreeMap<(u16, u8), u32>,
}

impl SimEl6224 {
    /// A master with `sensors[n]` plugged into port `n`; the other ports are empty.
    pub fn new(sensors: Vec<Box<dyn SimIoLinkSensor>>) -> SimEl6224 {
        let mut sensors = sensors.into_iter();
        let all: Vec<Port> = (0..ports())
            .map(|n| Port {
                sensor: sensors.next(),
                plugged: true,
                settings: Settings::default(),
                status: DISABLED,
                process_data: [0; MAX_PROCESS_DATA],
                sensor_status: 0,
                mapping_count: PORT_PDO_ENTRIES as u8,
                mapping: own_entries(n),
            })
            .collect();
        let mut assignment = vec![0; 1 + ports()];
        assignment[0] = STATUS_PDO;
        SimEl6224 {
            ports: all,
            assignment_count: 1,
            assignment,
            safe_op: false,
            layout: Vec::new(),
            refused: BTreeMap::new(),
        }
    }

    /// The master refuses this write.
    pub fn refuse_write(&mut self, index: u16, sub: u8) {
        self.refused.insert((index, sub), ABORT_GENERAL);
    }

    /// Pulls the sensor's cable from a port.
    pub fn unplug(&mut self, port: usize) {
        self.ports[port].plugged = false;
        self.evaluate(port);
    }

    pub fn plug(&mut self, port: usize) {
        self.ports[port].plugged = true;
        self.evaluate(port);
    }

    pub fn port_status(&self, port: usize) -> u8 {
        self.ports[port].status
    }

    /// The simulated sensor in a port, by its concrete type.
    pub fn sensor<S: SimIoLinkSensor>(&mut self, port: usize) -> &mut S {
        let sensor: &mut dyn Any = self.ports[port]
            .sensor
            .as_deref_mut()
            .expect("no sensor in this port");
        sensor
            .downcast_mut::<S>()
            .expect("the sensor in this port is another type")
    }

    fn evaluate(&mut self, port: usize) {
        let port = &mut self.ports[port];
        let settings = port.settings;
        port.status = if settings.start != IO_LINK_MODE {
            DISABLED
        } else {
            match &port.sensor {
                Some(sensor)
                    if port.plugged
                        && sensor.identity() == (settings.device_id, settings.vendor_id)
                        && pd_bytes(settings.pd_in_length) == Ok(sensor.process_data_bytes()) =>
                {
                    OPERATE
                }
                _ => COMSTOP,
            }
        };
    }

    /// The input image the current assignment lays out.
    fn segments(&self) -> Vec<Segment> {
        let mut segments = Vec::new();
        for &pdo in &self.assignment[..usize::from(self.assignment_count)] {
            if pdo == STATUS_PDO {
                segments.push(Segment::Status);
                continue;
            }
            let port = usize::from(pdo - PORT_PDO);
            let entries = &self.ports[port].mapping[..usize::from(self.ports[port].mapping_count)];
            for &entry in entries {
                segments.push(match (entry >> 8) & 0xFF {
                    1 => Segment::ProcessData { port, from: 0, len: 4 },
                    2 => Segment::ProcessData { port, from: 4, len: 1 },
                    _ => Segment::SensorStatus { port },
                });
            }
        }
        segments
    }

    fn port_settings_write(&mut self, port: usize, sub: u8, data: &[u8]) -> Result<(), u32> {
        let settings = &mut self.ports[port].settings;
        match sub {
            0x04 => settings.device_id = u32::from_le_bytes(exact(data)?),
            0x05 => settings.vendor_id = u32::from_le_bytes(exact(data)?),
            0x20 => settings.version = u8::from_le_bytes(exact(data)?),
            0x22 => settings.min_cycle_time = u8::from_le_bytes(exact(data)?),
            0x24 => settings.pd_in_length = u8::from_le_bytes(exact(data)?),
            0x25 => settings.pd_out_length = u8::from_le_bytes(exact(data)?),
            0x28 => {
                settings.start = u16::from_le_bytes(exact(data)?);
                self.evaluate(port);
            }
            _ => return Err(ABORT_NO_SUB),
        }
        Ok(())
    }

    fn port_settings_read(&self, port: usize, sub: u8) -> Result<Vec<u8>, u32> {
        let settings = &self.ports[port].settings;
        Ok(match sub {
            0x04 => settings.device_id.to_le_bytes().to_vec(),
            0x05 => settings.vendor_id.to_le_bytes().to_vec(),
            0x20 => vec![settings.version],
            0x22 => vec![settings.min_cycle_time],
            0x24 => vec![settings.pd_in_length],
            0x25 => vec![settings.pd_out_length],
            0x28 => settings.start.to_le_bytes().to_vec(),
            _ => return Err(ABORT_NO_SUB),
        })
    }

    fn mapping_write(&mut self, port: usize, sub: u8, data: &[u8]) -> Result<(), u32> {
        if self.safe_op {
            return Err(ABORT_DEVICE_STATE);
        }
        let ports = self.ports.len();
        let pdo = &mut self.ports[port];
        if sub == 0 {
            let count = u8::from_le_bytes(exact(data)?);
            if usize::from(count) > PORT_PDO_ENTRIES
                || pdo.mapping[..usize::from(count)].contains(&0)
            {
                return Err(ABORT_VALUE_RANGE);
            }
            pdo.mapping_count = count;
            return Ok(());
        }
        let Some(slot) = pdo.mapping.get_mut(usize::from(sub) - 1) else {
            return Err(ABORT_NO_SUB);
        };
        if pdo.mapping_count != 0 {
            return Err(ABORT_COUNT_NOT_ZERO);
        }
        let entry = u32::from_le_bytes(exact(data)?);
        if !mappable(entry, ports) {
            return Err(ABORT_NOT_MAPPABLE);
        }
        *slot = entry;
        Ok(())
    }

    fn assignment_write(&mut self, sub: u8, data: &[u8]) -> Result<(), u32> {
        if self.safe_op {
            return Err(ABORT_DEVICE_STATE);
        }
        if sub == 0 {
            let count = u8::from_le_bytes(exact(data)?);
            if usize::from(count) > self.assignment.len()
                || self.assignment[..usize::from(count)].contains(&0)
            {
                return Err(ABORT_VALUE_RANGE);
            }
            self.assignment_count = count;
            return Ok(());
        }
        let ports = self.ports.len() as u16;
        let Some(slot) = self.assignment.get_mut(usize::from(sub) - 1) else {
            return Err(ABORT_NO_SUB);
        };
        if self.assignment_count != 0 {
            return Err(ABORT_COUNT_NOT_ZERO);
        }
        let pdo = u16::from_le_bytes(exact(data)?);
        if pdo != STATUS_PDO && !(PORT_PDO..PORT_PDO + ports).contains(&pdo) {
            return Err(ABORT_VALUE_RANGE);
        }
        *slot = pdo;
        Ok(())
    }
}

/// Port `n`'s TxPDO entries at power-on: its own input object's three subindices.
fn own_entries(n: usize) -> [u32; PORT_PDO_ENTRIES] {
    let index = u32::from(PORT_INPUTS) + 0x10 * n as u32;
    [index << 16 | 0x0120, index << 16 | 0x0208, index << 16 | 0x0308]
}

/// An entry naming one of the input objects' subindices with its exact length.
fn mappable(entry: u32, ports: usize) -> bool {
    let index = (entry >> 16) as u16;
    let object = (0..ports).any(|n| index == PORT_INPUTS + 0x10 * n as u16);
    object && matches!(entry & 0xFFFF, 0x0120 | 0x0208 | 0x0308)
}

fn exact<const N: usize>(data: &[u8]) -> Result<[u8; N], u32> {
    data.try_into().map_err(|_| ABORT_LENGTH)
}

/// Which port an object in a per-port range belongs to.
fn port_of(index: u16, base: u16, stride: u16, ports: usize) -> Option<usize> {
    let offset = index.checked_sub(base)?;
    let port = usize::from(offset / stride);
    (offset % stride == 0 && port < ports).then_some(port)
}

impl SimDevice for SimEl6224 {
    fn identity(&self) -> Identity {
        Identity {
            name: bus_name().to_owned(),
            vendor: BECKHOFF,
            product: PRODUCT,
            revision: 0x0010_0000,
        }
    }

    fn image_sizes(&self) -> (usize, usize) {
        let inputs = self
            .segments()
            .iter()
            .map(|segment| match segment {
                Segment::Status => self.ports.len(),
                Segment::ProcessData { len, .. } => *len,
                Segment::SensorStatus { .. } => 1,
            })
            .sum();
        (inputs, 0)
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        let ports = self.ports.len();
        if let Some(port) = port_of(index, PORT_PDO, 1, ports) {
            let pdo = &self.ports[port];
            return match sub {
                0 => Ok(vec![pdo.mapping_count]),
                _ => pdo
                    .mapping
                    .get(usize::from(sub) - 1)
                    .map(|entry| entry.to_le_bytes().to_vec())
                    .ok_or(ABORT_NO_SUB),
            };
        }
        if let Some(port) = port_of(index, PORT_SETTINGS, 0x10, ports) {
            return self.port_settings_read(port, sub);
        }
        let identity = self.identity();
        match (index, sub) {
            (0x1008, 0) => Ok(identity.name.into_bytes()),
            (0x1018, 1) => Ok(identity.vendor.to_le_bytes().to_vec()),
            (0x1018, 2) => Ok(identity.product.to_le_bytes().to_vec()),
            (0x1018, 3) => Ok(identity.revision.to_le_bytes().to_vec()),
            (STATUS_PDO, 0) => Ok(vec![ports as u8]),
            (STATUS_PDO, sub) if usize::from(sub) <= ports => {
                Ok((u32::from(PORT_STATUS) << 16 | u32::from(sub) << 8 | 8).to_le_bytes().to_vec())
            }
            (0x1C12, 0) => Ok(vec![0]),
            (0x1C13, 0) => Ok(vec![self.assignment_count]),
            (0x1C13, sub) => self
                .assignment
                .get(usize::from(sub) - 1)
                .map(|pdo| pdo.to_le_bytes().to_vec())
                .ok_or(ABORT_NO_SUB),
            (PORT_STATUS, sub) if (1..=ports).contains(&usize::from(sub)) => {
                Ok(vec![self.ports[usize::from(sub) - 1].status])
            }
            (STATUS_PDO | PORT_STATUS, _) => Err(ABORT_NO_SUB),
            _ => Err(ABORT_NO_OBJECT),
        }
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        if let Some(abort) = self.refused.get(&(index, sub)) {
            return Err(*abort);
        }
        let ports = self.ports.len();
        if let Some(port) = port_of(index, PORT_PDO, 1, ports) {
            return self.mapping_write(port, sub, data);
        }
        if let Some(port) = port_of(index, PORT_SETTINGS, 0x10, ports) {
            return self.port_settings_write(port, sub, data);
        }
        match index {
            0x1C13 => self.assignment_write(sub, data),
            0x1008 | 0x1018 | STATUS_PDO | 0x1C12 | PORT_STATUS => Err(ABORT_READ_ONLY),
            _ => Err(ABORT_NO_OBJECT),
        }
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        self.safe_op = true;
        self.layout = self.segments();
        Ok(())
    }

    fn exchange(&mut self, _outputs: &[u8], inputs: &mut [u8], period: Duration) {
        for port in &mut self.ports {
            if port.status != OPERATE {
                continue;
            }
            if let Some(sensor) = &mut port.sensor {
                let bytes = sensor.process_data_bytes();
                port.sensor_status = sensor.exchange(period, &mut port.process_data[..bytes]);
            }
        }
        let mut at = 0;
        for segment in &self.layout {
            match *segment {
                Segment::Status => {
                    for port in &self.ports {
                        inputs[at] = port.status;
                        at += 1;
                    }
                }
                Segment::ProcessData { port, from, len } => {
                    inputs[at..at + len]
                        .copy_from_slice(&self.ports[port].process_data[from..from + len]);
                    at += len;
                }
                Segment::SensorStatus { port } => {
                    inputs[at] = self.ports[port].sensor_status;
                    at += 1;
                }
            }
        }
    }
}
