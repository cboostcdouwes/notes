//! Fake devices on a fake ring, shared by both drafts' tests. They stand for simulated devices and call no driver code.
#![allow(dead_code)]
use seam_draft::core_seam::*;
use seam_draft::devices::{dual_axis, io_link, safety_plc, single_axis, terminal};
use std::collections::BTreeMap;

/// One fake device: an object dictionary, the writes it saw, and what it does in an exchange.
pub struct Fake {
    pub identity: Identity,
    pub objects: BTreeMap<(u16, u8), Vec<u8>>,
    pub refuses: Vec<(u16, u8)>,
    pub writes: Vec<(u16, u8)>,
    pub registers: Vec<u16>,
    pub image: Image,
    pub exchange: fn(&mut Fake, &[u8], &mut [u8]),
    pub position: i32,
    pub plugged: bool,
}

impl Fake {
    pub fn new(identity: Identity, image: Image, exchange: fn(&mut Fake, &[u8], &mut [u8])) -> Fake {
        Fake { identity, objects: BTreeMap::new(), refuses: Vec::new(), writes: Vec::new(), registers: Vec::new(), image, exchange, position: 0, plugged: true }
    }
    pub fn object(mut self, index: u16, sub: u8, data: &[u8]) -> Fake {
        self.objects.insert((index, sub), data.to_vec());
        self
    }
}

impl Startup for Fake {
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, String> {
        self.objects.get(&(index, sub)).cloned().ok_or_else(|| format!("object {index:#06x}:{sub} does not exist"))
    }
    fn sdo_write(&mut self, index: u16, sub: u8, _data: &[u8]) -> Result<(), String> {
        if self.refuses.contains(&(index, sub)) {
            return Err(format!("object {index:#06x}:{sub} refused"));
        }
        self.writes.push((index, sub));
        Ok(())
    }
    fn register_write(&mut self, address: u16, _data: &[u8]) -> Result<(), String> {
        self.registers.push(address);
        Ok(())
    }
}

pub struct FakeRing(pub Vec<Fake>);

impl Ring for FakeRing {
    fn identity(&mut self, position: u16) -> Option<Identity> {
        self.0.get(usize::from(position)).map(|fake| fake.identity)
    }
    fn startup(&mut self, position: u16) -> &mut dyn Startup {
        &mut self.0[usize::from(position)]
    }
    fn image(&mut self, position: u16) -> Image {
        self.0[usize::from(position)].image
    }
    fn exchange(&mut self, position: u16, outputs: &[u8], inputs: &mut [u8]) {
        let fake = &mut self.0[usize::from(position)];
        (fake.exchange)(fake, outputs, inputs);
    }
}

fn nothing(_: &mut Fake, _: &[u8], _: &mut [u8]) {}

/// A drive that reaches a commanded position one unit of velocity per period.
fn drive(fake: &mut Fake, outputs: &[u8], inputs: &mut [u8]) {
    let control = u16::from_le_bytes([outputs[0], outputs[1]]);
    let goal = i32::from_le_bytes(outputs[2..6].try_into().unwrap());
    let velocity = u32::from_le_bytes(outputs[6..10].try_into().unwrap()) as i32;
    let mut status = 0u16;
    if control & 0x000f == 0x000f {
        status |= 0x0004;
    }
    if control == 0x001f {
        fake.position += (goal - fake.position).clamp(-velocity, velocity);
    }
    if fake.position == goal {
        status |= 0x0400;
    }
    inputs[0..2].copy_from_slice(&status.to_le_bytes());
    inputs[2..6].copy_from_slice(&fake.position.to_le_bytes());
}

/// Two axes: each jumps to its goal when enabled.
fn two_axes(_: &mut Fake, outputs: &[u8], inputs: &mut [u8]) {
    for (out, input) in outputs.chunks_exact(6).zip(inputs.chunks_exact_mut(6)) {
        input[0..2].copy_from_slice(&0x0400u16.to_le_bytes());
        if out[0] & 1 != 0 {
            input[2..6].copy_from_slice(&out[2..6]);
        }
    }
}

fn plc(_: &mut Fake, _: &[u8], inputs: &mut [u8]) {
    inputs.copy_from_slice(&[0b0000_0010, 0x00, 7, 1, 3, 0]);
}

fn master(fake: &mut Fake, _: &[u8], inputs: &mut [u8]) {
    inputs[0] = u8::from(fake.plugged);
    inputs[2] = 1;
    inputs[4..8].copy_from_slice(&1234u32.to_be_bytes());
    inputs[8..12].copy_from_slice(&88u32.to_be_bytes());
}

pub fn ring() -> FakeRing {
    FakeRing(vec![
        Fake::new(terminal::PROFILES[2].identity, Image { inputs: 0, outputs: 4 }, nothing),
        Fake::new(single_axis::IDENTITY, Image { inputs: 8, outputs: 10 }, drive),
        Fake::new(dual_axis::IDENTITY, Image { inputs: 12, outputs: 12 }, two_axes).object(0x3000, 0, &[2]),
        Fake::new(safety_plc::IDENTITY, Image { inputs: 6, outputs: 0 }, plc).object(0xf688, 0, &[16]).object(0xf100, 0, &[2]),
        Fake::new(io_link::IDENTITY, Image { inputs: 12, outputs: 0 }, master),
    ])
}

