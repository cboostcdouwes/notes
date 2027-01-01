//! The two lights as one axis.

use ethercat_frontend::targets::FrontTarget;
use ethercat_port::{
    AxisCommand, AxisRefusal, AxisState, Description, Limits, Outcome, Quantity, Reading, Reason, TargetId, TargetInfo,
    Value, axis_part,
};
use ethercat_realtime::Config;
use serde::Deserialize;

const NAME: &str = "LightLift";

/// How far two ends may be from level and still be one move's, in the lights' unit: the drive rounds.
const ROUNDING: f64 = 1.0;

/// The `[abstraction.LightLift]` table.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightLiftKeys {
    /// The heading a display shows it under.
    group: String,
    /// The light whose position is the lift's.
    height_of: String,
    beside: String,
    /// What `beside` reads more than `height_of` where the two are level.
    beside_reads_more: f64,
}

/// When one light gives up a move the two make together, the other one is stopped. They make one
/// together while their moves end level.
pub fn stops_together(config: &mut Config, keys: &LightLiftKeys) {
    let lights = [&keys.height_of, &keys.beside].map(|light| config.axis(light));
    let more = keys.beside_reads_more;
    let mut together = false;
    config.on_cycle("LightsStopTogether", move |io| {
        let [Some(first), Some(beside)] = lights.map(|light| io.read(light)) else {
            return;
        };
        if together {
            for (one, other, others) in [(first, lights[1], beside), (beside, lights[0], first)] {
                if one.target.is_none() && others.state == AxisState::Moving {
                    io.stop(other);
                }
            }
        }
        together = end_level(first.target, beside.target, more).is_some();
    });
}

/// Where the lift's move ends, if the two ends are level.
fn end_level(first: Option<f64>, beside: Option<f64>, more: f64) -> Option<f64> {
    first.filter(|first| beside.is_some_and(|beside| (beside - more - first).abs() <= ROUNDING))
}

/// What of the lift a target is. All but the axis itself are its parts.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    Axis,
    /// As the light reads it whose position is the lift's.
    OfTheFirst(&'static str),
    MoveEnd,
    Referenced,
    /// A setting of the moves: written to both lights, and read as the lower of the two.
    Setting(&'static str),
}

impl Shows {
    fn part(self) -> Option<&'static str> {
        match self {
            Shows::Axis => None,
            Shows::OfTheFirst(part) | Shows::Setting(part) => Some(part),
            Shows::MoveEnd => Some(axis_part::MOVE_END),
            Shows::Referenced => Some(axis_part::REFERENCED),
        }
    }
}

const SETTINGS: [&str; 2] = [axis_part::MOVE_SPEED, axis_part::MOVE_ACCELERATION];

/// The axis comes first: its parts are described as parts of the first abstraction.
pub fn targets(config: &mut Config, keys: &LightLiftKeys) -> Vec<Box<dyn FrontTarget>> {
    let shown = [
        Shows::Axis,
        Shows::OfTheFirst(axis_part::POSITION),
        Shows::OfTheFirst(axis_part::SPEED),
        Shows::MoveEnd,
        Shows::Referenced,
        Shows::Setting(SETTINGS[0]),
        Shows::Setting(SETTINGS[1]),
    ];
    let mut target = |shows: Shows| {
        let of = [&keys.height_of, &keys.beside].map(|light| {
            let name = shows.part().map_or(light.clone(), |part| format!("{light}.{part}"));
            config.target(&name)
        });
        let settings =
            [&keys.height_of, &keys.beside].map(|light| SETTINGS.map(|part| config.target(&format!("{light}.{part}"))));
        let more = keys.beside_reads_more;
        Box::new(Lift { shows, of, settings, more, group: keys.group.clone() }) as Box<dyn FrontTarget>
    };
    shown.map(&mut target).into()
}

struct Lift {
    shows: Shows,
    /// The targets of the two lights that this one shows.
    of: [TargetId; 2],
    /// Per light its [`SETTINGS`].
    settings: [[TargetId; 2]; 2],
    more: f64,
    group: String,
}

fn level(reading: Reading) -> bool {
    reading.value == Value::Boolean(true)
}

fn amount(reading: Reading) -> Option<f64> {
    reading.value.float().ok()
}

impl Lift {
    /// The limits of the two lights together, those of a position at the lift's height.
    fn limits(&self, machine: &Description) -> Vec<(Quantity, Limits)> {
        let [first, beside] = self.of.map(|target| &machine.targets[usize::from(target)]);
        let is_a_position = |quantity| match self.shows {
            Shows::OfTheFirst(part) => part == axis_part::POSITION,
            _ => quantity == Quantity::Position,
        };
        let at_the_lifts_height = |quantity, limits: Limits| match is_a_position(quantity) {
            true => {
                let at = |bound: Option<f64>| bound.map(|bound| bound - self.more);
                Limits { min: at(limits.min), max: at(limits.max) }
            }
            false => limits,
        };
        let both = first.limits.iter().map(|(quantity, limits)| {
            let others = beside.limits_of(*quantity).unwrap_or(Limits::UNBOUNDED);
            (*quantity, limits.within(at_the_lifts_height(*quantity, others)))
        });
        both.collect()
    }

    /// The commands for both lights, in the order of the lights.
    fn to_both(&self, first: Value, beside: Value) -> Vec<(TargetId, Value)> {
        self.of.into_iter().zip([first, beside]).collect()
    }

    fn axis_commands(
        &self,
        command: AxisCommand,
        states: [AxisState; 2],
        readings: &[Reading],
        machine: &Description,
    ) -> Result<Vec<(TargetId, Value)>, Reason> {
        let sent = Value::AxisCommand(command);
        let any = |state| states.contains(&state);
        match command {
            AxisCommand::MoveTo { position, direction } => {
                let limits = self.limits(machine);
                if limits.iter().any(|(of, limits)| *of == Quantity::Position && !limits.contains(position)) {
                    return Err(Reason::OutOfRange);
                }
                // Before either light is sent off alone.
                for state in states {
                    match state {
                        AxisState::Idle | AxisState::Moving => {}
                        AxisState::Disabled => return Err(AxisRefusal::NotEnabled.into()),
                        AxisState::NotHomed => return Err(AxisRefusal::NotHomed.into()),
                        AxisState::Homing => return Err(AxisRefusal::Busy.into()),
                        AxisState::Error => return Err(AxisRefusal::Faulted.into()),
                    }
                }
                // Level on the way too: at one speed and one acceleration.
                let [first, beside] = self.settings.map(|of| of.map(|setting| readings[usize::from(setting)]));
                let mut commands = Vec::new();
                for (setting, (one, other)) in first.into_iter().zip(beside).enumerate() {
                    if let (Some(one), Some(other)) = (amount(one), amount(other))
                        && one != other
                    {
                        let both = Value::Float(Some(one.min(other)));
                        commands.extend(self.settings.map(|of| (of[setting], both)));
                    }
                }
                let to = |position| Value::AxisCommand(AxisCommand::MoveTo { position, direction });
                commands.extend(self.to_both(to(position), to(position + self.more)));
                Ok(commands)
            }
            AxisCommand::Home if any(AxisState::Disabled) => Err(AxisRefusal::NotEnabled.into()),
            AxisCommand::Home | AxisCommand::Disable if any(AxisState::Moving) || any(AxisState::Homing) => {
                Err(AxisRefusal::Busy.into())
            }
            AxisCommand::Home | AxisCommand::Disable | AxisCommand::Enable | AxisCommand::Stop => {
                Ok(self.to_both(sent, sent))
            }
            // A light without a fault refuses it.
            AxisCommand::ResetFault if any(AxisState::Error) => {
                let lights = self.to_both(sent, sent).into_iter().zip(states);
                Ok(lights.filter(|(_, state)| *state == AxisState::Error).map(|(command, _)| command).collect())
            }
            AxisCommand::ResetFault => Err(AxisRefusal::NotFaulted.into()),
            _ => Err(Reason::NoSuchCommand),
        }
    }
}

/// The state of the two lights as one axis.
fn state([first, beside]: [AxisState; 2]) -> AxisState {
    use AxisState::{Disabled, Error, Homing, Idle, Moving, NotHomed};
    let order = [Error, Homing, Moving, Disabled, NotHomed];
    order.into_iter().find(|state| first == *state || beside == *state).unwrap_or(Idle)
}

fn axis_state(reading: Reading) -> AxisState {
    match reading.value {
        Value::Axis(state) => state,
        _ => AxisState::Disabled,
    }
}

impl FrontTarget for Lift {
    fn info(&self, machine: &Description) -> TargetInfo {
        let name = self.shows.part().map_or(NAME.to_owned(), |part| format!("{NAME}.{part}"));
        let lift = machine.targets.len() as TargetId;
        TargetInfo {
            name,
            device: None,
            part_of: (self.shows != Shows::Axis).then_some(lift),
            limits: self.limits(machine),
            ..machine.targets[usize::from(self.of[0])].clone()
        }
    }

    fn made_of(&self) -> Vec<TargetId> {
        match self.shows {
            Shows::Axis => self.of.into(),
            _ => Vec::new(),
        }
    }

    fn display_group(&self) -> Option<String> {
        Some(self.group.clone())
    }

    fn commands(
        &self,
        value: Value,
        readings: &[Reading],
        machine: &Description,
    ) -> Result<Vec<(TargetId, Value)>, Reason> {
        match self.shows {
            Shows::Axis => {
                let states = self.of.map(|light| axis_state(readings[usize::from(light)]));
                self.axis_commands(value.axis_command()?, states, readings, machine)
            }
            Shows::Setting(_) => {
                value.float()?;
                Ok(self.to_both(value, value))
            }
            _ => Err(Reason::ReadOnly),
        }
    }

    /// A light that took a motion the other one refused does not go alone.
    fn after_a_rejection(&self, value: Value, parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        if !matches!(value, Value::AxisCommand(AxisCommand::MoveTo { .. } | AxisCommand::Home)) {
            return Vec::new();
        }
        let took_it = parts.iter().filter(|(target, outcome)| self.of.contains(target) && *outcome == Outcome::Applied);
        took_it.map(|(light, _)| (*light, Value::AxisCommand(AxisCommand::Stop))).collect()
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        let both = self.of.map(|target| readings[usize::from(target)]);
        let [first, beside] = both;
        let fresh_at = first.fresh_at.zip(beside.fresh_at).map(|(first, beside)| first.min(beside));
        let value = match self.shows {
            Shows::Axis => Value::Axis(state(both.map(axis_state))),
            Shows::OfTheFirst(_) => return first,
            Shows::MoveEnd => Value::Float(end_level(amount(first), amount(beside), self.more)),
            Shows::Referenced => Value::Boolean(level(first) && level(beside)),
            Shows::Setting(_) => Value::Float(amount(first).zip(amount(beside)).map(|(one, other)| one.min(other))),
        };
        Reading { value, fresh_at }
    }
}
