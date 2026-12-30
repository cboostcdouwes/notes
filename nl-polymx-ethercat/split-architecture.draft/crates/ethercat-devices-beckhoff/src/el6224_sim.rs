//! A simulated EL6224, with simulated IO-Link devices on its ports: the object dictionary the
//! start-up touches (each port's TxPDO 0x1A00 + n and RxPDO 0x1600 + n, the assignments 0x1C13
//! and 0x1C12, each port's settings block 0x8000 + 0x10 * n, the port status F100), what the
//! master refuses, the images as the assignments lay them out, and each port's state.
//!
//! No EL6224 manual is among the sources. Read from the sources: the port status byte holds the
//! port mode in its low bits (0 disabled, 3 operate, 4 COMSTOP), bit 3 marks invalid process
//! data, errors sit in the high nibble (`docs/DIAGNOSTIC_CODES.md`); 0x1A80 carries F100:01-04;
//! the master validates a port's configured identity against the device's.
//!
//! Assumed, not read from a document:
//! - A port's TxPDO carries the device's input process data and its RxPDO the output process
//!   data, in the order of transmission, in entries of 8 or 32 bits. The 0.0.5 driver maps 32,
//!   8 and 8 bits for a device with six octets and reads it on the rig; every other mapping is
//!   untried on a master.
//! - A TxPDO 0x1A0n carries port n's data whichever input object 0x60k0 its entries name. The
//!   0.0.5 driver maps 0x6000 into every port's TxPDO and reads each port's own sensor on the
//!   rig, so the real master either does this or ignores the entries. An RxPDO is taken the
//!   same way.
//! - Mapping and assignment entries are writable only while their count is 0 and only in PRE-OP
//!   (ETG.1000.6).
//! - At power-on 0x1C13 assigns 0x1A80 alone, unless a test says otherwise
//!   ([`SimEl6224::assign_at_power_on`]), and each 0x1A0n maps its own 0x60n0:01-03; no
//!   output PDO is assigned or mapped.
//! - A port takes its settings when 0x80n0:28 is written: mode 3 with a plugged device whose
//!   identity and input process data length match goes to operate (3), otherwise COMSTOP (4);
//!   any other mode leaves the port disabled (0). An unplugged device puts its port in COMSTOP,
//!   and plugging it back returns the port to operate.
//! - A port out of operation keeps its last process data bytes in the image.
//! - A device gets its port's output process data from the first exchange in operation.

use crate::el6224::{BUS_NAME, El6224Config, El6224Factory, IO_LINK_MODE, PORTS};
use ethercat_devices_iolink::{SimIoLinkSensor, pd_octets};
use ethercat_realtime::{ABORT_NO_OBJECT, ABORT_READ_ONLY, Identity, SimDevice, SimulatedFamily};
use std::any::Any;
use std::collections::BTreeMap;
use std::time::Duration;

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
const PORT_OUTPUT_PDO: u16 = 0x1600;
const PORT_INPUTS: u16 = 0x6000;
const PORT_OUTPUTS: u16 = 0x7000;
const PORT_SETTINGS: u16 = 0x8000;
const PORT_STATUS: u16 = 0xF100;
/// Entries a port's PDO takes: what the longest process data needs in 32 and 8 bit entries.
const PORT_PDO_ENTRIES: usize = 10;
/// Octets of the longest process data a length byte can declare.
const MAX_PROCESS_DATA: usize = 32;

const DISABLED: u8 = 0;
const OPERATE: u8 = 3;
const COMSTOP: u8 = 4;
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

/// One PDO's mapping.
#[derive(Debug, Clone, Copy)]
struct Mapping {
    count: u8,
    entries: [u32; PORT_PDO_ENTRIES],
}

impl Mapping {
    fn mapped(&self) -> &[u32] {
        &self.entries[..usize::from(self.count)]
    }

    /// Octets the mapped entries carry.
    fn octets(&self) -> usize {
        self.mapped().iter().map(|entry| (entry & 0xFF) as usize / 8).sum()
    }

    fn read(&self, sub: u8) -> Result<Vec<u8>, u32> {
        match sub {
            0 => Ok(vec![self.count]),
            _ => self
                .entries
                .get(usize::from(sub) - 1)
                .map(|entry| entry.to_le_bytes().to_vec())
                .ok_or(ABORT_NO_SUB),
        }
    }

    /// `objects` is the first port's object of the kind this PDO maps.
    fn write(&mut self, sub: u8, data: &[u8], objects: u16, ports: usize) -> Result<(), u32> {
        if sub == 0 {
            let count = u8::from_le_bytes(exact(data)?);
            if usize::from(count) > PORT_PDO_ENTRIES
                || self.entries[..usize::from(count)].contains(&0)
            {
                return Err(ABORT_VALUE_RANGE);
            }
            self.count = count;
            return Ok(());
        }
        let Some(slot) = self.entries.get_mut(usize::from(sub) - 1) else {
            return Err(ABORT_NO_SUB);
        };
        if self.count != 0 {
            return Err(ABORT_COUNT_NOT_ZERO);
        }
        let entry = u32::from_le_bytes(exact(data)?);
        if !mappable(entry, objects, ports) {
            return Err(ABORT_NOT_MAPPABLE);
        }
        *slot = entry;
        Ok(())
    }
}

/// The PDOs assigned to one sync manager.
#[derive(Debug, Clone)]
struct Assignment {
    count: u8,
    pdos: Vec<u16>,
}

impl Assignment {
    fn assigned(&self) -> &[u16] {
        &self.pdos[..usize::from(self.count)]
    }

    fn read(&self, sub: u8) -> Result<Vec<u8>, u32> {
        match sub {
            0 => Ok(vec![self.count]),
            _ => self
                .pdos
                .get(usize::from(sub) - 1)
                .map(|pdo| pdo.to_le_bytes().to_vec())
                .ok_or(ABORT_NO_SUB),
        }
    }

    fn write(&mut self, sub: u8, data: &[u8], assignable: impl Fn(u16) -> bool) -> Result<(), u32> {
        if sub == 0 {
            let count = u8::from_le_bytes(exact(data)?);
            if usize::from(count) > self.pdos.len() || self.pdos[..usize::from(count)].contains(&0)
            {
                return Err(ABORT_VALUE_RANGE);
            }
            self.count = count;
            return Ok(());
        }
        let Some(slot) = self.pdos.get_mut(usize::from(sub) - 1) else {
            return Err(ABORT_NO_SUB);
        };
        if self.count != 0 {
            return Err(ABORT_COUNT_NOT_ZERO);
        }
        let pdo = u16::from_le_bytes(exact(data)?);
        if !assignable(pdo) {
            return Err(ABORT_VALUE_RANGE);
        }
        *slot = pdo;
        Ok(())
    }
}

struct Port {
    sensor: Option<Box<dyn SimIoLinkSensor>>,
    plugged: bool,
    settings: Settings,
    status: u8,
    process_data: [u8; MAX_PROCESS_DATA],
    /// The output process data of the last exchange.
    outputs: [u8; MAX_PROCESS_DATA],
    inputs_mapping: Mapping,
    outputs_mapping: Mapping,
}

impl Port {
    /// Port `n` after power-on.
    fn powered_on(n: usize, sensor: Option<Box<dyn SimIoLinkSensor>>, plugged: bool) -> Port {
        Port {
            sensor,
            plugged,
            settings: Settings::default(),
            status: DISABLED,
            process_data: [0; MAX_PROCESS_DATA],
            outputs: [0; MAX_PROCESS_DATA],
            inputs_mapping: own_entries(n),
            outputs_mapping: Mapping {
                count: 0,
                entries: [0; PORT_PDO_ENTRIES],
            },
        }
    }
}

/// Where one run of input bytes comes from.
#[derive(Debug, Clone, Copy)]
enum Segment {
    /// Every port's status byte.
    Status,
    /// Bytes of a port's process data.
    ProcessData { port: usize, from: usize, len: usize },
}

pub struct SimEl6224 {
    ports: Vec<Port>,
    inputs: Assignment,
    inputs_at_power_on: Assignment,
    outputs: Assignment,
    safe_op: bool,
    /// The input image, fixed when the master enters SAFE-OP.
    layout: Vec<Segment>,
    /// The output image, fixed with it: each assigned port and the octets its RxPDO carries.
    outputs_layout: Vec<(usize, usize)>,
    /// Writes a test makes the master refuse.
    refused: BTreeMap<(u16, u8), u32>,
}

impl SimEl6224 {
    /// A master with `sensors[n]` plugged into port `n`; the other ports are empty.
    pub fn new(sensors: Vec<Box<dyn SimIoLinkSensor>>) -> SimEl6224 {
        SimEl6224::on_ports(sensors.into_iter().enumerate().collect())
    }

    /// A master with each sensor plugged into the port given with it; the other ports are
    /// empty.
    pub fn on_ports(sensors: Vec<(usize, Box<dyn SimIoLinkSensor>)>) -> SimEl6224 {
        let mut sensors: Vec<_> = sensors.into_iter().map(|(port, sensor)| (port, Some(sensor))).collect();
        let all: Vec<Port> = (0..PORTS)
            .map(|n| {
                let sensor = sensors.iter_mut().find(|(port, _)| *port == n);
                Port::powered_on(n, sensor.and_then(|(_, sensor)| sensor.take()), true)
            })
            .collect();
        let mut inputs = vec![0; 1 + PORTS];
        inputs[0] = STATUS_PDO;
        let inputs = Assignment { count: 1, pdos: inputs };
        SimEl6224 {
            ports: all,
            inputs: inputs.clone(),
            inputs_at_power_on: inputs,
            outputs: no_outputs(),
            safe_op: false,
            layout: Vec::new(),
            outputs_layout: Vec::new(),
            refused: BTreeMap::new(),
        }
    }

    /// The input PDOs the master assigns at power-on, as a newer one does with every port's
    /// (EL6224 v3.5.0, p. 88: five or six of them).
    pub fn assign_at_power_on(&mut self, pdos: &[u16]) {
        self.inputs_at_power_on.pdos[..pdos.len()].copy_from_slice(pdos);
        self.inputs_at_power_on.count = pdos.len() as u8;
        self.inputs = self.inputs_at_power_on.clone();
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
                        && pd_octets(settings.pd_in_length) == sensor.process_data_bytes() =>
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
        for &pdo in self.inputs.assigned() {
            if pdo == STATUS_PDO {
                segments.push(Segment::Status);
                continue;
            }
            let port = usize::from(pdo - PORT_PDO);
            let len = self.ports[port].inputs_mapping.octets();
            segments.push(Segment::ProcessData { port, from: 0, len });
        }
        segments
    }

    /// The output image the current assignment lays out.
    fn output_segments(&self) -> Vec<(usize, usize)> {
        self.outputs
            .assigned()
            .iter()
            .map(|pdo| {
                let port = usize::from(pdo - PORT_OUTPUT_PDO);
                (port, self.ports[port].outputs_mapping.octets())
            })
            .collect()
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
}

/// The assignment of output PDOs at power-on.
fn no_outputs() -> Assignment {
    Assignment { count: 0, pdos: vec![0; PORTS] }
}

/// Port `n`'s TxPDO at power-on: its own input object's three subindices.
fn own_entries(n: usize) -> Mapping {
    let index = u32::from(PORT_INPUTS) + 0x10 * n as u32;
    let mut entries = [0; PORT_PDO_ENTRIES];
    entries[..3].copy_from_slice(&[index << 16 | 0x0120, index << 16 | 0x0208, index << 16 | 0x0308]);
    Mapping { count: 3, entries }
}

/// An entry of 8 or 32 bits naming a subindex of one of the ports' objects.
fn mappable(entry: u32, objects: u16, ports: usize) -> bool {
    let index = (entry >> 16) as u16;
    let object = (0..ports).any(|n| index == objects + 0x10 * n as u16);
    object && (entry >> 8) & 0xFF != 0 && matches!(entry & 0xFF, 8 | 32)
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
            name: BUS_NAME.to_owned(),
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
            })
            .sum();
        let outputs = self.output_segments().iter().map(|(_, len)| len).sum();
        (inputs, outputs)
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        let ports = self.ports.len();
        if let Some(port) = port_of(index, PORT_PDO, 1, ports) {
            return self.ports[port].inputs_mapping.read(sub);
        }
        if let Some(port) = port_of(index, PORT_OUTPUT_PDO, 1, ports) {
            return self.ports[port].outputs_mapping.read(sub);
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
            (0x1C12, sub) => self.outputs.read(sub),
            (0x1C13, sub) => self.inputs.read(sub),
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
        let pre_op = if self.safe_op { Err(ABORT_DEVICE_STATE) } else { Ok(()) };
        if let Some(port) = port_of(index, PORT_PDO, 1, ports) {
            pre_op?;
            return self.ports[port].inputs_mapping.write(sub, data, PORT_INPUTS, ports);
        }
        if let Some(port) = port_of(index, PORT_OUTPUT_PDO, 1, ports) {
            pre_op?;
            return self.ports[port].outputs_mapping.write(sub, data, PORT_OUTPUTS, ports);
        }
        if let Some(port) = port_of(index, PORT_SETTINGS, 0x10, ports) {
            return self.port_settings_write(port, sub, data);
        }
        let port_pdos = |base: u16| move |pdo: u16| (base..base + ports as u16).contains(&pdo);
        match index {
            0x1C12 => {
                pre_op?;
                self.outputs.write(sub, data, port_pdos(PORT_OUTPUT_PDO))
            }
            0x1C13 => {
                pre_op?;
                let ports = port_pdos(PORT_PDO);
                self.inputs.write(sub, data, |pdo| pdo == STATUS_PDO || ports(pdo))
            }
            0x1008 | 0x1018 | STATUS_PDO | PORT_STATUS => Err(ABORT_READ_ONLY),
            _ => Err(ABORT_NO_OBJECT),
        }
    }

    fn enter_pre_op(&mut self) {
        self.safe_op = false;
        for port in &mut self.ports {
            port.outputs = [0; MAX_PROCESS_DATA];
        }
    }

    /// The sensors lose their supply with the master; what they measure is the world's.
    fn lose_supply(&mut self) {
        for (n, port) in self.ports.iter_mut().enumerate() {
            *port = Port::powered_on(n, port.sensor.take(), port.plugged);
        }
        self.inputs = self.inputs_at_power_on.clone();
        self.outputs = no_outputs();
        self.safe_op = false;
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        self.safe_op = true;
        self.layout = self.segments();
        self.outputs_layout = self.output_segments();
        Ok(())
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        let mut at = 0;
        let mut carried = [0; PORTS];
        for &(port, len) in &self.outputs_layout {
            self.ports[port].outputs[..len].copy_from_slice(&outputs[at..at + len]);
            carried[port] = len;
            at += len;
        }
        for (port, carried) in self.ports.iter_mut().zip(carried) {
            if port.status != OPERATE {
                continue;
            }
            if let Some(sensor) = &mut port.sensor {
                let bytes = sensor.process_data_bytes();
                sensor.exchange(period, &port.outputs[..carried], &mut port.process_data[..bytes]);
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
            }
        }
    }
}

/// The master with the simulated device of each sensor model fitted to its ports.
impl SimulatedFamily for El6224Factory {
    fn simulated(&self, _model: &str, config: &El6224Config) -> Result<Box<dyn SimDevice>, String> {
        let mut on_ports = Vec::new();
        for fitted in &config.sensors {
            let sensor = self.sensor(&fitted.sensor);
            let sensor = sensor.ok_or_else(|| format!("unknown sensor model {}", fitted.sensor))?;
            on_ports.push((usize::from(fitted.port), sensor.simulated()));
        }
        Ok(Box::new(SimEl6224::on_ports(on_ports)))
    }
}
