//! A simulated terminal: any model of the terminals' table.
//!
//! An output terminal that got no frame for [`OUTPUTS_LET_GO_AFTER`] switches its outputs off,
//! stays operational, and takes the outputs of the next frame. An analog one goes to its
//! default value, which is 0 as it is delivered (EL40xx manual, 0x80n0:05 and :13).

use super::{BECKHOFF, NoConfig, ROWS, Row, Terminals};
use ethercat_realtime::coe::Place;
use ethercat_realtime::{ABORT_NO_OBJECT, Identity, OUTPUTS_LET_GO_AFTER, SimDevice, SimulatedFamily};
use std::time::Duration;

/// A simulated terminal of one row of the table. The outside world sets its inputs.
pub struct SimTerminal {
    row: &'static Row,
    /// What the field wiring presents to the input channels, and what the terminal reports, as
    /// the bytes of its input image.
    pub inputs: Vec<u8>,
    /// What the output channels are at, as the process image has them.
    outputs: Vec<u8>,
    /// The time since the last frame.
    without_a_frame: Duration,
}

impl SimTerminal {
    pub fn new(model: &str) -> SimTerminal {
        SimTerminal::of(Row::find(model))
    }

    pub(super) fn of(row: &'static Row) -> SimTerminal {
        let (inputs, outputs) = row.image_sizes();
        SimTerminal { row, inputs: vec![0; inputs], outputs: vec![0; outputs], without_a_frame: Duration::ZERO }
    }

    /// What the output channels are at now, which is not what the last frame carried once the
    /// terminal has let go of them.
    pub fn outputs(&self) -> &[u8] {
        &self.outputs
    }

    /// The level at a channel of a digital input terminal.
    pub fn set_input(&mut self, channel: u8, level: bool) {
        self.row.channels.place(channel).put(&mut self.inputs, level.into());
    }
}

impl SimDevice for SimTerminal {
    fn identity(&self) -> Identity {
        Identity { name: self.row.model.to_owned(), vendor: BECKHOFF, product: self.row.product, revision: 0x0011_0000 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.row.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        let identity = self.identity();
        match (index, sub) {
            (0x1008, 0) => Ok(identity.name.into_bytes()),
            (0x1018, 1) => Ok(identity.vendor.to_le_bytes().to_vec()),
            (0x1018, 2) => Ok(identity.product.to_le_bytes().to_vec()),
            (0x1018, 3) => Ok(identity.revision.to_le_bytes().to_vec()),
            _ => Err(ABORT_NO_OBJECT),
        }
    }

    fn enter_pre_op(&mut self) {
        self.outputs.fill(0);
    }

    fn lose_supply(&mut self) {
        self.outputs.fill(0);
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], _period: Duration) {
        self.outputs.copy_from_slice(outputs);
        self.without_a_frame = Duration::ZERO;
        inputs.copy_from_slice(&self.inputs);
        // The bits after the last one with a meaning read 1 of a terminal that reports on itself,
        // as an EL9410 on the bench had them, and 0 of any other.
        let after = self.row.input_bits();
        let without_a_meaning = Place { bit_offset: after, bits: inputs.len() * 8 - after };
        without_a_meaning.put(inputs, if self.row.conditions.is_empty() { 0 } else { u64::MAX });
    }

    fn without_a_frame(&mut self, passed: Duration) {
        self.without_a_frame += passed;
        if self.without_a_frame >= OUTPUTS_LET_GO_AFTER {
            self.outputs.fill(0);
        }
    }
}

impl SimulatedFamily for Terminals {
    fn simulated(&self, model: &str, _config: &NoConfig) -> Result<Box<dyn SimDevice>, String> {
        match ROWS.iter().any(|row| row.model == model) {
            true => Ok(Box::new(SimTerminal::new(model))),
            false => Err(format!("{model} is no terminal of the table")),
        }
    }
}
