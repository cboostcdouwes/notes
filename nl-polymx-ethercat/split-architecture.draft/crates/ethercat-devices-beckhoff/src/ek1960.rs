//! The Beckhoff EK1960 TwinSAFE compact controller: the standard (non-safe) signals its safety
//! project exchanges with this server, and its function blocks' info data. Ported from 0.0.5's
//! `drivers/ek1960.rs`; the mapping logic is that file's, the edges (startup, readings,
//! commands, conditions) are the device interface's.

use ethercat_port::{Reason, Value};
use ethercat_realtime::{
    Binder, Capabilities, Device, DeviceIo, Entry as SignalEntry, Factory, Identity, Local, Moment,
    Startup, TargetSetup,
};
use tracing::Level;

/// The name the controller reports on the ring, which is also the model name a machine file
/// writes.
pub(crate) const BUS_NAME: &str = "EK1960-0000";

/// The bits this server writes to the safety logic, its "Standard Inputs": one packed entry,
/// bit N carrying channel N.
///
/// Named from the logic's side, as the object dictionary does, which is the opposite of this
/// server's: what the logic reads is what the server outputs.
pub(crate) const STANDARD_OUTPUTS: u16 = 0xF788;
/// The bits the safety logic reports to this server, its "Standard Outputs", laid out as
/// [`STANDARD_OUTPUTS`].
pub(crate) const STANDARD_INPUTS: u16 = 0xF688;
/// The RxPDOs (master to device) assigned to the output sync manager.
pub(crate) const RX_PDO_ASSIGNMENT: u16 = 0x1C12;
/// The TxPDOs (device to master) assigned to the input sync manager.
pub(crate) const TX_PDO_ASSIGNMENT: u16 = 0x1C13;

/// The widest standard signal entry a direction can carry: a 64-bit input word, a 32-bit
/// output word.
const MAX_INPUT_CHANNELS: usize = u64::BITS as usize;
const MAX_OUTPUT_CHANNELS: usize = u32::BITS as usize;

/// The device's condition raised while the stop trigger is low, also where it is so from the
/// first exchange on.
const STOP: &str = "stop";
/// The part of a function block's signal that holds the block's diagnosis word. The signal
/// itself holds the block's state.
pub const BLOCK_DIAGNOSIS: &str = "diag";
/// The part of a block's signal, of its diagnosis or of a standard input that holds it as it
/// was in the period the stop trigger last fell, named `<signal>.at_stop`: what to read to find
/// the cause of a stop. Each of them has one on a device with a stop trigger.
const AT_STOP: &str = "at_stop";
/// The states of a function block that have a name, each with the number the safety logic gives
/// it. A state only the block's own type has is a number without a name.
const BLOCK_STATES: &[(u32, &str)] = &[
    // The safety logic gave no data.
    (0, "undefined"),
    (1, "run"),
    (2, "stop"),
    (3, "safe"),
    (4, "error"),
    (5, "reset"),
    (6, "start"),
];

/// A CoE object entry, written as the server logs it at start-up: `"0xF188:01"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(try_from = "String"))]
pub struct EntryAddress {
    pub index: u16,
    pub subindex: u8,
}

impl TryFrom<String> for EntryAddress {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let refused = || format!("{text:?} is not an entry written as \"0xF188:01\"");
        let (index, subindex) = text.split_once(':').ok_or_else(refused)?;
        let index = index.strip_prefix("0x").ok_or_else(refused)?;
        Ok(EntryAddress {
            index: u16::from_str_radix(index, 16).map_err(|_| refused())?,
            subindex: u8::from_str_radix(subindex, 16).map_err(|_| refused())?,
        })
    }
}

impl std::fmt::Display for EntryAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#06X}:{:02X}", self.index, self.subindex)
    }
}

/// Where one object sits in a process image, in bits from the start of that image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Field {
    bit_offset: usize,
    bits: usize,
}

/// Where the standard signals sit in the EK1960's process images, from this server's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Layout {
    inputs: Field,
    outputs: Field,
}

/// One assigned PDO with its raw mapping entries.
///
/// An entry is `index << 16 | subindex << 8 | bit length`, as CoE stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pdo {
    index: u16,
    mapping: Vec<u32>,
}

/// One direction's PDOs, in assignment order. The image is their entries laid end to end in
/// this order, padding entries (index 0) included.
type Pdos = Vec<Pdo>;

/// One object entry the safety project maps into a process image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    index: u16,
    subindex: u8,
    /// Bits from the start of this direction's image.
    bit_offset: usize,
    bits: usize,
}

impl Entry {
    fn field(&self) -> Field {
        Field {
            bit_offset: self.bit_offset,
            bits: self.bits,
        }
    }
}

/// Every object entry one direction carries, in image order, padding left out.
fn entries(pdos: &[Pdo]) -> Vec<Entry> {
    let mut found = Vec::new();
    let mut bit_offset = 0;
    for raw in pdos.iter().flat_map(|pdo| &pdo.mapping) {
        let index = (raw >> 16) as u16;
        let bits = (raw & 0xFF) as usize;
        if index != 0 {
            found.push(Entry {
                index,
                subindex: (raw >> 8) as u8,
                bit_offset,
                bits,
            });
        }
        bit_offset += bits;
    }
    found
}

/// Bytes an image of `entries` occupies, as the sync manager rounds it up.
fn image_bytes(entries: &[Entry]) -> usize {
    entries
        .iter()
        .map(|entry| entry.bit_offset + entry.bits)
        .max()
        .unwrap_or(0)
        .div_ceil(8)
}

/// Bits in a function block's state entry.
const BLOCK_STATE_BITS: usize = 8;
/// Bits in a function block's diagnosis entry.
const BLOCK_DIAG_BITS: usize = 16;

/// The entry mapping `address`, refused by name when the project maps it zero times or more
/// than once.
fn entry_of(entries: &[Entry], address: EntryAddress) -> Result<Entry, String> {
    let mut matching = entries
        .iter()
        .filter(|entry| entry.index == address.index && entry.subindex == address.subindex);
    let Some(entry) = matching.next() else {
        return Err(format!("the safety project does not map {address}"));
    };
    if matching.next().is_some() {
        return Err(format!(
            "{address} is mapped twice, so which copy to read is ambiguous"
        ));
    }
    Ok(*entry)
}

/// One function block: the input entries carrying its info data.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockSpec {
    /// Leads every startup error about the block, naming its signal.
    context: String,
    /// The 8-bit state entry.
    state: EntryAddress,
    /// The 16-bit diagnosis entry.
    diag: EntryAddress,
}

/// Where each declared function block's state and diagnosis entries sit in the input image,
/// refusing by the block's signal an entry that is not mapped at its width.
fn resolve_blocks(inputs: &[Entry], blocks: &[BlockSpec]) -> Result<Vec<(Field, Field)>, String> {
    blocks
        .iter()
        .map(|block| {
            let field = |name: &str, address: EntryAddress, bits: usize| {
                let entry = entry_of(inputs, address)
                    .map_err(|problem| format!("{}: {problem}", block.context))?;
                if entry.bits != bits {
                    return Err(format!(
                        "{}: its {name} entry {address} is {} bits, where a {name} is {bits}",
                        block.context, entry.bits
                    ));
                }
                Ok(entry.field())
            };
            Ok((
                field("state", block.state, BLOCK_STATE_BITS)?,
                field("diag", block.diag, BLOCK_DIAG_BITS)?,
            ))
        })
        .collect()
}

/// The field `object`'s one packed entry occupies in the image `pdos` describe, or `None` if
/// the project does not map it.
///
/// Found by index rather than by position, because the safety project decides what else the
/// image carries (function block and device info data now, the local safe I/O once enabled),
/// and each of those shifts everything after it.
fn locate(pdos: &[Pdo], object: u16) -> Result<Option<Field>, String> {
    let mut signals = entries(pdos)
        .into_iter()
        .filter(|entry| entry.index == object);
    let Some(entry) = signals.next() else {
        return Ok(None);
    };
    if signals.next().is_some() {
        return Err(format!(
            "{object:#06X} is mapped twice, so which copy carries the signals is ambiguous"
        ));
    }
    Ok(Some(entry.field()))
}

/// Locate `object` and check its width against the count the configuration declares.
///
/// An object that is not mapped carries no signals, so it matches a declared count of zero.
fn declared_field(
    pdos: &[Pdo],
    object: u16,
    declared: usize,
    field_name: &str,
) -> Result<Field, String> {
    let Some(field) = locate(pdos, object)? else {
        if declared != 0 {
            return Err(format!(
                "the safety project does not map {object:#06X}, but the configuration declares \
                 {field_name} = {declared}"
            ));
        }
        return Ok(Field {
            bit_offset: 0,
            bits: 0,
        });
    };
    if field.bits != declared {
        return Err(format!(
            "the safety project maps {} bits of {object:#06X}, but the configuration declares \
             {field_name} = {declared}",
            field.bits
        ));
    }
    Ok(field)
}

/// The standard signals' layout, checked against the counts the configuration declares.
fn layout(rx: &[Pdo], tx: &[Pdo], inputs: usize, outputs: usize) -> Result<Layout, String> {
    Ok(Layout {
        inputs: declared_field(tx, STANDARD_INPUTS, inputs, "inputs")?,
        outputs: declared_field(rx, STANDARD_OUTPUTS, outputs, "outputs")?,
    })
}

/// The log lines listing one direction's assigned PDOs as CoE holds them: each PDO's entry
/// count, then every raw mapping value with what it decodes to.
fn mapping_lines(direction: &str, pdos: &[Pdo]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut bit_offset = 0;
    for pdo in pdos {
        lines.push(format!(
            "{direction} PDO {:#06X}:00 = {}",
            pdo.index,
            pdo.mapping.len()
        ));
        for (subindex, raw) in (1..).zip(&pdo.mapping) {
            let bits = (raw & 0xFF) as usize;
            let content = match (raw >> 16) as u16 {
                0 => format!("padding, {bits} bits"),
                index => format!(
                    "{index:#06X}:{:02X}, {bits} bits at {direction} bit {bit_offset}",
                    (raw >> 8) as u8
                ),
            };
            lines.push(format!(
                "{direction} PDO {:#06X}:{subindex:02X} = {raw:#010X} ({content})",
                pdo.index
            ));
            bit_offset += bits;
        }
    }
    lines
}

/// The bits of `field` in `image`, bit N of the result being the field's bit N. A field wider
/// than 64 bits keeps only its low 64.
fn read_bits(image: &[u8], field: Field) -> u64 {
    let mut value = 0_u64;
    for bit in 0..field.bits.min(u64::BITS as usize) {
        let at = field.bit_offset + bit;
        if image[at / 8] & (1 << (at % 8)) != 0 {
            value |= 1 << bit;
        }
    }
    value
}

/// Write `value` into the bits of `field` in `image`, leaving every other bit as it was.
fn write_bits(image: &mut [u8], field: Field, value: u32) {
    for bit in 0..field.bits {
        let at = field.bit_offset + bit;
        let mask = 1 << (at % 8);
        if value & (1 << bit) != 0 {
            image[at / 8] |= mask;
        } else {
            image[at / 8] &= !mask;
        }
    }
}

/// One SDO value of `N` bytes, little endian as CoE stores it.
fn sdo_value<const N: usize>(
    bus: &mut dyn Startup,
    index: u16,
    subindex: u8,
) -> Result<[u8; N], String> {
    let data = bus
        .sdo_read(index, subindex)
        .map_err(|error| format!("reading {index:#06X}:{subindex:02X}: {error}"))?;
    <[u8; N]>::try_from(data.as_slice()).map_err(|_| {
        format!(
            "reading {index:#06X}:{subindex:02X}: {} bytes where {N} belong",
            data.len()
        )
    })
}

/// Read every PDO assigned at `assignment` (0x1C12 or 0x1C13), with its mapping entries.
///
/// Reads only: the manual warns that changing CoE objects on this device can put it in a
/// permanent Fail-Stop, so the layout the safety project left is taken as it is.
fn read_pdos(bus: &mut dyn Startup, assignment: u16) -> Result<Pdos, String> {
    let [count] = sdo_value::<1>(bus, assignment, 0)?;
    let mut pdos = Vec::new();
    for slot in 1..=count {
        let pdo = u16::from_le_bytes(sdo_value(bus, assignment, slot)?);
        let [entries] = sdo_value::<1>(bus, pdo, 0)?;
        let mut mapping = Vec::new();
        for entry in 1..=entries {
            mapping.push(u32::from_le_bytes(sdo_value(bus, pdo, entry)?));
        }
        pdos.push(Pdo {
            index: pdo,
            mapping,
        });
    }
    Ok(pdos)
}

/// The controller's configuration: what 0.0.5's `[[subdevice]]` entry carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Ek1960Config {
    /// Standard signals this server reads from the safety logic: the width of the 0xF688
    /// entry the safety project maps, unused bits included.
    pub inputs: usize,
    /// Standard signals this server writes to the safety logic: the width of 0xF788.
    pub outputs: usize,
}

/// What wires a signal to the controller: a standard signal (`channel`) or a function block
/// (`state`, `diag`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize))]
#[cfg_attr(feature = "machine-file", serde(deny_unknown_fields))]
pub struct Ek1960Wiring {
    pub channel: Option<usize>,
    /// Standard signals only: the server writes the channel instead of reading it.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub output: bool,
    /// Inputs only, at most one per device: the input whose fall marks the period every
    /// `at_stop` part is latched in: the fall of the level as the machine reads it, so
    /// of an `active_low` input the rise of its wire. 0.0.5's `[safety] trigger`.
    #[cfg_attr(feature = "machine-file", serde(default))]
    pub stop_trigger: bool,
    pub state: Option<EntryAddress>,
    pub diag: Option<EntryAddress>,
}

/// What one of the device's targets reads or drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wired {
    Input { channel: usize },
    Output { channel: usize },
    /// Index into the device's blocks.
    Block { block: usize, info: Info },
    /// Index into the device's blocks; latched at the stop trigger's fall. The [`AT_STOP`] part
    /// of the block's signal or of its diagnosis.
    BlockAtStop { block: usize, info: Info },
    /// Likewise the [`AT_STOP`] part of the input on this channel. A part is not inverted for
    /// the device, so it is here: `inverted` as the input is.
    InputAtStop { channel: usize, inverted: bool },
}

/// Which number of a function block's info data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Info {
    State,
    Diagnosis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Trigger {
    /// The trigger's channel among the standard inputs.
    channel: usize,
    /// The machine reads the channel inverted.
    inverted: bool,
}

/// Every EK1960 the profile names.
#[derive(Debug, Clone, Copy)]
pub struct Ek1960Factory;

impl Factory for Ek1960Factory {
    type Config = Ek1960Config;
    type Wiring = Ek1960Wiring;

    fn models(&self) -> Vec<&'static str> {
        vec![BUS_NAME]
    }

    fn is(&self, _model: &str, found: &Identity) -> bool {
        found.name == BUS_NAME
    }

    fn bind(
        &self,
        model: &str,
        config: Ek1960Config,
        binder: &mut Binder<Ek1960Wiring>,
    ) -> Result<Box<dyn Device>, String> {
        let mut errors = Vec::new();
        for (field, count, widest) in [
            ("inputs", config.inputs, MAX_INPUT_CHANNELS),
            ("outputs", config.outputs, MAX_OUTPUT_CHANNELS),
        ] {
            if count > widest {
                errors.push(format!("{model} requires {field} = 0..{widest}"));
            }
        }
        let mut wired: Vec<Wired> = Vec::new();
        let mut blocks: Vec<BlockSpec> = Vec::new();
        // Per block, the entry it was bound from, for the checks across blocks below.
        let mut block_entries: Vec<SignalEntry<Ek1960Wiring>> = Vec::new();
        let mut trigger = None;
        for entry in binder.entries() {
            match bind_signal(entry, &config, &mut wired, &mut blocks, binder) {
                Ok(Some(found)) => {
                    if trigger.replace(found).is_some() {
                        errors.push(entry.error("a second stop_trigger; the device has one"));
                    }
                }
                Ok(None) => {}
                Err(error) => errors.push(error),
            }
            if blocks.len() > block_entries.len() {
                block_entries.push(entry);
            }
        }
        let mut claimed = std::collections::BTreeSet::new();
        for (block, entry) in blocks.iter().zip(&block_entries) {
            for address in [block.state, block.diag] {
                if !claimed.insert(address) {
                    errors.push(entry.error(format_args!(
                        "{address} is already given to another block"
                    )));
                }
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        if trigger.is_some() {
            for target in 0..wired.len() {
                let (part, unknown) = match wired[target] {
                    Wired::Block { block, info } => {
                        (Wired::BlockAtStop { block, info }, Value::whole(0))
                    }
                    Wired::Input { channel } => {
                        let part = Wired::InputAtStop { channel, inverted: false };
                        (part, Value::Digital(false))
                    }
                    _ => continue,
                };
                let latched = binder.part_of(target as Local, AT_STOP, false, unknown);
                debug_assert_eq!(usize::from(latched), wired.len());
                if let Wired::BlockAtStop { info: Info::State, .. } = part {
                    binder.codes(latched, BLOCK_STATES);
                }
                wired.push(part);
            }
        }
        let stop = trigger.map(|_| binder.condition(STOP));
        Ok(Box::new(Ek1960 {
            inputs: config.inputs,
            outputs: config.outputs,
            wired,
            blocks,
            trigger,
            stop,
            layout: Layout::default(),
            block_fields: Vec::new(),
            mapped: (0, 0),
            sizes: (0, 0),
            trigger_was_high: None,
            output_levels: 0,
        }))
    }
}

/// Declares one entry's target. Returns the trigger wiring of the standard input marked
/// `stop_trigger`.
fn bind_signal(
    entry: SignalEntry<Ek1960Wiring>,
    config: &Ek1960Config,
    wired: &mut Vec<Wired>,
    blocks: &mut Vec<BlockSpec>,
    binder: &mut Binder<Ek1960Wiring>,
) -> Result<Option<Trigger>, String> {
    let wiring = entry.wiring();
    match (wiring.channel, wiring.state, wiring.diag) {
        (Some(channel), None, None) => {
            let output = wiring.output;
            let (direction, count) = match output {
                true => ("outputs", config.outputs),
                false => ("inputs", config.inputs),
            };
            if channel >= count {
                return Err(entry.error(format_args!(
                    "channel {channel} is past the {count} {direction} the device declares"
                )));
            }
            let taken = wired.iter().any(|w| match (w, output) {
                (Wired::Input { channel: c, .. }, false) | (Wired::Output { channel: c }, true) => {
                    *c == channel
                }
                _ => false,
            });
            if taken {
                return Err(entry.error(format_args!(
                    "{direction} channel {channel} is already used by another signal"
                )));
            }
            if output {
                if wiring.stop_trigger {
                    return Err(entry.error("stop_trigger is for inputs"));
                }
                binder.output(entry, Value::Digital(false))?;
                wired.push(Wired::Output { channel });
                Ok(None)
            } else {
                binder.input(entry, Value::Digital(false))?;
                wired.push(Wired::Input { channel });
                Ok(wiring.stop_trigger.then_some(Trigger { channel, inverted: false }))
            }
        }
        (None, Some(state), Some(diag)) => {
            if wiring.output {
                return Err(entry.error("output is for standard signals"));
            }
            if wiring.stop_trigger {
                return Err(entry.error("stop_trigger is for inputs"));
            }
            let signal = binder.input(entry, Value::whole(0))?;
            binder.codes(signal, BLOCK_STATES);
            binder.part_of(signal, BLOCK_DIAGNOSIS, false, Value::whole(0));
            let block = blocks.len();
            blocks.push(BlockSpec {
                context: entry.error("function block"),
                state,
                diag,
            });
            wired.extend([Info::State, Info::Diagnosis].map(|info| Wired::Block { block, info }));
            Ok(None)
        }
        _ => Err(entry.error("needs either `channel` or both `state` and `diag`")),
    }
}

/// A Beckhoff EK1960 TwinSAFE compact controller, carrying the standard (non-safe) signals
/// its safety project exchanges with this server.
///
/// The standard signals are bits the logic reads (resets, acknowledgements, mode requests) and
/// bits it reports, and which bit means what is set in the TwinSAFE project. The safe I/O is
/// driven by the safety logic, never by this server.
#[derive(Clone)]
struct Ek1960 {
    /// Declared in the configuration; startup refuses a device that maps a different count.
    inputs: usize,
    outputs: usize,
    /// Per target, in the order they were declared.
    wired: Vec<Wired>,
    /// The safety function blocks the configuration names; startup refuses a device that does not map
    /// their entries.
    blocks: Vec<BlockSpec>,
    trigger: Option<Trigger>,
    /// The device's stop condition, declared when it has a trigger.
    stop: Option<Local>,
    /// Read from the device at [`Moment::PreOp`], before any period runs.
    layout: Layout,
    /// Where each block's info entries sit in the input image, resolved at [`Moment::PreOp`].
    block_fields: Vec<(Field, Field)>,
    /// Bytes `(inputs, outputs)` the mapped entries cover.
    mapped: (usize, usize),
    /// Bytes `(inputs, outputs)` the ring granted at [`Moment::BeforeSafeOp`], at least
    /// `mapped`.
    sizes: (usize, usize),
    /// Whether the trigger was high in the last exchange, as the machine reads it. `None`
    /// before the first one: a trigger that is low from the start marks no fall.
    trigger_was_high: Option<bool>,
    /// The commanded output levels, bit N being channel N.
    output_levels: u32,
}

impl Ek1960 {
    /// Take on the mapping startup read: list every entry, check the standard signals against
    /// the declared counts and the blocks against their entries.
    fn adopt(&mut self, rx: &[Pdo], tx: &[Pdo], bus: &mut dyn Startup) -> Result<(), String> {
        let inputs = entries(tx);
        let outputs = entries(rx);
        // Listed before the check, so a refused mapping is in the log to correct against.
        for line in mapping_lines("input", tx)
            .into_iter()
            .chain(mapping_lines("output", rx))
        {
            bus.log(Level::INFO, format_args!("{line}"));
        }
        let layout = layout(rx, tx, self.inputs, self.outputs)?;
        self.block_fields = resolve_blocks(&inputs, &self.blocks)?;
        bus.log(Level::INFO, format_args!(
            "{} standard inputs at input bit {}, {} standard outputs at output bit {}",
            layout.inputs.bits,
            layout.inputs.bit_offset,
            layout.outputs.bits,
            layout.outputs.bit_offset
        ));
        self.layout = layout;
        self.mapped = (image_bytes(&inputs), image_bytes(&outputs));
        Ok(())
    }

    /// Records the trigger's level in this exchange and sets the stop condition: raised while
    /// it is low. True when it fell in this exchange.
    fn trigger_fell(&mut self, levels: u64, io: &mut DeviceIo) -> bool {
        let (Some(trigger), Some(stop)) = (self.trigger, self.stop) else {
            return false;
        };
        let wire = levels.checked_shr(trigger.channel as u32).unwrap_or(0) & 1 != 0;
        let high = wire != trigger.inverted;
        match high {
            true => io.clear(stop),
            false => io.raise(stop),
        }
        self.trigger_was_high.replace(high) == Some(true) && !high
    }
}

impl Device for Ek1960 {
    fn configure(&mut self, target: Local, setup: &TargetSetup) -> Result<Capabilities, String> {
        if let Some(&Wired::Input { channel: of_input }) = self.wired.get(usize::from(target)) {
            if let Some(trigger) = self.trigger.as_mut().filter(|trigger| trigger.channel == of_input) {
                trigger.inverted = setup.inverted;
            }
            for part in &mut self.wired {
                if let Wired::InputAtStop { channel, inverted } = part
                    && *channel == of_input
                {
                    *inverted = setup.inverted;
                }
            }
        }
        Ok(Capabilities::default())
    }

    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::PreOp => {
                let rx = read_pdos(bus, RX_PDO_ASSIGNMENT)?;
                let tx = read_pdos(bus, TX_PDO_ASSIGNMENT)?;
                self.adopt(&rx, &tx, bus)
            }
            Moment::BeforeSafeOp => {
                let granted = bus.image_sizes();
                if granted.0 < self.mapped.0 || granted.1 < self.mapped.1 {
                    return Err(format!(
                        "the ring grants {granted:?} bytes (in, out), the safety project maps \
                         {:?}",
                        self.mapped
                    ));
                }
                // The sync manager may carry bytes no entry claims; they are taken.
                self.sizes = granted;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        debug_assert_eq!(inputs.len(), self.sizes.0);
        // Whole: bind and startup hold the standard inputs to at most 64 bits.
        let levels = read_bits(inputs, self.layout.inputs);
        let fell = self.trigger_fell(levels, io);
        for (target, wired) in self.wired.iter().enumerate() {
            let target = target as Local;
            let number = |block: usize, info: Info| {
                let (state, diag) = self.block_fields[block];
                let field = match info {
                    Info::State => state,
                    Info::Diagnosis => diag,
                };
                Value::whole(read_bits(inputs, field) as i32)
            };
            match *wired {
                Wired::Input { channel } => {
                    io.set(target, Value::Digital(levels >> channel & 1 != 0))
                }
                Wired::Output { .. } => io.touch(target),
                Wired::Block { block, info } => io.set(target, number(block, info)),
                Wired::BlockAtStop { block, info } => {
                    if fell {
                        io.set(target, number(block, info));
                    }
                }
                Wired::InputAtStop { channel, inverted } => {
                    if fell {
                        io.set(target, Value::Digital((levels >> channel & 1 != 0) != inverted));
                    }
                }
            }
        }
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let Some(&Wired::Output { channel }) = self.wired.get(usize::from(target)) else {
            return Err(Reason::ReadOnly);
        };
        if value.digital()? {
            self.output_levels |= 1 << channel;
        } else {
            self.output_levels &= !(1 << channel);
        }
        io.set(target, value);
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        debug_assert_eq!(outputs.len(), self.sizes.1);
        write_bits(outputs, self.layout.outputs, self.output_levels);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An example input mapping: one function block's state and diagnosis, then two device
    /// status bytes, with no standard signals.
    fn example_tx() -> Pdos {
        vec![
            pdo(0x1BF1, vec![0xF188_0E08, 0xF18C_0E10]),
            pdo(0x1BFF, vec![0xF100_0108, 0xF100_0208]),
        ]
    }

    fn pdo(index: u16, mapping: Vec<u32>) -> Pdo {
        Pdo { index, mapping }
    }

    fn entry(index: u16, subindex: u8, bit_offset: usize, bits: usize) -> Entry {
        Entry {
            index,
            subindex,
            bit_offset,
            bits,
        }
    }

    fn at(index: u16, subindex: u8) -> EntryAddress {
        EntryAddress { index, subindex }
    }

    #[test]
    fn every_mapped_entry_is_listed_at_its_offset_in_image_order() {
        assert_eq!(
            entries(&example_tx()),
            [
                entry(0xF188, 0x0E, 0, 8),
                entry(0xF18C, 0x0E, 8, 16),
                entry(0xF100, 1, 24, 8),
                entry(0xF100, 2, 32, 8),
            ]
        );
    }

    #[test]
    fn padding_is_left_out_of_the_entries_but_still_shifts_what_follows() {
        let rx = vec![pdo(0x17F0, vec![0x0000_0004, 0xF788_0008])];
        assert_eq!(entries(&rx), [entry(0xF788, 0, 4, 8)]);
    }

    #[test]
    fn the_input_image_covers_every_mapped_bit_in_whole_bytes() {
        assert_eq!(image_bytes(&entries(&example_tx())), 5);
        let mut tx = example_tx();
        tx.push(pdo(0x1BFA, vec![0xF689_0101]));
        assert_eq!(image_bytes(&entries(&tx)), 6);
        assert_eq!(image_bytes(&[]), 0);
    }

    #[test]
    fn an_entry_the_project_does_not_map_is_refused_by_name() {
        let problem = entry_of(&entries(&example_tx()), at(0xF100, 3)).unwrap_err();
        assert!(problem.contains("0xF100:03"), "{problem}");
    }

    #[test]
    fn an_entry_mapped_twice_is_refused() {
        let tx = vec![
            pdo(0x1BFF, vec![0xF100_0108]),
            pdo(0x1BFE, vec![0xF100_0108]),
        ];
        let problem = entry_of(&entries(&tx), at(0xF100, 1)).unwrap_err();
        assert!(problem.contains("mapped twice"), "{problem}");
    }

    /// The rig's mapping, as its start-up log listed it on 2026-12-03 with the rebuilt safety
    /// project: the logic's standard outputs as one 32-bit entry, seven function blocks' state
    /// and diagnosis as separate entries (subindexes 0E-14), and the device status.
    fn rig_tx() -> Pdos {
        vec![
            pdo(0x1BF0, vec![0xF688_0020]),
            pdo(
                0x1BF1,
                (0x0E..=0x14)
                    .flat_map(|fb: u32| [0xF188_0008 | fb << 8, 0xF18C_0010 | fb << 8])
                    .collect(),
            ),
            pdo(0x1BFF, vec![0xF100_0108, 0xF100_0208]),
        ]
    }

    /// The rig's output mapping: the logic's standard inputs as one 8-bit entry, then padding.
    fn rig_rx() -> Pdos {
        vec![
            pdo(0x17F0, vec![0xF788_0008]),
            pdo(0x17FF, vec![0x0000_0010]),
        ]
    }

    #[test]
    fn the_rigs_standard_signals_are_its_two_packed_entries() {
        let layout = layout(&rig_rx(), &rig_tx(), 32, 8).unwrap();
        assert_eq!(
            layout.inputs,
            Field {
                bit_offset: 0,
                bits: 32
            }
        );
        assert_eq!(
            layout.outputs,
            Field {
                bit_offset: 0,
                bits: 8
            }
        );
    }

    /// The rig's input mapping with safety program v5, as its start-up log listed it on
    /// 2026-12-09: the standard outputs widened to 40 bits (33 signals, 7 padding), and the
    /// seven blocks' info data moved to subindexes 0F-15.
    fn rig_tx_v5() -> Pdos {
        vec![
            pdo(0x1BF0, vec![0xF688_0028]),
            pdo(
                0x1BF1,
                (0x0F..=0x15)
                    .flat_map(|fb: u32| [0xF188_0008 | fb << 8, 0xF18C_0010 | fb << 8])
                    .collect(),
            ),
            pdo(0x1BFF, vec![0xF100_0108, 0xF100_0208]),
        ]
    }

    #[test]
    fn the_v5_mapping_is_refused_against_the_v3_count() {
        let problem = layout(&rig_rx(), &rig_tx_v5(), 32, 8).unwrap_err();
        assert!(problem.contains("maps 40 bits of 0xF688"), "{problem}");
    }

    /// A block whose state is 0xF188:`fb` and diagnosis 0xF18C:`fb`, as the rig maps them.
    fn block(name: &str, fb: u8) -> BlockSpec {
        BlockSpec {
            context: name.to_owned(),
            state: at(0xF188, fb),
            diag: at(0xF18C, fb),
        }
    }

    #[test]
    fn a_declared_block_the_project_maps_is_taken() {
        assert!(resolve_blocks(&entries(&example_tx()), &[block("FB1", 0x0E)]).is_ok());
    }

    #[test]
    fn the_rigs_seven_blocks_are_taken() {
        let blocks: Vec<_> = (0x0E..=0x14)
            .map(|fb| block(&format!("FB{fb}"), fb))
            .collect();
        assert!(resolve_blocks(&entries(&rig_tx()), &blocks).is_ok());
    }

    #[test]
    fn a_block_entry_the_project_does_not_map_is_refused_by_the_blocks_name() {
        let problem = resolve_blocks(&entries(&example_tx()), &[block("FB2", 0x0F)]).unwrap_err();
        assert!(problem.contains("FB2"), "{problem}");
        assert!(problem.contains("0xF188:0F"), "{problem}");
    }

    #[test]
    fn a_block_entry_of_the_wrong_width_is_refused() {
        // State and diagnosis swapped: both entries are mapped, neither at its width.
        let swapped = BlockSpec {
            context: "FB1".to_owned(),
            state: at(0xF18C, 0x0E),
            diag: at(0xF188, 0x0E),
        };
        let problem = resolve_blocks(&entries(&example_tx()), &[swapped]).unwrap_err();
        assert!(problem.contains("16 bits, where a state is 8"), "{problem}");
    }

    /// The example mapping with 8 standard inputs behind the function block's info data.
    fn example_tx_with_standard_inputs() -> Pdos {
        let mut tx = example_tx();
        tx.insert(1, pdo(0x1BF0, vec![0xF688_0008]));
        tx
    }

    #[test]
    fn standard_inputs_are_found_behind_whatever_precedes_them() {
        let layout = layout(&rig_rx(), &example_tx_with_standard_inputs(), 8, 8).unwrap();
        assert_eq!(
            layout.inputs,
            Field {
                bit_offset: 24,
                bits: 8
            }
        );
    }

    #[test]
    fn a_count_the_safety_project_does_not_map_is_refused() {
        // The count is the entry's width, unused bits included: 29 against 32 mapped.
        assert!(layout(&rig_rx(), &rig_tx(), 29, 8).is_err());
        // Declared inputs, but this project sends no standard signals back.
        assert!(layout(&rig_rx(), &example_tx(), 2, 8).is_err());
    }

    #[test]
    fn a_count_of_zero_matches_an_object_the_project_does_not_map() {
        assert_eq!(layout(&rig_rx(), &example_tx(), 0, 8).unwrap().inputs.bits, 0);
    }

    #[test]
    fn the_refusal_names_the_object_whose_width_disagrees() {
        let problem = layout(&rig_rx(), &rig_tx(), 32, 3).unwrap_err();
        assert!(problem.contains("0xF788"), "{problem}");
    }

    #[test]
    fn the_refusal_names_an_object_the_project_does_not_map() {
        let problem = layout(&rig_rx(), &example_tx(), 2, 8).unwrap_err();
        assert!(problem.contains("0xF688"), "{problem}");
    }

    #[test]
    fn the_log_shows_padding_as_padding() {
        let lines = mapping_lines("output", &rig_rx());
        assert!(
            lines[3].ends_with("output PDO 0x17FF:01 = 0x00000010 (padding, 16 bits)"),
            "{}",
            lines[3]
        );
    }

    #[test]
    fn standard_signals_mapped_twice_are_refused() {
        let mut tx = rig_tx();
        tx.push(pdo(0x1BFE, vec![0xF688_0020]));
        let problem = layout(&rig_rx(), &tx, 32, 8).unwrap_err();
        assert!(problem.contains("0xF688 is mapped twice"), "{problem}");
    }

    #[test]
    fn bits_at_an_unaligned_offset_round_trip_without_touching_their_neighbours() {
        let field = Field {
            bit_offset: 5,
            bits: 9,
        };
        let mut image = [0xFF_u8; 3];
        write_bits(&mut image, field, 0);
        // Bits 0-4 and 14-23 are outside the field and stay set.
        assert_eq!(image, [0b0001_1111, 0b1100_0000, 0xFF]);
        write_bits(&mut image, field, 0b1_0110_1001);
        assert_eq!(read_bits(&image, field), 0b1_0110_1001);
    }

    #[test]
    fn a_field_with_no_bits_reads_as_nothing_and_writes_nothing() {
        let field = Field {
            bit_offset: 0,
            bits: 0,
        };
        let mut image = [0xA5_u8];
        write_bits(&mut image, field, u32::MAX);
        assert_eq!(image, [0xA5]);
        assert_eq!(read_bits(&image, field), 0);
    }

    #[test]
    fn an_entry_address_is_read_as_the_log_writes_it() {
        assert_eq!(
            EntryAddress::try_from("0xF188:0F".to_owned()),
            Ok(at(0xF188, 0x0F))
        );
        assert!(EntryAddress::try_from("F188:0F".to_owned()).is_err());
        assert!(EntryAddress::try_from("0xF188".to_owned()).is_err());
    }
}
