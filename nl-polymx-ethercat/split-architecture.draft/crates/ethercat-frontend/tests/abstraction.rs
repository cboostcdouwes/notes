//! An abstraction of the machine's crate: the light lift, two axes of a simulated drive as one,
//! with the lift's height as a part of it.

mod common;

use common::pump_reads;
use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{Client, ClientLimits, Clients, Message, NotGiven, StartError, start};
use ethercat_machine_file::Families;
use ethercat_port::{
    AxisCommand, AxisRefusal, AxisState, Description, Limits, Origin, Outcome, Port, Quantity, Reading, Reason,
    TargetId, TargetInfo, TargetKind, Value, axis_part,
};
use ethercat_realtime::{
    AxisSetup, CycleThread, Homing, HomingMethod, RealtimeConfig, Side, SimBus, SimHandle,
};
use ethercat_testkit::{ring, wait_until_in_control};
use std::collections::VecDeque;
use std::time::Duration;

const LIGHTS: &str = include_str!("../../ethercat-devices-axis/tests/machines/lights.toml");
const TRAVEL: Limits = Limits { min: Some(0.0), max: Some(600_000.0) };

/// Two lights as one axis.
struct Lift {
    lights: [TargetId; 2],
}

impl Lift {
    /// The positions both lights can reach, as the machine describes the lights.
    fn travel(&self, machine: &Description) -> Limits {
        // Asked before the front end has checked that the machine has the lights.
        let of_light = |light: &TargetId| machine.targets.get(usize::from(*light))?.limits_of(Quantity::Position);
        self.lights.iter().filter_map(of_light).fold(Limits::UNBOUNDED, Limits::within)
    }

    fn light(&self, readings: &[Reading], light: usize) -> AxisState {
        match readings[usize::from(self.lights[light])].value {
            Value::Axis(state) => state,
            other => panic!("a light reads {other:?}"),
        }
    }
}

impl FrontTarget for Lift {
    fn info(&self, machine: &Description) -> TargetInfo {
        TargetInfo {
            name: "Lift".into(),
            kind: TargetKind::Axis,
            writable: true,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: vec![(Quantity::Position, self.travel(machine))],
            unit: None,
            fault_codes: &[],
            part_of: None,
        }
    }

    fn made_of(&self) -> Vec<TargetId> {
        self.lights.into()
    }

    fn commands(
        &self,
        value: Value,
        readings: &[Reading],
        machine: &Description,
    ) -> Result<Vec<(TargetId, Value)>, Reason> {
        let command = value.axis_command()?;
        let to = |lights: &[usize]| lights.iter().map(|light| (self.lights[*light], value)).collect();
        match command {
            AxisCommand::ResetFault => {
                let faulted = |light: &usize| self.light(readings, *light) == AxisState::Error;
                let faulted: Vec<usize> = (0..2).filter(faulted).collect();
                match faulted.is_empty() {
                    true => Err(Reason::Axis(AxisRefusal::NotFaulted)),
                    false => Ok(to(&faulted)),
                }
            }
            // Checked before anything is sent: a position only one light could reach.
            AxisCommand::MoveTo { position, .. } if !self.travel(machine).contains(position) => {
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
    fn after_a_rejection(&self, _: Value, parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        let applied = parts.iter().filter(|(_, outcome)| *outcome == Outcome::Applied);
        applied.map(|(light, _)| (*light, Value::AxisCommand(AxisCommand::Stop))).collect()
    }

    /// The state of the pair: what the light that is furthest from standing ready shows.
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
        let of_the_pair = order.into_iter().find(|state| lights.contains(state));
        let fresh = self.lights.map(|light| readings[usize::from(light)].fresh_at);
        Reading {
            value: Value::Axis(of_the_pair.unwrap_or(AxisState::Error)),
            fresh_at: fresh[0].min(fresh[1]),
        }
    }
}

/// The lift's height: a part of the lift, which reads what the first light's position reads.
struct LiftHeight {
    lift: TargetId,
    first_light_position: TargetId,
}

impl FrontTarget for LiftHeight {
    fn info(&self, _: &Description) -> TargetInfo {
        TargetInfo {
            name: format!("Lift.{}", axis_part::POSITION),
            kind: TargetKind::Decimal,
            writable: false,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: Vec::new(),
            unit: None,
            fault_codes: &[],
            part_of: Some(self.lift),
        }
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        readings[usize::from(self.first_light_position)]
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
        if let Message::Reading { target, reading: Reading { value: Value::Axis(state), .. }, .. } = message
            && target == self.lift
        {
            self.told.push_back(state);
        }
        message
    }

    /// The outcome of a command, also where an abstraction's own check refuses it at once.
    async fn outcome(&mut self, target: TargetId, command: AxisCommand) -> Outcome {
        let of = match self.client.command(target, Value::AxisCommand(command)).await {
            Ok(id) => id,
            Err(NotGiven::Rejected { reason, .. }) => return Outcome::Rejected(reason),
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

fn first_light_position() -> String {
    format!("Light1.{}", axis_part::POSITION)
}

fn move_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo { position: position.into(), direction: None }
}

/// The two lights on their simulated drive, below the port.
fn lights() -> (Port, CycleThread, SimHandle) {
    let families = Families::new().family(EcomodulFactory);
    let mut config = ethercat_machine_file::config(LIGHTS, &families).unwrap();
    let at_the_limit_switch = HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false };
    let homing = Homing::new(at_the_limit_switch, 40_000.0).zero_speed(800.0).acceleration(400_000.0);
    for light in ["Light1", "Light2"] {
        let axis = config.axis(light);
        config.configure(axis, AxisSetup::default().homing(homing));
        config.limit(axis, Quantity::Position, TRAVEL);
        config.limit(axis, Quantity::Speed, Limits { min: None, max: Some(40_000.0) });
        config.limit(axis, Quantity::Acceleration, Limits { min: None, max: Some(400_000.0) });
    }
    let (bus, sim) = SimBus::with_ring(ring![SimEcomodul::new()], config.period());
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    (port, cycle, sim)
}

fn lights_of(port: &Port) -> [TargetId; 2] {
    ["Light1", "Light2"].map(|name| port.description.target(name).unwrap())
}

/// The lights with the lift above the port, followed by a client.
fn started() -> (Clients, Operator, CycleThread, SimHandle) {
    let (port, cycle, sim) = lights();
    let light = lights_of(&port);
    let lift = Lift { lights: light };
    let height = LiftHeight {
        // The front end's targets follow the machine's, in the order given.
        lift: port.description.targets.len() as TargetId,
        first_light_position: port.description.target(&first_light_position()).unwrap(),
    };
    let clients = start(port, vec![Box::new(lift), Box::new(height)], ClientLimits::default()).unwrap();
    let lift = clients.description().target("Lift").unwrap();
    let client = clients.client();
    client.follow(lift, Duration::ZERO);
    (clients, Operator { client, lift, light, told: VecDeque::new() }, cycle, sim)
}

/// Started, with both lights enabled and homed through the lift.
async fn homed() -> (Operator, CycleThread, SimHandle) {
    let (_, operator, cycle, sim) = homed_with_clients().await;
    (operator, cycle, sim)
}

async fn homed_with_clients() -> (Clients, Operator, CycleThread, SimHandle) {
    let (clients, mut operator, cycle, sim) = started();
    assert_eq!(operator.lifts(AxisCommand::Enable).await, Outcome::Applied);
    operator.shows(&[AxisState::NotHomed]).await;
    assert_eq!(operator.lifts(AxisCommand::Home).await, Outcome::Applied);
    operator.shows(&[AxisState::Homing, AxisState::Idle]).await;
    (clients, operator, cycle, sim)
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
async fn an_abstraction_describes_itself_with_what_the_machines_description_holds_once_started() {
    let (clients, operator, cycle, _sim) = started();
    // The lights' travel is the realtime part's to settle; the lift states none of its own.
    let described = &clients.description().targets;
    let of_lights = operator.light.map(|light| described[usize::from(light)].limits_of(Quantity::Position));
    assert_eq!(of_lights, [Some(TRAVEL); 2]);
    assert_eq!(described[usize::from(operator.lift)].limits_of(Quantity::Position), Some(TRAVEL));
    stop(cycle);
}

#[tokio::test]
async fn the_targets_an_abstraction_is_made_of_are_described_as_its_parts() {
    let (clients, operator, cycle, _sim) = started();
    let description = clients.description();
    for light in operator.light {
        assert_eq!(description.targets[usize::from(light)].part_of, Some(operator.lift));
    }
    stop(cycle);
}

/// Whether the front end starts with lifts made of these targets, one lift each.
fn starts_with_lifts_made_of(lifts: impl Fn(&Port) -> Vec<[TargetId; 2]>) -> Result<(), StartError> {
    let (port, cycle, _sim) = lights();
    let lifts = lifts(&port).into_iter().map(|lights| Box::new(Lift { lights }) as _);
    let started = start(port, lifts.collect(), ClientLimits::default());
    stop(cycle);
    started.map(|_| ())
}

#[test]
fn a_target_two_abstractions_are_made_of_is_reported_at_the_start() {
    let both_of_the_same = |port: &Port| vec![lights_of(port), lights_of(port)];
    assert!(matches!(starts_with_lifts_made_of(both_of_the_same), Err(StartError::MadeOf(_))));
}

#[test]
fn an_abstraction_made_of_a_part_of_another_target_is_reported_at_the_start() {
    let of_a_lights_part = |port: &Port| {
        let position = port.description.target(&first_light_position()).unwrap();
        vec![[position, lights_of(port)[1]]]
    };
    assert!(matches!(starts_with_lifts_made_of(of_a_lights_part), Err(StartError::MadeOf(_))));
}

#[test]
fn an_abstraction_made_of_a_target_nobody_has_is_reported_at_the_start() {
    let of_nothing = |port: &Port| vec![[TargetId::MAX, lights_of(port)[1]]];
    assert!(matches!(starts_with_lifts_made_of(of_nothing), Err(StartError::MadeOf(_))));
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
async fn an_abstractions_part_is_described_as_its_part_and_reads_from_the_machines_parts() {
    let (clients, mut operator, cycle, _sim) = homed_with_clients().await;
    let description = clients.description();
    let height = description.target(&format!("Lift.{}", axis_part::POSITION)).unwrap();
    assert_eq!(description.targets[usize::from(height)].part_of, Some(operator.lift));
    assert_eq!(operator.lifts(move_to(20_000)).await, Outcome::Applied);
    operator.shows(&[AxisState::Moving, AxisState::Idle]).await;
    let read = operator.client.read(height).expect("the lift's height is a target");
    assert_eq!(read.value, Value::Decimal(Some(20_000.0)));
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
    // The second light homes by itself, and takes no move for as long as it does.
    let second = operator.light[1];
    assert_eq!(operator.outcome(second, AxisCommand::Home).await, Outcome::Applied);
    operator.shows(&[AxisState::Homing]).await;
    let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
    assert_eq!(operator.lifts(move_to(200_000)).await, busy);
    // Its homing was not stopped: it has its reference again.
    operator.shows(&[AxisState::Idle]).await;
    let stopped_at = position(&sim, 1);
    assert!((1..20_000).contains(&stopped_at), "the first light stopped at {stopped_at}");
    stop(cycle);
}

#[tokio::test]
async fn a_rejection_of_what_an_abstractions_command_became_is_for_the_clients_one_command() {
    let (mut operator, cycle, _sim) = homed().await;
    // The second light is switched off, so it refuses the move the lift gives it second.
    let second = operator.light[1];
    assert_eq!(operator.outcome(second, AxisCommand::Disable).await, Outcome::Applied);
    operator.shows(&[AxisState::Disabled]).await;
    let of = operator.client.command(operator.lift, Value::AxisCommand(move_to(60_000))).await.unwrap();
    let came = loop {
        if let Message::Outcome { id, outcome, rejected_command, .. } = operator.next().await
            && id == of
        {
            break (outcome, rejected_command);
        }
    };
    assert_eq!(came, (Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)), Some(0)));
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
    let first_light = clients.description().target(&first_light_position()).unwrap();
    let apart = 5;
    watches.follow(first_light, apart * clients.description().period);
    assert_eq!(operator.lifts(move_to(20_000)).await, Outcome::Applied);
    operator.shows(&[AxisState::Moving, AxisState::Idle]).await;
    // Longer than the time between two readings, so that where the light stands is told.
    pump_reads(&clients, 4 * u64::from(apart));
    stop(cycle);
    let mut told = Vec::new();
    while let Some(Message::Reading { reading: Reading { value: Value::Decimal(at), .. }, period, .. }) =
        watches.next().await
    {
        told.push((at.expect("the light's position is known"), period));
    }
    // The present reading, then the light on its way, then where it stands; nothing after.
    assert!(told.len() >= 4, "{told:?}");
    assert!(told.windows(2).all(|pair| pair[1].1 - pair[0].1 >= apart as u64), "{told:?}");
    assert!(told.windows(2).all(|pair| pair[1].0 >= pair[0].0), "{told:?}");
    assert_eq!(told.last().unwrap().0, 20_000.0);
}

/// A level whose code has a mistake that ends the thread that reads it.
struct Broken;

impl FrontTarget for Broken {
    fn info(&self, _: &Description) -> TargetInfo {
        TargetInfo {
            name: "Broken".into(),
            kind: TargetKind::Digital,
            writable: false,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: Vec::new(),
            unit: None,
            fault_codes: &[],
            part_of: None,
        }
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, _: &[Reading]) -> Reading {
        panic!("a mistake in an abstraction");
    }
}

#[tokio::test]
async fn once_the_pump_ended_on_a_mistake_every_message_ends_and_no_command_is_given() {
    let (port, cycle, _sim) = lights();
    let light = lights_of(&port)[0];
    let clients = start(port, vec![Box::new(Broken)], ClientLimits::default()).unwrap();
    let mut client = clients.client();
    client.follow(clients.description().target("Broken").unwrap(), Duration::ZERO);
    assert_eq!(client.next().await, None);
    let given = client.command(light, Value::AxisCommand(AxisCommand::Enable)).await;
    assert_eq!(given, Err(NotGiven::Ended));
    stop(cycle);
}
