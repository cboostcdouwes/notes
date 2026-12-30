//! The EL6224 IO-Link master, reading and commanding the devices plugged into its ports. Ported
//! from 0.0.5's `drivers/el6224.rs`; the image layout and the start-up writes are that file's,
//! the edges (startup, readings, conditions) are the device interface's.
//!
//! The master is the device on the ring; the devices on its ports are not on the ring at all.
//! So this file is the master's half only: its image and its settings objects. The numbers
//! written into those objects and the meaning of a port's process data are the device's,
//! supplied through [`IoLinkSensor`] by a crate that knows the device.

use ethercat_devices_iolink::{Fittable, IoLinkSensor, Signal, SignalKind, pd_octets};
use ethercat_port::{Reason, Value};
use ethercat_realtime::{Binder, Device, DeviceIo, Factory, Identity, Local, Moment, Startup};
use std::fmt::Debug;
use std::ops::Range;
use std::sync::Arc;

/// The name the master reports on the ring, and the model name a machine file writes.
pub(crate) const BUS_NAME: &str = "EL6224";

/// IO-Link ports this model has.
pub(crate) const PORTS: usize = 4;

/// The port operating mode (0x80n0:28) that runs a port as IO-Link.
pub(crate) const IO_LINK_MODE: u16 = 3;

/// The object a port's TxPDO entries name. Every port's TxPDO names port 0's input object, as
/// 0.0.5's driver does on the rig.
const INPUT_OBJECT: u16 = 0x6000;

/// Port 0's output object; port `n`'s is 0x10 * n further.
const OUTPUT_OBJECT: u16 = 0x7000;

/// The entries of a PDO that carries `octets` of a port's process data: 32 bits each while
/// four octets are left, then 8 bits each, from subindex 1.
fn entries(object: u16, octets: usize) -> Vec<u32> {
    let mut entries = Vec::new();
    let mut left = octets;
    while left > 0 {
        let bits: u32 = if left >= 4 { 32 } else { 8 };
        let sub = entries.len() as u32 + 1;
        entries.push(u32::from(object) << 16 | sub << 8 | bits);
        left -= bits as usize / 8;
    }
    entries
}

/// The TxPDO carrying the master's own status byte per port.
const PORT_STATUS_PDO: u16 = 0x1A80;

/// The status byte of a port whose IO-Link device is in operation.
const PORT_OPERATE: u8 = 3;

/// The condition of a sensor whose port is out of operation, named `<signal>.out_of_operation`.
const OUT_OF_OPERATION: &str = "out_of_operation";

/// The master's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct El6224Config {
    /// The ports that carry a sensor. A port not listed is left as the master starts it.
    pub sensors: Vec<Fitted>,
}

/// One port with the sensor model fitted to it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Fitted {
    pub port: u8,
    /// A model the factory was given with [`El6224Factory::with_sensor`].
    pub sensor: String,
}

/// What wires a signal to the master: the port its sensor is on. The signal names the sensor:
/// its target is the sensor's first signal, and each other signal of the sensor is a target
/// named `<signal>.<the sensor's name for it>`, described as a part of the first.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Port {
    pub port: u8,
}

/// The model `EL6224`, with the sensor models it can be given.
#[derive(Default, Clone)]
pub struct El6224Factory {
    sensors: Vec<Arc<dyn Fittable>>,
}

impl El6224Factory {
    pub fn new() -> El6224Factory {
        El6224Factory::default()
    }

    /// Lets a configuration fit this sensor model to the master's ports.
    pub fn with_sensor(mut self, sensor: impl Fittable) -> El6224Factory {
        assert!(
            self.sensor(sensor.model()).is_none(),
            "sensor model {} is registered twice",
            sensor.model()
        );
        self.sensors.push(Arc::new(sensor));
        self
    }

    pub(crate) fn sensor(&self, model: &str) -> Option<&Arc<dyn Fittable>> {
        self.sensors.iter().find(|sensor| sensor.model() == model)
    }

    /// The fitted ports in port order, each with its model and its place in the images. The
    /// place has two halves: the bytes before the first port's process data are the master's,
    /// the octets of each port are its device's.
    fn fit(&self, config: &El6224Config) -> Result<Vec<FittedPort>, String> {
        let mut in_port_order: Vec<&Fitted> = config.sensors.iter().collect();
        in_port_order.sort_by_key(|fitted| fitted.port);
        let mut ports: Vec<FittedPort> = Vec::new();
        let mut inputs = PORTS;
        let mut outputs = 0;
        for fitted in in_port_order {
            let port = fitted.port;
            if usize::from(port) >= PORTS {
                return Err(format!(
                    "a sensor is fitted to port {port} of an EL6224, which has ports 0 to {}",
                    PORTS - 1
                ));
            }
            if ports.last().is_some_and(|before| before.port == port) {
                return Err(format!("two sensors are fitted to port {port}"));
            }
            let sensor = self.sensor(&fitted.sensor).ok_or_else(|| {
                let known: Vec<_> = self.sensors.iter().map(|sensor| sensor.model()).collect();
                format!(
                    "unknown sensor model {} (known: {})",
                    fitted.sensor,
                    known.join(", ")
                )
            })?;
            let signals = sensor.signals();
            if signals.is_empty() {
                return Err(format!("the {} offers no signal", sensor.model()));
            }
            let settings = sensor.settings();
            let sent = pd_octets(settings.pd_in_length);
            if sent == 0 {
                return Err(format!("the {} declares no input process data", sensor.model()));
            }
            // A device without a signal it takes gets no RxPDO.
            let commanded = signals.iter().any(|signal| signal.kind == SignalKind::DigitalOut);
            let taken = if commanded { pd_octets(settings.pd_out_length) } else { 0 };
            if commanded && taken == 0 {
                return Err(format!(
                    "the {} has a signal it takes and declares no output process data",
                    sensor.model()
                ));
            }
            ports.push(FittedPort {
                port,
                sensor: sensor.clone(),
                inputs: inputs..inputs + sent,
                outputs: outputs..outputs + taken,
                wired: vec![None; signals.len()],
                out_of_operation: 0,
                values: signals.iter().map(|signal| signal.kind.initial()).collect(),
                signals,
            });
            inputs += sent;
            outputs += taken;
        }
        Ok(ports)
    }
}

impl Factory for El6224Factory {
    type Config = El6224Config;
    type Wiring = Port;

    fn models(&self) -> Vec<&'static str> {
        vec![BUS_NAME]
    }

    fn is(&self, _model: &str, found: &Identity) -> bool {
        found.name == BUS_NAME
    }

    fn bind(
        &self,
        _model: &str,
        config: El6224Config,
        binder: &mut Binder<Port>,
    ) -> Result<Box<dyn Device>, String> {
        let mut ports = self.fit(&config)?;

        let mut errors = Vec::new();
        for entry in binder.entries() {
            let wiring = entry.wiring();
            let Some(port) = ports.iter_mut().find(|port| port.port == wiring.port) else {
                errors.push(entry.error(format_args!("port {} carries no sensor", wiring.port)));
                continue;
            };
            if port.wired[0].is_some() {
                errors.push(entry.error(format_args!(
                    "port {} is already wired to another signal",
                    wiring.port
                )));
                continue;
            }
            let (first, others) = port.signals.split_first().expect("fitted with a signal");
            let declared = match first.kind.writable() {
                true => binder.output(entry, first.kind.initial()),
                false => binder.input(entry, first.kind.initial()),
            };
            match declared {
                Ok(sensor) => {
                    port.wired[0] = Some(sensor);
                    for (wired, signal) in port.wired[1..].iter_mut().zip(others) {
                        let writable = signal.kind.writable();
                        *wired = Some(match signal.kind {
                            SignalKind::Condition => binder.condition_of(sensor, signal.name),
                            _ => binder.part_of(sensor, signal.name, writable, signal.kind.initial()),
                        });
                    }
                    for (target, signal) in port.wired.iter().zip(&port.signals) {
                        if let (Some(target), Some(unit)) = (target, signal.unit) {
                            binder.unit(*target, unit);
                        }
                    }
                }
                Err(error) => errors.push(error),
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        for port in &mut ports {
            port.out_of_operation = match port.wired[0] {
                Some(sensor) => binder.condition_of(sensor, OUT_OF_OPERATION),
                None => binder.condition(&format!("port_{}.{OUT_OF_OPERATION}", port.port)),
            };
        }
        Ok(Box::new(El6224 { ports }))
    }
}

/// One port with a sensor fitted to it.
#[derive(Clone)]
struct FittedPort {
    port: u8,
    sensor: Arc<dyn IoLinkSensor>,
    /// The model's signals.
    signals: Vec<Signal>,
    /// The port's input process data in the input image.
    inputs: Range<usize>,
    /// The port's output process data in the output image; empty for a device that takes no
    /// signal.
    outputs: Range<usize>,
    /// The target of each signal; `None` where no signal is wired to the port.
    wired: Vec<Option<Local>>,
    /// Raised while the port's status byte doesn't read "operate": named after the signal wired
    /// to the port, or after the port where none is.
    out_of_operation: Local,
    /// The value of each signal: what the device sent last, and what it is to take.
    values: Vec<Value>,
}

/// A four-port IO-Link master with the ports a sensor is fitted to, in port order.
#[derive(Clone)]
struct El6224 {
    ports: Vec<FittedPort>,
}

/// Writes one CoE object during startup. A refusal comes back naming the object and the value.
fn sdo_write(
    bus: &mut dyn Startup,
    index: u16,
    sub: u8,
    data: &[u8],
    value: impl Debug,
) -> Result<(), String> {
    bus.sdo_write(index, sub, data)
        .map_err(|error| format!("writing {index:#06X}:{sub:02X} = {value:?}: {error}"))
}

fn write_u8(bus: &mut dyn Startup, index: u16, sub: u8, value: u8) -> Result<(), String> {
    sdo_write(bus, index, sub, &[value], value)
}

fn write_u16(bus: &mut dyn Startup, index: u16, sub: u8, value: u16) -> Result<(), String> {
    sdo_write(bus, index, sub, &value.to_le_bytes(), value)
}

fn write_u32(bus: &mut dyn Startup, index: u16, sub: u8, value: u32) -> Result<(), String> {
    sdo_write(bus, index, sub, &value.to_le_bytes(), value)
}

impl El6224 {
    /// Writes one PDO's entries, with its count at 0 while they change.
    fn map(bus: &mut dyn Startup, pdo: u16, entries: &[u32]) -> Result<(), String> {
        write_u8(bus, pdo, 0x00, 0)?;
        for (sub, entry) in (1u8..).zip(entries) {
            write_u32(bus, pdo, sub, *entry)?;
        }
        write_u8(bus, pdo, 0x00, entries.len() as u8)
    }

    /// Assigns the PDOs to a sync manager, with the count at 0 while they change.
    fn assign(bus: &mut dyn Startup, assignment: u16, pdos: &[u16]) -> Result<(), String> {
        write_u8(bus, assignment, 0x00, 0)?;
        for (sub, pdo) in (1u8..).zip(pdos) {
            write_u16(bus, assignment, sub, *pdo)?;
        }
        write_u8(bus, assignment, 0x00, pdos.len() as u8)
    }

    /// PRE-OP: each fitted port's TxPDO, then the input assignment, also where no port is
    /// fitted: what a master assigns at power-on differs between its versions; each RxPDO of a port whose
    /// device takes a signal, then the output assignment.
    fn map_process_data(&self, bus: &mut dyn Startup) -> Result<(), String> {
        let mut inputs = vec![PORT_STATUS_PDO];
        for port in &self.ports {
            let pdo = 0x1A00 + u16::from(port.port);
            El6224::map(bus, pdo, &entries(INPUT_OBJECT, port.inputs.len()))?;
            // Each port's own PDO: 0x1A00 for every port leaves all but the last empty.
            inputs.push(pdo);
        }
        El6224::assign(bus, 0x1C13, &inputs)?;

        let mut outputs = Vec::new();
        for port in self.ports.iter().filter(|port| !port.outputs.is_empty()) {
            let pdo = 0x1600 + u16::from(port.port);
            let object = OUTPUT_OBJECT + 0x10 * u16::from(port.port);
            El6224::map(bus, pdo, &entries(object, port.outputs.len()))?;
            outputs.push(pdo);
        }
        if outputs.is_empty() {
            return Ok(());
        }
        El6224::assign(bus, 0x1C12, &outputs)
    }

    /// OP: each fitted port is told which device to expect and how to run it. The values are
    /// the device's and the addresses are the master's. The per-port settings block at
    /// 0x8000 + 0x10 * port is the layout every Beckhoff IO-Link master uses.
    fn configure_ports(&self, bus: &mut dyn Startup) -> Result<(), String> {
        for port in &self.ports {
            let settings = port.sensor.settings();
            let block: u16 = 0x8000 + 0x10 * u16::from(port.port);
            write_u32(bus, block, 0x04, settings.device_id)?;
            write_u32(bus, block, 0x05, settings.vendor_id)?;
            write_u8(bus, block, 0x20, settings.version)?;
            write_u8(bus, block, 0x22, settings.min_cycle_time)?;
            write_u8(bus, block, 0x24, settings.pd_in_length)?;
            write_u8(bus, block, 0x25, settings.pd_out_length)?;
            write_u16(bus, block, 0x28, IO_LINK_MODE)?;
        }
        Ok(())
    }
}

impl Device for El6224 {
    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::PreOp => self.map_process_data(bus),
            // The master's status bytes and every fitted port's process data.
            Moment::BeforeSafeOp => bus.expect_image(
                self.ports.last().map_or(PORTS, |port| port.inputs.end),
                self.ports.last().map_or(0, |port| port.outputs.end),
            ),
            Moment::Op => self.configure_ports(bus),
            _ => Ok(()),
        }
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        for port in &mut self.ports {
            // The whole byte must read "operate": a port in operation with invalid process data
            // (bit 3) or with an error in the high nibble has no reading either.
            let operating = inputs[usize::from(port.port)] == PORT_OPERATE;
            if operating {
                port.sensor.decode(&inputs[port.inputs.clone()], &mut port.values);
            }
            if operating {
                io.clear(port.out_of_operation);
            } else {
                io.raise(port.out_of_operation);
            }
            let signals = port.signals.iter().zip(&port.wired).zip(&port.values);
            for ((signal, target), value) in signals {
                let Some(target) = *target else {
                    continue;
                };
                match signal.kind {
                    SignalKind::Measurement if operating => io.set(target, *value),
                    SignalKind::Measurement => io.set(target, Value::Decimal(None)),
                    // A level and a number have no "none": out of operation they keep their
                    // last reading and go stale.
                    SignalKind::DigitalIn | SignalKind::Number if operating => {
                        io.set(target, *value)
                    }
                    SignalKind::DigitalOut if operating => io.touch(target),
                    SignalKind::DigitalIn | SignalKind::Number | SignalKind::DigitalOut => {}
                    // Out of operation nothing is known of the reading: the port's own
                    // condition tells that.
                    SignalKind::Condition if operating && *value == Value::Digital(true) => {
                        io.raise(target)
                    }
                    SignalKind::Condition => io.clear(target),
                }
            }
        }
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        for port in &mut self.ports {
            let signals = port.signals.iter().zip(&port.wired).zip(&mut port.values);
            for ((signal, wired), held) in signals {
                if *wired == Some(target) && signal.kind == SignalKind::DigitalOut {
                    value.digital()?;
                    *held = value;
                    io.set(target, value);
                    return Ok(());
                }
            }
        }
        Err(Reason::ReadOnly)
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        for port in self.ports.iter().filter(|port| !port.outputs.is_empty()) {
            port.sensor.encode(&port.values, &mut outputs[port.outputs.clone()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{INPUT_OBJECT, entries};

    #[test]
    fn six_octets_are_mapped_as_0_0_5_maps_them_on_the_rig() {
        // 32 bits at 0x6000:01, 8 bits at 0x6000:02, 8 bits at 0x6000:03.
        assert_eq!(entries(INPUT_OBJECT, 6), [0x6000_0120, 0x6000_0208, 0x6000_0308]);
    }

    #[test]
    fn a_pdos_entries_carry_exactly_the_octets_of_the_process_data() {
        for octets in 0..=32 {
            let carried: u32 = entries(INPUT_OBJECT, octets).iter().map(|entry| entry & 0xFF).sum();
            assert_eq!(carried as usize, octets * 8, "{octets} octets");
        }
    }
}
