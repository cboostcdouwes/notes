//! A simulated terminal: any model of the terminals' table.

use super::{BECKHOFF, NoConfig, ROWS, Row, Shape, Terminals};
use ethercat_realtime::{ABORT_NO_OBJECT, Identity, SimDevice, SimulatedFamily};
use std::time::Duration;

/// A simulated terminal of one of [`ROWS`]. The outside world sets its input levels.
pub struct SimTerminal {
    row: &'static Row,
    /// What the field wiring presents to the input channels, or the terminal's conditions by
    /// the bit that reports each.
    pub field_inputs: u8,
}

impl SimTerminal {
    pub fn new(model: &str) -> SimTerminal {
        SimTerminal {
            row: Row::find(model),
            field_inputs: 0,
        }
    }

    pub fn set_input(&mut self, channel: u8, level: bool) {
        if level {
            self.field_inputs |= 1 << channel;
        } else {
            self.field_inputs &= !(1 << channel);
        }
    }
}

impl SimDevice for SimTerminal {
    fn identity(&self) -> Identity {
        Identity {
            name: self.row.model.to_owned(),
            vendor: BECKHOFF,
            product: self.row.product,
            revision: 0x0011_0000,
        }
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

    fn exchange(&mut self, _outputs: &[u8], inputs: &mut [u8], _period: Duration) {
        match self.row.shape {
            Shape::DigitalIn => {
                let present = (1u16 << self.row.channels) - 1;
                inputs[0] = self.field_inputs & present as u8;
            }
            // The bits without a meaning read 1, as an EL9410 on the bench had them.
            Shape::Conditions(names) => inputs[0] = self.field_inputs | !0 << names.len(),
            _ => {}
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
