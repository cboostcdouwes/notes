//! A machine file's simulated ring: one simulated device per device the file declares, as the
//! device families offer them. What a server's `--sim` and the tests run on.

use crate::{DeviceEntry, Families, Machine, read};
use ethercat_realtime::{SimDevice, SimulatedFamily};
use serde::de::DeserializeOwned;

/// What a device family brings beside its drivers: its simulated devices, as the file's tables
/// reach them. Every [`SimulatedFamily`] whose configuration is read from a file has it.
pub trait Simulated {
    /// The simulated device of one `[[device]]` table.
    #[doc(hidden)]
    fn simulated_device(&self, device: &DeviceEntry) -> Result<Box<dyn SimDevice>, String>;
}

impl<F> Simulated for F
where
    F: SimulatedFamily,
    F::Config: DeserializeOwned,
{
    fn simulated_device(&self, device: &DeviceEntry) -> Result<Box<dyn SimDevice>, String> {
        let config = read::<F::Config>(&device.config)?;
        self.simulated(&device.model, &config)
    }
}

/// A ring position the simulated ring has no device for.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotSimulated {
    /// No family offers a simulated device for the model the file declares there.
    #[error("position {position} ({model}) has no simulated device: {why}")]
    NoneOffered {
        position: u16,
        model: String,
        why: String,
    },
    /// The file leaves the position out (`allow_undeclared_devices`), so no model is known.
    #[error("position {position} has no simulated device: the file leaves the position out")]
    LeftOutOfTheFile { position: u16 },
}

impl Families {
    /// The machine's ring, simulated: for every device the file declares, in ring order, the
    /// simulated device its family offers, set up from the device's own table. Every position
    /// up to the last declared one that gets no device is reported.
    pub fn simulated_ring(
        &self,
        machine: &Machine,
    ) -> Result<Vec<Box<dyn SimDevice>>, Vec<NotSimulated>> {
        let mut missing = Vec::new();
        let mut ring = Vec::new();
        let mut next = 0;
        for device in &machine.devices {
            let left_out = next..device.position;
            missing.extend(left_out.map(|position| NotSimulated::LeftOutOfTheFile { position }));
            next = device.position + 1;
            let simulated = match self.of(&device.model) {
                Some(family) => family.simulated_device(device),
                None => Err("no family has this model".to_owned()),
            };
            match simulated {
                Ok(simulated) => ring.push(simulated),
                Err(why) => missing.push(NotSimulated::NoneOffered {
                    position: device.position,
                    model: device.model.clone(),
                    why,
                }),
            }
        }
        match missing.is_empty() {
            true => Ok(ring),
            false => Err(missing),
        }
    }
}
