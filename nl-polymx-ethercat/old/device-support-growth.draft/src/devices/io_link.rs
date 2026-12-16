//! Shaped after the EL6224 driver's needs: sensors behind its ports, each of a model the master's
//! code does not name; port configuration from the sensor's profile; a setting written after OP;
//! an unplugged sensor is absent while the master is healthy.
use crate::core_seam::*;
use std::sync::Arc;

/// Belongs to the master's crate, not to the shared part.
pub trait SensorModel: Send + Sync {
    fn name(&self) -> &'static str;
    fn device_id(&self) -> u32;
    fn bytes(&self) -> usize;
    fn kind(&self) -> &'static str;
    fn decode(&self, data: &[u8]) -> Value;
}

#[derive(Default)]
pub struct IoLinkMaster {
    sensors: Vec<Arc<dyn SensorModel>>,
}

impl IoLinkMaster {
    pub fn sensor(mut self, model: impl SensorModel + 'static) -> IoLinkMaster {
        self.sensors.push(Arc::new(model));
        self
    }
}

pub const IDENTITY: Identity = Identity { vendor: 2, product: 0x1850_3052 };
const PORTS: usize = 4;

impl Factory for IoLinkMaster {
    fn models(&self) -> Vec<(&'static str, Identity)> {
        vec![("EL6224", IDENTITY)]
    }

    /// `ports = "0:ILR1040:SledDistance,2:ILR1040:LiftDistance"`
    fn bind(&self, _model: &str, config: &Table, binder: &mut Binder) -> Result<Box<dyn Device>, String> {
        let mut ports = Vec::new();
        let mut offset = PORTS;
        for entry in config.get("ports").ok_or("ports is missing")?.split(',') {
            let mut parts = entry.split(':');
            let (Some(port), Some(model), Some(name)) = (parts.next(), parts.next(), parts.next()) else {
                return Err("expected port:model:name".into());
            };
            let port: usize = port.parse().map_err(|_| "port is not a number")?;
            if port >= PORTS || ports.iter().any(|known: &Port| known.port == port) {
                return Err(format!("port {port} doesn't exist or is used twice"));
            }
            let sensor = self.sensors.iter().find(|sensor| sensor.name() == model).ok_or_else(|| format!("no sensor model {model}"))?;
            ports.push(Port { port, sensor: sensor.clone(), target: binder.target(name, sensor.kind()), offset });
            offset += sensor.bytes();
        }
        Ok(Box::new(Master { ports, bytes: offset }))
    }
}

struct Port {
    port: usize,
    sensor: Arc<dyn SensorModel>,
    target: Local,
    offset: usize,
}

struct Master {
    ports: Vec<Port>,
    bytes: usize,
}

impl Device for Master {
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        for port in &self.ports {
            let index = 0x8000 + 0x10 * port.port as u16;
            match moment {
                Moment::PreOp => {
                    ring.sdo_write(index, 0x04, &port.sensor.device_id().to_le_bytes())?;
                    ring.sdo_write(index, 0x24, &[port.sensor.bytes() as u8])?;
                }
                Moment::Op => ring.sdo_write(index, 0x28, &[3])?,
                _ => {}
            }
        }
        Ok(())
    }

    fn image(&self) -> Image {
        Image { inputs: self.bytes, outputs: 0 }
    }

    fn decode(&mut self, inputs: &[u8], out: &mut Readings<'_>) {
        for port in &self.ports {
            // One status byte per port, then the sensors' data. Bit 0: process data valid.
            if inputs[port.port] & 1 != 0 {
                out.set(port.target, port.sensor.decode(&inputs[port.offset..port.offset + port.sensor.bytes()]));
            }
        }
    }
}

pub struct Ilr1040;

impl SensorModel for Ilr1040 {
    fn name(&self) -> &'static str {
        "ILR1040"
    }
    fn device_id(&self) -> u32 {
        0x0001_0203
    }
    fn bytes(&self) -> usize {
        4
    }
    fn kind(&self) -> &'static str {
        "distance"
    }
    fn decode(&self, data: &[u8]) -> Value {
        Value::Distance { mm: u32::from_be_bytes([data[0], data[1], data[2], data[3]]) }
    }
}
