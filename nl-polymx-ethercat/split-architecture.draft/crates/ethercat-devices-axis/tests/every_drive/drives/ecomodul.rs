use super::DriveUnderTest;
use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_machine_file::Families;
use ethercat_realtime::{AxisSetup, Homing, HomingMethod, Side};

/// The first of its two axes.
#[derive(Debug, Clone, Copy)]
pub struct Ecomodul;

const AXIS: usize = 1;

impl DriveUnderTest for Ecomodul {
    type Simulated = SimEcomodul;

    fn families() -> Families {
        Families::new().family(EcomodulFactory)
    }

    const DEVICE: &'static str = r#"model = "ECOMODUL"
axis.1.increments_per_revolution = 8000"#;
    const SIGNAL: &'static [&'static str] = &[
        "axis = 1",
        "rated_current = 2000",
        "inputs.positive_limit = { input = 1, normally_closed = false }",
        "inputs.negative_limit = { input = 2, normally_closed = false }",
        "inputs.reference = { input = 3, normally_closed = false }",
        "end_stop = { current = 1000, time_ms = 100 }",
    ];
    const SIGNAL_OF_ITS_HOMING: &'static [&'static str] = Self::SIGNAL.split_at(3).0;

    fn setup() -> AxisSetup {
        let method = HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false };
        AxisSetup::default().homing(Homing::new(method, 40_000.0).zero_speed(800.0).acceleration(400_000.0))
    }

    fn simulated(homing_periods: u32) -> SimEcomodul {
        let mut module = SimEcomodul::new();
        module.homing_periods = homing_periods;
        module
    }

    fn fault(module: &mut SimEcomodul) {
        module.inject_fault(AXIS, 0x7305);
    }

    fn lose_power(module: &mut SimEcomodul) {
        module.drop_power(AXIS);
    }

    fn fail_next_homing(module: &mut SimEcomodul) {
        module.fail_next_homing(AXIS);
    }

    fn act(module: &mut SimEcomodul, acts: bool) {
        module.set_answering(acts);
    }

    fn powered(module: &SimEcomodul) -> bool {
        module.powered(AXIS)
    }

    const BRAKE: Option<fn(&mut SimEcomodul)> = Some(|module| module.quick_stop(AXIS));
    const HIDE_STATUS_BITS: Option<fn(&mut SimEcomodul, u16)> = Some(SimEcomodul::hide_status_bits);
}
