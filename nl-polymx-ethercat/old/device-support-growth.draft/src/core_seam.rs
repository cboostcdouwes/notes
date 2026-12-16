//! The shared part: what every machine's period runs through, and the startup that feeds it.
//! It names no device model, and it never matches on `Value` or on a target's kind.
use std::collections::BTreeMap;

// ---- Port vocabulary. Owned by the port crate; the core only moves it. ----
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Digital(bool),
    Analog(i16),
    Distance { mm: u32 },
    Axis { position: i32, moving: bool, fault: bool },
    MoveTo { position: i32, velocity: u32 },
    Block { state: u8, diagnosis: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Reading {
    pub value: Option<Value>,
    /// Period of the last exchange that carried it.
    pub fresh_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub device: u16,
    pub code: &'static str,
}

// ---- The seam ----
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Identity {
    pub vendor: u32,
    pub product: u32,
}

/// The points of the EtherCAT state machine at which a device can be configured.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moment {
    /// In PRE-OP, before the process data is laid out.
    PreOp,
    /// Process data laid out, SAFE-OP not yet requested.
    BeforeSafeOp,
    /// In OP, before the first period.
    Op,
}

/// What device code may use from the ring, at startup only.
pub trait Startup {
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, String>;
    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), String>;
    fn register_write(&mut self, address: u16, data: &[u8]) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Image {
    pub inputs: usize,
    pub outputs: usize,
}

/// A target, numbered within its device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local(pub u16);

/// A device declares its targets here when it is bound.
#[derive(Default)]
pub struct Binder {
    targets: Vec<(String, &'static str)>,
}

impl Binder {
    pub fn target(&mut self, name: &str, kind: &'static str) -> Local {
        self.targets.push((name.to_owned(), kind));
        Local(self.targets.len() as u16 - 1)
    }
}

/// A device's own readings for this period, and its way to report a condition.
pub struct Readings<'a> {
    slots: &'a mut [Reading],
    events: &'a mut Vec<Event>,
    device: u16,
    period: u64,
}

impl Readings<'_> {
    pub fn set(&mut self, target: Local, value: Value) {
        self.slots[usize::from(target.0)] = Reading {
            value: Some(value),
            fresh_at: Some(self.period),
        };
    }

    pub fn raise(&mut self, code: &'static str) {
        if self.events.len() < self.events.capacity() {
            self.events.push(Event {
                device: self.device,
                code,
            });
        }
    }
}

pub trait Device: Send {
    fn startup(&mut self, _moment: Moment, _ring: &mut dyn Startup) -> Result<(), String> {
        Ok(())
    }
    /// The process data it exchanges. Asked once, after `Moment::PreOp`.
    fn image(&self) -> Image;
    fn decode(&mut self, inputs: &[u8], out: &mut Readings<'_>);
    fn apply(&mut self, _target: Local, _value: Value) -> Result<(), &'static str> {
        Err("read-only")
    }
    fn encode(&mut self, _outputs: &mut [u8]) {}
}

/// Stand-in for the rest of a `[[device]]` table; the real one is deserialised by the device.
pub type Table = BTreeMap<String, String>;

pub trait Factory {
    fn models(&self) -> Vec<(&'static str, Identity)>;
    fn bind(&self, model: &str, config: &Table, binder: &mut Binder) -> Result<Box<dyn Device>, String>;
}

#[derive(Default)]
pub struct Kinds(Vec<Box<dyn Factory>>);

impl Kinds {
    pub fn with(mut self, factory: impl Factory + 'static) -> Kinds {
        self.0.push(Box::new(factory));
        self
    }
}

pub struct DeviceEntry {
    pub position: u16,
    pub model: String,
    pub config: Table,
}

pub trait Ring {
    fn identity(&mut self, position: u16) -> Option<Identity>;
    fn startup(&mut self, position: u16) -> &mut dyn Startup;
    /// What the device at `position` exchanges, as the ring reports it once configured.
    fn image(&mut self, position: u16) -> Image;
    fn exchange(&mut self, position: u16, outputs: &[u8], inputs: &mut [u8]);
}

struct Slot {
    position: u16,
    device: Box<dyn Device>,
    inputs: Box<[u8]>,
    outputs: Box<[u8]>,
    first_target: usize,
    targets: usize,
}

pub struct Core {
    slots: Vec<Slot>,
    /// Per target: name, kind, slot, number within the device.
    targets: Vec<(String, &'static str, usize, Local)>,
    readings: Vec<Reading>,
    pub events: Vec<Event>,
    period: u64,
}

pub fn build(machine: &[DeviceEntry], kinds: &Kinds, ring: &mut dyn Ring) -> Result<Core, String> {
    let mut slots = Vec::new();
    let mut targets = Vec::new();
    for entry in machine {
        let (factory, expected) = kinds
            .0
            .iter()
            .find_map(|factory| {
                let models = factory.models();
                let (_, identity) = models.iter().find(|(name, _)| *name == entry.model)?;
                Some((factory, *identity))
            })
            .ok_or_else(|| format!("no device support for model {}", entry.model))?;
        if ring.identity(entry.position) != Some(expected) {
            return Err(format!("position {}: not a {}", entry.position, entry.model));
        }
        let mut binder = Binder::default();
        let mut device = factory
            .bind(&entry.model, &entry.config, &mut binder)
            .map_err(|why| format!("{} at {}: {why}", entry.model, entry.position))?;
        let failed = |why: String| format!("{} at {}: {why}", entry.model, entry.position);
        device.startup(Moment::PreOp, ring.startup(entry.position)).map_err(failed)?;
        let image = device.image();
        device.startup(Moment::BeforeSafeOp, ring.startup(entry.position)).map_err(failed)?;
        if ring.image(entry.position) != image {
            return Err(format!(
                "{} at {}: exchanges {:?}, its driver expects {:?}",
                entry.model,
                entry.position,
                ring.image(entry.position),
                image
            ));
        }
        device.startup(Moment::Op, ring.startup(entry.position)).map_err(failed)?;
        let first_target = targets.len();
        for (number, (name, kind)) in binder.targets.into_iter().enumerate() {
            targets.push((name, kind, slots.len(), Local(number as u16)));
        }
        slots.push(Slot {
            position: entry.position,
            device,
            inputs: vec![0; image.inputs].into(),
            outputs: vec![0; image.outputs].into(),
            first_target,
            targets: targets.len() - first_target,
        });
    }
    Ok(Core {
        readings: vec![Reading::default(); targets.len()],
        slots,
        targets,
        events: Vec::with_capacity(64),
        period: 0,
    })
}

impl Core {
    /// One period: exchange, decode, apply the commands, encode. Returns how many were refused.
    pub fn step(&mut self, ring: &mut dyn Ring, commands: &[(usize, Value)]) -> usize {
        self.period += 1;
        self.events.clear();
        for slot in &mut self.slots {
            ring.exchange(slot.position, &slot.outputs, &mut slot.inputs);
            let mut out = Readings {
                slots: &mut self.readings[slot.first_target..slot.first_target + slot.targets],
                events: &mut self.events,
                device: slot.position,
                period: self.period,
            };
            slot.device.decode(&slot.inputs, &mut out);
        }
        let mut refused = 0;
        for (target, value) in commands {
            let (_, _, slot, local) = &self.targets[*target];
            if self.slots[*slot].device.apply(*local, *value).is_err() {
                refused += 1;
            }
        }
        for slot in &mut self.slots {
            slot.device.encode(&mut slot.outputs);
        }
        refused
    }

    pub fn target(&self, name: &str) -> Option<usize> {
        self.targets.iter().position(|(known, ..)| known == name)
    }

    pub fn kind(&self, target: usize) -> &'static str {
        self.targets[target].1
    }

    pub fn reading(&self, target: usize) -> Reading {
        self.readings[target]
    }

    pub fn period(&self) -> u64 {
        self.period
    }
}
