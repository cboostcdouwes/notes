//! A move by a distance on an axis whose driver states that its drive makes such a move itself:
//! what the cycle does with the command before that driver gets it. No drive of the draft's
//! drivers moves by a distance, so the driver here stands in for one: it reports where its
//! axis stands and keeps what reaches it.

use ethercat_port::axis_part::{MOVE_ACCELERATION, MOVE_SPEED};
use ethercat_port::{AxisCommand, AxisFeature, AxisRefusal, AxisState, Limits, Outcome, Quantity, Reason, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisReading, AxisTargetSetup, Binder, Capabilities, Config, Device, DeviceIo, Factory, Identity,
    Local, MoveRates, Scale, Signal, SimDevice,
};
use ethercat_testkit::{Rig, ring};
use std::num::NonZeroI32;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MODEL: &str = "MOVES-BY";
const AXIS: &str = "Table";

/// The move the driver accepted last, with the speed and the acceleration it came with.
type Accepted = Arc<Mutex<Option<(AxisCommand, Option<MoveRates>)>>>;

/// The driver of a drive that moves to positions and by distances. Its axis stands at
/// `stands_at`, in the drive's units, whatever it is commanded.
#[derive(Clone)]
struct MovingByItself {
    stands_at: i32,
    accepted: Accepted,
}

impl MovingByItself {
    fn standing_at(stands_at: i32) -> MovingByItself {
        MovingByItself { stands_at, accepted: Accepted::default() }
    }
}

impl Factory for MovingByItself {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            binder.output(entry, Value::Axis(AxisState::NotHomed))?;
        }
        Ok(Box::new(self.clone()))
    }
}

/// The driver's one target.
const THE_AXIS: Local = 0;

impl Device for MovingByItself {
    fn configure_axis(&mut self, _axis: Local, _setup: &AxisTargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = &[AxisFeature::Positioning, AxisFeature::RelativePositioning];
        Ok(capabilities)
    }

    fn decode(&mut self, _inputs: &[u8], io: &mut DeviceIo) {
        let standing =
            AxisReading { state: AxisState::Idle, position: self.stands_at, referenced: true, ..AxisReading::INITIAL };
        io.set_axis(THE_AXIS, standing);
    }

    fn apply(&mut self, _target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        if let Value::AxisCommand(command @ (AxisCommand::MoveTo { .. } | AxisCommand::MoveBy { .. })) = value {
            *self.accepted.lock().unwrap() = Some((command, io.move_rates()));
        }
        Ok(())
    }
}

struct SimMovesBy;

impl SimDevice for SimMovesBy {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.into(), vendor: 1, product: 1, revision: 1 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (0, 0)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: Duration) {}
}

/// The highest speed and acceleration the test's machine states, in the axis's unit.
const SPEED: i32 = 100;
const ACCELERATION: i32 = 1000;

/// The machine's configuration with the axis on `driver`, its highest speed and acceleration
/// stated.
fn with(driver: &MovingByItself) -> Config {
    let mut config = Config::new("moves by", Duration::from_millis(1));
    config.device(0, MODEL, driver.clone(), (), vec![Signal::new(AXIS, ())]);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Speed, Limits::between(1, SPEED));
    config.limit(axis, Quantity::Acceleration, Limits::between(1, ACCELERATION));
    config
}

/// The machine started and stepped until the axis has reported where it stands.
fn started(config: Config) -> Rig {
    let mut rig = Rig::start(config, ring![SimMovesBy]).expect("the machine starts");
    rig.steps(2);
    rig
}

fn by(distance: i32) -> AxisCommand {
    AxisCommand::MoveBy { distance: distance.into() }
}

fn outcome(rig: &mut Rig, command: AxisCommand) -> Option<Outcome> {
    rig.command(AXIS, Value::AxisCommand(command))
}

const OUT_OF_RANGE: Option<Outcome> = Some(Outcome::Rejected(Reason::OutOfRange));

#[test]
fn the_driver_gets_the_distance_in_the_drives_units_and_no_position() {
    let driver = MovingByItself::standing_at(0);
    let mut config = with(&driver);
    let axis = config.axis(AXIS);
    // The drive counts ten to the unit, the other way round.
    config.convert(axis, Scale::new(NonZeroI32::new(-10).unwrap(), "mm"));
    let mut rig = started(config);
    assert_eq!(outcome(&mut rig, by(3)), Some(Outcome::Applied));
    let (accepted, _) = driver.accepted.lock().unwrap().expect("the driver accepted a move");
    assert_eq!(accepted, by(-30));
}

#[test]
fn the_move_is_made_with_the_axis_two_settings_and_refused_while_one_holds_none() {
    let driver = MovingByItself::standing_at(0);
    let mut config = Config::new("moves by", Duration::from_millis(1));
    config.device(0, MODEL, driver.clone(), (), vec![Signal::new(AXIS, ())]);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Acceleration, Limits::between(1, ACCELERATION));
    let mut rig = started(config);

    let unset = Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SpeedNotStated)));
    assert_eq!(outcome(&mut rig, by(3)), unset);
    assert!(driver.accepted.lock().unwrap().is_none());

    let written = rig.command(&format!("{AXIS}.{MOVE_SPEED}"), Value::Float(Some(7.0)));
    assert_eq!(written, Some(Outcome::Applied));
    assert_eq!(outcome(&mut rig, by(3)), Some(Outcome::Applied));
    let (_, rates) = driver.accepted.lock().unwrap().expect("the driver accepted a move");
    let Value::Float(Some(acceleration)) = rig.reading(&format!("{AXIS}.{MOVE_ACCELERATION}")).value else {
        panic!("the acceleration setting holds no value");
    };
    assert_eq!(rates.map(|rates| (rates.speed, f64::from(rates.acceleration))), Some((7, acceleration)));
}

#[test]
fn a_move_that_ends_outside_the_axis_positions_is_rejected_and_does_not_reach_the_driver() {
    const STANDS_AT: i32 = 4;
    let travel = Limits::between(0, 12);
    let driver = MovingByItself::standing_at(STANDS_AT);
    let mut config = with(&driver);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Position, travel);
    let mut rig = started(config);
    let left = travel.max.unwrap() as i32 - STANDS_AT;

    assert_eq!(outcome(&mut rig, by(left + 1)), OUT_OF_RANGE);
    assert_eq!(outcome(&mut rig, by(-STANDS_AT - 1)), OUT_OF_RANGE);
    assert!(driver.accepted.lock().unwrap().is_none());
    assert_eq!(outcome(&mut rig, by(left)), Some(Outcome::Applied));
    // From the end of that move no further distance is left.
    rig.step();
    assert_eq!(outcome(&mut rig, by(1)), OUT_OF_RANGE);
    assert_eq!(outcome(&mut rig, by(i32::MAX)), OUT_OF_RANGE);
    assert_eq!(driver.accepted.lock().unwrap().map(|(command, _)| command), Some(by(left)));
}
