//! Shaped after the ECOMODUL driver's needs: a read at startup that decides whether to start,
//! several axes behind one ring position, and a target per axis that is not part of the axis kind.
use crate::core_seam::*;

pub struct DualAxis;
pub const IDENTITY: Identity = Identity { vendor: 0x0a1b, product: 0x2 };
const IN: usize = 6;
const OUT: usize = 6;

impl Factory for DualAxis {
    fn models(&self) -> Vec<(&'static str, Identity)> {
        vec![("ECOMODUL", IDENTITY)]
    }

    /// `axes = "LiftLeft,LiftRight"`
    fn bind(&self, _model: &str, config: &Table, binder: &mut Binder) -> Result<Box<dyn Device>, String> {
        let mut axes = Vec::new();
        for name in config.get("axes").ok_or("axes is missing")?.split(',') {
            let axis = binder.target(name, "axis");
            let enable = binder.target(&format!("{name}Enable"), "digital_out");
            axes.push(Axis { axis, enable, enabled: false, goal: 0 });
        }
        Ok(Box::new(Drive { axes }))
    }
}

struct Axis {
    axis: Local,
    enable: Local,
    enabled: bool,
    goal: i32,
}

struct Drive {
    axes: Vec<Axis>,
}

impl Device for Drive {
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        if moment == Moment::PreOp {
            let nodes = ring.sdo_read(0x3000, 0)?;
            if usize::from(nodes[0]) != self.axes.len() {
                return Err(format!("the drive reports {} axes, the machine file names {}", nodes[0], self.axes.len()));
            }
        }
        Ok(())
    }

    fn image(&self) -> Image {
        Image { inputs: IN * self.axes.len(), outputs: OUT * self.axes.len() }
    }

    fn decode(&mut self, inputs: &[u8], out: &mut Readings<'_>) {
        for (axis, bytes) in self.axes.iter().zip(inputs.chunks_exact(IN)) {
            let status = u16::from_le_bytes([bytes[0], bytes[1]]);
            let position = i32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
            out.set(axis.axis, Value::Axis { position, moving: status & 0x0400 == 0, fault: status & 0x0008 != 0 });
            out.set(axis.enable, Value::Digital(axis.enabled));
        }
    }

    fn apply(&mut self, target: Local, value: Value) -> Result<(), &'static str> {
        for axis in &mut self.axes {
            match value {
                Value::MoveTo { position, .. } if target == axis.axis => {
                    if !axis.enabled {
                        return Err("axis is not enabled");
                    }
                    axis.goal = position;
                    return Ok(());
                }
                Value::Digital(enabled) if target == axis.enable => {
                    axis.enabled = enabled;
                    return Ok(());
                }
                _ => {}
            }
        }
        Err("wrong kind of value")
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        for (axis, bytes) in self.axes.iter().zip(outputs.chunks_exact_mut(OUT)) {
            bytes[0..2].copy_from_slice(&u16::from(axis.enabled).to_le_bytes());
            bytes[2..6].copy_from_slice(&axis.goal.to_le_bytes());
        }
    }
}
