//! A move by a distance on an axis whose driver states that its drive makes such a move itself:
//! what the cycle does with the command before that driver gets it. No drive of the draft's
//! drivers moves by a distance, so the driver here stands in for one: it reports where its
//! axis stands and keeps what reaches it.

use ethercat_port::axis_part::{MOVE_ACCELERATION, MOVE_SPEED};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Limits, Outcome, Quantity, Reason, TargetKind,
    Value,
};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisMode, AxisReading, AxisSetup, Binder, Capabilities, Config, Device,
    DeviceIo, Factory, Identity, Local, MoveRates, Refusal, Scale, Signal, SimDevice, TargetSetup,
};
use ethercat_testkit::{Rig, ring};
use std::num::{NonZeroI32, NonZeroU32};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MODEL: &str = "MOVES-BY";
const AXIS: &str = "Table";

/// The move the driver took last, with the speed and the acceleration it came with.
type Taken = Arc<Mutex<Option<(AxisCommand, Option<MoveRates>)>>>;

/// The driver of a drive that moves to positions and by distances. Its axis stands at
/// `stands_at`, in the drive's units, whatever it is commanded.
#[derive(Clone)]
struct MovingByItself {
    features: &'static [AxisFeature],
    stands_at: i32,
    taken: Taken,
}

const BOTH_MOVES: &[AxisFeature] = &[AxisFeature::Positioning, AxisFeature::RelativePositioning];

impl MovingByItself {
    fn standing_at(stands_at: i32) -> MovingByItself {
        MovingByItself {
            features: BOTH_MOVES,
            stands_at,
            taken: Taken::default(),
        }
    }
}

impl Factory for MovingByItself {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn is(&self, model: &str, found: &Identity) -> bool {
        found.name == model
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            binder.target(entry, TargetKind::Axis, Value::Axis(AxisState::NotHomed))?;
        }
        Ok(Box::new(self.clone()))
    }
}

/// The driver's one target.
const THE_AXIS: Local = 0;

impl Device for MovingByItself {
    fn configure(&mut self, _target: Local, _setup: &TargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = self.features;
        capabilities.wraps = true;
        Ok(capabilities)
    }

    fn decode(&mut self, _inputs: &[u8], io: &mut DeviceIo) {
        let standing = AxisReading {
            state: AxisState::Idle,
            position: self.stands_at,
            referenced: true,
            ..AxisReading::INITIAL
        };
        io.set_axis(THE_AXIS, standing);
    }

    fn apply(&mut self, _target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        if let Value::AxisCommand(command @ (AxisCommand::MoveTo { .. } | AxisCommand::MoveBy { .. })) = value {
            *self.taken.lock().unwrap() = Some((command, io.move_rates()));
        }
        Ok(())
    }
}

struct SimMovesBy;

impl SimDevice for SimMovesBy {
    fn identity(&self) -> Identity {
        Identity {
            name: MODEL.into(),
            vendor: 1,
            product: 1,
            revision: 1,
        }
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
    config.limit(axis, Quantity::Speed, Limits::between(1, SPEED.into()));
    config.limit(axis, Quantity::Acceleration, Limits::between(1, ACCELERATION.into()));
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
    let (taken, _) = driver.taken.lock().unwrap().expect("the driver took a move");
    assert_eq!(taken, by(-30));
}

#[test]
fn the_move_is_made_with_the_axis_two_settings_and_refused_while_one_holds_none() {
    let driver = MovingByItself::standing_at(0);
    let mut config = Config::new("moves by", Duration::from_millis(1));
    config.device(0, MODEL, driver.clone(), (), vec![Signal::new(AXIS, ())]);
    let axis = config.axis(AXIS);
    config.limit(axis, Quantity::Acceleration, Limits::between(1, ACCELERATION.into()));
    let mut rig = started(config);

    let unset = Some(Outcome::Rejected(Reason::Axis(AxisRefusal::SpeedNotStated)));
    assert_eq!(outcome(&mut rig, by(3)), unset);
    assert!(driver.taken.lock().unwrap().is_none());

    let written = rig.command(&format!("{AXIS}.{MOVE_SPEED}"), Value::Number(7));
    assert_eq!(written, Some(Outcome::Applied));
    assert_eq!(outcome(&mut rig, by(3)), Some(Outcome::Applied));
    let (_, rates) = driver.taken.lock().unwrap().expect("the driver took a move");
    let Value::Number(acceleration) = rig.reading(&format!("{AXIS}.{MOVE_ACCELERATION}")).value else {
        panic!("the acceleration setting holds no number");
    };
    assert_eq!(rates.map(|rates| (rates.speed, i64::from(rates.acceleration))), Some((7, acceleration.into())));
}

#[test]
fn the_move_ends_that_far_from_where_the_last_move_ends_and_from_where_the_axis_stands_after_a_stop() {
    const STANDS_AT: i32 = 4;
    let mut rig = started(with(&MovingByItself::standing_at(STANDS_AT)));
    let ends_at = |rig: &mut Rig| {
        rig.step();
        rig.axis(AXIS).target
    };
    assert_eq!(outcome(&mut rig, by(3)), Some(Outcome::Applied));
    assert_eq!(ends_at(&mut rig), Some(STANDS_AT + 3));
    // The axis has not moved: the next distance counts from the end, not from where it stands.
    assert_eq!(outcome(&mut rig, by(2)), Some(Outcome::Applied));
    assert_eq!(ends_at(&mut rig), Some(STANDS_AT + 3 + 2));

    assert_eq!(outcome(&mut rig, AxisCommand::Stop), Some(Outcome::Applied));
    assert_eq!(ends_at(&mut rig), None);
    assert_eq!(outcome(&mut rig, by(2)), Some(Outcome::Applied));
    assert_eq!(ends_at(&mut rig), Some(STANDS_AT + 2));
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
    let left = i32::try_from(travel.max.unwrap()).unwrap() - STANDS_AT;

    assert_eq!(outcome(&mut rig, by(left + 1)), OUT_OF_RANGE);
    assert_eq!(outcome(&mut rig, by(-STANDS_AT - 1)), OUT_OF_RANGE);
    assert!(driver.taken.lock().unwrap().is_none());
    assert_eq!(outcome(&mut rig, by(left)), Some(Outcome::Applied));
    // From the end of that move no further distance is left.
    rig.step();
    assert_eq!(outcome(&mut rig, by(1)), OUT_OF_RANGE);
    assert_eq!(outcome(&mut rig, by(i32::MAX)), OUT_OF_RANGE);
    assert_eq!(driver.taken.lock().unwrap().map(|(taken, _)| taken), Some(by(left)));
}

#[test]
fn a_guard_sees_where_the_move_ends_and_the_axis_takes_what_the_guard_lets_through() {
    const STANDS_AT: i32 = 4;
    const REACH: i32 = 9;
    let driver = MovingByItself::standing_at(STANDS_AT);
    let mut config = with(&driver);
    let axis = config.axis(AXIS);
    config.on_command("Reach", move |io, command| {
        let Value::AxisCommand(given) = command.value else {
            return Ok(());
        };
        match io.move_end(axis, given) {
            Some(end) if end > REACH.into() => Err(Refusal("beyond the reach")),
            _ => Ok(()),
        }
    });
    let mut rig = started(config);
    let beyond = outcome(&mut rig, by(REACH - STANDS_AT + 1));
    assert!(matches!(beyond, Some(Outcome::Rejected(Reason::Refused { .. }))), "{beyond:?}");
    assert_eq!(outcome(&mut rig, by(REACH - STANDS_AT)), Some(Outcome::Applied));
    assert_eq!(driver.taken.lock().unwrap().map(|(taken, _)| taken), Some(by(REACH - STANDS_AT)));
}

#[test]
fn on_a_rotary_axis_the_move_ends_at_a_place_of_the_turn_and_the_driver_gets_the_whole_distance() {
    const TURN: i32 = 360;
    const STANDS_AT: i32 = 350;
    let driver = MovingByItself::standing_at(STANDS_AT);
    let mut config = with(&driver);
    let axis = config.axis(AXIS);
    let turn = NonZeroU32::new(TURN.unsigned_abs()).unwrap();
    config.configure(axis, AxisSetup::default().mode(AxisMode::Rotary { turn }));
    let mut rig = started(config);
    let far = TURN + 40;
    assert_eq!(outcome(&mut rig, by(far)), Some(Outcome::Applied));
    rig.step();
    assert_eq!(rig.axis(AXIS).target, Some((STANDS_AT + far).rem_euclid(TURN)));
    assert_eq!(driver.taken.lock().unwrap().map(|(taken, _)| taken), Some(by(far)));
}

#[test]
fn an_axis_that_takes_no_other_move_than_by_a_distance_has_its_two_settings_to_write() {
    let only = MovingByItself {
        features: &[AxisFeature::RelativePositioning],
        ..MovingByItself::standing_at(0)
    };
    let mut rig = started(with(&only));
    for part in [MOVE_SPEED, MOVE_ACCELERATION] {
        let setting = format!("{AXIS}.{part}");
        assert_eq!(rig.command(&setting, Value::Number(5)), Some(Outcome::Applied), "{part}");
    }
    let to = AxisCommand::MoveTo { position: 1.0, direction: None };
    assert_eq!(outcome(&mut rig, to), Some(Outcome::Rejected(Reason::NoSuchCommand)));
    assert_eq!(outcome(&mut rig, by(1)), Some(Outcome::Applied));
}
