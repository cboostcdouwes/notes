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

use crate::el6224::{BUS_NAME, El6224Config, El6224Factory};
use ethercat_devices_iolink::{SimIoLinkSensor, pd_octets};
use ethercat_realtime::coe::Mapped;
use ethercat_realtime::coe_sim::{ABORT_RANGE, INPUT_ASSIGNMENT, OUTPUT_ASSIGNMENT, Objects, OwnRule};
use ethercat_realtime::{Identity, SimDevice, SimulatedFamily};
use std::any::Any;
use std::time::Duration;

const BECKHOFF: u32 = 0x0000_0002;
/// The EL6224's product code; nothing in the cycle reads it.
const PRODUCT: u32 = 0x1850_3052;

/// The general refusal a test can inject.
const ABORT_GENERAL: u32 = 0x0800_0000;

const PORTS: u16 = 4;
const STATUS_PDO: u16 = 0x1A80;
const PORT_PDO: u16 = 0x1A00;
const PORT_OUTPUT_PDO: u16 = 0x1600;
const PORT_INPUTS: u16 = 0x6000;
const PORT_OUTPUTS: u16 = 0x7000;
const PORT_SETTINGS: u16 = 0x8000;
/// Each port's own objects lie this far behind those of the port before it.
const PORT_STRIDE: u16 = 0x10;
const PORT_STATUS: u16 = 0xF100;
/// Entries a port's PDO takes: what the longest process data needs in 32 and 8 bit entries.
const PORT_PDO_ENTRIES: u8 = 10;
/// Octets of the longest process data a length byte can declare.
const MAX_PROCESS_DATA: usize = 32;

/// In a port's settings block: what the port expects of its device, and the port's mode.
const DEVICE_ID: u8 = 0x04;
const VENDOR_ID: u8 = 0x05;
const PD_IN_LENGTH: u8 = 0x24;
const MODE: u8 = 0x28;
const IO_LINK_MODE: u32 = 3;

const DISABLED: u8 = 0;
const OPERATE: u8 = 3;
const COMSTOP: u8 = 4;

struct Port {
    sensor: Option<Box<dyn SimIoLinkSensor>>,
    plugged: bool,
    status: u8,
    /// Bits the port's status byte in the input image has besides `status`.
    diagnostics: u8,
    process_data: [u8; MAX_PROCESS_DATA],
}

impl Port {
    fn powered_on(sensor: Option<Box<dyn SimIoLinkSensor>>, plugged: bool) -> Port {
        Port { sensor, plugged, status: DISABLED, diagnostics: 0, process_data: [0; MAX_PROCESS_DATA] }
    }
}

pub struct SimEl6224 {
    ports: Vec<Port>,
    objects: Objects,
    assigned_at_power_on: Vec<u16>,
}

fn identity() -> Identity {
    Identity { name: BUS_NAME.to_owned(), vendor: BECKHOFF, product: PRODUCT, revision: 0x0010_0000 }
}

/// Whether a mapping entry is of 8 or 32 bits and names a subindex of one of the ports' objects.
fn is_of_a_port(entry: u32, first_object: u16) -> bool {
    let Mapped { index, sub, bits } = entry.into();
    let object = (0..PORTS).any(|port| index == first_object + PORT_STRIDE * port);
    object && sub != 0 && matches!(bits, 8 | 32)
}

/// The master's objects at power-on.
fn at_power_on(assigned: &[u16]) -> Objects {
    let mut objects = Objects::of(&identity());
    for port in 0..PORTS {
        let own = PORT_INPUTS + PORT_STRIDE * port;
        let own = [(1, 32), (2, 8), (3, 8)].map(|(sub, bits)| u32::from(Mapped { index: own, sub, bits }));
        objects.list(PORT_PDO + port, PORT_PDO_ENTRIES, &own, |entry| is_of_a_port(entry, PORT_INPUTS));
        let none: &[u32] = &[];
        objects.list(PORT_OUTPUT_PDO + port, PORT_PDO_ENTRIES, none, |entry| is_of_a_port(entry, PORT_OUTPUTS));
        let settings = PORT_SETTINGS + PORT_STRIDE * port;
        for sub in [DEVICE_ID, VENDOR_ID] {
            objects.set(settings, sub, 0u32);
        }
        // Revision, minimum cycle time, and the lengths of the process data.
        for sub in [0x20, 0x22, PD_IN_LENGTH, 0x25] {
            objects.set(settings, sub, 0u8);
        }
        objects.set(settings, MODE, 0u16);
        objects.set(PORT_STATUS, port as u8 + 1, DISABLED);
    }
    let status: Vec<u32> = (1..=PORTS as u8).map(|sub| Mapped { index: PORT_STATUS, sub, bits: 8 }.into()).collect();
    objects.list(STATUS_PDO, PORTS as u8, &status, |_| false);
    objects.read_only(STATUS_PDO);
    objects.read_only(PORT_STATUS);
    let of_a_port = |pdo: u32, first: u16| (first..first + PORTS).contains(&(pdo as u16));
    let takes = move |pdo| pdo == u32::from(STATUS_PDO) || of_a_port(pdo, PORT_PDO);
    objects.list(INPUT_ASSIGNMENT, 1 + PORTS as u8, assigned, takes);
    let none: &[u16] = &[];
    objects.list(OUTPUT_ASSIGNMENT, PORTS as u8, none, move |pdo| of_a_port(pdo, PORT_OUTPUT_PDO));
    objects
}

impl SimEl6224 {
    /// A master with `sensors[n]` plugged into port `n`; the other ports are empty.
    pub fn new(sensors: Vec<Box<dyn SimIoLinkSensor>>) -> SimEl6224 {
        SimEl6224::on_ports(sensors.into_iter().enumerate().collect())
    }

    /// A master with each sensor plugged into the port given with it; the other ports are
    /// empty.
    pub fn on_ports(sensors: Vec<(usize, Box<dyn SimIoLinkSensor>)>) -> SimEl6224 {
        let mut ports: Vec<Port> = (0..PORTS).map(|_| Port::powered_on(None, true)).collect();
        for (port, sensor) in sensors {
            ports[port].sensor = Some(sensor);
        }
        let assigned_at_power_on = vec![STATUS_PDO];
        SimEl6224 { ports, objects: at_power_on(&assigned_at_power_on), assigned_at_power_on }
    }

    /// The input PDOs the master assigns at power-on, as a newer one does with every port's
    /// (EL6224 v3.5.0, p. 88: five or six of them).
    pub fn assign_at_power_on(&mut self, pdos: &[u16]) {
        self.assigned_at_power_on = pdos.to_vec();
        self.objects.lose_supply(at_power_on(pdos));
    }

    /// The master refuses this write.
    pub fn refuse_write(&mut self, index: u16, sub: u8) {
        self.objects.refuse_write(index, sub, ABORT_GENERAL);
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

    /// The port reports these bits besides its mode: bit 3 for invalid process data, the high nibble
    /// for an error. Its process data goes on.
    pub fn report(&mut self, port: usize, diagnostics: u8) {
        self.ports[port].diagnostics = diagnostics;
    }

    pub fn port_status(&self, port: usize) -> u8 {
        self.ports[port].status
    }

    /// The simulated sensor in a port, by its concrete type.
    pub fn sensor<S: SimIoLinkSensor>(&mut self, port: usize) -> &mut S {
        let sensor: &mut dyn Any = self.ports[port].sensor.as_deref_mut().expect("no sensor in this port");
        sensor.downcast_mut::<S>().expect("the sensor in this port is another type")
    }

    fn evaluate(&mut self, port: usize) {
        let setting = |sub| self.objects.number(PORT_SETTINGS + PORT_STRIDE * port as u16, sub);
        let fits = |sensor: &dyn SimIoLinkSensor| {
            sensor.identity() == (setting(DEVICE_ID), setting(VENDOR_ID))
                && pd_octets(setting(PD_IN_LENGTH) as u8) == sensor.process_data_bytes()
        };
        let Port { sensor, plugged, .. } = &self.ports[port];
        let status = match sensor {
            _ if setting(MODE) != IO_LINK_MODE => DISABLED,
            Some(sensor) if *plugged && fits(&**sensor) => OPERATE,
            _ => COMSTOP,
        };
        self.ports[port].status = status;
        self.objects.set(PORT_STATUS, port as u8 + 1, status);
    }

    /// Assumed: the master takes no count over an entry that is not set or that it does not have.
    fn own_rule(&self, index: u16, sub: u8, data: &[u8]) -> OwnRule {
        let set = |sub| self.objects.read(index, sub).is_ok_and(|entry| entry.iter().any(|byte| *byte != 0));
        let changes = matches!(index, INPUT_ASSIGNMENT | OUTPUT_ASSIGNMENT)
            || [PORT_PDO, PORT_OUTPUT_PDO].iter().any(|first| (*first..first + PORTS).contains(&index));
        match (sub, data) {
            (0, [count]) if changes && !(1..=*count).all(set) => OwnRule::Refuse(ABORT_RANGE),
            _ => OwnRule::AsTheStandardSays,
        }
    }
}

impl SimDevice for SimEl6224 {
    fn identity(&self) -> Identity {
        identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.objects.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.objects.read(index, sub)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        let own = self.own_rule(index, sub, data);
        self.objects.write(index, sub, data, own)?;
        let port = (0..PORTS).find(|port| index == PORT_SETTINGS + PORT_STRIDE * port);
        if let (Some(port), MODE) = (port, sub) {
            self.evaluate(port.into());
        }
        Ok(())
    }

    fn enter_pre_op(&mut self) {
        self.objects.enter_pre_op();
    }

    /// The sensors lose their supply with the master; what they measure is the world's.
    fn lose_supply(&mut self) {
        for port in &mut self.ports {
            *port = Port::powered_on(port.sensor.take(), port.plugged);
        }
        self.objects.lose_supply(at_power_on(&self.assigned_at_power_on));
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        self.objects.enter_safe_op()
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        let mut carried: [&[u8]; PORTS as usize] = Default::default();
        for pdo in self.objects.outputs() {
            carried[usize::from(pdo.index - PORT_OUTPUT_PDO)] = &outputs[pdo.bytes()];
        }
        for (port, carried) in self.ports.iter_mut().zip(carried) {
            if let (OPERATE, Some(sensor)) = (port.status, &mut port.sensor) {
                let bytes = sensor.process_data_bytes();
                sensor.exchange(period, carried, &mut port.process_data[..bytes]);
            }
        }
        for pdo in self.objects.inputs() {
            let image = &mut inputs[pdo.bytes()];
            if pdo.index == STATUS_PDO {
                image.iter_mut().zip(&self.ports).for_each(|(byte, port)| *byte = port.status | port.diagnostics);
            } else {
                let sent = &self.ports[usize::from(pdo.index - PORT_PDO)].process_data;
                image.copy_from_slice(&sent[..image.len()]);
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
