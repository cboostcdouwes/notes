use super::DriveUnderTest;
use ethercat_devices_axis::ix7nh::{Ix7nhFactory, SimIx7nh};
use ethercat_machine_file::Families;
use ethercat_realtime::{AxisSetup, Homing, HomingMethod, Side};

#[derive(Debug, Clone, Copy)]
pub struct Ix7nh;

impl DriveUnderTest for Ix7nh {
    type Simulated = SimIx7nh;

    fn families() -> Families {
        Families::new().family(Ix7nhFactory)
    }

    const DEVICE: &'static str = r#"model = "iX7NH""#;
    const WIRED: &'static [&'static str] = &[
        "positive_limit = { input = 1, normally_closed = false }",
        "negative_limit = { input = 2, normally_closed = false }",
    ];
    const SIGNAL: &'static [&'static str] = &["stopper = { torque_percent = 30, hold_ms = 100 }"];
    const SIGNAL_OF_ITS_HOMING: &'static [&'static str] = Self::SIGNAL;

    /// None at a home switch that is on to the end of the travel.
    const KINDS_OF_HOMING: usize = HomingMethod::KINDS - 1;

    fn setup() -> AxisSetup {
        let homing = Homing::new(HomingMethod::Stop { at: Side::Negative, at_index_pulse: false }, 50_000.0);
        AxisSetup::default().homing(homing.zero_speed(10_000.0)).position_window(1000.0)
    }

    fn simulated(homing_periods: u32) -> SimIx7nh {
        let mut drive = SimIx7nh::new();
        drive.homing_periods = homing_periods;
        drive
    }

    fn fault(drive: &mut SimIx7nh) {
        drive.inject_fault(0x51);
    }

    fn lose_power(drive: &mut SimIx7nh) {
        drive.drop_power();
    }

    fn fail_next_homing(drive: &mut SimIx7nh) {
        drive.fail_next_homing();
    }

    fn act(drive: &mut SimIx7nh, acts: bool) {
        drive.set_answering(acts);
    }

    fn powered(drive: &SimIx7nh) -> bool {
        drive.powered()
    }

    const OPEN_CIRCUIT: Option<fn(&mut SimIx7nh, bool)> = Some(SimIx7nh::set_sto_open);
    const HIDE_STATUS_BITS: Option<fn(&mut SimIx7nh, u16)> = Some(SimIx7nh::hide_status_bits);

    /// It still shows a homing as attained after it left the homing mode, so many times.
    fn behave(drive: &mut SimIx7nh, degree: u32) {
        drive.keep_homing_attained(degree);
    }
}
