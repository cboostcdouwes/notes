//! Several axes as one, such as a lift of two lights, each on an axis of its own. Every machine can
//! have one; its machine file states it, in a `[combined_axis.<name>]` table.
//!
//! To a client it is an axis with a position, a `move_speed` and a `move_acceleration`:
//!
//! - **Where the axes stand.** Each axis has an offset: where it stands when the combined axis
//!   stands at 0. A move to a position sends each axis to that position plus its offset. The
//!   position read is the first axis's, less its offset.
//! - **What is refused before anything is sent.** A position or a move setting that one of the axes
//!   would not take, and a fault reset while no axis is in a fault. Of the moves it takes one to a
//!   position only: no speed or torque to follow, no hold.
//! - **What is sent.** Enable, disable, home, stop and a move go to every axis, read by one cycle
//!   together. A fault reset goes to the axes in a fault, since another would refuse it.
//! - **When one axis refuses,** the client's command is rejected with that axis's reason, and the axes
//!   that accepted theirs are stopped. The one that refused goes on with what it was doing.
//! - **What it reads** is the state of the axis furthest from standing ready. So it moves until
//!   the last axis stands, and is in a fault as soon as one axis is; the others go on, since
//!   nothing here acts by itself.
//!
//! The axes start together and are not kept together on the way: each makes its own move. Axes that
//! would damage something when they are not at the same height need a function block below the
//! port. Each axis also stays a target a client commands on its own.

use crate::targets::FrontTarget;
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Description, Limits, Origin, Outcome, Quantity, Reading, Reason,
    TargetId, TargetInfo, TargetKind, Value, axis_part,
};

/// One of the axes a combined axis is made of.
#[derive(Debug, Clone, Copy)]
pub struct AxisWithOffset {
    pub axis: TargetId,
    /// Where the axis stands when the combined axis stands at 0, in the unit they all have.
    pub offset: f64,
    /// The axis's parts of these names.
    pub position: TargetId,
    pub move_speed: TargetId,
    pub move_acceleration: TargetId,
}

/// The front end's targets of the combined axis `name`: the axis, its position and the two settings
/// its moves are made at, in this order. `place` is the first one's number in the description
/// clients get: the machine's targets come first there, then the front end's in the order given.
/// `axes` holds one axis at least.
pub fn combined_axis(
    name: &str,
    display_group: Option<String>,
    axes: &[AxisWithOffset],
    place: TargetId,
) -> Vec<Box<dyn FrontTarget>> {
    let part = |part: &str| format!("{name}.{part}");
    let setting = |named: &str, of_axis: fn(&AxisWithOffset) -> TargetId| {
        Box::new(MoveSetting { name: part(named), whole: place, of_axes: axes.iter().map(of_axis).collect() })
    };
    vec![
        Box::new(CombinedAxis { name: name.to_owned(), display_group, axes: axes.to_vec() }),
        Box::new(Position { name: part(axis_part::POSITION), whole: place, axes: axes.to_vec() }),
        setting(axis_part::MOVE_SPEED, |axis| axis.move_speed),
        setting(axis_part::MOVE_ACCELERATION, |axis| axis.move_acceleration),
    ]
}

/// The limits the machine describes a target with, where it has any.
fn limits_of(target: TargetId, quantity: Quantity, machine: &Description) -> Limits {
    let described = machine.targets.get(usize::from(target));
    described.and_then(|target| target.limits_of(quantity)).unwrap_or(Limits::UNBOUNDED)
}

/// The positions at which every axis is within its own travel.
fn travel(axes: &[AxisWithOffset], machine: &Description) -> Limits {
    let of_axis = |axis: &AxisWithOffset| {
        let Limits { min, max } = limits_of(axis.axis, Quantity::Position, machine);
        Limits { min: min.map(|min| min - axis.offset), max: max.map(|max| max - axis.offset) }
    };
    axes.iter().map(of_axis).fold(Limits::UNBOUNDED, Limits::within)
}

struct CombinedAxis {
    name: String,
    display_group: Option<String>,
    axes: Vec<AxisWithOffset>,
}

fn state(axis: TargetId, readings: &[Reading]) -> Option<AxisState> {
    match readings.get(usize::from(axis))?.value {
        Value::Axis(state) => Some(state),
        _ => None,
    }
}

impl FrontTarget for CombinedAxis {
    fn info(&self, machine: &Description) -> TargetInfo {
        let first = machine.targets.get(usize::from(self.axes[0].axis));
        TargetInfo {
            writable: true,
            features: vec![AxisFeature::Positioning],
            limits: vec![(Quantity::Position, travel(&self.axes, machine))],
            unit: first.and_then(|axis| axis.unit.clone()),
            ..TargetInfo::new(&self.name, TargetKind::Axis)
        }
    }

    fn made_of(&self) -> Vec<TargetId> {
        self.axes.iter().map(|axis| axis.axis).collect()
    }

    fn display_group(&self) -> Option<String> {
        self.display_group.clone()
    }

    fn commands(
        &self,
        value: Value,
        readings: &[Reading],
        machine: &Description,
    ) -> Result<Vec<(TargetId, Value)>, Reason> {
        match value.axis_command()? {
            AxisCommand::MoveTo { position, direction: None } => {
                if !travel(&self.axes, machine).contains(position) {
                    return Err(Reason::OutOfRange);
                }
                let to = |offset| AxisCommand::MoveTo { position: position + offset, direction: None };
                Ok(self.axes.iter().map(|axis| (axis.axis, Value::AxisCommand(to(axis.offset)))).collect())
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
                Ok(self.made_of().into_iter().map(|axis| (axis, value)).collect())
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
        let states: Vec<Option<AxisState>> = self.axes.iter().map(|axis| state(axis.axis, readings)).collect();
        let furthest_from_ready_first = [
            AxisState::Error,
            AxisState::Homing,
            AxisState::Moving,
            AxisState::Disabled,
            AxisState::NotHomed,
            AxisState::Idle,
        ];
        let of_all = furthest_from_ready_first.into_iter().find(|state| states.contains(&Some(*state)));
        let fresh_at = |axis: &AxisWithOffset| readings.get(usize::from(axis.axis)).and_then(|axis| axis.fresh_at);
        Reading {
            value: Value::Axis(of_all.unwrap_or(AxisState::Error)),
            fresh_at: self.axes.iter().map(fresh_at).min().flatten(),
        }
    }
}

/// The position part of a combined axis, which is only read.
struct Position {
    name: String,
    whole: TargetId,
    axes: Vec<AxisWithOffset>,
}

impl FrontTarget for Position {
    fn info(&self, machine: &Description) -> TargetInfo {
        let first = machine.targets.get(usize::from(self.axes[0].position));
        TargetInfo {
            limits: vec![(Quantity::Value, travel(&self.axes, machine))],
            unit: first.and_then(|position| position.unit.clone()),
            part_of: Some(self.whole),
            ..TargetInfo::new(&self.name, TargetKind::Float)
        }
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Err(Reason::ReadOnly)
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let first = &self.axes[0];
        match readings.get(usize::from(first.position)) {
            Some(Reading { value: Value::Float(Some(position)), fresh_at }) => {
                Reading { value: Value::Float(Some(position - first.offset)), fresh_at: *fresh_at }
            }
            Some(not_known) => *not_known,
            None => Reading { value: Value::Float(None), fresh_at: None },
        }
    }
}

/// The speed or the acceleration a combined axis's moves are made at: a part of it that writes the
/// setting of every axis, or of none, and reads the first one's.
struct MoveSetting {
    name: String,
    whole: TargetId,
    /// The same setting of each axis.
    of_axes: Vec<TargetId>,
}

impl MoveSetting {
    /// What every axis takes for the setting.
    fn limits(&self, machine: &Description) -> Limits {
        let of_axis = |setting: &TargetId| limits_of(*setting, Quantity::Value, machine);
        self.of_axes.iter().map(of_axis).fold(Limits::UNBOUNDED, Limits::within)
    }
}

impl FrontTarget for MoveSetting {
    /// The first axis's setting as the machine describes it, as a part of the combined axis.
    fn info(&self, machine: &Description) -> TargetInfo {
        TargetInfo {
            name: self.name.clone(),
            origin: Origin::Virtual,
            device: None,
            limits: vec![(Quantity::Value, self.limits(machine))],
            part_of: Some(self.whole),
            ..machine.targets[usize::from(self.of_axes[0])].clone()
        }
    }

    fn commands(&self, value: Value, _: &[Reading], machine: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        match self.limits(machine).contains(value.float()?) {
            true => Ok(self.of_axes.iter().map(|setting| (*setting, value)).collect()),
            false => Err(Reason::OutOfRange),
        }
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let never = Reading { value: Value::Float(Some(0.0)), fresh_at: None };
        readings.get(usize::from(self.of_axes[0])).copied().unwrap_or(never)
    }
}
