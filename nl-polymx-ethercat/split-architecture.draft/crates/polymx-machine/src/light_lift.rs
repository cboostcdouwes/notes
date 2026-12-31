//! The light lift: the machine's two lights, each on an axis of its own, as one axis for clients.
//!
//! - **Where the lights stand.** The second light goes `second_light_higher_by` above the first,
//!   at every height. The height read is the first light's.
//! - **What is refused before anything is sent.** A height or a move setting that one of the lights
//!   would not take, and a fault reset while neither is in a fault. Of the moves it takes one to a
//!   position only: no speed or torque to follow, no hold.
//! - **What is sent.** Enable, disable, home, stop and a move go to both lights, read by one cycle
//!   together. A fault reset goes to the lights in a fault, since another would refuse it.
//! - **When one light refuses,** the client's command is rejected with that light's reason, and the
//!   other is stopped where it accepted its own. The one that refused goes on with what it was doing.
//! - **What it reads** is the state of the light furthest from standing ready. So it moves until
//!   the last light stands, and is in a fault as soon as one is; the other goes on, since nothing here
//!   acts by itself.
//!
//! The lights start together and are not kept together on the way: each makes its own move. Each also
//! stays a target a client commands on its own.

use crate::{LIGHT_LIFT, LIGHTS};
use ethercat_frontend::targets::FrontTarget;
use ethercat_machine_file::{LoadError, Machine};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Description, Limits, Origin, Outcome, Quantity, Reading, Reason,
    TargetId, TargetInfo, TargetKind, Value, axis_part,
};
use ethercat_realtime::Config;
use serde::Deserialize;

/// The group a display shows the lift in, with the lights.
const DISPLAY_GROUP: &str = "Light lift";

/// The machine file's `[abstraction]` tables.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Abstractions {
    #[serde(rename = "LightLift")]
    light_lift: LightLiftKeys,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LightLiftKeys {
    /// How much higher above its own homing reference the second light goes than the first, in the
    /// lights' unit; negative for lower. It makes up for how the two homing sensors are mounted.
    second_light_higher_by: f64,
}

/// The file's `second_light_higher_by`.
pub fn second_light_higher_by(file: &Machine) -> Result<f64, LoadError> {
    Ok(file.abstractions::<Abstractions>()?.light_lift.second_light_higher_by)
}

/// The front end's targets of the lift, for a configuration that is complete: they are numbered on
/// from the machine's.
pub fn light_lift(config: &mut Config, second_light_higher_by: f64) -> Vec<Box<dyn FrontTarget>> {
    let [first, second] = LIGHTS.map(|light| {
        let mut part = |part: &str| config.target(&format!("{light}.{part}"));
        Light {
            position: part(axis_part::POSITION),
            move_speed: part(axis_part::MOVE_SPEED),
            move_acceleration: part(axis_part::MOVE_ACCELERATION),
            axis: config.axis(light).id(),
        }
    });
    let [of_first, of_second] = [first, second].map(|light| config.targets().nth(light.axis.into())?.unit.clone());
    if of_first != of_second {
        config.problem(format_args!("{LIGHT_LIFT}: its lights are not in one unit"));
    }
    let place = config.targets().len() as TargetId;
    light_lift_of([first, second], second_light_higher_by, place)
}

/// One of the lights, and its parts of these names.
#[derive(Debug, Clone, Copy)]
pub struct Light {
    pub axis: TargetId,
    pub position: TargetId,
    pub move_speed: TargetId,
    pub move_acceleration: TargetId,
}

/// The lift of these lights: the axis, its height and the two settings its moves are made at, in this
/// order. `place` is the first one's number in the description clients get.
pub fn light_lift_of(lights: [Light; 2], second_higher_by: f64, place: TargetId) -> Vec<Box<dyn FrontTarget>> {
    let of_lights = |setting: fn(Light) -> TargetId| lights.map(setting);
    let lift = LightLift { lights, second_higher_by };
    vec![
        Box::new(lift),
        Box::new(Height { lift, place }),
        Box::new(MoveSetting {
            part: axis_part::MOVE_SPEED,
            lift: place,
            of_lights: of_lights(|light| light.move_speed),
        }),
        Box::new(MoveSetting {
            part: axis_part::MOVE_ACCELERATION,
            lift: place,
            of_lights: of_lights(|light| light.move_acceleration),
        }),
    ]
}

/// The limits the machine describes a target with, where it has any.
fn limits_of(target: TargetId, quantity: Quantity, machine: &Description) -> Limits {
    let described = machine.targets.get(usize::from(target));
    described.and_then(|target| target.limits_of(quantity)).unwrap_or(Limits::UNBOUNDED)
}

#[derive(Clone, Copy)]
struct LightLift {
    lights: [Light; 2],
    second_higher_by: f64,
}

impl LightLift {
    fn axes(&self) -> [TargetId; 2] {
        self.lights.map(|light| light.axis)
    }

    /// The heights at which both lights are within their own travel.
    fn travel(&self, machine: &Description) -> Limits {
        let [first, second] = self.axes().map(|axis| limits_of(axis, Quantity::Position, machine));
        let lowered = |end: Option<f64>| end.map(|end| end - self.second_higher_by);
        first.within(Limits { min: lowered(second.min), max: lowered(second.max) })
    }
}

fn state(axis: TargetId, readings: &[Reading]) -> Option<AxisState> {
    match readings.get(usize::from(axis))?.value {
        Value::Axis(state) => Some(state),
        _ => None,
    }
}

impl FrontTarget for LightLift {
    fn info(&self, machine: &Description) -> TargetInfo {
        let first = machine.targets.get(usize::from(self.lights[0].axis));
        TargetInfo {
            writable: true,
            features: vec![AxisFeature::Positioning],
            limits: vec![(Quantity::Position, self.travel(machine))],
            unit: first.and_then(|axis| axis.unit.clone()),
            ..TargetInfo::new(LIGHT_LIFT, TargetKind::Axis)
        }
    }

    fn made_of(&self) -> Vec<TargetId> {
        self.axes().into()
    }

    fn display_group(&self) -> Option<String> {
        Some(DISPLAY_GROUP.into())
    }

    fn commands(
        &self,
        value: Value,
        readings: &[Reading],
        machine: &Description,
    ) -> Result<Vec<(TargetId, Value)>, Reason> {
        match value.axis_command()? {
            AxisCommand::MoveTo { position, direction: None } => {
                if !self.travel(machine).contains(position) {
                    return Err(Reason::OutOfRange);
                }
                let to = |position| Value::AxisCommand(AxisCommand::MoveTo { position, direction: None });
                let [first, second] = self.axes();
                Ok(vec![(first, to(position)), (second, to(position + self.second_higher_by))])
            }
            AxisCommand::ResetFault => {
                let mut faulted = self.made_of();
                faulted.retain(|axis| state(*axis, readings) == Some(AxisState::Error));
                match faulted.is_empty() {
                    true => Err(Reason::Axis(AxisRefusal::NotFaulted)),
                    false => Ok(faulted.into_iter().map(|axis| (axis, value)).collect()),
                }
            }
            AxisCommand::Enable | AxisCommand::Disable | AxisCommand::Home | AxisCommand::Stop => {
                Ok(self.axes().map(|axis| (axis, value)).into())
            }
            // Of the moves to a position, one the other way round is a rotary axis's.
            AxisCommand::MoveTo { .. }
            | AxisCommand::MoveBy { .. }
            | AxisCommand::Hold
            | AxisCommand::Resume
            | AxisCommand::Speed { .. }
            | AxisCommand::Torque { .. } => Err(Reason::NoSuchCommand),
        }
    }

    fn after_a_rejection(&self, _: Value, parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        let accepted = parts.iter().filter(|(_, outcome)| *outcome == Outcome::Applied);
        accepted.map(|(axis, _)| (*axis, Value::AxisCommand(AxisCommand::Stop))).collect()
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let states = self.axes().map(|axis| state(axis, readings));
        let furthest_from_ready_first = [
            AxisState::Error,
            AxisState::Homing,
            AxisState::Moving,
            AxisState::Disabled,
            AxisState::NotHomed,
            AxisState::Idle,
        ];
        let of_both = furthest_from_ready_first.into_iter().find(|state| states.contains(&Some(*state)));
        let [first, second] = self.axes().map(|axis| readings.get(usize::from(axis)).and_then(|axis| axis.fresh_at));
        Reading { value: Value::Axis(of_both.unwrap_or(AxisState::Error)), fresh_at: first.min(second) }
    }
}

/// The lift's height, a part of it that is only read: the first light's position.
struct Height {
    lift: LightLift,
    /// The lift's own number.
    place: TargetId,
}

impl FrontTarget for Height {
    fn info(&self, machine: &Description) -> TargetInfo {
        let first = machine.targets.get(usize::from(self.lift.lights[0].position));
        TargetInfo {
            limits: vec![(Quantity::Value, self.lift.travel(machine))],
            unit: first.and_then(|position| position.unit.clone()),
            part_of: Some(self.place),
            ..TargetInfo::new(format!("{LIGHT_LIFT}.{}", axis_part::POSITION), TargetKind::Float)
        }
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let never = Reading { value: Value::Float(None), fresh_at: None };
        readings.get(usize::from(self.lift.lights[0].position)).copied().unwrap_or(never)
    }
}

/// The speed or the acceleration the lift's moves are made at: a part of it that writes the setting of
/// both lights, or of neither, and reads the first one's.
struct MoveSetting {
    /// Its name on an axis.
    part: &'static str,
    /// The lift's own number.
    lift: TargetId,
    of_lights: [TargetId; 2],
}

impl MoveSetting {
    /// What both lights take for the setting.
    fn limits(&self, machine: &Description) -> Limits {
        let [first, second] = self.of_lights.map(|setting| limits_of(setting, Quantity::Value, machine));
        first.within(second)
    }
}

impl FrontTarget for MoveSetting {
    /// The first light's setting as the machine describes it, as a part of the lift.
    fn info(&self, machine: &Description) -> TargetInfo {
        TargetInfo {
            name: format!("{LIGHT_LIFT}.{}", self.part),
            origin: Origin::Virtual,
            device: None,
            limits: vec![(Quantity::Value, self.limits(machine))],
            part_of: Some(self.lift),
            ..machine.targets[usize::from(self.of_lights[0])].clone()
        }
    }

    fn commands(&self, value: Value, _: &[Reading], machine: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        match self.limits(machine).contains(value.float()?) {
            true => Ok(self.of_lights.map(|setting| (setting, value)).into()),
            false => Err(Reason::OutOfRange),
        }
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let never = Reading { value: Value::Float(Some(0.0)), fresh_at: None };
        readings.get(usize::from(self.of_lights[0])).copied().unwrap_or(never)
    }
}
