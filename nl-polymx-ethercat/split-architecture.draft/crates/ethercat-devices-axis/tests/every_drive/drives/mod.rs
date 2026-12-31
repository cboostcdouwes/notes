//! What the tests of every drive have to know of one drive. A new drive gets a file here, and its
//! name in the `#[values]` of those tests.

mod ecomodul;
mod ix7nh;

pub use ecomodul::Ecomodul;
pub use ix7nh::Ix7nh;

use ethercat_machine_file::Families;
use ethercat_realtime::HomingMethod;
use ethercat_testkit::SimDevice;

pub trait DriveUnderTest: Copy + 'static {
    type Simulated: SimDevice;

    /// The driver.
    fn families() -> Families;

    /// The entry of the drive in a machine file, below its position.
    const DEVICE: &'static str;
    /// The signal of its axis there, below its device and kind, with a homing the drive has.
    const SIGNAL: &'static str;
    /// All that the file can state of what a homing uses, as `path = value` each.
    const USED_BY_HOMINGS: &'static [&'static str];

    /// How many kinds of homing method the drive has.
    const KINDS_OF_HOMING: usize = HomingMethod::KINDS;

    /// The drive, whose homing takes `homing_periods` and ends at position 0.
    fn simulated(homing_periods: u32) -> Self::Simulated;

    fn fault(simulated: &mut Self::Simulated);
    fn lose_power(simulated: &mut Self::Simulated);
    fn fail_next_homing(simulated: &mut Self::Simulated);
    /// Whether the drive acts on what it is sent, from now on.
    fn act(simulated: &mut Self::Simulated, acts: bool);
    fn powered(simulated: &Self::Simulated) -> bool;

    /// Whether this controlword asks the axis to brake and stand.
    fn asks_to_stand(controlword: u16) -> bool;
    /// The speed of the last move the drive took, until it has another set-point.
    fn move_speed(simulated: &Self::Simulated) -> Option<u32>;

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
