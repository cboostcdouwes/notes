//! A simulated device's objects: what they hold, the process data its mappings lay out, and what
//! a device refuses by the standard (ETG.1000.6).
//!
//! What a device's manual says, or a measurement showed, comes before the standard: the device
//! gives each write its [`OwnRule`], which is asked first.

use crate::bus::Identity;
use crate::bus::sim::{ABORT_NO_OBJECT, ABORT_READ_ONLY};
use crate::coe::{Mapped, Number, Place};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The PDOs a device receives, and those it sends.
pub const OUTPUT_ASSIGNMENT: u16 = 0x1C12;
pub const INPUT_ASSIGNMENT: u16 = 0x1C13;

/// Subindex cannot be written, SI0 must be 0 for write access.
pub const ABORT_COUNT_NOT_ZERO: u32 = 0x0601_0003;
/// The object cannot be mapped to the PDO.
pub const ABORT_NOT_MAPPABLE: u32 = 0x0604_0041;
/// The number and length of the mapped objects exceed the PDO length.
pub const ABORT_PDO_LENGTH: u32 = 0x0604_0042;
/// Data type does not match, length of service parameter does not match.
pub const ABORT_LENGTH: u32 = 0x0607_0010;
/// Subindex does not exist.
pub const ABORT_NO_SUBINDEX: u32 = 0x0609_0011;
/// Value range of parameter exceeded.
pub const ABORT_RANGE: u32 = 0x0609_0030;
/// Data cannot be transferred in the present device state.
pub const ABORT_DEVICE_STATE: u32 = 0x0800_0022;

/// What a device itself says of a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnRule {
    /// It takes the write, whatever the standard says.
    Accept,
    /// It refuses the write with this abort code.
    Refuse(u32),
    AsTheStandardSays,
}

/// One PDO of a process image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignedPdo {
    pub index: u16,
    /// Every entry of its mapping, padding included, with its place in the image.
    pub entries: Vec<(Mapped, Place)>,
}

impl AssignedPdo {
    /// The bytes of a PDO that starts and ends at whole ones.
    pub fn bytes(&self) -> Range<usize> {
        let (first, end) = (self.entries.first(), self.entries.last());
        let start = first.map_or(0, |(_, place)| place.bit_offset);
        start / 8..end.map_or(0, |(_, place)| place.bit_offset + place.bits) / 8
    }
}

/// The process images, fixed when the device enters SAFE-OP.
#[derive(Debug, Default)]
struct Images {
    inputs: Vec<AssignedPdo>,
    outputs: Vec<AssignedPdo>,
}

/// The entries a list takes, by their value: a [`Mapped`] as it is written, or a PDO's index.
type Takes = Box<dyn Fn(u32) -> bool + Send>;

#[derive(Default)]
pub struct Objects {
    values: BTreeMap<(u16, u8), Vec<u8>>,
    read_only: BTreeSet<u16>,
    /// The mappings and the assignments.
    lists: BTreeMap<u16, Takes>,
    /// Writes a test makes the device refuse, with the abort code.
    refused: BTreeMap<(u16, u8), u32>,
    /// Writes a test makes the device accept without keeping them.
    forgotten: BTreeSet<(u16, u8)>,
    images: Images,
    /// From SAFE-OP on a device takes no other mapping.
    after_pre_op: bool,
}

impl Objects {
    /// The objects a device identifies itself with.
    pub fn of(identity: &Identity) -> Objects {
        let mut objects = Objects::default();
        objects.values.insert((0x1008, 0), identity.name.clone().into_bytes());
        for (sub, number) in (1..).zip([identity.vendor, identity.product, identity.revision]) {
            objects.set(0x1018, sub, number);
        }
        objects.read_only(0x1008);
        objects.read_only(0x1018);
        objects
    }

    /// Gives an object this value and this width, from inside the device: nothing is refused.
    pub fn set<T: Number>(&mut self, index: u16, sub: u8, value: T) {
        self.set_bytes(index, sub, &value.bytes());
    }

    pub fn set_bytes(&mut self, index: u16, sub: u8, bytes: &[u8]) {
        let held = self.values.entry((index, sub)).or_default();
        held.clear();
        held.extend_from_slice(bytes);
    }

    /// Makes the device refuse every write to an object.
    pub fn read_only(&mut self, index: u16) {
        self.read_only.insert(index);
    }

    /// Gives the device a list of `length` entries of which it counts the `counted` first, and
    /// says which others it takes.
    pub fn list<T: Number + Default>(
        &mut self,
        index: u16,
        length: u8,
        counted: &[T],
        takes: impl Fn(u32) -> bool + Send + 'static,
    ) {
        self.set(index, 0, counted.len() as u8);
        for sub in 1..=length {
            self.set(index, sub, counted.get(usize::from(sub) - 1).copied().unwrap_or_default());
        }
        self.lists.insert(index, Box::new(takes));
    }

    pub fn refuse_write(&mut self, index: u16, sub: u8, abort: u32) {
        self.refused.insert((index, sub), abort);
    }

    pub fn forget(&mut self, index: u16, sub: u8) {
        self.forgotten.insert((index, sub));
    }

    /// Every object holds what it does in `at_power_on`. What a test asked for stays.
    pub fn lose_supply(&mut self, at_power_on: Objects) {
        self.values = at_power_on.values;
        self.enter_pre_op();
    }

    pub fn read(&self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.held(index, sub).cloned()
    }

    fn held(&self, index: u16, sub: u8) -> Result<&Vec<u8>, u32> {
        let has_object = || self.values.range((index, 0)..=(index, u8::MAX)).next().is_some();
        self.values.get(&(index, sub)).ok_or_else(|| if has_object() { ABORT_NO_SUBINDEX } else { ABORT_NO_OBJECT })
    }

    /// What an object of up to 32 bits holds. Panics where the device does not have it.
    pub fn number(&self, index: u16, sub: u8) -> u32 {
        number(&self.values[&(index, sub)])
    }

    pub fn write(&mut self, index: u16, sub: u8, data: &[u8], own: OwnRule) -> Result<(), u32> {
        if let Some(abort) = self.refused.get(&(index, sub)) {
            return Err(*abort);
        }
        match own {
            OwnRule::Accept => {}
            OwnRule::Refuse(abort) => return Err(abort),
            OwnRule::AsTheStandardSays => self.check(index, sub, data)?,
        }
        if !self.forgotten.contains(&(index, sub)) {
            self.set_bytes(index, sub, data);
        }
        Ok(())
    }

    fn check(&self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        let held = self.held(index, sub);
        if held == Err(ABORT_NO_OBJECT) {
            return Err(ABORT_NO_OBJECT);
        }
        if self.read_only.contains(&index) {
            return Err(ABORT_READ_ONLY);
        }
        let list = self.lists.get(&index);
        if list.is_some() && self.after_pre_op {
            return Err(ABORT_DEVICE_STATE);
        }
        let held = held?;
        if list.is_some() && sub != 0 && self.number(index, 0) != 0 {
            return Err(ABORT_COUNT_NOT_ZERO);
        }
        if held.len() != data.len() {
            return Err(ABORT_LENGTH);
        }
        match list {
            Some(_) if sub == 0 && data[0] > self.length(index) => Err(ABORT_PDO_LENGTH),
            Some(takes) if sub != 0 && !takes(number(data)) => match index {
                OUTPUT_ASSIGNMENT | INPUT_ASSIGNMENT => Err(ABORT_RANGE),
                _ => Err(ABORT_NOT_MAPPABLE),
            },
            _ => Ok(()),
        }
    }

    /// How many entries a list has, counted or not.
    fn length(&self, index: u16) -> u8 {
        let last = self.values.range((index, 0)..=(index, u8::MAX)).next_back();
        last.map_or(0, |((_, sub), _)| *sub)
    }

    /// The entries a list counts, `None` where it counts more than it has.
    fn counted(&self, index: u16) -> Option<Vec<u32>> {
        let count = number(self.values.get(&(index, 0))?) as u8;
        (1..=count).map(|sub| self.values.get(&(index, sub)).map(|entry| number(entry))).collect()
    }

    /// The process image under the present mapping: the PDOs in the order they are assigned,
    /// their entries end to end. `None` for an assignment that names what the device does not have.
    pub fn image(&self, assignment: u16) -> Option<Vec<AssignedPdo>> {
        let mut bit_offset = 0;
        let mut placed = |raw: u32| {
            let entry = Mapped::from(raw);
            let place = Place { bit_offset, bits: entry.bits.into() };
            bit_offset += place.bits;
            (entry, place)
        };
        let pdos = self.counted(assignment)?.into_iter().map(|pdo| {
            let entries = self.counted(pdo as u16)?.into_iter().map(&mut placed).collect();
            Some(AssignedPdo { index: pdo as u16, entries })
        });
        pdos.collect()
    }

    /// The bytes of the process images `(inputs, outputs)` under the present mapping.
    pub fn image_sizes(&self) -> (usize, usize) {
        let bytes = |assignment| {
            let pdos = self.image(assignment).unwrap_or_default();
            let entries = pdos.iter().flat_map(|pdo| &pdo.entries);
            entries.map(|(_, place)| place.bits).sum::<usize>().div_ceil(8)
        };
        (bytes(INPUT_ASSIGNMENT), bytes(OUTPUT_ASSIGNMENT))
    }

    pub fn enter_pre_op(&mut self) {
        self.after_pre_op = false;
    }

    /// Fixes the process images.
    pub fn enter_safe_op(&mut self) -> Result<(), String> {
        let (outputs, inputs) = (self.image(OUTPUT_ASSIGNMENT), self.image(INPUT_ASSIGNMENT));
        self.images = Images {
            outputs: outputs.ok_or("invalid output configuration (AL status code 0x001D)")?,
            inputs: inputs.ok_or("invalid input configuration (AL status code 0x001E)")?,
        };
        self.after_pre_op = true;
        Ok(())
    }

    pub fn inputs(&self) -> &[AssignedPdo] {
        &self.images.inputs
    }

    pub fn outputs(&self) -> &[AssignedPdo] {
        &self.images.outputs
    }

    /// Gives every mapped object the device has its value from the output image. Nothing is
    /// refused.
    pub fn take_outputs(&mut self, image: &[u8]) {
        for (entry, place) in self.images.outputs.iter().flat_map(|pdo| &pdo.entries) {
            if let Some(held) = self.values.get_mut(&(entry.index, entry.sub)) {
                held.copy_from_slice(&place.get(image).to_le_bytes()[..place.bits / 8]);
            }
        }
    }

    /// Fills the input image with the value of every object mapped there. Padding is 0.
    pub fn give_inputs(&self, image: &mut [u8], value: impl Fn(Mapped) -> u64) {
        image.fill(0);
        let entries = self.inputs().iter().flat_map(|pdo| &pdo.entries);
        for (entry, place) in entries.filter(|(entry, _)| entry.index != 0) {
            place.put(image, value(*entry));
        }
    }
}

/// The number in the low 32 bits of an object.
pub fn number(bytes: &[u8]) -> u32 {
    let mut word = [0; 4];
    let low = bytes.len().min(4);
    word[..low].copy_from_slice(&bytes[..low]);
    u32::from_le_bytes(word)
}

#[cfg(test)]
mod tests {
    use super::*;
    use OwnRule::{Accept, AsTheStandardSays, Refuse};

    const STORED: u16 = 0x2000;
    const FIXED: u16 = 0x2001;
    const PDO: u16 = 0x1A00;
    const ENTRY: u32 = 0x6000_0110;

    fn device() -> Objects {
        let mut objects = Objects::default();
        objects.set(STORED, 1, 5u16);
        objects.set(FIXED, 0, 5u16);
        objects.read_only(FIXED);
        objects.list::<u32>(PDO, 2, &[], |entry| entry == ENTRY);
        objects.list(INPUT_ASSIGNMENT, 1, &[PDO], |pdo| pdo == u32::from(PDO));
        objects.list::<u16>(OUTPUT_ASSIGNMENT, 1, &[], |_| false);
        objects
    }

    /// Per write what the standard answers, with what was written before it.
    #[test]
    fn a_write_is_refused_with_the_standards_code_for_the_reason() {
        let one = &1u8.bytes()[..];
        let entry = &ENTRY.bytes()[..];
        let mapped: &[(u16, u8, &[u8])] = &[(PDO, 1, entry), (PDO, 0, one)];
        let cases: [(&[_], (u16, u8, &[u8]), Result<(), u32>); 13] = [
            (&[], (STORED, 1, &[1, 0]), Ok(())),
            (&[], (0x2002, 0, &[1, 0]), Err(ABORT_NO_OBJECT)),
            (&[], (STORED, 2, &[1, 0]), Err(ABORT_NO_SUBINDEX)),
            (&[], (STORED, 1, one), Err(ABORT_LENGTH)),
            (&[], (FIXED, 0, &[1, 0]), Err(ABORT_READ_ONLY)),
            (&[], (PDO, 1, entry), Ok(())),
            (&[], (PDO, 1, &[1, 0, 0, 0]), Err(ABORT_NOT_MAPPABLE)),
            (&[], (PDO, 3, entry), Err(ABORT_NO_SUBINDEX)),
            (&[], (PDO, 0, &[3]), Err(ABORT_PDO_LENGTH)),
            (mapped, (PDO, 1, entry), Err(ABORT_COUNT_NOT_ZERO)),
            (&[], (INPUT_ASSIGNMENT, 1, &PDO.bytes()), Err(ABORT_COUNT_NOT_ZERO)),
            (&[(INPUT_ASSIGNMENT, 0, &[0])], (INPUT_ASSIGNMENT, 1, &PDO.bytes()), Ok(())),
            (&[(INPUT_ASSIGNMENT, 0, &[0])], (INPUT_ASSIGNMENT, 1, &[0, 0]), Err(ABORT_RANGE)),
        ];
        for (before, (index, sub, data), answer) in cases {
            let mut objects = device();
            for (index, sub, data) in before {
                objects.write(*index, *sub, data, AsTheStandardSays).unwrap();
            }
            let held = objects.read(index, sub);
            assert_eq!(objects.write(index, sub, data, AsTheStandardSays), answer, "{index:#06X}:{sub} = {data:?}");
            let holds = if answer.is_ok() { Ok(data.to_vec()) } else { held };
            assert_eq!(objects.read(index, sub), holds, "{index:#06X}:{sub} = {data:?}");
        }
    }

    #[test]
    fn a_devices_own_rule_comes_before_the_standard() {
        let mut objects = device();
        assert_eq!(objects.write(FIXED, 0, &[1, 0], Accept), Ok(()));
        assert_eq!(objects.number(FIXED, 0), 1);
        // Where the standard has another code, and where it accepts.
        for index in [0x2002, STORED] {
            assert_eq!(objects.write(index, 1, &[1, 0], Refuse(ABORT_RANGE)), Err(ABORT_RANGE));
        }
        assert_eq!(objects.number(STORED, 1), 5);
    }

    #[test]
    fn a_mapping_is_fixed_from_safe_op_until_the_next_pre_op() {
        let mut objects = device();
        let empties = |objects: &mut Objects| objects.write(PDO, 0, &[0], AsTheStandardSays);
        objects.enter_safe_op().unwrap();
        assert_eq!(empties(&mut objects), Err(ABORT_DEVICE_STATE));
        assert_eq!(objects.write(STORED, 1, &[1, 0], AsTheStandardSays), Ok(()));
        objects.enter_pre_op();
        assert_eq!(empties(&mut objects), Ok(()));
    }

    #[test]
    fn the_image_has_the_entries_of_the_assigned_pdos_end_to_end() {
        let mut objects = Objects::default();
        // An object, then padding.
        objects.list(0x1A01, 2, &[0x6001_0108_u32, 0x0000_0004], |_| true);
        objects.list(PDO, 1, &[ENTRY], |_| true);
        objects.list(INPUT_ASSIGNMENT, 2, &[0x1A01u16, PDO], |_| true);
        objects.list::<u16>(OUTPUT_ASSIGNMENT, 1, &[], |_| true);
        assert_eq!(objects.image_sizes(), (4, 0));
        objects.enter_safe_op().unwrap();
        let mut image = [0xFF; 4];
        objects.give_inputs(&mut image, |entry| if entry.index == 0x6001 { 0xAB } else { 0x1234 });
        assert_eq!(image, [0xAB, 0x40, 0x23, 0x01]);
    }

    #[test]
    fn the_output_image_gives_the_mapped_objects_their_values() {
        let mut objects = device();
        objects.set(0x7000, 1, 0u32);
        // The object after padding of a byte.
        objects.list(0x1600, 2, &[0x0000_0008, 0x7000_0120_u32], |_| true);
        objects.list(OUTPUT_ASSIGNMENT, 1, &[0x1600u16], |_| true);
        objects.enter_safe_op().unwrap();
        objects.take_outputs(&[0xFF, 1, 2, 3, 4]);
        assert_eq!(objects.read(0x7000, 1), Ok(vec![1, 2, 3, 4]));
        assert_eq!(objects.number(STORED, 1), 5);
    }

    #[test]
    fn an_assignment_of_what_the_device_does_not_have_keeps_it_out_of_safe_op() {
        let mut objects = device();
        objects.set(INPUT_ASSIGNMENT, 0, 2u8);
        assert!(objects.enter_safe_op().is_err());
        assert_eq!(objects.image_sizes(), (0, 0));
    }
}
