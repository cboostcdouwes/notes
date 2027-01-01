//! The two lights as one axis, as a client commands it, on the simulated drive.

mod common;

use common::file;
use ethercat_devices_axis::ecomodul::SimEcomodul;
use ethercat_frontend::{ClientLimits, Clients, NotQueued, start};
use ethercat_port::{AxisCommand, AxisRefusal, AxisState, Outcome, Quantity, Reason, Value};
use ethercat_realtime::RealtimeConfig;
use ethercat_testkit::stepped_cycle::{SharedCycle, SteppedCycle};
use plate_cell_server::{families, machine, ring_with_a_flipper};

const LIFT: &str = "LightLift";
/// Light2 reads this much more than Light1 where the two are level: its sensor is 2 mm lower.
const LOWER: f64 = 2000.0;
const PER_UM: f64 = 8.0;

struct Lift {
    clients: Clients,
    cycle: SharedCycle,
    beat: bool,
}

type Answer = Result<Outcome, NotQueued>;

fn refused(why: AxisRefusal) -> Answer {
    Ok(Outcome::Rejected(Reason::Axis(why)))
}

/// Refused by the lift, before anything was sent.
fn not_sent(why: impl Into<Reason>) -> Answer {
    Err(NotQueued::Rejected { reason: why.into(), command: 0 })
}

impl Lift {
    async fn new() -> Lift {
        let (file, families) = (file(), families());
        let (config, lift) = machine(&file, &families).unwrap();
        let ring = ring_with_a_flipper(&file, &families).unwrap();
        let (port, mut cycle) = SteppedCycle::start(config, ring, &RealtimeConfig::default()).unwrap();
        let clients = start(port, lift, ClientLimits::default()).unwrap();
        let reader = clients.clone();
        cycle.waits_for_the_reader(move || reader.readings(&[]).0);
        cycle.steps(2);
        Lift { clients, cycle: SharedCycle::new(cycle), beat: false }
    }

    async fn homed() -> Lift {
        let mut lift = Lift::new().await;
        assert_eq!(lift.axis(LIFT, AxisCommand::Enable).await, Ok(Outcome::Applied));
        lift.until(|lift| lift.state(LIFT) == AxisState::NotHomed).await;
        assert_eq!(lift.axis(LIFT, AxisCommand::Home).await, Ok(Outcome::Applied));
        assert_eq!(lift.state(LIFT), AxisState::Homing);
        lift.until(|lift| lift.state(LIFT) == AxisState::Idle).await;
        lift
    }

    async fn send(&self, target: &str, value: Value) -> Answer {
        let target = self.clients.description().target(target).expect(target);
        let sent = self.cycle.during(self.clients.send(&[(target, value)])).await?;
        Ok(self.cycle.during(sent.answer()).await.expect("the cycle runs").outcome)
    }

    async fn axis(&self, axis: &str, command: AxisCommand) -> Answer {
        self.send(axis, Value::AxisCommand(command)).await
    }

    async fn to(&self, axis: &str, position: f64) -> Answer {
        self.axis(axis, AxisCommand::MoveTo { position, direction: None }).await
    }

    /// A tenth of a second with a program that shows it is alive.
    async fn steps(&mut self, count: usize) {
        for step in 0..count {
            if step % 8 == 0 {
                self.beat = !self.beat;
                assert_eq!(self.send(common::BEAT, Value::Boolean(self.beat)).await, Ok(Outcome::Applied));
            }
            self.cycle.cycle().step();
        }
    }

    async fn until(&mut self, done: impl Fn(&Lift) -> bool) {
        for _ in 0..10_000 {
            if done(self) {
                return;
            }
            self.steps(1).await;
        }
        panic!("it does not come");
    }

    fn value(&self, name: &str) -> Value {
        let target = self.clients.description().target(name).expect(name);
        self.clients.readings(&[target]).1[0].expect("the machine has it").value
    }

    fn state(&self, axis: &str) -> AxisState {
        match self.value(axis) {
            Value::Axis(state) => state,
            other => panic!("{other:?}"),
        }
    }

    fn amount(&self, name: &str) -> f64 {
        self.value(name).float().expect(name)
    }

    fn drive<R>(&self, look: impl FnOnce(&mut SimEcomodul) -> R) -> R {
        self.cycle.cycle().sim.with_device(common::LIGHTS, look)
    }

    /// Where each light is above its own sensor.
    fn heights(&self) -> [f64; 2] {
        [1, 2].map(|axis| -f64::from(self.drive(|drive| drive.position(axis))) / PER_UM)
    }

    fn unlevel(&self) -> f64 {
        let [first, second] = self.heights();
        (second - LOWER - first).abs()
    }
}

#[tokio::test]
async fn the_lift_is_an_axis_at_the_height_of_light1_over_the_heights_both_lights_reach() {
    let mut lift = Lift::homed().await;
    let description = lift.clients.description().clone();
    let axis = &description.targets[usize::from(description.target(LIFT).unwrap())];
    let travel = axis.limits_of(Quantity::Position).unwrap();
    assert_eq!((travel.min, travel.max, axis.unit.as_deref()), (Some(0.0), Some(76_000.0), Some("um")));
    for (to, answer) in [
        (76_000.0, Ok(Outcome::Applied)),
        (76_000.1, not_sent(Reason::OutOfRange)),
        (-0.1, not_sent(Reason::OutOfRange)),
        (f64::NAN, not_sent(Reason::OutOfRange)),
        (0.0, Ok(Outcome::Applied)),
    ] {
        assert_eq!(lift.to(LIFT, to).await, answer, "{to}");
        lift.until(|lift| lift.state(LIFT) == AxisState::Idle).await;
        if answer.is_ok() {
            assert_eq!(lift.heights(), [to, to + LOWER]);
            assert_eq!((lift.amount("LightLift.position"), lift.amount("LightLift.move_end")), (to, to));
        }
    }
}

#[tokio::test]
async fn once_level_the_lights_stay_level_all_the_way_also_when_a_move_is_replaced_or_stopped() {
    let mut lift = Lift::homed().await;
    assert_eq!(lift.to(LIFT, 1_000.0).await, Ok(Outcome::Applied));
    lift.until(|lift| lift.state(LIFT) == AxisState::Idle).await;
    // One light was last moved alone, and slowly.
    assert_eq!(lift.send("Light2.move_speed", Value::Float(Some(1000.0))).await, Ok(Outcome::Applied));
    assert_eq!(lift.to(LIFT, 9_000.0).await, Ok(Outcome::Applied));
    assert_eq!(lift.amount("LightLift.move_speed"), 1000.0);
    for (speed, to) in [(3000.0, 20_000.0), (5000.0, 5_000.0)] {
        for _ in 0..150 {
            lift.steps(1).await;
            assert!(lift.unlevel() <= 0.25, "{:?}", lift.heights());
        }
        assert_eq!(lift.send("LightLift.move_speed", Value::Float(Some(speed))).await, Ok(Outcome::Applied));
        assert_eq!(lift.to(LIFT, to).await, Ok(Outcome::Applied));
    }
    for _ in 0..50 {
        lift.steps(1).await;
        assert!(lift.unlevel() <= 0.25, "{:?}", lift.heights());
    }
    assert_eq!(lift.axis(LIFT, AxisCommand::Disable).await, not_sent(AxisRefusal::Busy));
    assert_eq!(lift.axis(LIFT, AxisCommand::Stop).await, Ok(Outcome::Applied));
    lift.until(|lift| lift.state(LIFT) == AxisState::Idle).await;
    assert!(lift.unlevel() <= 0.25, "{:?}", lift.heights());
}

#[tokio::test]
async fn each_light_still_moves_alone_and_the_lift_then_brings_them_level() {
    let mut lift = Lift::homed().await;
    assert_eq!(lift.to(LIFT, 10_000.0).await, Ok(Outcome::Applied));
    lift.until(|lift| lift.state(LIFT) == AxisState::Idle).await;
    for (light, to, heights) in [("Light1", 4_000.0, [4_000.0, 12_000.0]), ("Light2", 500.0, [4_000.0, 500.0])] {
        assert_eq!(lift.to(light, to).await, Ok(Outcome::Applied));
        assert_eq!(lift.state(LIFT), AxisState::Moving);
        lift.until(|lift| lift.state(LIFT) == AxisState::Idle).await;
        assert_eq!(lift.heights(), heights);
    }
    assert_eq!(lift.to(LIFT, 6_000.0).await, Ok(Outcome::Applied));
    lift.until(|lift| lift.state(LIFT) == AxisState::Idle).await;
    assert_eq!(lift.heights(), [6_000.0, 8_000.0]);
}

#[tokio::test]
async fn a_light_that_gives_up_the_common_move_takes_the_other_one_with_it() {
    for failing in [1, 2] {
        let mut lift = Lift::homed().await;
        assert_eq!(lift.to(LIFT, 40_000.0).await, Ok(Outcome::Applied));
        lift.steps(200).await;
        lift.drive(|drive| drive.inject_fault(failing, 0x7500));
        lift.steps(150).await;
        let other = ["Light2", "Light1"][failing - 1];
        assert_eq!((lift.state(other), lift.state(LIFT)), (AxisState::Idle, AxisState::Error));
        assert!(lift.heights().iter().all(|height| *height < 20_000.0), "{:?}", lift.heights());
        // No light goes alone for the lift, and the other can still be moved by itself.
        assert_eq!(lift.to(LIFT, 30_000.0).await, not_sent(AxisRefusal::Faulted));
        lift.steps(5).await;
        assert_eq!(lift.state(other), AxisState::Idle);
        assert_eq!(lift.axis(LIFT, AxisCommand::ResetFault).await, Ok(Outcome::Applied));
        lift.steps(20).await;
        assert_eq!(lift.axis(LIFT, AxisCommand::ResetFault).await, not_sent(AxisRefusal::NotFaulted));
        assert_eq!(lift.to(other, 1_000.0).await, Ok(Outcome::Applied));
    }
}

#[tokio::test]
async fn a_light_that_took_a_move_the_other_refused_is_stopped() {
    let mut lift = Lift::homed().await;
    assert_eq!(lift.to(LIFT, 40_000.0).await, Ok(Outcome::Applied));
    // Both move on for the lift to see, and Light2 is sent a move of its own, which its drive has yet
    // to act on when the next one for the lift comes.
    lift.steps(100).await;
    let light2 = lift.clients.description().target("Light2").unwrap();
    let of_its_own = Value::AxisCommand(AxisCommand::MoveTo { position: 30_000.0, direction: None });
    let for_the_lift = Value::AxisCommand(AxisCommand::MoveTo { position: 50_000.0, direction: None });
    let lifts = lift.clients.description().target(LIFT).unwrap();
    let first = lift.clients.send(&[(light2, of_its_own)]).await.unwrap();
    let second = lift.clients.send(&[(lifts, for_the_lift)]).await.unwrap();
    assert_eq!(lift.cycle.during(first.answer()).await.unwrap().outcome, Outcome::Applied);
    assert_eq!(lift.cycle.during(second.answer()).await.unwrap().outcome, refused(AxisRefusal::Busy).unwrap());
    lift.steps(200).await;
    assert_eq!(lift.state("Light1"), AxisState::Idle);
    assert!(lift.heights()[0] < 20_000.0, "{:?}", lift.heights());
}

#[tokio::test]
async fn the_lift_tells_first_what_keeps_it_from_moving() {
    let mut lift = Lift::new().await;
    lift.steps(3).await;
    assert_eq!(lift.state(LIFT), AxisState::Disabled);
    assert_eq!(lift.to(LIFT, 10.0).await, not_sent(AxisRefusal::NotEnabled));
    assert_eq!(lift.axis(LIFT, AxisCommand::Home).await, not_sent(AxisRefusal::NotEnabled));
    assert_eq!(lift.axis(LIFT, AxisCommand::Enable).await, Ok(Outcome::Applied));
    lift.until(|lift| lift.state(LIFT) == AxisState::NotHomed).await;
    assert_eq!(lift.to(LIFT, 10.0).await, not_sent(AxisRefusal::NotHomed));
    assert_eq!(lift.axis(LIFT, AxisCommand::Speed { speed: 1.0 }).await, not_sent(Reason::NoSuchCommand));
    assert_eq!(lift.send("LightLift.position", Value::Float(Some(1.0))).await, not_sent(Reason::ReadOnly));
}

#[tokio::test]
async fn the_lift_is_refused_by_supervision_while_no_program_is_there() {
    let mut lift = Lift::homed().await;
    assert_eq!(lift.to(LIFT, 40_000.0).await, Ok(Outcome::Applied));
    lift.steps(100).await;
    (0..150).for_each(|_| lift.cycle.cycle().step());
    assert_eq!(lift.state(LIFT), AxisState::Idle);
    assert!(matches!(lift.to(LIFT, 1_000.0).await, Ok(Outcome::Rejected(Reason::Refused { .. }))));
    lift.steps(2).await;
    assert_eq!(lift.to(LIFT, 1_000.0).await, Ok(Outcome::Applied));
}
