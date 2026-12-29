//! The light lift: the machine's two lights as one axis, for clients. An abstraction of the
//! front end, above the port; the two lights stay axes a client commands on their own.

use crate::LIGHTS;
use ethercat_frontend::targets::FrontTarget;
use ethercat_machine_file::Machine;
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Description, Limits, Origin, Outcome, Quantity,
    Reading, Reason, TargetId, TargetInfo, TargetKind, Value, axis_part,
};
use ethercat_realtime::Config;
use serde::Deserialize;

/// The lift's name as clients see it, and the name of its table in the machine file.
pub const LIGHT_LIFT: &str = "LightLift";

/// The key of the lift's table that [`LightLiftKeys::second_light_higher_by`] is read from.
pub(crate) const LIGHT_LIFT_SECOND_HIGHER_BY: &str = "second_light_higher_by";

/// The lift's table in the machine file, `[abstraction.LightLift]`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct LightLiftKeys {
    /// How much higher above its own homing reference the second light goes than the first,
    /// at every height of the lift, in the lights' unit; negative for lower. It makes up for
    /// the two homing sensors being mounted each on its own, and is found by moving the
    /// lights one by one.
    #[serde(default)]
    second_light_higher_by: i32,
}

/// The lift, its height and the two settings its moves are made at, as the front end's targets
/// of this machine, in the order the front end describes them. The configuration is complete
/// when this is called: the front end's targets follow the machine's in the description, and
/// the lift's parts name the lift by its place there. What is wrong with the file's table of
/// the lift is a problem the configuration keeps.
pub fn light_lift(config: &mut Config, file: &Machine) -> Vec<Box<dyn FrontTarget>> {
    for unread in file.abstractions_other_than(&[LIGHT_LIFT]) {
        config.problem(format_args!("abstraction {unread}: the machine has no abstraction of that name"));
    }
    let keys = file.abstraction::<LightLiftKeys>(LIGHT_LIFT).unwrap_or_else(|problem| {
        config.problem(format_args!("{problem}"));
        LightLiftKeys::default()
    });
    let lights = LIGHTS.map(|light| config.axis(light).id());
    let part = |config: &mut Config, light: usize, part: &str| config.target(&format!("{}.{part}", LIGHTS[light]));
    let first_position = part(config, 0, axis_part::POSITION);
    let first_move_end = part(config, 0, axis_part::MOVE_END);
    let lift = config.targets().len() as TargetId;
    let second_higher_by = keys.second_light_higher_by;
    let mut targets: Vec<Box<dyn FrontTarget>> = vec![
        Box::new(LightLift { lights, first_position, first_move_end, second_higher_by }),
        Box::new(LightLiftHeight { lift, first_position, lights, second_higher_by }),
    ];
    for setting in [axis_part::MOVE_SPEED, axis_part::MOVE_ACCELERATION] {
        let of_lights = [0, 1].map(|light| part(config, light, setting));
        targets.push(Box::new(LightLiftMoveSetting { setting, lift, of_lights }));
    }
    targets
}

/// The heights of the lift at which each light is within its own travel, as the machine
/// describes the lights: the second light stands `second_higher_by` above the lift's height.
fn travel(lights: [TargetId; 2], second_higher_by: i32, machine: &Description) -> Limits {
    let of_light = |light: usize| {
        let described = machine.targets.get(usize::from(lights[light]));
        described.and_then(|light| light.limits_of(Quantity::Position)).unwrap_or(Limits::UNBOUNDED)
    };
    let lowered = |end: Option<i64>| end.map(|end| end - i64::from(second_higher_by));
    let of_second = of_light(1);
    of_light(0).within(Limits { min: lowered(of_second.min), max: lowered(of_second.max) })
}

/// The two lights as one axis: it is enabled, homed, moved, held and stopped as one, and reads
/// as the state of the light that is furthest from standing ready. Its height is the first
/// light's; the second light stands `second_higher_by` above that.
struct LightLift {
    lights: [TargetId; 2],
    /// The first light's position and the end of its move: where a move by a distance starts.
    first_position: TargetId,
    first_move_end: TargetId,
    second_higher_by: i32,
}

fn measured(readings: &[Reading], target: TargetId) -> Option<f64> {
    match readings.get(usize::from(target))?.value {
        Value::Measurement(measured) => measured,
        _ => None,
    }
}

impl LightLift {
    fn light(&self, readings: &[Reading], light: usize) -> Option<AxisState> {
        match readings.get(usize::from(self.lights[light]))?.value {
            Value::Axis(state) => Some(state),
            _ => None,
        }
    }

    fn travel(&self, machine: &Description) -> Limits {
        travel(self.lights, self.second_higher_by, machine)
    }

    /// The move to a height, given to both lights, where both can reach it.
    fn to(&self, height: i32, machine: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        if !self.travel(machine).contains(height.into()) {
            return Err(Reason::OutOfRange);
        }
        let second = height.checked_add(self.second_higher_by).ok_or(Reason::OutOfRange)?;
        let to = |position| Value::AxisCommand(AxisCommand::MoveTo { position, direction: None });
        Ok(vec![(self.lights[0], to(height)), (self.lights[1], to(second))])
    }
}

impl FrontTarget for LightLift {
    fn info(&self, machine: &Description) -> TargetInfo {
        let first = machine.targets.get(usize::from(self.lights[0]));
        TargetInfo {
            name: LIGHT_LIFT.into(),
            kind: TargetKind::Axis,
            origin: Origin::Virtual,
            device: None,
            features: vec![AxisFeature::Positioning],
            limits: vec![(Quantity::Position, self.travel(machine))],
            unit: first.and_then(|light| light.unit.clone()),
            fault_codes: &[],
            part_of: None,
        }
    }

    fn made_of(&self) -> Vec<TargetId> {
        self.lights.into()
    }

    fn display_group(&self) -> Option<String> {
        Some("Light lift".into())
    }

    fn commands(
        &self,
        value: Value,
        readings: &[Reading],
        machine: &Description,
    ) -> Result<Vec<(TargetId, Value)>, Reason> {
        let both = || Ok(self.lights.map(|light| (light, value)).into());
        match value.axis_command()? {
            AxisCommand::MoveTo { position, direction: None } => self.to(position, machine),
            // Both lights end at the lift's one height: the distance counts from where the
            // first light's move ends, or from where it stands.
            AxisCommand::MoveBy { distance } => {
                let from = measured(readings, self.first_move_end)
                    .or_else(|| measured(readings, self.first_position))
                    .ok_or(Reason::NotExchanging)?;
                let position = (from.round() as i64).checked_add(distance.into());
                self.to(position.and_then(|to| i32::try_from(to).ok()).ok_or(Reason::OutOfRange)?, machine)
            }
            // Only a light in a fault takes a reset: the other would refuse it, and the lift
            // with it.
            AxisCommand::ResetFault => {
                let faulted = |light: &usize| self.light(readings, *light) == Some(AxisState::Error);
                let faulted: Vec<usize> = (0..self.lights.len()).filter(faulted).collect();
                match faulted.is_empty() {
                    true => Err(Reason::Axis(AxisRefusal::NotFaulted)),
                    false => Ok(faulted.iter().map(|light| (self.lights[*light], value)).collect()),
                }
            }
            AxisCommand::Enable
            | AxisCommand::Disable
            | AxisCommand::Home
            | AxisCommand::Stop
            | AxisCommand::Hold
            | AxisCommand::Resume => both(),
            // A way round is for a rotary axis; a speed or a torque to follow is not a lift's.
            AxisCommand::MoveTo { .. } | AxisCommand::Speed { .. } | AxisCommand::Torque { .. } => {
                Err(Reason::NoSuchCommand)
            }
        }
    }

    /// Stops the light that took its command; the one that refused is left to what it was doing.
    fn after_a_rejection(&self, parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        let applied = parts.iter().filter(|(_, outcome)| *outcome == Outcome::Applied);
        applied.map(|(light, _)| (*light, Value::AxisCommand(AxisCommand::Stop))).collect()
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let lights = [self.light(readings, 0), self.light(readings, 1)];
        let furthest_from_ready_first = [
            AxisState::Error,
            AxisState::Homing,
            AxisState::Moving,
            AxisState::Disabled,
            AxisState::NotHomed,
            AxisState::Idle,
        ];
        let of_the_pair = furthest_from_ready_first.into_iter().find(|state| lights.contains(&Some(*state)));
        let fresh = self.lights.map(|light| readings.get(usize::from(light)).and_then(|light| light.fresh_at));
        Reading {
            value: Value::Axis(of_the_pair.unwrap_or(AxisState::Error)),
            fresh_at: fresh[0].min(fresh[1]),
        }
    }
}

/// The lift's height: a part of the lift, which reads what the first light's position reads.
struct LightLiftHeight {
    lift: TargetId,
    first_position: TargetId,
    lights: [TargetId; 2],
    second_higher_by: i32,
}

impl FrontTarget for LightLiftHeight {
    fn info(&self, machine: &Description) -> TargetInfo {
        let first = machine.targets.get(usize::from(self.first_position));
        TargetInfo {
            name: format!("{LIGHT_LIFT}.{}", axis_part::POSITION),
            kind: TargetKind::Measurement,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: vec![(Quantity::Value, travel(self.lights, self.second_higher_by, machine))],
            unit: first.and_then(|position| position.unit.clone()),
            fault_codes: &[],
            part_of: Some(self.lift),
        }
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let never = Reading { value: Value::Measurement(None), fresh_at: None };
        readings.get(usize::from(self.first_position)).copied().unwrap_or(never)
    }
}

/// One of the two settings the lift's moves are made at, the speed or the acceleration: a part
/// of the lift that writes the setting of both lights and reads the first light's.
struct LightLiftMoveSetting {
    /// The part's name on an axis.
    setting: &'static str,
    lift: TargetId,
    /// The same setting of each light.
    of_lights: [TargetId; 2],
}

impl LightLiftMoveSetting {
    /// What both lights take for the setting, as the machine describes theirs.
    fn limits(&self, machine: &Description) -> Limits {
        let of_light = |setting: &TargetId| {
            let described = machine.targets.get(usize::from(*setting));
            described.and_then(|setting| setting.limits_of(Quantity::Value)).unwrap_or(Limits::UNBOUNDED)
        };
        self.of_lights.iter().map(of_light).fold(Limits::UNBOUNDED, Limits::within)
    }
}

impl FrontTarget for LightLiftMoveSetting {
    /// The first light's setting as the machine describes it, as a part of the lift.
    fn info(&self, machine: &Description) -> TargetInfo {
        let first = &machine.targets[usize::from(self.of_lights[0])];
        TargetInfo {
            name: format!("{LIGHT_LIFT}.{}", self.setting),
            origin: Origin::Virtual,
            device: None,
            limits: vec![(Quantity::Value, self.limits(machine))],
            part_of: Some(self.lift),
            ..first.clone()
        }
    }

    /// Both lights get the value, or neither where one would not take it.
    fn commands(&self, value: Value, _: &[Reading], machine: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        match self.limits(machine).contains(value.number()?.into()) {
            true => Ok(self.of_lights.map(|setting| (setting, value)).into()),
            false => Err(Reason::OutOfRange),
        }
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let never = Reading { value: Value::Number(0), fresh_at: None };
        readings.get(usize::from(self.of_lights[0])).copied().unwrap_or(never)
    }
}
