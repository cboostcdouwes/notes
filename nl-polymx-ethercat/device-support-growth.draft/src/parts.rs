//! The same five device shapes as parts of the blind core, plus a rule and the client side, which
//! are parts too. A value with several fields is several points under one name; a command with
//! arguments is its argument points and a counter point that starts it.
use crate::blind_core::*;
use crate::devices::terminal::Profile;
use crate::devices::{dual_axis, io_link, safety_plc, single_axis};

/// Stands for the client side: the points clients may write, listed per machine.
pub struct ClientPoints(pub Vec<&'static str>);

impl Part for ClientPoints {
    fn wire(&mut self, wiring: &mut Wiring) -> Result<(), String> {
        self.0.iter().try_for_each(|name| wiring.provide(name).map(|_| ()))
    }
    fn run(&mut self, _: Phase, _: &mut Io<'_>) {}
}

pub struct AnalogOut {
    pub position: u16,
    pub profile: &'static Profile,
    pub name: &'static str,
    wired: Option<(Point, Point)>,
}

impl AnalogOut {
    pub fn new(position: u16, profile: &'static Profile, name: &'static str) -> AnalogOut {
        AnalogOut { position, profile, name, wired: None }
    }
}

impl Part for AnalogOut {
    fn position(&self) -> Option<(u16, Identity)> {
        Some((self.position, self.profile.identity))
    }
    fn wire(&mut self, wiring: &mut Wiring) -> Result<(), String> {
        self.wired = Some((wiring.use_point(&format!("{}.set", self.name)), wiring.provide(self.name)?));
        Ok(())
    }
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        if moment == Moment::PreOp {
            for (index, sub, data) in self.profile.init_sdo {
                ring.sdo_write(*index, *sub, data)?;
            }
        }
        Ok(())
    }
    fn image(&self) -> Image {
        self.profile.image
    }
    fn run(&mut self, phase: Phase, io: &mut Io<'_>) {
        let (set, reading) = self.wired.expect("wired before the first period");
        if phase == Phase::Outputs {
            let counts = io.get(set) as i16;
            io.outputs[0..2].copy_from_slice(&counts.to_le_bytes());
            io.set(reading, i64::from(counts));
        }
    }
}

/// The points every axis has, whatever drive it is on. A convention between parts, not core code.
#[derive(Clone, Copy)]
struct AxisPoints {
    goal: Point,
    velocity: Point,
    start: Point,
    inhibit: Point,
    position: Point,
    moving: Point,
    fault: Point,
}

impl AxisPoints {
    fn wire(name: &str, wiring: &mut Wiring) -> Result<AxisPoints, String> {
        let used = |wiring: &mut Wiring, field: &str| wiring.use_point(&format!("{name}.{field}"));
        Ok(AxisPoints {
            goal: used(wiring, "goal"),
            velocity: used(wiring, "velocity"),
            start: used(wiring, "start"),
            inhibit: used(wiring, "inhibit"),
            position: wiring.provide(&format!("{name}.position"))?,
            moving: wiring.provide(&format!("{name}.moving"))?,
            fault: wiring.provide(&format!("{name}.fault"))?,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase1 {
    Idle,
    Enabling,
    Moving,
}

pub struct SingleAxis {
    position: u16,
    name: &'static str,
    points: Option<AxisPoints>,
    torque_mapped: bool,
    phase: Phase1,
    started: i64,
}

impl SingleAxis {
    pub fn new(position: u16, name: &'static str) -> SingleAxis {
        SingleAxis { position, name, points: None, torque_mapped: false, phase: Phase1::Idle, started: 0 }
    }
}

impl Part for SingleAxis {
    fn position(&self) -> Option<(u16, Identity)> {
        Some((self.position, single_axis::IDENTITY))
    }
    fn wire(&mut self, wiring: &mut Wiring) -> Result<(), String> {
        self.points = Some(AxisPoints::wire(self.name, wiring)?);
        Ok(())
    }
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::PreOp => {
                ring.sdo_write(0x6060, 0, &[1])?;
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
    fn run(&mut self, phase: Phase, io: &mut Io<'_>) {
        let points = self.points.expect("wired before the first period");
        match phase {
            Phase::Inputs => {
                let status = u16::from_le_bytes([io.inputs[0], io.inputs[1]]);
                let fault = status & 0x0008 != 0;
                self.phase = match self.phase {
                    _ if fault => Phase1::Idle,
                    Phase1::Enabling if status & 0x0004 != 0 => Phase1::Moving,
                    Phase1::Moving if status & 0x0400 != 0 => Phase1::Idle,
                    phase => phase,
                };
                io.set(points.position, i64::from(i32::from_le_bytes([io.inputs[2], io.inputs[3], io.inputs[4], io.inputs[5]])));
                io.set(points.fault, i64::from(fault));
            }
            Phase::Logic => {}
            Phase::Outputs => {
                if io.get(points.inhibit) != 0 {
                    self.phase = Phase1::Idle;
                } else if io.get(points.start) != self.started {
                    self.phase = Phase1::Enabling;
                }
                self.started = io.get(points.start);
                io.set(points.moving, i64::from(self.phase != Phase1::Idle));
                let control: u16 = match self.phase {
                    Phase1::Idle => 0x0006,
                    Phase1::Enabling => 0x000f,
                    Phase1::Moving => 0x001f,
                };
                io.outputs[0..2].copy_from_slice(&control.to_le_bytes());
                let (goal, velocity) = (io.get(points.goal) as i32, io.get(points.velocity) as u32);
                io.outputs[2..6].copy_from_slice(&goal.to_le_bytes());
                io.outputs[6..10].copy_from_slice(&velocity.to_le_bytes());
            }
        }
    }
}

pub struct DualAxis {
    position: u16,
    names: [&'static str; 2],
    axes: Vec<(AxisPoints, Point, Point)>,
}

impl DualAxis {
    pub fn new(position: u16, names: [&'static str; 2]) -> DualAxis {
        DualAxis { position, names, axes: Vec::new() }
    }
}

impl Part for DualAxis {
    fn position(&self) -> Option<(u16, Identity)> {
        Some((self.position, dual_axis::IDENTITY))
    }
    fn wire(&mut self, wiring: &mut Wiring) -> Result<(), String> {
        for name in self.names {
            let enable = wiring.use_point(&format!("{name}.enable"));
            let refused = wiring.provide(&format!("{name}.refused"))?;
            self.axes.push((AxisPoints::wire(name, wiring)?, enable, refused));
        }
        Ok(())
    }
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        if moment == Moment::PreOp && usize::from(ring.sdo_read(0x3000, 0)?[0]) != self.names.len() {
            return Err("the drive's axis count differs from the machine's".into());
        }
        Ok(())
    }
    fn image(&self) -> Image {
        Image { inputs: 12, outputs: 12 }
    }
    fn run(&mut self, phase: Phase, io: &mut Io<'_>) {
        for (number, (points, enable, refused)) in self.axes.iter().enumerate() {
            let at = number * 6;
            match phase {
                Phase::Inputs => {
                    let status = u16::from_le_bytes([io.inputs[at], io.inputs[at + 1]]);
                    let position = i32::from_le_bytes([io.inputs[at + 2], io.inputs[at + 3], io.inputs[at + 4], io.inputs[at + 5]]);
                    io.set(points.position, i64::from(position));
                    io.set(points.moving, i64::from(status & 0x0400 == 0));
                    io.set(points.fault, i64::from(status & 0x0008 != 0));
                }
                Phase::Logic => {}
                Phase::Outputs => {
                    let enabled = io.get(*enable) != 0 && io.get(points.inhibit) == 0;
                    // A refused command has no return path of its own: it is one more point.
                    io.set(*refused, i64::from(!enabled && io.get(points.start) != 0));
                    io.outputs[at..at + 2].copy_from_slice(&u16::from(enabled).to_le_bytes());
                    if enabled {
                        let goal = io.get(points.goal) as i32;
                        io.outputs[at + 2..at + 6].copy_from_slice(&goal.to_le_bytes());
                    }
                }
            }
        }
    }
}

pub struct SafetyPlc {
    position: u16,
    inputs: Vec<&'static str>,
    blocks: Vec<&'static str>,
    input_points: Vec<Point>,
    block_points: Vec<(Point, Point)>,
    input_bytes: usize,
    image: Image,
}

impl SafetyPlc {
    pub fn new(position: u16, inputs: Vec<&'static str>, blocks: Vec<&'static str>) -> SafetyPlc {
        SafetyPlc { position, inputs, blocks, input_points: Vec::new(), block_points: Vec::new(), input_bytes: 0, image: Image { inputs: 0, outputs: 0 } }
    }
}

impl Part for SafetyPlc {
    fn position(&self) -> Option<(u16, Identity)> {
        Some((self.position, safety_plc::IDENTITY))
    }
    fn wire(&mut self, wiring: &mut Wiring) -> Result<(), String> {
        for name in &self.inputs {
            self.input_points.push(wiring.provide(name)?);
        }
        for name in &self.blocks {
            self.block_points.push((wiring.provide(&format!("{name}.state"))?, wiring.provide(&format!("{name}.diagnosis"))?));
        }
        Ok(())
    }
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        if moment == Moment::PreOp {
            let input_bits = usize::from(ring.sdo_read(0xf688, 0)?[0]);
            let blocks = usize::from(ring.sdo_read(0xf100, 0)?[0]);
            if input_bits < self.inputs.len() || blocks != self.blocks.len() {
                return Err("the safety program's layout differs from the machine's".into());
            }
            self.input_bytes = input_bits.div_ceil(8);
            self.image = Image { inputs: self.input_bytes + 2 * blocks, outputs: 0 };
        }
        Ok(())
    }
    fn image(&self) -> Image {
        self.image
    }
    fn run(&mut self, phase: Phase, io: &mut Io<'_>) {
        if phase != Phase::Inputs {
            return;
        }
        for (bit, point) in self.input_points.iter().enumerate() {
            io.set(*point, i64::from(io.inputs[bit / 8] & (1 << (bit % 8)) != 0));
        }
        for (number, (state, diagnosis)) in self.block_points.iter().enumerate() {
            io.set(*state, i64::from(io.inputs[self.input_bytes + 2 * number]));
            io.set(*diagnosis, i64::from(io.inputs[self.input_bytes + 2 * number + 1]));
        }
    }
}

pub struct IoLinkMaster {
    position: u16,
    /// Port, sensor name; every sensor here is the one model the draft has.
    ports: Vec<(usize, &'static str)>,
    points: Vec<Point>,
}

impl IoLinkMaster {
    pub fn new(position: u16, ports: Vec<(usize, &'static str)>) -> IoLinkMaster {
        IoLinkMaster { position, ports, points: Vec::new() }
    }
}

impl Part for IoLinkMaster {
    fn position(&self) -> Option<(u16, Identity)> {
        Some((self.position, io_link::IDENTITY))
    }
    fn wire(&mut self, wiring: &mut Wiring) -> Result<(), String> {
        for (_, name) in &self.ports {
            self.points.push(wiring.provide(&format!("{name}.mm"))?);
        }
        Ok(())
    }
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        for (port, _) in &self.ports {
            let index = 0x8000 + 0x10 * *port as u16;
            match moment {
                Moment::PreOp => ring.sdo_write(index, 0x04, &[3, 2, 1, 0])?,
                Moment::Op => ring.sdo_write(index, 0x28, &[3])?,
                _ => {}
            }
        }
        Ok(())
    }
    fn image(&self) -> Image {
        Image { inputs: 4 + 4 * self.ports.len(), outputs: 0 }
    }
    fn run(&mut self, phase: Phase, io: &mut Io<'_>) {
        if phase != Phase::Inputs {
            return;
        }
        for (number, ((port, _), point)) in self.ports.iter().zip(&self.points).enumerate() {
            if io.inputs[*port] & 1 != 0 {
                let at = 4 + 4 * number;
                io.set(*point, i64::from(u32::from_be_bytes([io.inputs[at], io.inputs[at + 1], io.inputs[at + 2], io.inputs[at + 3]])));
            }
        }
    }
}

/// A protection rule as a part: while a safety block is not in its running state, an axis is
/// inhibited. It acts in the period in which the block's state arrived.
pub struct InhibitUnlessRunning {
    pub block: &'static str,
    pub axis: &'static str,
    pub running: i64,
    wired: Option<(Point, Point)>,
}

impl InhibitUnlessRunning {
    pub fn new(block: &'static str, axis: &'static str, running: i64) -> InhibitUnlessRunning {
        InhibitUnlessRunning { block, axis, running, wired: None }
    }
}

impl Part for InhibitUnlessRunning {
    fn wire(&mut self, wiring: &mut Wiring) -> Result<(), String> {
        self.wired = Some((wiring.use_point(&format!("{}.state", self.block)), wiring.provide(&format!("{}.inhibit", self.axis))?));
        Ok(())
    }
    fn run(&mut self, phase: Phase, io: &mut Io<'_>) {
        let (state, inhibit) = self.wired.expect("wired before the first period");
        if phase == Phase::Logic {
            io.set(inhibit, i64::from(io.get(state) != self.running));
        }
    }
}
