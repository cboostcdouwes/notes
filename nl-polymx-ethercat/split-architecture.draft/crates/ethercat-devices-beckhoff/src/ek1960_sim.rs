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

use crate::ek1960::{BUS_NAME, Ek1960Config, Ek1960Factory};
use ethercat_realtime::coe_sim::{INPUT_ASSIGNMENT, OUTPUT_ASSIGNMENT, Objects};
use ethercat_realtime::{Identity, SimDevice, SimulatedFamily};
use std::collections::BTreeMap;
use std::time::Duration;

const BECKHOFF: u32 = 0x0000_0002;
/// Function block info data: the 8-bit state and 16-bit diagnosis objects, one subindex per
/// block, as the rig's safety project maps them.
const BLOCK_STATE: u16 = 0xF188;
const BLOCK_DIAG: u16 = 0xF18C;

/// The bits the logic reports to the server, and those it reads, each object one packed entry.
const STANDARD_OUTPUTS: u16 = 0xF688;
const STANDARD_INPUTS: u16 = 0xF788;

pub struct SimEk1960 {
    objects: Objects,
    /// What the logic puts in each input entry, by index and subindex.
    values: BTreeMap<(u16, u8), u64>,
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
        let blocks: Vec<u32> =
            (0x0F..=0x15).flat_map(|fb: u32| [0xF188_0008 | fb << 8, 0xF18C_0010 | fb << 8]).collect();
        let objects = Objects::default();
        let mut sim = SimEk1960 { objects, values: BTreeMap::new(), received: Vec::new(), sdo_reads: 0 };
        sim.set_mapping(
            &[(0x1BF0, &[0xF688_0028]), (0x1BF1, &blocks), (0x1BFF, &[0xF100_0108, 0xF100_0208])],
            &[(0x17F0, &[0xF788_0008]), (0x17FF, &[0x0000_0010])],
        );
        sim
    }

    /// Loads another safety project's mapping. Before the ring is brought up only.
    pub fn set_mapping(&mut self, tx: &[(u16, &[u32])], rx: &[(u16, &[u32])]) {
        self.objects = Objects::of(&self.identity());
        for (assignment, pdos) in [(INPUT_ASSIGNMENT, tx), (OUTPUT_ASSIGNMENT, rx)] {
            let assigned: Vec<u16> = pdos.iter().map(|(index, _)| *index).collect();
            self.objects.list(assignment, assigned.len() as u8, &assigned, |_| false);
            for (index, entries) in pdos {
                self.objects.list(*index, entries.len() as u8, entries, |_| false);
            }
        }
        self.received = vec![0; self.objects.image_sizes().1];
    }

    /// What the logic reports in input entry `index:subindex` from the next exchange on.
    pub fn set_entry(&mut self, index: u16, subindex: u8, value: u64) {
        self.values.insert((index, subindex), value);
    }

    /// One of the logic's standard outputs, the server's input `channel`.
    pub fn set_input(&mut self, channel: u8, level: bool) {
        let mut word = self.values.get(&(STANDARD_OUTPUTS, 0)).copied().unwrap_or(0);
        if level {
            word |= 1 << channel;
        } else {
            word &= !(1 << channel);
        }
        self.set_entry(STANDARD_OUTPUTS, 0, word);
    }

    /// The info data of the block at `subindex`.
    pub fn set_block(&mut self, subindex: u8, state: u8, diag: u16) {
        self.set_entry(BLOCK_STATE, subindex, u64::from(state));
        self.set_entry(BLOCK_DIAG, subindex, u64::from(diag));
    }

    /// The logic's standard input `channel` as the last exchange delivered it.
    pub fn output(&self, channel: u8) -> bool {
        let pdos = self.objects.image(OUTPUT_ASSIGNMENT).unwrap_or_default();
        let mut entries = pdos.iter().flat_map(|pdo| &pdo.entries);
        let packed = entries.find(|(entry, _)| entry.index == STANDARD_INPUTS);
        let (_, place) = packed.expect("the safety project maps no standard inputs");
        place.get(&self.received) >> channel & 1 != 0
    }

    /// SDO reads so far.
    pub fn sdo_reads(&self) -> u64 {
        self.sdo_reads
    }
}

impl SimDevice for SimEk1960 {
    fn identity(&self) -> Identity {
        Identity { name: BUS_NAME.to_owned(), vendor: BECKHOFF, product: 0, revision: 0 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.objects.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.sdo_reads += 1;
        self.objects.read(index, sub)
    }

    fn enter_pre_op(&mut self) {
        self.received.fill(0);
    }

    fn lose_supply(&mut self) {
        self.received.fill(0);
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        self.objects.enter_safe_op()
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], _period: Duration) {
        self.received.copy_from_slice(outputs);
        let value = |index, sub| self.values.get(&(index, sub)).copied().unwrap_or(0);
        self.objects.give_inputs(inputs, |entry| value(entry.index, entry.sub));
    }
}

impl SimulatedFamily for Ek1960Factory {
    fn simulated(&self, _model: &str, _config: &Ek1960Config) -> Result<Box<dyn SimDevice>, String> {
        Ok(Box::new(SimEk1960::new()))
    }
}
