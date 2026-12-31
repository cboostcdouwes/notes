//! Terminals with plain bit or word process data under their default mapping. One row per
//! model; the code below, and the simulated terminal, know no model.

use ethercat_port::{Limits, Quantity, Reason, Value};
use ethercat_realtime::coe::Place;
use ethercat_realtime::{Binder, Device, DeviceIo, Factory, Identity, Local, Moment, Startup};

#[cfg(feature = "simulated-ring")]
#[path = "terminal_sim.rs"]
mod sim;
#[cfg(feature = "simulated-ring")]
pub use sim::SimTerminal;

const BECKHOFF: u32 = 0x0000_0002;

/// What one channel of a terminal carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChannelValue {
    Level,
    /// A signed 16-bit number, with the lowest and the highest the channel can have.
    Counts(i16, i16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Input,
    Output,
}

/// Something a terminal reports as going on: its name, and the bit that is set while it lasts.
type ConditionBit = (&'static str, usize);

/// A terminal's channels: all alike, one after the other in the image of their direction.
#[derive(Clone, Copy)]
struct Channels {
    count: u8,
    direction: Direction,
    value: ChannelValue,
    /// Where the first channel's value is.
    first: Place,
    /// Bits from one channel's value to the next one's.
    stride: usize,
    /// What each channel reports beside its value; the bits are the first channel's.
    conditions: &'static [ConditionBit],
}

impl Channels {
    /// For a terminal without a channel.
    const NONE: Channels = Channels::levels(Direction::Input, 0);

    /// One bit per channel and nothing beside it.
    const fn levels(direction: Direction, count: u8) -> Channels {
        let first = Place { bit_offset: 0, bits: 1 };
        Channels { count, direction, value: ChannelValue::Level, first, stride: 1, conditions: &[] }
    }

    /// One word per channel and nothing beside it.
    const fn counts(direction: Direction, count: u8, lowest: i16, highest: i16) -> Channels {
        let first = Place { bit_offset: 0, bits: 16 };
        Channels { count, direction, value: ChannelValue::Counts(lowest, highest), first, stride: 16, conditions: &[] }
    }

    fn place(&self, channel: u8) -> Place {
        Place { bit_offset: self.first.bit_offset + usize::from(channel) * self.stride, ..self.first }
    }

    /// Bits of the image of `direction` the channels take.
    fn bits(&self, direction: Direction) -> usize {
        if self.direction == direction { usize::from(self.count) * self.stride } else { 0 }
    }
}

struct Row {
    model: &'static str,
    product: u32,
    channels: Channels,
    /// What the terminal reports on itself, with the bits of the input image.
    conditions: &'static [ConditionBit],
}

const ROWS: &[Row] = &[
    // A coupler, without process data.
    Row { model: "EK1100", product: 0x044c_2c52, channels: Channels::NONE, conditions: &[] },
    Row { model: "EL1008", product: 0x03f0_3052, channels: Channels::levels(Direction::Input, 8), conditions: &[] },
    Row { model: "EL1084", product: 0x043c_3052, channels: Channels::levels(Direction::Input, 4), conditions: &[] },
    Row { model: "EL2008", product: 0x07d8_3052, channels: Channels::levels(Direction::Output, 8), conditions: &[] },
    // 0-10 V over 0..=32767 counts: Beckhoff's EL40xx documentation, "Presentation function"
    // (full scale value 32767), and a meter on the rig (2026-08-27).
    Row {
        model: "EL4002",
        product: 0x0fa2_3052,
        channels: Channels::counts(Direction::Output, 2, 0, i16::MAX),
        conditions: &[],
    },
    // Supplies the bus and the power contacts to its right. The bits are its process data
    // "Undervoltage" of the supply it names Us, then of the one it names Up: each is set below
    // 17 V (Beckhoff's EL9xxx documentation, chapter EL9400, EL9410).
    Row {
        model: "EL9410",
        product: 0x24c2_3052,
        channels: Channels::NONE,
        conditions: &[("bus_supply_undervoltage", 0), ("power_contacts_undervoltage", 1)],
    },
];

impl Row {
    fn find(model: &str) -> &'static Row {
        ROWS.iter().find(|row| row.model == model).expect("the cycle asks a factory only for its own models")
    }

    /// Bits of the input image up to the last one the table gives a meaning.
    fn input_bits(&self) -> usize {
        let conditions = self.conditions.iter().map(|(_, bit)| bit + 1).max();
        self.channels.bits(Direction::Input).max(conditions.unwrap_or(0))
    }

    /// Process data bytes `(inputs, outputs)` under the model's default mapping.
    fn image_sizes(&self) -> (usize, usize) {
        (self.input_bits().div_ceil(8), self.channels.bits(Direction::Output).div_ceil(8))
    }

    /// The driver of a terminal of this row, with one target per signal.
    fn bind(&'static self, binder: &mut Binder<Channel>) -> Result<Box<dyn Device>, String> {
        let Row { model, channels, .. } = self;
        let at = |bit| Place { bit_offset: bit, bits: 1 };
        let mut conditions: Vec<_> =
            self.conditions.iter().map(|(name, bit)| (binder.condition(name), at(*bit))).collect();
        let mut wired: Vec<(Local, Place)> = Vec::new();
        let mut errors = Vec::new();
        for entry in binder.entries() {
            let Channel { channel } = *entry.wiring();
            let place = channels.place(channel);
            if channel >= channels.count {
                errors.push(
                    entry.error(format_args!(
                        "channel {channel} is past the {} channels of the {model}",
                        channels.count
                    )),
                );
                continue;
            }
            if wired.iter().any(|(_, taken)| *taken == place) {
                errors.push(entry.error(format_args!("channel {channel} is already used by another signal")));
                continue;
            }
            let initial = match channels.value {
                ChannelValue::Level => Value::Boolean(false),
                ChannelValue::Counts(..) => Value::Integer(0),
            };
            let declared = match channels.direction {
                Direction::Input => binder.input(entry, initial),
                Direction::Output => binder.output(entry, initial),
            };
            match declared {
                Ok(target) => {
                    if let ChannelValue::Counts(lowest, highest) = channels.value {
                        binder.limit(target, Quantity::Value, Limits::between(lowest, highest));
                    }
                    let further = usize::from(channel) * channels.stride;
                    let own = channels.conditions.iter();
                    conditions.extend(own.map(|(name, bit)| (binder.condition_of(target, name), at(bit + further))));
                    wired.push((target, place));
                }
                Err(error) => errors.push(error),
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        Ok(Box::new(Terminal { row: self, wired, conditions, outputs: vec![0; self.image_sizes().1] }))
    }
}

/// Every model in [`ROWS`].
#[derive(Debug, Clone, Copy)]
pub struct Terminals;

impl Terminals {
    /// The lowest and the highest count an analog output terminal of `model` takes as a
    /// command; `None` for any other model.
    pub fn count_range(model: &str) -> Option<(i16, i16)> {
        match ROWS.iter().find(|row| row.model == model)?.channels {
            Channels { direction: Direction::Output, value: ChannelValue::Counts(lowest, highest), .. } => {
                Some((lowest, highest))
            }
            _ => None,
        }
    }
}

/// None beyond its signals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct NoConfig {}

/// Where on the terminal the signal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(schemars::JsonSchema, serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Channel {
    /// Counted from 0, where the terminal's label counts from 1.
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

    fn bind(&self, model: &str, _config: NoConfig, binder: &mut Binder<Channel>) -> Result<Box<dyn Device>, String> {
        Row::find(model).bind(binder)
    }
}

#[derive(Clone)]
struct Terminal {
    row: &'static Row,
    /// The target of each wired channel, with where its value is.
    wired: Vec<(Local, Place)>,
    /// Each condition with the input bit that reports it.
    conditions: Vec<(Local, Place)>,
    /// The outputs as the next exchange carries them.
    outputs: Vec<u8>,
}

impl Device for Terminal {
    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        let (inputs, outputs) = self.row.image_sizes();
        match moment {
            Moment::BeforeSafeOp => bus.expect_image(inputs, outputs),
            _ => Ok(()),
        }
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        for (condition, bit) in &self.conditions {
            match bit.get(inputs) {
                0 => io.clear(*condition),
                _ => io.raise(*condition),
            }
        }
        let Channels { direction, value, .. } = self.row.channels;
        for (target, place) in &self.wired {
            match (direction, value) {
                (Direction::Output, _) => io.touch(*target),
                (Direction::Input, ChannelValue::Level) => io.set(*target, Value::Boolean(place.get(inputs) != 0)),
                (Direction::Input, ChannelValue::Counts(..)) => {
                    io.set(*target, Value::Integer((place.get(inputs) as i16).into()));
                }
            }
        }
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let channels = &self.row.channels;
        let place = self.wired.iter().find(|(wired, _)| *wired == target).map(|(_, place)| place);
        let Some(place) = place.filter(|_| channels.direction == Direction::Output) else {
            return Err(Reason::ReadOnly);
        };
        let bits = match channels.value {
            ChannelValue::Level => value.boolean()?.into(),
            ChannelValue::Counts(..) => i16::try_from(value.integer()?).map_err(|_| Reason::OutOfRange)? as u64,
        };
        place.put(&mut self.outputs, bits);
        io.set(target, value);
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        outputs.copy_from_slice(&self.outputs);
    }
}

#[cfg(all(test, feature = "simulated-ring"))]
mod tests {
    use super::*;
    use ethercat_realtime::{Config, Signal};
    use ethercat_testkit::{Rig, ring};
    use std::time::Duration;

    /// Two channels, each a status word and then its counts. Its status bits are those of
    /// Beckhoff's EL30xx: bit 0 "Underrange", bit 1 "Overrange", bit 6 "Error". No machine has
    /// such a terminal.
    static WITH_STATUS_WORDS: Row = Row {
        model: "STATUS",
        product: 0,
        channels: Channels {
            first: Place { bit_offset: 16, bits: 16 },
            stride: 32,
            conditions: &[("underrange", 0), ("overrange", 1), ("error", 6)],
            ..Channels::counts(Direction::Input, 2, i16::MIN, i16::MAX)
        },
        conditions: &[],
    };

    #[derive(Clone)]
    struct OneRow(&'static Row);

    impl Factory for OneRow {
        type Config = NoConfig;
        type Wiring = Channel;

        fn models(&self) -> Vec<&'static str> {
            vec![self.0.model]
        }

        fn bind(&self, _: &str, _: NoConfig, binder: &mut Binder<Channel>) -> Result<Box<dyn Device>, String> {
            self.0.bind(binder)
        }
    }

    #[test]
    fn a_row_can_have_a_status_word_before_each_value_whose_bits_are_conditions_of_the_channel() {
        let mut config = Config::new("status words", Duration::from_millis(1));
        // The second channel first: a signal's number is not its channel's.
        let signals = vec![Signal::new("Second", Channel::new(1)), Signal::new("First", Channel::new(0))];
        config.device(0, WITH_STATUS_WORDS.model, OneRow(&WITH_STATUS_WORDS), NoConfig {}, signals);
        let mut rig = Rig::new(config, ring![SimTerminal::of(&WITH_STATUS_WORDS)]);
        // The bytes, the counts of each channel, and which of each channel's conditions last.
        let images = [
            ([0x00, 0x00, 0x34, 0x12, 0x00, 0x00, 0xfe, 0xff], [0x1234, -2], [[false; 3]; 2]),
            (
                [0x41, 0x00, 0x00, 0x80, 0x42, 0x00, 0xff, 0x7f],
                [-32768, 32767],
                [[true, false, true], [false, true, true]],
            ),
            // Every bit of the status words that is no condition of the row.
            ([0xbc, 0xff, 0x01, 0x00, 0xbc, 0xff, 0x00, 0x01], [1, 256], [[false; 3]; 2]),
        ];
        for (bytes, counts, conditions) in images {
            rig.sim.with_device::<SimTerminal, _>(0, |terminal| terminal.inputs = bytes.to_vec());
            rig.step();
            for (channel, name) in ["First", "Second"].into_iter().enumerate() {
                assert_eq!(rig.reading(name).value, Value::Integer(counts[channel]), "{name} in {bytes:02x?}");
                let read = ["underrange", "overrange", "error"]
                    .map(|condition| rig.reading(&format!("{name}.{condition}")).value);
                assert_eq!(read, conditions[channel].map(Value::Boolean), "{name} in {bytes:02x?}");
            }
        }
    }
}
