//! An abstraction of the machine's crate: the light lift, two axes of a simulated drive as one.

use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{Client, ClientLimits, Clients, Message, NotGiven, start};
use ethercat_machine_file::Families;
use ethercat_port::{
    AxisCommand, AxisReading, AxisRefusal, AxisState, Limits, Origin, Outcome, Quantity, Reading,
    Reason, TargetId, TargetInfo, TargetKind, Value,
};
use ethercat_realtime::{
    AxisSetup, CycleThread, Homing, HomingMethod, RealtimeConfig, Side, SimBus, SimHandle,
};
use ethercat_testkit::ring;
use std::collections::VecDeque;
use std::time::Duration;

const LIGHTS: &str = include_str!("../../ethercat-devices-axis/tests/machines/lights.toml");
const TRAVEL: Limits = Limits { min: Some(0), max: Some(600_000) };

/// Two lights as one axis.
struct Lift {
    lights: [TargetId; 2],
    /// The positions both lights can reach.
    travel: Limits,
}

impl Lift {
    fn light(&self, readings: &[Reading], light: usize) -> AxisReading {
        match readings[usize::from(self.lights[light])].value {
            Value::Axis(reading) => reading,
            other => panic!("a light reads {other:?}"),
        }
    }
}

impl FrontTarget for Lift {
    fn info(&self) -> TargetInfo {
        TargetInfo {
            name: "Lift".into(),
            kind: TargetKind::Axis,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: vec![(Quantity::Position, self.travel)],
            unit: None,
            fault_codes: &[],
            moves_every_period: false,
        }
    }

    fn commands(&self, value: Value, readings: &[Reading]) -> Result<Vec<(TargetId, Value)>, Reason> {
        let command = value.axis_command()?;
        let to = |lights: &[usize]| lights.iter().map(|light| (self.lights[*light], value)).collect();
        match command {
            AxisCommand::ResetFault => {
                let faulted = |light: &usize| self.light(readings, *light).state == AxisState::Error;
                let faulted: Vec<usize> = (0..2).filter(faulted).collect();
                match faulted.is_empty() {
                    true => Err(Reason::Axis(AxisRefusal::NotFaulted)),
                    false => Ok(to(&faulted)),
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
            | AxisCommand::Stop => Ok(to(&[0, 1])),
            _ => Err(Reason::NoSuchCommand),
        }
    }

    /// Stops the lights that took their command; one that refused is left to what it was doing.
    fn after_a_rejection(&self, parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        let applied = parts.iter().filter(|(_, outcome)| *outcome == Outcome::Applied);
        applied.map(|(light, _)| (*light, Value::AxisCommand(AxisCommand::Stop))).collect()
    }

    /// The first light's reading, with the pair's state and the fault code of a faulted light.
    fn reading(&self, readings: &[Reading]) -> Reading {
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
        let pair = AxisReading {
            state: of_the_pair.unwrap_or(AxisState::Error),
            fault_code: lights.iter().find_map(|light| light.fault_code),
            ..lights[0]
        };
        let fresh = self.lights.map(|light| readings[usize::from(light)].fresh_at);
        Reading { value: Value::Axis(pair), fresh_at: fresh[0].min(fresh[1]) }
    }
}

/// A client that follows the lift, with the lift's states it was told and has not looked at.
struct Operator {
    client: Client,
    lift: TargetId,
    light: [TargetId; 2],
    told: VecDeque<AxisState>,
}

impl Operator {
    async fn next(&mut self) -> Message {
        let message = self.client.next().await.expect("the client is connected");
        if let Message::Reading { target, reading: Reading { value: Value::Axis(axis), .. }, .. } = message
            && target == self.lift
        {
            self.told.push_back(axis.state);
        }
        message
    }

    /// The outcome of a command, also where an abstraction's own check refuses it at once.
    async fn outcome(&mut self, target: TargetId, command: AxisCommand) -> Outcome {
        let of = match self.client.command(target, Value::AxisCommand(command)).await {
            Ok(id) => id,
            Err(NotGiven::Rejected(reason)) => return Outcome::Rejected(reason),
            Err(other) => panic!("{other}"),
        };
        loop {
            if let Message::Outcome { id, outcome, .. } = self.next().await
                && id == of
            {
                return outcome;
            }
        }
    }

    async fn lifts(&mut self, command: AxisCommand) -> Outcome {
        self.outcome(self.lift, command).await
    }

    /// Waits until the lift has shown each of these states in turn.
    async fn shows(&mut self, states: &[AxisState]) {
        for wanted in states {
            while self.told.pop_front() != Some(*wanted) {
                if self.told.is_empty() {
                    self.next().await;
                }
            }
        }
    }
}

fn move_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo { position, speed: None, acceleration: None, direction: None }
}

/// The two lights on their simulated drive, with the lift above the port, followed by a client.
fn started() -> (Clients, Operator, CycleThread, SimHandle) {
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
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    let light = ["Light1", "Light2"].map(|name| port.description.target(name).unwrap());
    let lift = Lift { lights: light, travel: TRAVEL };
    let clients = start(port, vec![Box::new(lift)], ClientLimits::default()).unwrap();
    let lift = clients.description().target("Lift").unwrap();
    let client = clients.client();
    client.follow(lift, Duration::ZERO);
    (clients, Operator { client, lift, light, told: VecDeque::new() }, cycle, sim)
}

/// Started, with both lights enabled and homed through the lift.
async fn homed() -> (Operator, CycleThread, SimHandle) {
    let (_, mut operator, cycle, sim) = started();
    assert_eq!(operator.lifts(AxisCommand::Enable).await, Outcome::Applied);
    operator.shows(&[AxisState::NotHomed]).await;
    assert_eq!(operator.lifts(AxisCommand::Home).await, Outcome::Applied);
    operator.shows(&[AxisState::Homing, AxisState::Idle]).await;
    (operator, cycle, sim)
}

fn position(sim: &SimHandle, light: usize) -> i32 {
    sim.with_device::<SimEcomodul, _>(0, |module| module.position(light))
}

fn stop(cycle: CycleThread) {
    cycle.stop();
    cycle.join();
}

#[tokio::test]
async fn an_abstraction_is_described_after_the_machines_targets_as_it_describes_itself() {
    let (clients, operator, cycle, _sim) = started();
    let description = clients.description();
    let lift = &description.targets[usize::from(operator.lift)];
    assert_eq!((lift.name.as_str(), lift.kind), ("Lift", TargetKind::Axis));
    assert_eq!(lift.limits_of(Quantity::Position), Some(TRAVEL));
    assert!(operator.light.iter().all(|light| *light < operator.lift));
    stop(cycle);
}

#[tokio::test]
async fn a_command_to_an_abstraction_becomes_the_machines_commands_and_one_outcome() {
    let (mut operator, cycle, sim) = homed().await;
    assert_eq!(operator.lifts(move_to(20_000)).await, Outcome::Applied);
    operator.shows(&[AxisState::Moving, AxisState::Idle]).await;
    assert_eq!((position(&sim, 1), position(&sim, 2)), (20_000, 20_000));
    stop(cycle);
}

#[tokio::test]
async fn what_an_abstractions_own_check_refuses_is_not_given() {
    let (mut operator, cycle, sim) = homed().await;
    let beyond_the_travel = operator.lifts(move_to(700_000)).await;
    assert_eq!(beyond_the_travel, Outcome::Rejected(Reason::OutOfRange));
    let none_faulted = operator.lifts(AxisCommand::ResetFault).await;
    assert_eq!(none_faulted, Outcome::Rejected(Reason::Axis(AxisRefusal::NotFaulted)));
    assert_eq!((position(&sim, 1), position(&sim, 2)), (0, 0));
    stop(cycle);
}

#[tokio::test]
async fn when_one_part_is_rejected_what_started_is_stopped_and_the_rest_is_left_alone() {
    let (mut operator, cycle, sim) = homed().await;
    // The second light is on a move of its own, given to it directly.
    let second = operator.light[1];
    assert_eq!(operator.outcome(second, move_to(60_000)).await, Outcome::Applied);
    operator.shows(&[AxisState::Moving]).await;
    let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
    assert_eq!(operator.lifts(move_to(200_000)).await, busy);
    operator.shows(&[AxisState::Idle]).await;
    let stopped_at = position(&sim, 1);
    assert!((1..20_000).contains(&stopped_at), "the first light stopped at {stopped_at}");
    assert_eq!(position(&sim, 2), 60_000);
    stop(cycle);
}

#[tokio::test]
async fn an_abstraction_judges_a_command_by_the_latest_readings() {
    let (mut operator, cycle, sim) = homed().await;
    sim.with_device::<SimEcomodul, _>(0, |module| module.inject_fault(2, 0x7500));
    operator.shows(&[AxisState::Error]).await;
    // Only the faulted light gets the reset: the other would refuse it, and the lift with it.
    assert_eq!(operator.lifts(AxisCommand::ResetFault).await, Outcome::Applied);
    operator.shows(&[AxisState::Disabled]).await;
    stop(cycle);
}

#[tokio::test]
async fn a_position_that_moves_is_told_at_the_rate_asked_and_not_while_it_stands() {
    let (clients, mut operator, cycle, _sim) = started();
    assert_eq!(operator.lifts(AxisCommand::Enable).await, Outcome::Applied);
    operator.shows(&[AxisState::NotHomed]).await;
    assert_eq!(operator.lifts(AxisCommand::Home).await, Outcome::Applied);
    operator.shows(&[AxisState::Homing, AxisState::Idle]).await;

    let mut watches = clients.client();
    let (first_light, apart) = (operator.light[0], 5);
    watches.follow(first_light, apart * clients.description().period);
    assert_eq!(operator.lifts(move_to(20_000)).await, Outcome::Applied);
    operator.shows(&[AxisState::Moving, AxisState::Idle]).await;
    std::thread::sleep(20 * clients.description().period);
    stop(cycle);
    let mut told = Vec::new();
    while let Some(Message::Reading { reading: Reading { value: Value::Axis(axis), .. }, period, .. }) =
        watches.next().await
    {
        told.push((axis.position, period));
    }
    // The present reading, then the light on its way, then where it stands; nothing after.
    assert!(told.len() >= 4, "{told:?}");
    assert!(told.windows(2).all(|pair| pair[1].1 - pair[0].1 >= apart as u64), "{told:?}");
    assert!(told.windows(2).all(|pair| pair[1].0 >= pair[0].0), "{told:?}");
    assert_eq!(told.last().unwrap().0, 20_000);
}
