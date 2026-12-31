//! Process data as its mapping states it. The entries a drive is given, as `(object, bits)` in
//! mapping order, are the only statement of the layout: they are written to the mapping objects,
//! give the image its size, and say where each value is.

use crate::axis::{Reported, Sent};
use ethercat_realtime::Startup;
use ethercat_realtime::coe::{self, INPUT_ASSIGNMENT, Mapped, OUTPUT_ASSIGNMENT};
use tracing::Level;

/// An object at the first axis's index, and its width in bits.
pub(crate) type Entry = (u16, u8);

/// Axis n's objects lie at n times this from the first axis's (ETG.6010), its PDOs likewise.
pub(crate) const AXIS_OBJECTS: u16 = 0x800;
const AXIS_PDO: u16 = 0x10;

/// One axis's process data: what is received by the drive, and what it reports.
#[derive(Debug, Clone)]
pub(crate) struct ProcessData {
    pub received: Vec<Entry>,
    pub reported: Vec<Entry>,
}

fn bytes(entries: &[Entry]) -> usize {
    entries.iter().map(|(_, bits)| usize::from(bits / 8)).sum()
}

impl ProcessData {
    /// The bytes of one axis `(inputs, outputs)`.
    pub fn image(&self) -> (usize, usize) {
        (bytes(&self.reported), bytes(&self.received))
    }

    pub fn pack(&self, sent: &Sent, mut image: &mut [u8]) {
        for (object, bits) in &self.received {
            let value = match object {
                0x6040 => sent.controlword.into(),
                0x6060 => sent.mode as u32,
                0x607A => sent.to.position as u32,
                0x6081 => sent.to.speed,
                0x6083 | 0x6084 => sent.to.acceleration,
                0x60FF => sent.speed as u32,
                0x6071 => sent.torque as u32,
                other => unreachable!("no axis sends {other:#06x}"),
            };
            let (at, rest) = image.split_at_mut(usize::from(bits / 8));
            at.copy_from_slice(&value.to_le_bytes()[..at.len()]);
            image = rest;
        }
    }

    pub fn unpack(&self, mut image: &[u8]) -> Reported {
        let mut reported = Reported::default();
        for (object, bits) in &self.reported {
            let (at, rest) = image.split_at(usize::from(bits / 8));
            let mut word = [0; 4];
            word[..at.len()].copy_from_slice(at);
            let value = u32::from_le_bytes(word);
            match object {
                0x6041 => reported.statusword = value as u16,
                0x6061 => reported.mode = value as i8,
                0x6064 => reported.position = value as i32,
                0x606C => reported.speed = value as i32,
                0x6077 => reported.torque = Some(value as i16),
                0x603F => reported.error_code = value as u16,
                // Bit 31: the safe-torque-off input is not made (iX7NH). The statusword is no
                // substitute: with the input open the fault bit stays clear.
                0x60FD => reported.safe_torque_off = Some(value & 1 << 31 != 0),
                other => unreachable!("no axis reads {other:#06x}"),
            }
            image = rest;
        }
        reported
    }

    /// Maps and assigns the process data of `axes` axes, in PRE-OP. The last `optional` reported
    /// entries are left out where the drive refuses them.
    pub fn map(&mut self, bus: &mut dyn Startup, axes: usize, optional: usize) -> Result<(), String> {
        let needed = self.reported.len() - optional;
        let axes = 0..axes as u16;
        let pdo = |first: u16, axis: u16| first + axis * AXIS_PDO;
        for axis in axes.clone() {
            coe::write_list(bus, pdo(0x1600, axis), &mapping(&self.received, axis))?;
            let taken = map_what_it_takes(bus, pdo(0x1A00, axis), &mapping(&self.reported, axis), needed)?;
            self.reported.truncate(taken);
        }
        for (assignment, first) in [(OUTPUT_ASSIGNMENT, 0x1600), (INPUT_ASSIGNMENT, 0x1A00)] {
            let assigned: Vec<u16> = axes.clone().map(|axis| pdo(first, axis)).collect();
            coe::write_list(bus, assignment, &assigned)?;
        }
        Ok(())
    }
}

/// The entries as the mapping of an axis's PDO holds them.
fn mapping(entries: &[Entry], axis: u16) -> Vec<u32> {
    let mapped = |(object, bits): &Entry| Mapped { index: object + axis * AXIS_OBJECTS, sub: 0, bits: *bits }.into();
    entries.iter().map(mapped).collect()
}

/// Writes a PDO's mapping as [`coe::write_list`] does, but goes without the entries from `needed`
/// on that the drive refuses. How many it took.
fn map_what_it_takes(bus: &mut dyn Startup, pdo: u16, mapping: &[u32], needed: usize) -> Result<usize, String> {
    coe::write(bus, pdo, 0, 0u8)?;
    let mut taken = 0;
    for entry in mapping {
        match coe::write(bus, pdo, taken as u8 + 1, *entry) {
            Ok(()) => taken += 1,
            Err(error) if taken >= needed => {
                let object = Mapped::from(*entry).index;
                bus.log(
                    Level::WARN,
                    format_args!("{error}; the drive runs without what it reports in {object:#06X} and after it"),
                );
                break;
            }
            Err(error) => return Err(error),
        }
    }
    loop {
        match coe::write(bus, pdo, 0, taken as u8) {
            Ok(()) => return Ok(taken),
            Err(error) if taken > needed => {
                bus.log(Level::WARN, format_args!("{error}; mapping one entry fewer"));
                let _ = coe::write(bus, pdo, taken as u8, 0u32);
                taken -= 1;
            }
            Err(error) => return Err(error),
        }
    }
}
