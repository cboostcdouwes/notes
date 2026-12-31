//! Built without the feature `simulated-ring`: the server has no simulated ring, and `--sim`
//! is refused.

use crate::RunError;
use ethercat_machine_file::{Families, Machine};
use ethercat_port::Port;
use ethercat_realtime::{Config, CycleThread, RealtimeConfig};
use ethercat_recorder::RingRecording;
use std::marker::PhantomData;

/// The simulated devices a server runs on when its arguments ask for them in place of a ring.
/// This build has none.
pub struct SimulatedRing<'a>(PhantomData<&'a Families>);

/// What keeps a simulated ring until the server ends: never made in this build.
pub(crate) type Kept = std::convert::Infallible;

impl<'a> SimulatedRing<'a> {
    /// The simulated ring of the machine file. A build with the feature `simulated-ring` makes
    /// it from what these families offer.
    pub fn of_the_file(_families: &'a Families) -> SimulatedRing<'a> {
        SimulatedRing(PhantomData)
    }

    /// Whether this build can run on simulated devices: it cannot.
    pub(crate) fn in_this_build() -> Result<(), RunError> {
        Err(RunError::NoSimulatedRing)
    }

    pub(crate) fn start(
        self,
        _config: Config,
        _file: &Machine,
        _realtime: RealtimeConfig,
        _recording: Option<&RingRecording>,
    ) -> Result<(Port, CycleThread, Kept), RunError> {
        Err(RunError::NoSimulatedRing)
    }
}
