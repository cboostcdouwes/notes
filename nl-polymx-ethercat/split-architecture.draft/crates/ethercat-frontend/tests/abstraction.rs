//! An abstraction above the port, as a machine's crate writes one: here a lift of two axes of a
//! simulated drive.

mod common;

use common::{answer, in_time, next};
use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_frontend::targets::FrontTarget;
use ethercat_frontend::{Answer, ClientLimits, Clients, FollowedReadings, NotQueued, StartError, start};
use ethercat_machine_file::Families;
use ethercat_port::{
    AxisCommand, AxisRefusal, AxisState, Description, Limits, Outcome, Port, Quantity, Reading, Reason, TargetId,
    TargetInfo, TargetKind, Value, axis_part,
};
use ethercat_realtime::{AxisSetup, CycleThread, Homing, HomingMethod, RealtimeConfig, Side, SimBus, SimHandle};
use ethercat_testkit::{ring, wait_until_in_control};
use std::time::Duration;

const LIGHTS: &str = include_str!("../../ethercat-devices-axis/tests/machines/lights.toml");
const TRAVEL: Limits = Limits { min: Some(0.0), max: Some(600_000.0) };

/// A client that follows the lift.
struct Operator {
    clients: Clients,
    lifts_states: FollowedReadings,
    lift: TargetId,
    light: [TargetId; 2],
}

impl Operator {
    /// The outcome of a command, also where an abstraction's own check refuses it at once.
    async fn outcome(&self, target: TargetId, command: AxisCommand) -> Outcome {
        match in_time(self.clients.send(&[(target, Value::AxisCommand(command))])).await {
            Ok(queued) => in_time(queued.answer()).await.expect("the machine runs").outcome,
            Err(NotQueued::Rejected { reason, .. }) => Outcome::Rejected(reason),
            Err(other) => panic!("{other}"),
        }
    }

    async fn lifts(&self, command: AxisCommand) -> Outcome {
        self.outcome(self.lift, command).await
    }

    /// Waits until the lift has shown each of these states in turn.
    async fn shows(&mut self, states: &[AxisState]) {
        for wanted in states {
            while next(&mut self.lifts_states).await.reading.value != Value::Axis(*wanted) {}
        }
    }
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

/// Two axes that go to one height together, as one axis.
struct Lift {
    name: String,
    axes: [TargetId; 2],
}

fn state(axis: TargetId, readings: &[Reading]) -> AxisState {
    match readings[usize::from(axis)].value {
        Value::Axis(state) => state,
        other => panic!("an axis reads {other:?}"),
    }
}

impl FrontTarget for Lift {
    /// With the travel of its first axis, which only the machine's description tells.
    fn info(&self, machine: &Description) -> TargetInfo {
        let first = machine.targets.get(usize::from(self.axes[0]));
        let limits = first.map(|axis| axis.limits.clone()).unwrap_or_default();
        TargetInfo { writable: true, limits, ..TargetInfo::new(&self.name, TargetKind::Axis) }
    }

    fn made_of(&self) -> Vec<TargetId> {
        self.axes.into()
    }

    fn commands(&self, value: Value, readings: &[Reading], of: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        let mut to = self.made_of();
        match value.axis_command()? {
            AxisCommand::MoveTo { position, .. } => {
                let travel = self.info(of).limits_of(Quantity::Position).expect("the lights have a travel");
                if !travel.contains(position) {
                    return Err(Reason::OutOfRange);
                }
            }
            AxisCommand::ResetFault => to.retain(|axis| state(*axis, readings) == AxisState::Error),
            _ => {}
        }
        match to.is_empty() {
            true => Err(Reason::Axis(AxisRefusal::NotFaulted)),
            false => Ok(to.into_iter().map(|axis| (axis, value)).collect()),
        }
    }

    fn after_a_rejection(&self, _: Value, parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        let accepted = parts.iter().filter(|(_, outcome)| *outcome == Outcome::Applied);
        accepted.map(|(axis, _)| (*axis, Value::AxisCommand(AxisCommand::Stop))).collect()
    }

    /// The first of its axes' states in the order the tests wait for them.
    fn reading(&self, readings: &[Reading]) -> Reading {
        let states = self.axes.map(|axis| state(axis, readings));
        let order = [AxisState::Error, AxisState::Homing, AxisState::Moving, AxisState::Disabled, AxisState::NotHomed];
        let shown = order.into_iter().find(|state| states.contains(state)).unwrap_or(AxisState::Idle);
        Reading { value: Value::Axis(shown), ..readings[usize::from(self.axes[0])] }
    }
}

/// A part of the lift, which reads what a target of the machine reads.
struct Height {
    lift: TargetId,
    name: String,
    of_first: TargetId,
}

impl FrontTarget for Height {
    fn info(&self, _: &Description) -> TargetInfo {
        TargetInfo { part_of: Some(self.lift), ..TargetInfo::new(&self.name, TargetKind::Float) }
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        readings[usize::from(self.of_first)]
    }
}

/// The lift `name` of these axes, with the first light's position as its height.
fn lift_of(name: &str, axes: [TargetId; 2], port: &Port, place: usize) -> Vec<Box<dyn FrontTarget>> {
    let of_first = port.description.target(&format!("Light1.{}", axis_part::POSITION)).unwrap();
    let height = format!("{name}.{}", axis_part::POSITION);
    vec![
        Box::new(Lift { name: name.to_owned(), axes }),
        Box::new(Height { lift: place as TargetId, name: height, of_first }),
    ]
}

/// The lights with the lift above the port, followed by a client.
fn started() -> (Clients, Operator, CycleThread, SimHandle) {
    let (port, cycle, sim) = lights();
    let light = lights_of(&port);
    let lift = lift_of("Lift", light, &port, port.description.targets.len());
    let clients = start(port, lift, ClientLimits::default()).unwrap();
    let lift = clients.description().target("Lift").unwrap();
    let lifts_states = clients.follow(&[lift], Duration::ZERO);
    (clients.clone(), Operator { clients, lifts_states, lift, light }, cycle, sim)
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
    let mut targets = Vec::new();
    for (number, lights) in lifts(&port).into_iter().enumerate() {
        let place = port.description.targets.len() + targets.len();
        targets.extend(lift_of(&format!("Lift{number}"), lights, &port, place));
    }
    let started = start(port, targets, ClientLimits::default());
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
        let position = port.description.target(&format!("Light1.{}", axis_part::POSITION)).unwrap();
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
    let read = clients.readings(&[height]).1[0].expect("the lift's height is a target");
    assert_eq!(read.value, Value::Float(Some(20_000.0)));
    stop(cycle);
}

#[tokio::test]
async fn what_an_abstractions_own_check_refuses_is_not_queued() {
    let (operator, cycle, sim) = homed().await;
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
    // Up first: a homing from there lasts long enough to send the lift a move meanwhile.
    assert_eq!(operator.lifts(move_to(40_000)).await, Outcome::Applied);
    operator.shows(&[AxisState::Moving, AxisState::Idle]).await;
    // The second light homes by itself, and accepts no move for as long as it does.
    let second = operator.light[1];
    assert_eq!(operator.outcome(second, AxisCommand::Home).await, Outcome::Applied);
    operator.shows(&[AxisState::Homing]).await;
    let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
    assert_eq!(operator.lifts(move_to(200_000)).await, busy);
    // Its homing was not stopped: it has its reference again.
    operator.shows(&[AxisState::Idle]).await;
    let stopped_at = position(&sim, 1);
    assert!((40_001..200_000).contains(&stopped_at), "the first light stopped at {stopped_at}");
    // The stop was sent once: the light goes where it is sent next.
    assert_eq!(operator.outcome(operator.light[0], move_to(30_000)).await, Outcome::Applied);
    operator.shows(&[AxisState::Moving, AxisState::Idle]).await;
    assert_eq!(position(&sim, 1), 30_000);
    stop(cycle);
}

#[tokio::test]
async fn a_rejection_of_what_an_abstractions_command_became_is_for_the_clients_one_command() {
    let (mut operator, cycle, _sim) = homed().await;
    // The second light is switched off, so it refuses the move the lift sends it second.
    let second = operator.light[1];
    assert_eq!(operator.outcome(second, AxisCommand::Disable).await, Outcome::Applied);
    operator.shows(&[AxisState::Disabled]).await;
    let Answer { outcome, rejected_command, .. } =
        answer(&operator.clients, &[(operator.lift, Value::AxisCommand(move_to(60_000)))]).await;
    assert_eq!(outcome, Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled)));
    assert_eq!(rejected_command, Some(0));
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

/// A level whose code has a mistake that ends the thread that reads it.
struct Broken;

impl FrontTarget for Broken {
    fn info(&self, _: &Description) -> TargetInfo {
        TargetInfo::new("Broken", TargetKind::Boolean)
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, _: &[Reading]) -> Reading {
        panic!("a mistake in an abstraction");
    }
}

#[tokio::test]
async fn once_the_pump_ended_on_a_mistake_every_follow_ends_and_no_command_is_queued() {
    let (port, cycle, _sim) = lights();
    let light = lights_of(&port)[0];
    let clients = start(port, vec![Box::new(Broken)], ClientLimits::default()).unwrap();
    let mut followed = clients.follow(&[clients.description().target("Broken").unwrap()], Duration::ZERO);
    assert_eq!(in_time(followed.next()).await, None);
    let queued = in_time(clients.send(&[(light, Value::AxisCommand(AxisCommand::Enable))])).await;
    assert!(matches!(queued, Err(NotQueued::Ended)), "{queued:?}");
    stop(cycle);
}
