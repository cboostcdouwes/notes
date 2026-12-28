//! The light lift: the machine's two lights as one axis, for clients. An abstraction of the
//! front end, above the port; the two lights stay axes a client commands on their own.

use crate::LIGHTS;
use ethercat_frontend::targets::FrontTarget;
use ethercat_machine_file::Machine;
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Limits, Origin, Outcome, Quantity, Reading,
    Reason, TargetId, TargetInfo, TargetKind, Value, axis_part,
};
use ethercat_realtime::Config;

/// The lift's name as clients see it.
pub const LIGHT_LIFT: &str = "LightLift";

/// The lift and its height, as the front end's targets of this machine, in the order the front
/// end describes them. The configuration is complete when this is called: the front end's
/// targets follow the machine's in the description, and the lift's height names the lift by
/// its place there.
pub fn light_lift(config: &mut Config, file: &Machine) -> Vec<Box<dyn FrontTarget>> {
    let lights = LIGHTS.map(|light| config.axis(light).id());
    let part = |config: &mut Config, part: &str| config.target(&format!("{}.{part}", LIGHTS[0]));
    let first_position = part(config, axis_part::POSITION);
    let first_move_end = part(config, axis_part::MOVE_END);
    // Where both lights can be: what the file states for each, taken together.
    let stated = |light: &&str| file.signals.iter().find(|signal| signal.name == *light)?.limits_of(Quantity::Position);
    let travel = LIGHTS.iter().filter_map(stated).fold(Limits::UNBOUNDED, Limits::within);
    let unit = config.targets()[usize::from(lights[0])].unit.clone();
    let lift = config.targets().len() as TargetId;
    vec![
        Box::new(LightLift { lights, first_position, first_move_end, travel, unit: unit.clone() }),
        Box::new(LightLiftHeight { lift, first_position, travel, unit }),
    ]
}

/// The two lights as one axis: it is enabled, homed, moved, held and stopped as one, and reads
/// as the state of the light that is furthest from standing ready.
struct LightLift {
    lights: [TargetId; 2],
    /// The first light's position and the end of its move: where a move by a distance starts.
    first_position: TargetId,
    first_move_end: TargetId,
    /// The heights both lights can reach.
    travel: Limits,
    unit: Option<String>,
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

    /// The move to a height, given to both lights, where both can reach it.
    fn to(&self, position: i32) -> Result<Vec<(TargetId, Value)>, Reason> {
        if !self.travel.contains(position.into()) {
            return Err(Reason::OutOfRange);
        }
        let to = Value::AxisCommand(AxisCommand::MoveTo { position, direction: None });
        Ok(self.lights.map(|light| (light, to)).into())
    }
}

impl FrontTarget for LightLift {
    fn info(&self) -> TargetInfo {
        TargetInfo {
            name: LIGHT_LIFT.into(),
            kind: TargetKind::Axis,
            origin: Origin::Virtual,
            device: None,
            features: vec![AxisFeature::Positioning],
            limits: vec![(Quantity::Position, self.travel)],
            unit: self.unit.clone(),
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

    fn commands(&self, value: Value, readings: &[Reading]) -> Result<Vec<(TargetId, Value)>, Reason> {
        let both = || Ok(self.lights.map(|light| (light, value)).into());
        match value.axis_command()? {
            AxisCommand::MoveTo { position, direction: None } => self.to(position),
            // Both lights end at one height: the distance counts from where the first light's
            // move ends, or from where it stands.
            AxisCommand::MoveBy { distance } => {
                let from = measured(readings, self.first_move_end)
                    .or_else(|| measured(readings, self.first_position))
                    .ok_or(Reason::NotExchanging)?;
                let position = (from.round() as i64).checked_add(distance.into());
                self.to(position.and_then(|to| i32::try_from(to).ok()).ok_or(Reason::OutOfRange)?)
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
    travel: Limits,
    unit: Option<String>,
}

impl FrontTarget for LightLiftHeight {
    fn info(&self) -> TargetInfo {
        TargetInfo {
            name: format!("{LIGHT_LIFT}.{}", axis_part::POSITION),
            kind: TargetKind::Measurement,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: vec![(Quantity::Value, self.travel)],
            unit: self.unit.clone(),
            fault_codes: &[],
            part_of: Some(self.lift),
        }
    }

    fn commands(&self, _: Value, _: &[Reading]) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let never = Reading { value: Value::Measurement(None), fresh_at: None };
        readings.get(usize::from(self.first_position)).copied().unwrap_or(never)
    }
}
