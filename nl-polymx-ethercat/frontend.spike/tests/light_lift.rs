//! The light lift as one axis, made of the two axes of a simulated ECOMODUL: a move with an
//! offset, a disable while busy, one axis refusing, and a fault reset for the faulted axis only.

use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_machine_file::Families;
use ethercat_port::{
    AxisCommand, AxisReading, AxisRefusal, AxisState, Limits, Outcome, Quantity, Reason, TargetId,
    Value,
};
use ethercat_realtime::{AxisSetup, Homing, HomingMethod, RealtimeConfig, Side, SimBus, start};
use ethercat_testkit::ring;
use frontend_spike::Message;
use frontend_spike::delivery::{Client, FrontTarget, pump};

const LIGHTS: &str =
    include_str!("../../function-blocks.draft/crates/ethercat-devices-axis/tests/machines/lights.toml");
const TRAVEL: Limits = Limits { min: Some(0), max: Some(600_000) };

/// Two lights as one axis. The second stands `offset` above the first.
struct Lift {
    lights: [TargetId; 2],
    /// A number clients set, kept below the port as a virtual signal.
    offset: TargetId,
}

impl Lift {
    fn light(&self, readings: &[Value], light: usize) -> AxisReading {
        match readings[usize::from(self.lights[light])] {
            Value::Axis(reading) => reading,
            other => panic!("a light reads {other:?}"),
        }
    }

    fn both(&self, command: AxisCommand) -> Vec<(TargetId, Value)> {
        self.lights.iter().map(|light| (*light, Value::AxisCommand(command))).collect()
    }
}

impl FrontTarget for Lift {
    fn commands(&self, value: Value, readings: &[Value]) -> Result<Vec<(TargetId, Value)>, Reason> {
        let lights = [self.light(readings, 0), self.light(readings, 1)];
        let busy = |light: &AxisReading| matches!(light.state, AxisState::Moving | AxisState::Homing);
        match value.axis_command()? {
            AxisCommand::Disable if lights.iter().any(busy) => Err(Reason::Axis(AxisRefusal::Busy)),
            AxisCommand::ResetFault => {
                let faulted: Vec<_> = (0..2)
                    .filter(|light| lights[*light].state == AxisState::Error)
                    .map(|light| (self.lights[light], value))
                    .collect();
                match faulted.is_empty() {
                    true => Err(Reason::Axis(AxisRefusal::NotFaulted)),
                    false => Ok(faulted),
                }
            }
            AxisCommand::MoveTo { position, speed, acceleration, direction } => {
                let Value::Number(offset) = readings[usize::from(self.offset)] else {
                    return Err(Reason::WrongValueKind);
                };
                let to = |position| AxisCommand::MoveTo { position, speed, acceleration, direction };
                let moves = [to(position), to(position + offset)];
                Ok(self.lights.iter().zip(moves).map(|(l, m)| (*l, Value::AxisCommand(m))).collect())
            }
            command @ (AxisCommand::Enable | AxisCommand::Disable | AxisCommand::Home | AxisCommand::Stop) => {
                Ok(self.both(command))
            }
            _ => Err(Reason::NoSuchCommand),
        }
    }

    fn after_a_rejection(&self) -> Vec<(TargetId, Value)> {
        self.both(AxisCommand::Stop)
    }

    /// The first light's reading, with the state that says most about the pair.
    fn value(&self, readings: &[Value]) -> Value {
        let lights = [self.light(readings, 0), self.light(readings, 1)];
        let order = [
            AxisState::Error,
            AxisState::Disabled,
            AxisState::NotHomed,
            AxisState::Homing,
            AxisState::Moving,
            AxisState::Idle,
        ];
        let of_the_pair = order.into_iter().find(|state| lights.iter().any(|l| l.state == *state));
        Value::Axis(AxisReading { state: of_the_pair.unwrap_or(AxisState::Error), ..lights[0] })
    }
}

/// A client that follows the lift, with the lift's states it was told and has not looked at.
struct Operator {
    client: Client,
    told: std::cell::RefCell<std::collections::VecDeque<AxisState>>,
}

impl Operator {
    /// The next message; a state of the lift is kept for `shows`.
    fn next(&self) -> Message {
        let message = self.client.messages.recv_timeout(std::time::Duration::from_secs(8));
        let message = message.unwrap_or_else(|_| panic!("no message; told {:?}", self.told));
        if let Message::Value { target, value: Value::Axis(reading), .. } = &message
            && target == "Lift"
        {
            self.told.borrow_mut().push_back(reading.state);
        }
        message
    }

    fn outcome(&self, name: &str, value: Value) -> Outcome {
        let of = self.client.command(name, value);
        loop {
            if let Message::Outcome { id, outcome, .. } = self.next()
                && id == of
            {
                return outcome;
            }
        }
    }

    fn lift(&self, command: AxisCommand) -> Outcome {
        self.outcome("Lift", Value::AxisCommand(command))
    }

    /// Waits until the lift has shown each of these states in turn.
    fn shows(&self, states: &[AxisState]) {
        for wanted in states {
            loop {
                let told = self.told.borrow_mut().pop_front();
                match told {
                    Some(state) if state == *wanted => break,
                    Some(_) => {}
                    None => drop(self.next()),
                }
            }
        }
    }
}

fn move_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo { position, speed: None, acceleration: None, direction: None }
}

#[test]
fn the_light_lift_as_one_axis() {
    let families = Families::new().family(EcomodulFactory);
    let mut config = ethercat_machine_file::config(LIGHTS, &families).unwrap();
    let at_the_limit_switch = HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false };
    let homing = Homing::new(at_the_limit_switch, 40_000).zero_speed(800).acceleration(400_000);
    for light in ["Light1", "Light2"] {
        let axis = config.axis(light);
        config.configure(axis, AxisSetup::default().homing(homing));
        config.limit(axis, Quantity::Position, TRAVEL);
        config.limit(axis, Quantity::Speed, Limits { min: None, max: Some(40_000) });
        config.limit(axis, Quantity::Acceleration, Limits { min: None, max: Some(400_000) });
    }
    config.virtual_signal("LiftOffset", 0i32).client_writable();
    let (bus, sim) = SimBus::with_ring(ring![SimEcomodul::new()], config.period());
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    let target = |name| port.description.target(name).unwrap();
    let the_lift = Lift { lights: [target("Light1"), target("Light2")], offset: target("LiftOffset") };
    let clients = pump(port, vec![("Lift", Box::new(the_lift))]);
    let client = clients.client();
    client.follow("Lift");
    let client = Operator { client, told: Default::default() };
    let position = |light| sim.with_device::<SimEcomodul, _>(0, |module| module.position(light));

    assert_eq!(client.lift(AxisCommand::Enable), Outcome::Applied);
    client.shows(&[AxisState::NotHomed]);
    assert_eq!(client.lift(AxisCommand::Home), Outcome::Applied);
    client.shows(&[AxisState::Homing, AxisState::Idle]);

    // A move with an offset: the second light ends that much further.
    assert_eq!(client.outcome("LiftOffset", Value::Number(5_000)), Outcome::Applied);
    assert_eq!(client.lift(move_to(20_000)), Outcome::Applied);
    client.shows(&[AxisState::Moving]);
    // A disable while busy is refused by the lift's own code, from the readings.
    assert_eq!(client.lift(AxisCommand::Disable), Outcome::Rejected(Reason::Axis(AxisRefusal::Busy)));
    client.shows(&[AxisState::Idle]);
    assert_eq!((position(1), position(2)), (20_000, 25_000));

    // One axis refusing: the second light's position is beyond its travel. The first, which
    // took its move, is stopped afterwards.
    assert_eq!(client.outcome("LiftOffset", Value::Number(590_000)), Outcome::Applied);
    assert_eq!(client.lift(move_to(200_000)), Outcome::Rejected(Reason::OutOfRange));
    client.shows(&[AxisState::Moving, AxisState::Idle]);
    let stopped_at = position(1);
    assert!((20_000..60_000).contains(&stopped_at), "the first light stopped at {stopped_at}");
    assert_eq!(position(2), 25_000);

    // A fault reset goes to the faulted light only; with none faulted the lift refuses it.
    assert_eq!(
        client.lift(AxisCommand::ResetFault),
        Outcome::Rejected(Reason::Axis(AxisRefusal::NotFaulted))
    );
    sim.with_device::<SimEcomodul, _>(0, |module| module.inject_fault(2, 0x7500));
    client.shows(&[AxisState::Error]);
    assert_eq!(client.lift(AxisCommand::ResetFault), Outcome::Applied);
    client.shows(&[AxisState::Disabled]);

    println!("the first light, stopped after the second refused, stood at {stopped_at}");
    cycle.stop();
    cycle.join();
}
