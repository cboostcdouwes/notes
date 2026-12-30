//! Terminals with plain bit or word process data under their default mapping. One row per
//! model; the code below knows no model.

use ethercat_port::{Limits, Quantity, Reason, TargetKind, Value};
use ethercat_realtime::{Binder, Device, DeviceIo, Factory, Identity, Local, Moment, Startup};

#[cfg(feature = "simulated-ring")]
#[path = "terminal_sim.rs"]
mod sim;
#[cfg(feature = "simulated-ring")]
pub use sim::SimTerminal;

const BECKHOFF: u32 = 0x0000_0002;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Carries no process data, such as a coupler.
    Passive,
    DigitalIn,
    DigitalOut,
    /// 16-bit words, with the accepted command range in counts.
    AnalogOut { counts: (i16, i16) },
    /// Reports on itself only: one bit per condition of the terminal, in the order of these
    /// names, set while the condition lasts. It has no channel for a signal.
    Conditions(&'static [&'static str]),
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
    // 0-10 V over 0..=32767 counts: Beckhoff's EL40xx documentation, "Presentation function"
    // (full scale value 32767), and a meter on the rig (2026-08-27).
    Row {
        model: "EL4002",
        product: 0x0fa2_3052,
        shape: Shape::AnalogOut {
            counts: (0, i16::MAX),
        },
        channels: 2,
    },
    // Supplies the bus and the power contacts to its right. The bits are its process data
    // "Undervoltage" of the supply it names Us, then of the one it names Up: each is set below
    // 17 V (Beckhoff's EL9xxx documentation, chapter EL9400, EL9410).
    Row {
        model: "EL9410",
        product: 0x24c2_3052,
        shape: Shape::Conditions(&["bus_supply_undervoltage", "power_contacts_undervoltage"]),
        channels: 0,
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
            Shape::DigitalIn | Shape::Conditions(_) => (1, 0),
            Shape::DigitalOut => (0, 1),
            Shape::AnalogOut { .. } => (0, 2 * usize::from(self.channels)),
        }
    }
}

/// Every model in [`ROWS`].
#[derive(Debug, Clone, Copy)]
pub struct Terminals;

impl Terminals {
    /// The lowest and the highest count an analog output terminal of `model` takes as a
    /// command; `None` for any other model.
    pub fn count_range(model: &str) -> Option<(i16, i16)> {
        match ROWS.iter().find(|row| row.model == model)?.shape {
            Shape::AnalogOut { counts } => Some(counts),
            _ => None,
        }
    }
}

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
}

impl Channel {
    pub fn new(channel: u8) -> Channel {
        Channel { channel }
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
        let conditions = match row.shape {
            Shape::Conditions(names) => names.iter().map(|name| binder.condition(name)).collect(),
            _ => Vec::new(),
        };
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
            let declared = match row.shape {
                Shape::Passive | Shape::Conditions(_) => {
                    Err(entry.error(format_args!("a {model} has no channels")))
                }
                Shape::DigitalIn => {
                    binder.target(entry, TargetKind::DigitalIn, Value::Digital(false))
                }
                Shape::DigitalOut => {
                    binder.target(entry, TargetKind::DigitalOut, Value::Digital(false))
                }
                Shape::AnalogOut { counts: (min, max) } => {
                    let declared = binder.target(entry, TargetKind::NumberOut, Value::Number(0));
                    if let Ok(target) = declared {
                        let counts = Limits::between(min, max);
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
            conditions,
            image: [0; MAX_OUTPUT_BYTES],
        }))
    }

}

/// Output bytes of the largest row.
const MAX_OUTPUT_BYTES: usize = 4;

#[derive(Clone)]
struct Terminal {
    shape: Shape,
    sizes: (usize, usize),
    /// Per target, in the order they were declared.
    wired: Vec<Channel>,
    /// The terminal's own conditions, by the bit that reports each.
    conditions: Vec<Local>,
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
        for (bit, condition) in self.conditions.iter().enumerate() {
            if inputs[0] & (1 << bit) != 0 {
                io.raise(*condition);
            } else {
                io.clear(*condition);
            }
        }
        for (target, wiring) in self.wired.iter().enumerate() {
            let target = target as Local;
            match self.shape {
                Shape::DigitalIn => {
                    let level = inputs[0] & (1 << wiring.channel) != 0;
                    io.set(target, Value::Digital(level));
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
                let counts = i16::try_from(value.number()?).map_err(|_| Reason::OutOfRange)?;
                self.image[2 * channel..2 * channel + 2].copy_from_slice(&counts.to_le_bytes());
            }
            Shape::Passive | Shape::DigitalIn | Shape::Conditions(_) => {
                return Err(Reason::ReadOnly);
            }
        }
        io.set(target, value);
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        outputs.copy_from_slice(&self.image[..outputs.len()]);
    }
}
