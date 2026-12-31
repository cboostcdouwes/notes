//! What the tests of every drive have to know of one drive. A new drive gets a file here, and its
//! name in the `#[values]` of those tests.

mod ecomodul;
mod ix7nh;

pub use ecomodul::Ecomodul;
pub use ix7nh::Ix7nh;

use ethercat_machine_file::Families;
use ethercat_realtime::{AxisSetup, HomingMethod};
use ethercat_testkit::SimDevice;

pub trait DriveUnderTest: Copy + 'static {
    type Simulated: SimDevice;

    /// The driver.
    fn families() -> Families;

    /// The entry of the drive in a machine file, below its position.
    const DEVICE: &'static str;
    /// What the entry may state beside that of what is wired to the drive, a line each.
    const WIRED: &'static [&'static str] = &[];
    /// What the signal of its axis may state there beside its device and kind, a line each.
    const SIGNAL: &'static [&'static str];
    /// Those of them that go with [`setup`](Self::setup).
    const SIGNAL_OF_ITS_HOMING: &'static [&'static str];

    /// How many kinds of homing method the drive has.
    const KINDS_OF_HOMING: usize = HomingMethod::KINDS;

    /// With a homing the drive has.
    fn setup() -> AxisSetup;

    /// The drive, whose homing takes `homing_periods` and ends at position 0.
    fn simulated(homing_periods: u32) -> Self::Simulated;

    fn fault(simulated: &mut Self::Simulated);
    fn lose_power(simulated: &mut Self::Simulated);
    fn fail_next_homing(simulated: &mut Self::Simulated);
    /// Whether the drive acts on what it is sent, from now on.
    fn act(simulated: &mut Self::Simulated, acts: bool);
    fn powered(simulated: &Self::Simulated) -> bool;

    // What only some simulated drives do.

    /// It brakes the axis by itself, as at a limit switch.
    const BRAKE: Option<fn(&mut Self::Simulated)> = None;
    /// Its safety circuit opens, or closes.
    const OPEN_CIRCUIT: Option<fn(&mut Self::Simulated, bool)> = None;
    /// Bits of the statusword are missing in one exchange.
    const HIDE_STATUS_BITS: Option<fn(&mut Self::Simulated, u16)> = None;
    /// A way it may behave that no other drive does, in a degree from 0, which is not at all.
    fn behave(_simulated: &mut Self::Simulated, _degree: u32) {}
}
