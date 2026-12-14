//! Second draft: a core that knows bytes and call order only (options F3, K11, H15).
//! It owns the images, a table of scalar points, and an ordered list of parts. It knows no target,
//! no kind, no command, no rule: devices, rules and the client side are all parts.
pub use crate::core_seam::{Identity, Image, Moment, Ring, Startup};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point(pub usize);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    pub value: i64,
    /// Period in which it was last written; 0 means never.
    pub fresh_at: u64,
}

/// At startup each part names the points it provides and the points it uses.
#[derive(Default)]
pub struct Wiring {
    names: Vec<String>,
    provided: Vec<bool>,
}

impl Wiring {
    fn find(&mut self, name: &str) -> usize {
        self.names.iter().position(|known| known == name).unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.provided.push(false);
            self.names.len() - 1
        })
    }

    pub fn provide(&mut self, name: &str) -> Result<Point, String> {
        let point = self.find(name);
        if std::mem::replace(&mut self.provided[point], true) {
            return Err(format!("point {name} is provided twice"));
        }
        Ok(Point(point))
    }

    pub fn use_point(&mut self, name: &str) -> Point {
        Point(self.find(name))
    }
}

/// The call order within a period, after the exchange.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Inputs,
    Logic,
    Outputs,
}

pub struct Io<'a> {
    pub inputs: &'a [u8],
    pub outputs: &'a mut [u8],
    points: &'a mut [Cell],
    period: u64,
}

impl Io<'_> {
    pub fn set(&mut self, point: Point, value: i64) {
        self.points[point.0] = Cell { value, fresh_at: self.period };
    }
    pub fn get(&self, point: Point) -> i64 {
        self.points[point.0].value
    }
}

pub trait Part: Send {
    /// The ring position whose image it owns, with the identity it expects there.
    fn position(&self) -> Option<(u16, Identity)> {
        None
    }
    fn wire(&mut self, wiring: &mut Wiring) -> Result<(), String>;
    fn startup(&mut self, _moment: Moment, _ring: &mut dyn Startup) -> Result<(), String> {
        Ok(())
    }
    fn image(&self) -> Image {
        Image { inputs: 0, outputs: 0 }
    }
    fn run(&mut self, phase: Phase, io: &mut Io<'_>);
}

struct Slot {
    part: Box<dyn Part>,
    position: Option<u16>,
    inputs: Box<[u8]>,
    outputs: Box<[u8]>,
}

pub struct Blind {
    slots: Vec<Slot>,
    names: Vec<String>,
    points: Vec<Cell>,
    period: u64,
}

pub fn build(parts: Vec<Box<dyn Part>>, ring: &mut dyn Ring) -> Result<Blind, String> {
    let mut wiring = Wiring::default();
    let mut slots = Vec::new();
    for mut part in parts {
        part.wire(&mut wiring)?;
        let mut image = Image { inputs: 0, outputs: 0 };
        let position = part.position().map(|(position, _)| position);
        if let Some((position, expected)) = part.position() {
            if ring.identity(position) != Some(expected) {
                return Err(format!("position {position}: not the device its part expects"));
            }
            let failed = |why: String| format!("position {position}: {why}");
            part.startup(Moment::PreOp, ring.startup(position)).map_err(failed)?;
            image = part.image();
            part.startup(Moment::BeforeSafeOp, ring.startup(position)).map_err(failed)?;
            if ring.image(position) != image {
                return Err(format!("position {position}: exchanges {:?}, its part expects {image:?}", ring.image(position)));
            }
            part.startup(Moment::Op, ring.startup(position)).map_err(failed)?;
        }
        slots.push(Slot { part, position, inputs: vec![0; image.inputs].into(), outputs: vec![0; image.outputs].into() });
    }
    if let Some(unprovided) = wiring.provided.iter().position(|provided| !provided) {
        return Err(format!("point {} is used and no part provides it", wiring.names[unprovided]));
    }
    Ok(Blind { points: vec![Cell::default(); wiring.names.len()], names: wiring.names, slots, period: 0 })
}

impl Blind {
    pub fn step(&mut self, ring: &mut dyn Ring) {
        self.period += 1;
        for slot in &mut self.slots {
            if let Some(position) = slot.position {
                ring.exchange(position, &slot.outputs, &mut slot.inputs);
            }
        }
        for phase in [Phase::Inputs, Phase::Logic, Phase::Outputs] {
            for slot in &mut self.slots {
                let mut io = Io { inputs: &slot.inputs, outputs: &mut slot.outputs, points: &mut self.points, period: self.period };
                slot.part.run(phase, &mut io);
            }
        }
    }

    pub fn point(&self, name: &str) -> Option<Point> {
        self.names.iter().position(|known| known == name).map(Point)
    }

    pub fn cell(&self, point: Point) -> Cell {
        self.points[point.0]
    }

    /// Stands for the client-side part writing a point it provides.
    pub fn write(&mut self, point: Point, value: i64) {
        self.points[point.0] = Cell { value, fresh_at: self.period };
    }

    pub fn period(&self) -> u64 {
        self.period
    }
}
