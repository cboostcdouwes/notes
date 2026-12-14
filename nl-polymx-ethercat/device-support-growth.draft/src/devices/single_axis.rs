//! Shaped after the iX7NH driver's needs: startup SDOs, an optional mapping the drive may refuse,
//! a register write after the process data is laid out, a phase machine across periods, a command
//! with arguments, a reading with several values, a condition.
use crate::core_seam::*;

pub struct SingleAxis;
pub const IDENTITY: Identity = Identity { vendor: 0x7595, product: 0x10 };

impl Factory for SingleAxis {
    fn models(&self) -> Vec<(&'static str, Identity)> {
        vec![("iX7NH", IDENTITY)]
    }

    fn bind(&self, _model: &str, config: &Table, binder: &mut Binder) -> Result<Box<dyn Device>, String> {
        let target = binder.target(config.get("axis").ok_or("axis is missing")?, "axis");
        Ok(Box::new(Drive { target, torque_mapped: false, phase: Phase::Idle, goal: 0, velocity: 0, fault_reported: false }))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Enabling,
    Moving,
}

struct Drive {
    target: Local,
    torque_mapped: bool,
    phase: Phase,
    goal: i32,
    velocity: u32,
    fault_reported: bool,
}

impl Device for Drive {
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::PreOp => {
                ring.sdo_write(0x6060, 0, &[1])?;
                // The drive may refuse this mapping; the image is then two bytes shorter.
                self.torque_mapped = ring.sdo_write(0x1a01, 1, &0x6077_0010u32.to_le_bytes()).is_ok();
            }
            Moment::BeforeSafeOp => ring.register_write(0x0806, &[1])?,
            _ => {}
        }
        Ok(())
    }

    fn image(&self) -> Image {
        Image { inputs: if self.torque_mapped { 8 } else { 6 }, outputs: 10 }
    }

    fn decode(&mut self, inputs: &[u8], out: &mut Readings<'_>) {
        let status = u16::from_le_bytes([inputs[0], inputs[1]]);
        let position = i32::from_le_bytes([inputs[2], inputs[3], inputs[4], inputs[5]]);
        let fault = status & 0x0008 != 0;
        if fault && !self.fault_reported {
            out.raise("drive_fault");
        }
        self.fault_reported = fault;
        self.phase = match self.phase {
            _ if fault => Phase::Idle,
            Phase::Enabling if status & 0x0004 != 0 => Phase::Moving,
            Phase::Moving if status & 0x0400 != 0 => Phase::Idle,
            phase => phase,
        };
        out.set(self.target, Value::Axis { position, moving: self.phase != Phase::Idle, fault });
    }

    fn apply(&mut self, _target: Local, value: Value) -> Result<(), &'static str> {
        let Value::MoveTo { position, velocity } = value else {
            return Err("wrong kind of value");
        };
        if self.fault_reported {
            return Err("drive fault");
        }
        (self.goal, self.velocity, self.phase) = (position, velocity, Phase::Enabling);
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        let control: u16 = match self.phase {
            Phase::Idle => 0x0006,
            Phase::Enabling => 0x000f,
            Phase::Moving => 0x001f,
        };
        outputs[0..2].copy_from_slice(&control.to_le_bytes());
        outputs[2..6].copy_from_slice(&self.goal.to_le_bytes());
        outputs[6..10].copy_from_slice(&self.velocity.to_le_bytes());
    }
}
