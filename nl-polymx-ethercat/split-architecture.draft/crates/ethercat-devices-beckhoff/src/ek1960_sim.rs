//! A simulated EK1960, written from the controller's manual and the mapping its start-up log
//! listed on the rig, not from the driver: the PDO assignment (0x1C12, 0x1C13) and mapping
//! objects the safety project leaves, the process images laid out by them bit by bit, the
//! logic's standard outputs and the function blocks' info data set by the test, and the
//! standard inputs the logic receives readable by the test.
//!
//! Assumed, not read from the manual: every object refuses a write with "read only" (the
//! manual only says a change can put the controller in a permanent Fail-Stop); the product
//! code is not documented and reads 0; an entry wider than 64 bits carries zeros; the sync
//! manager's image is every assigned PDO's bits, padding included, rounded up to whole bytes.

use crate::ek1960::{
    BUS_NAME, Ek1960Config, Ek1960Factory, RX_PDO_ASSIGNMENT, STANDARD_INPUTS, STANDARD_OUTPUTS,
    TX_PDO_ASSIGNMENT,
};
use ethercat_realtime::{ABORT_NO_OBJECT, ABORT_READ_ONLY, Identity, SimDevice, SimulatedFamily};
use std::time::Duration;

/// Subindex does not exist (ETG.1000.6).
const ABORT_NO_SUBINDEX: u32 = 0x0609_0011;
const BECKHOFF: u32 = 0x0000_0002;
/// Function block info data: the 8-bit state and 16-bit diagnosis objects, one subindex per
/// block, as the rig's safety project maps them.
const BLOCK_STATE: u16 = 0xF188;
const BLOCK_DIAG: u16 = 0xF18C;

/// One assigned PDO: its index and raw mapping entries, `index << 16 | subindex << 8 | bits`.
type Pdo = (u16, Vec<u32>);

pub struct SimEk1960 {
    /// TxPDOs (device to master), in assignment order.
    tx: Vec<Pdo>,
    /// RxPDOs (master to device), in assignment order.
    rx: Vec<Pdo>,
    /// What the logic puts in each input entry: index, subindex, value.
    values: Vec<(u16, u8, u64)>,
    /// The output image of the last exchange.
    received: Vec<u8>,
    sdo_reads: u64,
}

impl Default for SimEk1960 {
    fn default() -> Self {
        Self::new()
    }
}

impl SimEk1960 {
    /// The rig's safety project v5, as the controller's start-up log listed it on 2026-12-09:
    /// 40 bits of standard outputs (0xF688), seven blocks' state and diagnosis at subindexes
    /// 0F-15, two device status bytes; 8 bits of standard inputs (0xF788), then 16 of padding.
    pub fn new() -> SimEk1960 {
        let blocks: Vec<u32> = (0x0F..=0x15)
            .flat_map(|fb: u32| [0xF188_0008 | fb << 8, 0xF18C_0010 | fb << 8])
            .collect();
        let mut sim = SimEk1960 {
            tx: Vec::new(),
            rx: Vec::new(),
            values: Vec::new(),
            received: Vec::new(),
            sdo_reads: 0,
        };
        sim.set_mapping(
            &[
                (0x1BF0, &[0xF688_0028]),
                (0x1BF1, &blocks),
                (0x1BFF, &[0xF100_0108, 0xF100_0208]),
            ],
            &[(0x17F0, &[0xF788_0008]), (0x17FF, &[0x0000_0010])],
        );
        sim
    }

    /// Loads another safety project's mapping. Before the ring is brought up only.
    pub fn set_mapping(&mut self, tx: &[(u16, &[u32])], rx: &[(u16, &[u32])]) {
        let own = |pdos: &[(u16, &[u32])]| -> Vec<Pdo> {
            pdos.iter().map(|(index, entries)| (*index, entries.to_vec())).collect()
        };
        self.tx = own(tx);
        self.rx = own(rx);
        self.received = vec![0; bytes(&self.rx)];
    }

    /// What the logic reports in input entry `index:subindex` from the next exchange on.
    pub fn set_entry(&mut self, index: u16, subindex: u8, value: u64) {
        match self
            .values
            .iter_mut()
            .find(|(i, s, _)| (*i, *s) == (index, subindex))
        {
            Some(slot) => slot.2 = value,
            None => self.values.push((index, subindex, value)),
        }
    }

    fn entry(&self, index: u16, subindex: u8) -> u64 {
        self.values
            .iter()
            .find(|(i, s, _)| (*i, *s) == (index, subindex))
            .map_or(0, |(_, _, value)| *value)
    }

    /// One of the logic's standard outputs, the server's input `channel`.
    pub fn set_input(&mut self, channel: u8, level: bool) {
        let mut word = self.entry(STANDARD_INPUTS, 0);
        if level {
            word |= 1 << channel;
        } else {
            word &= !(1 << channel);
        }
        self.set_entry(STANDARD_INPUTS, 0, word);
    }

    /// The info data of the block at `subindex`.
    pub fn set_block(&mut self, subindex: u8, state: u8, diag: u16) {
        self.set_entry(BLOCK_STATE, subindex, u64::from(state));
        self.set_entry(BLOCK_DIAG, subindex, u64::from(diag));
    }

    /// The logic's standard input `channel` as the last exchange delivered it.
    pub fn output(&self, channel: u8) -> bool {
        let mut offset = 0;
        for raw in self.rx.iter().flat_map(|(_, entries)| entries) {
            if (raw >> 16) as u16 == STANDARD_OUTPUTS {
                let at = offset + usize::from(channel);
                return self.received[at / 8] & (1 << (at % 8)) != 0;
            }
            offset += (raw & 0xFF) as usize;
        }
        panic!("the safety project maps no standard inputs");
    }

    /// SDO reads so far.
    pub fn sdo_reads(&self) -> u64 {
        self.sdo_reads
    }

    fn pdo(&self, index: u16) -> Option<&Pdo> {
        self.tx.iter().chain(&self.rx).find(|(own, _)| *own == index)
    }
}

/// Bytes the sync manager carries for `pdos`.
fn bytes(pdos: &[Pdo]) -> usize {
    pdos.iter()
        .flat_map(|(_, entries)| entries)
        .map(|raw| (raw & 0xFF) as usize)
        .sum::<usize>()
        .div_ceil(8)
}

impl SimDevice for SimEk1960 {
    fn identity(&self) -> Identity {
        Identity {
            name: BUS_NAME.to_owned(),
            vendor: BECKHOFF,
            product: 0,
            revision: 0,
        }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (bytes(&self.tx), bytes(&self.rx))
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.sdo_reads += 1;
        let assigned = match index {
            RX_PDO_ASSIGNMENT => Some(&self.rx),
            TX_PDO_ASSIGNMENT => Some(&self.tx),
            _ => None,
        };
        if let Some(pdos) = assigned {
            return match sub {
                0 => Ok(vec![pdos.len() as u8]),
                slot => pdos
                    .get(usize::from(slot) - 1)
                    .map(|(pdo, _)| pdo.to_le_bytes().to_vec())
                    .ok_or(ABORT_NO_SUBINDEX),
            };
        }
        if let Some((_, entries)) = self.pdo(index) {
            return match sub {
                0 => Ok(vec![entries.len() as u8]),
                entry => entries
                    .get(usize::from(entry) - 1)
                    .map(|raw| raw.to_le_bytes().to_vec())
                    .ok_or(ABORT_NO_SUBINDEX),
            };
        }
        match (index, sub) {
            (0x1008, 0) => Ok(BUS_NAME.as_bytes().to_vec()),
            (0x1018, 1) => Ok(BECKHOFF.to_le_bytes().to_vec()),
            _ => Err(ABORT_NO_OBJECT),
        }
    }

    fn sdo_write(&mut self, _index: u16, _sub: u8, _data: &[u8]) -> Result<(), u32> {
        Err(ABORT_READ_ONLY)
    }

    fn enter_pre_op(&mut self) {
        self.received.fill(0);
    }

    fn lose_supply(&mut self) {
        self.received.fill(0);
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], _period: Duration) {
        self.received.copy_from_slice(outputs);
        inputs.fill(0);
        let mut offset = 0;
        for raw in self.tx.iter().flat_map(|(_, entries)| entries) {
            let bits = (raw & 0xFF) as usize;
            let index = (raw >> 16) as u16;
            if index != 0 {
                let value = self.entry(index, (raw >> 8) as u8);
                for bit in 0..bits.min(64) {
                    if value >> bit & 1 != 0 {
                        let at = offset + bit;
                        inputs[at / 8] |= 1 << (at % 8);
                    }
                }
            }
            offset += bits;
        }
    }
}

impl SimulatedFamily for Ek1960Factory {
    fn simulated(&self, _model: &str, _config: &Ek1960Config) -> Result<Box<dyn SimDevice>, String> {
        Ok(Box::new(SimEk1960::new()))
    }
}
