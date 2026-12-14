//! The EL6224 IO-Link master, reading the sensors plugged into its ports. Ported from 0.0.5's
//! `drivers/el6224.rs`; the image layout and the start-up writes are that file's, the edges
//! (startup, readings, conditions) are the device interface's.
//!
//! The master is the device on the ring; the sensors are not on the ring at all. So this file
//! carries two halves, and which fact comes from which is the whole distinction: the image layout
//! and the port settings block are the master's, the numbers written into that block and the
//! meaning of the bytes read out of it are the sensor's, supplied through [`IoLinkSensor`] by a
//! crate that knows the sensor.

use crate::el6224_sim::{SimEl6224, SimIoLinkSensor};
use ethercat_port::{Measurement, TargetKind, Value};
use ethercat_realtime::{Device, DeviceBinder, Factory, Identity, Io, Local, Moment, SimDevice, Startup};
use serde::Deserialize;
use std::fmt::Debug;
use std::sync::{Arc, OnceLock};

/// The master's profile, read from the 0.0.5 server's source so it is stated once.
const PROFILE: &str =
    include_str!("/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/server/lib/profiles/el6224.toml");

#[derive(Deserialize)]
struct Profile {
    identity: ProfileIdentity,
    master: ProfileMaster,
}

#[derive(Deserialize)]
struct ProfileIdentity {
    name: String,
}

#[derive(Deserialize)]
struct ProfileMaster {
    ports: usize,
}

fn profile() -> &'static Profile {
    static PARSED: OnceLock<Profile> = OnceLock::new();
    PARSED.get_or_init(|| toml::from_str(PROFILE).expect("the EL6224 profile parses"))
}

/// The name the master reports on the ring, and the model name a machine file writes.
pub(crate) fn bus_name() -> &'static str {
    &profile().identity.name
}

/// IO-Link ports this model has.
pub(crate) fn ports() -> usize {
    profile().master.ports
}

/// What a master writes into one port's settings block at start-up, so the port runs this
/// sensor. The master validates the identity against what the sensor reports and refuses a
/// mismatch, which is how plugging the wrong sensor into a port becomes an error rather than
/// nonsense readings. Lengths and times are in the master's encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortSettings {
    /// 0x80n0:04.
    pub device_id: u32,
    /// 0x80n0:05.
    pub vendor_id: u32,
    /// IO-Link revision the master negotiates with (0x80n0:20).
    pub version: u8,
    /// 0x80n0:22.
    pub min_cycle_time: u8,
    /// Input process data length (0x80n0:24): bit 7 set means bytes, the count in the low five
    /// bits.
    pub pd_in_length: u8,
    /// 0x80n0:25.
    pub pd_out_length: u8,
    /// Port operating mode (0x80n0:28).
    pub start: u16,
}

/// One IO-Link sensor model, as a master needs it. Implemented by the crate that knows the
/// sensor; the master names no model.
pub trait IoLinkSensor: Send + Sync + 'static {
    /// The name a machine file writes for this sensor.
    fn model(&self) -> &'static str;

    /// What the master writes into the settings block of a port this sensor is fitted to.
    fn settings(&self) -> PortSettings;

    /// The unit of [`Measurement::value`], where a source states one.
    fn unit(&self) -> Option<&'static str>;

    /// One reading from a port in operation: `process_data` is the sensor's input process data,
    /// `status` the byte the master places after it. Must not allocate or block.
    fn decode(&self, process_data: &[u8], status: u8) -> Measurement;

    /// The simulated sensor, plugged into a simulated master's port.
    fn simulated(&self) -> Box<dyn SimIoLinkSensor>;
}

/// Bytes of process data an IO-Link length byte declares.
///
/// Bit 7 set means the count is in bytes; the count itself is in the low five bits. A bit-wise
/// length has no byte count to derive a stride from, and treating one as bytes would misread
/// every reading after the first, so it is refused rather than guessed at.
pub fn pd_bytes(pd_length: u8) -> Result<usize, String> {
    if pd_length & 0x80 == 0 {
        return Err(format!(
            "a bit-wise IO-Link process-data length ({pd_length:#04x}) has no byte count to \
             derive a stride from"
        ));
    }
    Ok(usize::from(pd_length & 0x1F))
}

/// The entries of each populated port's TxPDO (0x1A00 + port): 32 bits of measurement at
/// 0x6000:01, 8 bits of scaling at 0x6000:02, 8 bits of status at 0x6000:03.
const PORT_PDO_ENTRIES: [u32; 3] = [0x6000_0120, 0x6000_0208, 0x6000_0308];

/// The TxPDO carrying the master's own status byte per port.
const PORT_STATUS_PDO: u16 = 0x1A80;

/// The status byte of a port whose IO-Link device is in operation.
const PORT_OPERATE: u8 = 3;

/// Bytes each populated port's TxPDO carries, from [`PORT_PDO_ENTRIES`].
fn port_pdo_bytes() -> usize {
    PORT_PDO_ENTRIES
        .iter()
        .map(|entry| usize::from((entry & 0xFF) as u8) / 8)
        .sum()
}

/// One condition code per port, so a port dropping out of operation is reported by number.
const OUT_OF_OPERATION: [&str; 8] = [
    "port_0_out_of_operation",
    "port_1_out_of_operation",
    "port_2_out_of_operation",
    "port_3_out_of_operation",
    "port_4_out_of_operation",
    "port_5_out_of_operation",
    "port_6_out_of_operation",
    "port_7_out_of_operation",
];

/// Where each sensor's bytes sit in the master's input image.
///
/// Both halves are needed and neither would do alone: the leading offset is the master's and the
/// stride is the sensor's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    /// Bytes before the first sensor's block - the master's own per-port status, one byte each.
    leading: usize,
    /// Bytes per sensor.
    stride: usize,
}

impl Layout {
    /// Refuses a sensor whose process data the port's TxPDO doesn't carry: the mapping is fixed,
    /// so another length would put every sensor after the first at the wrong offset.
    fn of(ports: usize, sensor: &dyn IoLinkSensor) -> Result<Layout, String> {
        // The master appends one status byte to each port's process data.
        let stride = pd_bytes(sensor.settings().pd_in_length)? + 1;
        if stride != port_pdo_bytes() {
            return Err(format!(
                "each port's process data object carries {} bytes, {} of process data and the \
                 status byte; the {} declares {} bytes of process data",
                port_pdo_bytes(),
                port_pdo_bytes() - 1,
                sensor.model(),
                stride - 1
            ));
        }
        Ok(Layout {
            leading: ports,
            stride,
        })
    }

    /// First byte of sensor `port`'s block.
    fn base(&self, port: usize) -> usize {
        self.leading + self.stride * port
    }

    /// The sensor's process data, at the start of its block.
    fn process_data(&self, port: usize) -> std::ops::Range<usize> {
        self.base(port)..self.base(port) + self.stride - 1
    }

    /// The status byte the master appends, at the end of the block.
    fn status(&self, port: usize) -> usize {
        self.base(port) + self.stride - 1
    }
}

/// Refuses a population this driver cannot represent, before the bus is touched.
fn check_population(ports: usize, n_sensors: u8) -> Result<(), String> {
    if ports > OUT_OF_OPERATION.len() {
        return Err(format!(
            "the EL6224 profile declares {ports} ports, more than the {} this driver has \
             condition codes for",
            OUT_OF_OPERATION.len()
        ));
    }
    if usize::from(n_sensors) > ports {
        return Err(format!(
            "{n_sensors} sensors were declared on an EL6224, which has {ports} ports"
        ));
    }
    Ok(())
}

/// The master's `[[device]]` table.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MasterConfig {
    /// The sensor model fitted to every populated port.
    sensor: String,
    /// How many ports, counted from port 0, carry a sensor.
    sensors: u8,
}

/// A signal's table: the port whose sensor it reads.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wiring {
    port: u8,
}

/// The model the master profile names, with the sensor models it can be given.
#[derive(Default)]
pub struct El6224Factory {
    sensors: Vec<Arc<dyn IoLinkSensor>>,
}

impl El6224Factory {
    pub fn new() -> El6224Factory {
        El6224Factory::default()
    }

    /// Lets machine files fit this sensor model to the master's ports.
    pub fn with_sensor(mut self, sensor: impl IoLinkSensor) -> El6224Factory {
        assert!(
            self.sensor(sensor.model()).is_none(),
            "sensor model {} is registered twice",
            sensor.model()
        );
        self.sensors.push(Arc::new(sensor));
        self
    }

    fn sensor(&self, model: &str) -> Option<&Arc<dyn IoLinkSensor>> {
        self.sensors.iter().find(|sensor| sensor.model() == model)
    }
}

impl Factory for El6224Factory {
    fn models(&self) -> Vec<&'static str> {
        vec![bus_name()]
    }

    fn is(&self, _model: &str, found: &Identity) -> bool {
        found.name == bus_name()
    }

    fn bind(&self, _model: &str, binder: &mut DeviceBinder) -> Result<Box<dyn Device>, String> {
        let config: MasterConfig = binder.config()?;
        let ports = ports();
        check_population(ports, config.sensors)?;
        let sensor = self.sensor(&config.sensor).ok_or_else(|| {
            let known: Vec<_> = self.sensors.iter().map(|sensor| sensor.model()).collect();
            format!(
                "unknown sensor model {} (known: {})",
                config.sensor,
                known.join(", ")
            )
        })?;
        let layout = Layout::of(ports, &**sensor)?;

        let mut targets = vec![None; usize::from(config.sensors)];
        let mut errors = Vec::new();
        for signal in binder.signals() {
            let wiring: Wiring = match signal.config() {
                Ok(wiring) => wiring,
                Err(error) => {
                    errors.push(error);
                    continue;
                }
            };
            let Some(slot) = targets.get_mut(usize::from(wiring.port)) else {
                errors.push(format!(
                    "{}: port {} carries no sensor; the master is declared with sensors = {}",
                    signal.name, wiring.port, config.sensors
                ));
                continue;
            };
            if slot.is_some() {
                errors.push(format!(
                    "{}: port {} is already read by another signal",
                    signal.name, wiring.port
                ));
                continue;
            }
            match binder.target(signal, TargetKind::Measurement, Value::Measurement(None), None) {
                Ok(target) => {
                    if let Some(unit) = sensor.unit() {
                        binder.unit(target, unit);
                    }
                    *slot = Some(target);
                }
                Err(error) => errors.push(error),
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        Ok(Box::new(El6224 {
            sensor: sensor.clone(),
            n_sensors: config.sensors,
            layout,
            out_of_operation: vec![false; targets.len()],
            targets,
        }))
    }

    /// The master as built: the sensor model fitted to the first `sensors` ports. A table the
    /// bind refuses still builds a master, so that the refusal is the bind's to report.
    fn simulated(&self, _model: &str, config: &toml::Table) -> Result<Box<dyn SimDevice>, String> {
        let sensors: Vec<Box<dyn SimIoLinkSensor>> = match (
            config.get("sensor").and_then(toml::Value::as_str),
            config.get("sensors").and_then(toml::Value::as_integer),
        ) {
            (Some(model), Some(count)) => match self.sensor(model) {
                Some(sensor) => (0..count.clamp(0, ports() as i64))
                    .map(|_| sensor.simulated())
                    .collect(),
                None => Vec::new(),
            },
            _ => Vec::new(),
        };
        Ok(Box::new(SimEl6224::new(sensors)))
    }
}

/// A four-port IO-Link master reading the sensors plugged into its first `n_sensors` ports.
struct El6224 {
    /// The model fitted to every populated port. One model rather than one per port, because
    /// this machine fits the same sensor to each.
    sensor: Arc<dyn IoLinkSensor>,
    n_sensors: u8,
    layout: Layout,
    /// Per populated port, the target of the signal that reads it.
    targets: Vec<Option<Local>>,
    /// Per populated port, whether the last exchange found it out of operation.
    out_of_operation: Vec<bool>,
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
    /// PRE-OP: each populated port's TxPDO, then the input assignment.
    fn map_process_data(&self, bus: &mut dyn Startup) -> Result<(), String> {
        if self.n_sensors == 0 {
            return Ok(());
        }
        for n in 0..self.n_sensors {
            let pdo: u16 = 0x1A00 + u16::from(n);
            write_u8(bus, pdo, 0x00, 0)?; // Disable mapping
            for (sub, entry) in (1u8..).zip(PORT_PDO_ENTRIES) {
                write_u32(bus, pdo, sub, entry)?;
            }
            write_u8(bus, pdo, 0x00, PORT_PDO_ENTRIES.len() as u8)?; // Enable mapping
        }
        write_u8(bus, 0x1C13, 0x00, 0)?; // Clear count
        write_u16(bus, 0x1C13, 0x01, PORT_STATUS_PDO)?;
        for n in 0..self.n_sensors {
            // Each slot maps its own port's PDO: writing 0x1A00 into every slot left the first
            // slots carrying nothing and put port 0's data in the last one.
            write_u16(bus, 0x1C13, 0x02 + n, 0x1A00 + u16::from(n))?;
        }
        write_u8(bus, 0x1C13, 0x00, 1 + self.n_sensors) // Set count
    }

    /// OP: each populated port is told which sensor to expect and how to run it. The values are
    /// the sensor's and the addresses are the master's. The per-port settings block at
    /// 0x8000 + 0x10 * port is the layout every Beckhoff IO-Link master uses.
    fn configure_ports(&self, bus: &mut dyn Startup) -> Result<(), String> {
        let settings = self.sensor.settings();
        for n in 0..self.n_sensors {
            let block: u16 = 0x8000 + 0x10 * u16::from(n);
            write_u32(bus, block, 0x04, settings.device_id)?;
            write_u32(bus, block, 0x05, settings.vendor_id)?;
            write_u8(bus, block, 0x20, settings.version)?;
            write_u8(bus, block, 0x22, settings.min_cycle_time)?;
            write_u8(bus, block, 0x24, settings.pd_in_length)?;
            write_u8(bus, block, 0x25, settings.pd_out_length)?;
            write_u16(bus, block, 0x28, settings.start)?;
        }
        Ok(())
    }
}

impl Device for El6224 {
    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::PreOp => self.map_process_data(bus),
            Moment::Op => self.configure_ports(bus),
            _ => Ok(()),
        }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (self.layout.base(usize::from(self.n_sensors)), 0)
    }

    fn decode(&mut self, inputs: &[u8], io: &mut Io) {
        for (port, target) in self.targets.iter().enumerate() {
            // The whole byte must read "operate": a port in operation with invalid process data
            // (bit 3) or with an error in the high nibble has no reading either.
            let reading = (inputs[port] == PORT_OPERATE).then(|| {
                self.sensor.decode(
                    &inputs[self.layout.process_data(port)],
                    inputs[self.layout.status(port)],
                )
            });
            let out = reading.is_none();
            if out != self.out_of_operation[port] {
                self.out_of_operation[port] = out;
                if out {
                    io.raise(OUT_OF_OPERATION[port]);
                } else {
                    io.clear(OUT_OF_OPERATION[port]);
                }
            }
            if let Some(target) = *target {
                io.set(target, Value::Measurement(reading));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{OUT_OF_OPERATION, check_population, pd_bytes, port_pdo_bytes};

    /// A byte-wise length of five bytes.
    const FIVE_BYTES: u8 = 0x85;

    fn layout() -> super::Layout {
        super::Layout {
            leading: super::ports(),
            stride: pd_bytes(FIVE_BYTES).unwrap() + 1,
        }
    }

    #[test]
    fn the_derived_layout_is_the_one_the_decoder_used_to_hardcode() {
        // The offsets the sensors actually sit at, stated independently of the formula that
        // derives them: stride 6, process data at 4 + 6n, status at 9 + 6n.
        let layout = layout();
        assert_eq!(layout.leading, 4);
        assert_eq!(layout.stride, 6);
        for port in 0..3 {
            assert_eq!(layout.base(port), 4 + 6 * port, "base of port {port}");
            assert_eq!(layout.process_data(port).start, 4 + 6 * port);
            assert_eq!(layout.status(port), 9 + 6 * port, "status of port {port}");
        }
    }

    #[test]
    fn the_stride_of_a_five_byte_sensor_is_what_each_ports_pdo_carries() {
        assert_eq!(pd_bytes(FIVE_BYTES), Ok(5));
        assert_eq!(layout().stride, port_pdo_bytes());
    }

    #[test]
    fn byte_counts_are_read_out_of_the_low_five_bits() {
        assert_eq!(pd_bytes(0x80), Ok(0));
        assert_eq!(pd_bytes(0x81), Ok(1));
        assert_eq!(pd_bytes(0x9F), Ok(31));
        // Bits between the flag and the count must not leak into it.
        assert_eq!(pd_bytes(0xE5), Ok(5));
    }

    #[test]
    fn a_bit_wise_length_is_refused_rather_than_read_as_bytes() {
        assert!(pd_bytes(0x05).is_err());
    }

    #[test]
    fn the_master_takes_as_many_sensors_as_it_has_ports() {
        for populated in 0..=4 {
            assert!(check_population(4, populated).is_ok(), "{populated} sensors were refused");
        }
    }

    #[test]
    fn a_master_wider_than_the_condition_codes_is_refused() {
        // Unreachable from the shipped profile: an eight-port master is one profile edit away,
        // and a ninth port would have no condition code.
        let ports = OUT_OF_OPERATION.len();
        assert!(check_population(ports + 1, 0).is_err());
        assert!(check_population(ports, ports as u8).is_ok());
    }
}
