//! Simple terminals: one data-driven device for all of them. A new terminal model is a row.
use crate::core_seam::*;

pub struct Profile {
    pub name: &'static str,
    pub identity: Identity,
    pub kind: &'static str,
    pub image: Image,
    pub init_sdo: &'static [(u16, u8, &'static [u8])],
}

const BECKHOFF: u32 = 2;
pub static PROFILES: &[Profile] = &[
    Profile { name: "EL1008", identity: Identity { vendor: BECKHOFF, product: 0x03f0_3052 }, kind: "digital_in", image: Image { inputs: 1, outputs: 0 }, init_sdo: &[] },
    Profile { name: "EL2008", identity: Identity { vendor: BECKHOFF, product: 0x07d8_3052 }, kind: "digital_out", image: Image { inputs: 0, outputs: 1 }, init_sdo: &[] },
    Profile { name: "EL4002", identity: Identity { vendor: BECKHOFF, product: 0x0fa2_3052 }, kind: "analog_out", image: Image { inputs: 0, outputs: 4 }, init_sdo: &[(0x8000, 0x05, &[1])] },
];

pub struct Terminals;

impl Factory for Terminals {
    fn models(&self) -> Vec<(&'static str, Identity)> {
        PROFILES.iter().map(|profile| (profile.name, profile.identity)).collect()
    }

    /// `channels = "0:Green,2:FlipperUp"`
    fn bind(&self, model: &str, config: &Table, binder: &mut Binder) -> Result<Box<dyn Device>, String> {
        let profile = PROFILES.iter().find(|profile| profile.name == model).expect("listed in models()");
        let mut channels = Vec::new();
        for pair in config.get("channels").ok_or("channels is missing")?.split(',') {
            let (channel, name) = pair.split_once(':').ok_or("expected channel:name")?;
            channels.push(channel.parse::<u8>().map_err(|error| error.to_string())?);
            binder.target(name, profile.kind);
        }
        Ok(Box::new(Terminal { profile, channels, levels: 0, counts: [0; 2] }))
    }
}

struct Terminal {
    profile: &'static Profile,
    /// Channel per target.
    channels: Vec<u8>,
    levels: u8,
    counts: [i16; 2],
}

impl Device for Terminal {
    fn startup(&mut self, moment: Moment, ring: &mut dyn Startup) -> Result<(), String> {
        if moment == Moment::PreOp {
            for (index, sub, data) in self.profile.init_sdo {
                ring.sdo_write(*index, *sub, data)?;
            }
        }
        Ok(())
    }

    fn image(&self) -> Image {
        self.profile.image
    }

    fn decode(&mut self, inputs: &[u8], out: &mut Readings<'_>) {
        for (target, channel) in self.channels.iter().enumerate() {
            let value = match self.profile.kind {
                "digital_in" => Value::Digital(inputs[0] & (1 << channel) != 0),
                "digital_out" => Value::Digital(self.levels & (1 << channel) != 0),
                _ => Value::Analog(self.counts[usize::from(*channel)]),
            };
            out.set(Local(target as u16), value);
        }
    }

    fn apply(&mut self, target: Local, value: Value) -> Result<(), &'static str> {
        let channel = self.channels[usize::from(target.0)];
        match (self.profile.kind, value) {
            ("digital_out", Value::Digital(true)) => self.levels |= 1 << channel,
            ("digital_out", Value::Digital(false)) => self.levels &= !(1 << channel),
            ("analog_out", Value::Analog(counts)) => self.counts[usize::from(channel)] = counts,
            ("digital_in", _) => return Err("read-only"),
            _ => return Err("wrong kind of value"),
        }
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        match self.profile.kind {
            "digital_out" => outputs[0] = self.levels,
            "analog_out" => {
                for (word, count) in outputs.chunks_exact_mut(2).zip(self.counts) {
                    word.copy_from_slice(&count.to_le_bytes());
                }
            }
            _ => {}
        }
    }
}
