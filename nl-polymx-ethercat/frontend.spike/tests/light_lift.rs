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
use frontend_spike::delivery::{Client, ClientLimits, FrontTarget, NotGiven, pump};

const LIGHTS: &str =
    include_str!("../../split-architecture.draft/crates/ethercat-devices-axis/tests/machines/lights.toml");
const TRAVEL: Limits = Limits { min: Some(0), max: Some(600_000) };

/// Two lights as one axis.
struct Lift {
    lights: [TargetId; 2],
    /// The positions both lights can reach.
    travel: Limits,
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
        let command = value.axis_command()?;
        match command {
            AxisCommand::ResetFault => {
                let faulted: Vec<_> = (0..2)
                    .filter(|light| self.light(readings, *light).state == AxisState::Error)
                    .map(|light| (self.lights[light], value))
                    .collect();
                match faulted.is_empty() {
                    true => Err(Reason::Axis(AxisRefusal::NotFaulted)),
                    false => Ok(faulted),
                }
            }
            // Checked before anything is sent: a position only one light could reach.
            AxisCommand::MoveTo { position, .. } if !self.travel.contains(position.into()) => {
                Err(Reason::OutOfRange)
            }
            AxisCommand::MoveTo { .. }
            | AxisCommand::Enable
            | AxisCommand::Disable
            | AxisCommand::Home
            | AxisCommand::Stop => Ok(self.both(command)),
            _ => Err(Reason::NoSuchCommand),
        }
    }

    /// Stops the lights that took their command; one that refused is left to what it was doing.
    fn after_a_rejection(&self, parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        let applied = parts.iter().filter(|(_, outcome)| *outcome == Outcome::Applied);
        applied.map(|(light, _)| (*light, Value::AxisCommand(AxisCommand::Stop))).collect()
    }

    /// The first light's reading, with the pair's state and the fault code of a faulted light.
    fn value(&self, readings: &[Value]) -> Value {
        let lights = [self.light(readings, 0), self.light(readings, 1)];
        let order = [
            AxisState::Error,
            AxisState::Homing,
            AxisState::Moving,
            AxisState::Disabled,
            AxisState::NotHomed,
            AxisState::Idle,
        ];
        let of_the_pair = order.into_iter().find(|state| lights.iter().any(|l| l.state == *state));
        Value::Axis(AxisReading {
            state: of_the_pair.unwrap_or(AxisState::Error),
            fault_code: lights.iter().find_map(|light| light.fault_code),
            ..lights[0]
        })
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
        let of = match self.client.command(name, value) {
            Ok(id) => id,
            Err(NotGiven::Rejected(reason)) => return Outcome::Rejected(reason),
            Err(NotGiven::QueueFull) => panic!("the command queue stayed full"),
        };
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
    let (bus, sim) = SimBus::with_ring(ring![SimEcomodul::new()], config.period());
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    let target = |name| port.description.target(name).unwrap();
    let the_lift = Lift { lights: [target("Light1"), target("Light2")], travel: TRAVEL };
    let limits = ClientLimits { unread: 1024, queue_wait: std::time::Duration::from_secs(1) };
    let clients = pump(port, vec![("Lift", Box::new(the_lift))], limits);
    let client = clients.client();
    client.follow("Lift");
    let client = Operator { client, told: Default::default() };
    let position = |light| sim.with_device::<SimEcomodul, _>(0, |module| module.position(light));
    let applied = Outcome::Applied;

    assert_eq!(client.lift(AxisCommand::Enable), applied);
    client.shows(&[AxisState::NotHomed]);
    assert_eq!(client.lift(AxisCommand::Home), applied);
    client.shows(&[AxisState::Homing, AxisState::Idle]);

    // A move takes both lights to the same position.
    assert_eq!(client.lift(move_to(20_000)), applied);
    client.shows(&[AxisState::Moving, AxisState::Idle]);
    assert_eq!((position(1), position(2)), (20_000, 20_000));

    // A position beyond the travel is refused by the lift's own check; nothing moves.
    assert_eq!(client.lift(move_to(700_000)), Outcome::Rejected(Reason::OutOfRange));

    // One light refusing for a reason only its drive knows: the second is on a move of its own,
    // given to it directly. The first, which took the lift's move, is stopped afterwards; the
    // second finishes its own move.
    assert_eq!(client.outcome("Light2", Value::AxisCommand(move_to(60_000))), applied);
    client.shows(&[AxisState::Moving]);
    let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
    assert_eq!(client.lift(move_to(200_000)), busy);
    client.shows(&[AxisState::Idle]);
    let stopped_at = position(1);
    assert!((20_000..40_000).contains(&stopped_at), "the first light stopped at {stopped_at}");
    assert_eq!(position(2), 60_000);

    // A disable while moving is taken.
    assert_eq!(client.lift(move_to(100_000)), applied);
    client.shows(&[AxisState::Moving]);
    assert_eq!(client.lift(AxisCommand::Disable), applied);
    client.shows(&[AxisState::Disabled]);

    // A fault reset goes to the faulted light only; with none faulted the lift refuses it.
    let not_faulted = Outcome::Rejected(Reason::Axis(AxisRefusal::NotFaulted));
    assert_eq!(client.lift(AxisCommand::ResetFault), not_faulted);
    sim.with_device::<SimEcomodul, _>(0, |module| module.inject_fault(2, 0x7500));
    client.shows(&[AxisState::Error]);
    assert_eq!(client.lift(AxisCommand::ResetFault), applied);
    client.shows(&[AxisState::Disabled]);

    println!("the first light, stopped after the second refused, stood at {stopped_at}");
    cycle.stop();
    cycle.join();
}
