//! CANopen over EtherCAT: how a device's objects are written as bytes, and how a driver reads,
//! writes and lists them during the start.
//!
//! A simulated device takes only [`Number`], [`Mapped`] and [`Place`] from here. A mistake it
//! shares with its driver shows in no test, so what it holds, refuses and lays out by its
//! mapping is written a second time, in `coe_sim`.

use crate::device::Startup;
use std::fmt::Debug;

/// The RxPDOs (master to device) assigned to the output sync manager.
pub const OUTPUT_ASSIGNMENT: u16 = 0x1C12;
/// The TxPDOs (device to master) assigned to the input sync manager.
pub const INPUT_ASSIGNMENT: u16 = 0x1C13;

/// A number as an object holds it: little-endian, as wide as its type.
pub trait Number: Copy + Debug {
    fn bytes(self) -> Vec<u8>;
    /// `None` for bytes of another width.
    fn from_bytes(bytes: &[u8]) -> Option<Self>;
}

macro_rules! number {
    ($($type:ty),*) => {$(
        impl Number for $type {
            fn bytes(self) -> Vec<u8> {
                self.to_le_bytes().to_vec()
            }

            fn from_bytes(bytes: &[u8]) -> Option<Self> {
                Some(<$type>::from_le_bytes(bytes.try_into().ok()?))
            }
        }
    )*};
}

number!(u8, i8, u16, i16, u32, i32);

/// An entry of a PDO's mapping: the object it carries, and the bits it takes of the process
/// data. Index 0 is padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mapped {
    pub index: u16,
    pub sub: u8,
    pub bits: u8,
}

impl From<u32> for Mapped {
    fn from(raw: u32) -> Mapped {
        Mapped { index: (raw >> 16) as u16, sub: (raw >> 8) as u8, bits: raw as u8 }
    }
}

impl From<Mapped> for u32 {
    fn from(entry: Mapped) -> u32 {
        u32::from(entry.index) << 16 | u32::from(entry.sub) << 8 | u32::from(entry.bits)
    }
}

/// Where a number sits in process data, in bits from the start of the image, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    pub bit_offset: usize,
    pub bits: usize,
}

impl Place {
    /// The number there. Of one wider than 64 bits the low 64.
    pub fn get(self, image: &[u8]) -> u64 {
        (0..self.bits.min(64)).fold(0, |value, bit| {
            let at = self.bit_offset + bit;
            value | u64::from(image[at / 8] >> (at % 8) & 1) << bit
        })
    }

    /// Puts the number there and leaves every other bit as it was. Bits from the 64th on are 0.
    pub fn put(self, image: &mut [u8], value: u64) {
        for bit in 0..self.bits {
            let at = self.bit_offset + bit;
            let mask = 1 << (at % 8);
            match bit < 64 && value >> bit & 1 != 0 {
                true => image[at / 8] |= mask,
                false => image[at / 8] &= !mask,
            }
        }
    }
}

pub fn read_bytes(bus: &mut dyn Startup, index: u16, sub: u8) -> Result<Vec<u8>, String> {
    bus.sdo_read(index, sub).map_err(|error| format!("reading {index:#06X}:{sub:02X}: {error}"))
}

pub fn read<T: Number>(bus: &mut dyn Startup, index: u16, sub: u8) -> Result<T, String> {
    let bytes = read_bytes(bus, index, sub)?;
    T::from_bytes(&bytes).ok_or_else(|| {
        let belong = size_of::<T>();
        format!("reading {index:#06X}:{sub:02X}: {} bytes where {belong} belong", bytes.len())
    })
}

pub fn write_bytes(bus: &mut dyn Startup, index: u16, sub: u8, bytes: &[u8]) -> Result<(), String> {
    bus.sdo_write(index, sub, bytes).map_err(|error| format!("writing {index:#06X}:{sub:02X} = {bytes:02X?}: {error}"))
}

pub fn write<T: Number>(bus: &mut dyn Startup, index: u16, sub: u8, value: T) -> Result<(), String> {
    write_bytes(bus, index, sub, &value.bytes())
}

/// The list an object holds: its length in subindex 0, its entries from subindex 1 on.
pub fn read_list<T: Number>(bus: &mut dyn Startup, index: u16) -> Result<Vec<T>, String> {
    (1..=read::<u8>(bus, index, 0)?).map(|sub| read(bus, index, sub)).collect()
}

/// Writes such a list: a PDO's mapping, or the PDOs assigned to a sync manager. Its length is 0
/// while its entries change, because a device takes them only then.
pub fn write_list<T: Number>(bus: &mut dyn Startup, index: u16, entries: &[T]) -> Result<(), String> {
    write(bus, index, 0, 0u8)?;
    for (sub, entry) in (1..).zip(entries) {
        write(bus, index, sub, *entry)?;
    }
    write(bus, index, 0, entries.len() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_number_put_in_process_data_is_read_back_and_leaves_every_other_bit(
            image in prop::collection::vec(any::<u8>(), 12),
            bit_offset in 0usize..32,
            bits in 0usize..=64,
            value: u64,
        ) {
            let place = Place { bit_offset, bits };
            let mut written = image.clone();
            place.put(&mut written, value);
            let held = if bits < 64 { value & ((1 << bits) - 1) } else { value };
            prop_assert_eq!(place.get(&written), held);
            place.put(&mut written, place.get(&image));
            prop_assert_eq!(written, image);
        }

        #[test]
        fn a_mapping_entry_is_its_index_subindex_and_width_from_the_highest_byte_on(index: u16, sub: u8, bits: u8) {
            let [high, low] = index.to_be_bytes();
            let raw = u32::from_be_bytes([high, low, sub, bits]);
            prop_assert_eq!(Mapped::from(raw), Mapped { index, sub, bits });
            prop_assert_eq!(u32::from(Mapped { index, sub, bits }), raw);
        }
    }
}
