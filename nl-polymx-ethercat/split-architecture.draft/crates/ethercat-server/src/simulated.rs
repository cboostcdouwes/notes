//! What `--sim` runs on: the machine's ring, simulated.

use crate::RunError;
use crate::running::start_on;
use ethercat_machine_file::{Families, Machine, NotSimulated};
use ethercat_port::Port;
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, SimBus, SimDevice, SimHandle};
use ethercat_recorder::RingRecording;

/// The simulated devices a server runs on when its arguments ask for them in place of a ring.
pub struct SimulatedRing<'a>(Source<'a>);

enum Source<'a> {
    TheFile(&'a Families),
    TheMachine(Vec<Box<dyn SimDevice>>),
}

/// What keeps a simulated ring until the server ends.
pub(crate) type Kept = SimHandle;

impl<'a> SimulatedRing<'a> {
    /// One simulated device per device the machine file declares, as these families offer
    /// them. What every machine gets without code of its own.
    pub fn of_the_file(families: &'a Families) -> SimulatedRing<'a> {
        SimulatedRing(Source::TheFile(families))
    }

    /// The machine's own simulated devices, in ring order, in place of those the families
    /// offer: for a machine that couples its devices to a model of the machine as a whole.
    pub fn of_the_machine(devices: Vec<Box<dyn SimDevice>>) -> SimulatedRing<'static> {
        SimulatedRing(Source::TheMachine(devices))
    }

    /// Whether this build can run on simulated devices: it can.
    pub(crate) fn in_this_build() -> Result<(), RunError> {
        Ok(())
    }

    /// Starts the realtime part on the simulated ring.
    pub(crate) fn start(
        self,
        config: Config,
        file: &Machine,
        realtime: RealtimeConfig,
        recording: Option<&RingRecording>,
    ) -> Result<(Port, CycleThread, Kept), RunError> {
        let devices = match self.0 {
            Source::TheFile(families) => {
                let missing = |missing: Vec<NotSimulated>| {
                    RunError::SimulatedRing(missing.iter().map(ToString::to_string).collect())
                };
                families.simulated_ring(file).map_err(missing)?
            }
            Source::TheMachine(devices) => devices,
        };
        let (bus, ring) = SimBus::with_ring(devices, config.period());
        let (port, cycle) = start_on(bus, config, realtime, recording)?;
        Ok((port, cycle, ring))
    }
}
