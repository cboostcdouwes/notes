//! Shaped after the EK1960 driver's needs: the layout is read from the device at startup and
//! checked against the machine file; inputs and function blocks are targets of one device.
use crate::core_seam::*;

pub struct SafetyPlc;
pub const IDENTITY: Identity = Identity { vendor: 2, product: 0x07a8_3052 };

impl Factory for SafetyPlc {
    fn models(&self) -> Vec<(&'static str, Identity)> {
        vec![("EK1960", IDENTITY)]
    }

    /// `inputs = "Start,Stop"`, `blocks = "EStop,Door"`
    fn bind(&self, _model: &str, config: &Table, binder: &mut Binder) -> Result<Box<dyn Device>, String> {
        let names = |key: &str| config.get(key).map(|list| list.split(',').collect::<Vec<_>>()).unwrap_or_default();
        let inputs = names("inputs").iter().map(|name| binder.target(name, "digital_in")).collect();
        let blocks = names("blocks").iter().map(|name| binder.target(name, "safety_block")).collect();
        Ok(Box::new(Plc { inputs, blocks, input_bytes: 0, image: Image { inputs: 0, outputs: 0 } }))
    }
}

struct Plc {
    inputs: Vec<Local>,
    blocks: Vec<Local>,
    /// Bytes of standard inputs before the block bytes, as the device reported them.
    input_bytes: usize,
    image: Image,
}

impl Device for Plc {
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        if moment == Moment::PreOp {
            // Entry 1: bit length of the standard inputs. Entry 2: number of function blocks.
            let input_bits = usize::from(ring.sdo_read(0xf688, 0)?[0]);
            let blocks = usize::from(ring.sdo_read(0xf100, 0)?[0]);
            if input_bits < self.inputs.len() {
                return Err(format!("the safety program has {input_bits} inputs, the machine file names {}", self.inputs.len()));
            }
            if blocks != self.blocks.len() {
                return Err(format!("the safety program has {blocks} function blocks, the machine file names {}", self.blocks.len()));
            }
            self.input_bytes = input_bits.div_ceil(8);
            self.image = Image { inputs: self.input_bytes + 2 * blocks, outputs: 0 };
        }
        Ok(())
    }

    fn image(&self) -> Image {
        self.image
    }

    fn decode(&mut self, inputs: &[u8], out: &mut Readings<'_>) {
        for (bit, target) in self.inputs.iter().enumerate() {
            out.set(*target, Value::Digital(inputs[bit / 8] & (1 << (bit % 8)) != 0));
        }
        for (target, bytes) in self.blocks.iter().zip(inputs[self.input_bytes..].chunks_exact(2)) {
            out.set(*target, Value::Block { state: bytes[0], diagnosis: bytes[1] });
        }
    }
}
