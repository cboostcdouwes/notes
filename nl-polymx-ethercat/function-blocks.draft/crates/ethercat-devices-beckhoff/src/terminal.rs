//! Terminals with plain bit or word process data under their default mapping. One row per
//! model; the code below knows no model.

use ethercat_port::{Limits, Quantity, Reason, TargetKind, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, Binder, Device, Factory, Identity, DeviceIo, Local, Moment, SimDevice, Startup,
};
use std::time::Duration;

const BECKHOFF: u32 = 0x0000_0002;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Carries no process data, such as a coupler.
    Passive,
    DigitalIn,
    DigitalOut,
    /// 16-bit words, with the accepted command range in counts.
    AnalogOut { counts: (i16, i16) },
}

struct Row {
    model: &'static str,
    product: u32,
    shape: Shape,
    channels: u8,
}

const ROWS: &[Row] = &[
    Row {
        model: "EK1100",
        product: 0x044c_2c52,
        shape: Shape::Passive,
        channels: 0,
    },
    Row {
        model: "EL1008",
        product: 0x03f0_3052,
        shape: Shape::DigitalIn,
        channels: 8,
    },
    Row {
        model: "EL1084",
        product: 0x043c_3052,
        shape: Shape::DigitalIn,
        channels: 4,
    },
    Row {
        model: "EL2008",
        product: 0x07d8_3052,
        shape: Shape::DigitalOut,
        channels: 8,
    },
    // 0-10 V over 0..=32767 counts, measured with a meter on the rig (2026-08-27).
    Row {
        model: "EL4002",
        product: 0x0fa2_3052,
        shape: Shape::AnalogOut {
            counts: (0, i16::MAX),
        },
        channels: 2,
    },
];

impl Row {
    fn find(model: &str) -> &'static Row {
        ROWS.iter()
            .find(|row| row.model == model)
            .expect("the cycle asks a factory only for its own models")
    }

    /// Process data bytes `(inputs, outputs)` under the model's default mapping.
    fn image_sizes(&self) -> (usize, usize) {
        match self.shape {
            Shape::Passive => (0, 0),
            Shape::DigitalIn => (1, 0),
            Shape::DigitalOut => (0, 1),
            Shape::AnalogOut { .. } => (0, 2 * usize::from(self.channels)),
        }
    }
}

/// Every model in [`ROWS`].
#[derive(Debug, Clone, Copy)]
pub struct Terminals;

/// A terminal's configuration: it has none beyond its signals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct NoConfig {}

/// What wires a signal to a terminal: the channel it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Channel {
    pub channel: u8,
    /// Inputs only: the signal is true when the terminal reads low.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub active_low: bool,
}

impl Channel {
    pub fn new(channel: u8) -> Channel {
        Channel {
            channel,
            active_low: false,
        }
    }

    /// The signal is true when the terminal reads low.
    pub fn active_low(mut self) -> Channel {
        self.active_low = true;
        self
    }
}

impl Factory for Terminals {
    type Config = NoConfig;
    type Wiring = Channel;

    fn models(&self) -> Vec<&'static str> {
        ROWS.iter().map(|row| row.model).collect()
    }

    fn is(&self, model: &str, found: &Identity) -> bool {
        (found.vendor, found.product) == (BECKHOFF, Row::find(model).product)
    }

    fn bind(
        &self,
        model: &str,
        _config: NoConfig,
        binder: &mut Binder<Channel>,
    ) -> Result<Box<dyn Device>, String> {
        let row = Row::find(model);
        let mut wired = Vec::new();
        let mut errors = Vec::new();
        for entry in binder.entries() {
            let wiring = *entry.wiring();
            if wiring.channel >= row.channels {
                errors.push(entry.error(format_args!(
                    "channel {} is past the {} channels of the {model}",
                    wiring.channel, row.channels
                )));
                continue;
            }
            if wired.iter().any(|w: &Channel| w.channel == wiring.channel) {
                errors.push(entry.error(format_args!(
                    "channel {} is already used by another signal",
                    wiring.channel
                )));
                continue;
            }
            if wiring.active_low && row.shape != Shape::DigitalIn {
                errors.push(entry.error("active_low is for inputs"));
                continue;
            }
            let declared = match row.shape {
                Shape::Passive => Err(entry.error(format_args!("a {model} has no channels"))),
                Shape::DigitalIn => {
                    binder.target(entry, TargetKind::DigitalIn, Value::Digital(false))
                }
                Shape::DigitalOut => {
                    binder.target(entry, TargetKind::DigitalOut, Value::Digital(false))
                }
                Shape::AnalogOut { counts: (min, max) } => {
                    let declared = binder.target(entry, TargetKind::AnalogOut, Value::Analog(0));
                    if let Ok(target) = declared {
                        let counts = Limits::between(min.into(), max.into());
                        binder.limit(target, Quantity::Value, counts);
                    }
                    declared
                }
            };
            match declared {
                Ok(_) => wired.push(wiring),
                Err(error) => errors.push(error),
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        Ok(Box::new(Terminal {
            shape: row.shape,
            sizes: row.image_sizes(),
            wired,
            image: [0; MAX_OUTPUT_BYTES],
        }))
    }

}

/// Output bytes of the largest row.
const MAX_OUTPUT_BYTES: usize = 4;

struct Terminal {
    shape: Shape,
    sizes: (usize, usize),
    /// Per target, in the order they were declared.
    wired: Vec<Channel>,
    /// The outputs as the next exchange carries them.
    image: [u8; MAX_OUTPUT_BYTES],
}

impl Device for Terminal {
    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::BeforeSafeOp => bus.expect_image(self.sizes.0, self.sizes.1),
            _ => Ok(()),
        }
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        for (target, wiring) in self.wired.iter().enumerate() {
            let target = target as Local;
            match self.shape {
                Shape::DigitalIn => {
                    let level = inputs[0] & (1 << wiring.channel) != 0;
                    io.set(target, Value::Digital(level != wiring.active_low));
                }
                _ => io.touch(target),
            }
        }
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let channel = usize::from(self.wired[usize::from(target)].channel);
        match self.shape {
            Shape::DigitalOut => {
                if value.digital()? {
                    self.image[0] |= 1 << channel;
                } else {
                    self.image[0] &= !(1 << channel);
                }
            }
            Shape::AnalogOut { .. } => {
                let counts = value.analog()?;
                self.image[2 * channel..2 * channel + 2].copy_from_slice(&counts.to_le_bytes());
            }
            Shape::Passive | Shape::DigitalIn => return Err(Reason::ReadOnly),
        }
        io.set(target, value);
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        outputs.copy_from_slice(&self.image[..outputs.len()]);
    }
}

/// A simulated terminal of one of [`ROWS`]. The outside world sets its input levels.
pub struct SimTerminal {
    row: &'static Row,
    /// What the field wiring presents to the input channels.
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
        if self.row.shape == Shape::DigitalIn {
            let present = (1u16 << self.row.channels) - 1;
            inputs[0] = self.field_inputs & present as u8;
        }
    }
}
