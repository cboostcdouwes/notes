//! Function blocks every machine can use, as plain functions that add to a configuration.

use crate::{Axis, Config, Input, Io, Output, Refusal, Virtual, VirtualNumber};
use ethercat_port::{AxisCommand, AxisState, TargetId, TargetKind, Value};

/// At most one of the member outputs is on at a time: a command that switches a member on while
/// another is on is refused. Switching from one member to another takes two commands: the first
/// off, then the other on.
pub fn mutually_exclusive(config: &mut Config, name: &str, members: &[&str]) {
    if members.len() < 2 {
        config.problem(format_args!("{name}: needs at least two members"));
    }
    let members: Vec<Output> = members.iter().map(|member| config.output(member)).collect();
    config.on_command(name, move |io, command| {
        let switches_member_on = command.value == Value::Digital(true)
            && members.iter().any(|member| member.id() == command.target);
        let another_is_on = members
            .iter()
            .any(|member| member.id() != command.target && io.read(*member));
        if switches_member_on && another_is_on {
            return Err(Refusal("another member of this interlock is on"));
        }
        Ok(())
    });
}

/// A level a guard requires before a client may apply it.
#[derive(Clone, Copy)]
enum Requirement {
    Input(Input),
    Output(Output),
}

impl Requirement {
    /// An input holds at a level read in this period, an output at its commanded level.
    fn holds(self, io: &Io, level: bool) -> bool {
        match self {
            Requirement::Input(input) => io.read(input) == Some(level),
            Requirement::Output(output) => io.read(output) == level,
        }
    }
}

/// A guard a client holds: a client-writable virtual signal named `name`. While it is true,
/// every command to a `refuse` target is refused. A client's write of true is refused unless
/// every `require` entry holds, and so is a write of the level the guard already has.
pub fn held_guard(
    config: &mut Config,
    name: &str,
    require: &[(&str, bool)],
    refuse: &[&str],
) -> Virtual {
    let require: Vec<(Requirement, bool)> = require
        .iter()
        .map(|(signal, level)| {
            let found = config.targets().iter().find(|target| target.name == *signal);
            let requirement = match found.map(|target| target.kind) {
                Some(TargetKind::DigitalOut) => Requirement::Output(config.output(signal)),
                _ => Requirement::Input(config.input(signal)),
            };
            (requirement, *level)
        })
        .collect();
    let refuse: Vec<TargetId> = refuse.iter().map(|target| config.target(target)).collect();
    let guard = config.virtual_signal(name, false).client_writable();
    config.on_command(name, move |io, command| {
        let applied = io.read(guard);
        if command.target == guard.id() {
            let apply = command.value == Value::Digital(true);
            if apply == applied {
                return Err(Refusal(if apply {
                    "already applied"
                } else {
                    "not applied"
                }));
            }
            let met = require
                .iter()
                .all(|(requirement, level)| requirement.holds(io, *level));
            if apply && !met {
                return Err(Refusal("apply condition not met"));
            }
        } else if applied && refuse.contains(&command.target) {
            return Err(Refusal("held by a client"));
        }
        Ok(())
    });
    guard
}

/// The most speed changes one move can have.
pub const MOVE_SPEED_CHANGES: usize = 2;

/// The signals of [`speed_changes`], as its two functions hold them.
#[derive(Clone, Copy)]
struct SpeedChangeSignals {
    moved: Axis,
    count: VirtualNumber,
    at: [VirtualNumber; MOVE_SPEED_CHANGES],
    speed: [VirtualNumber; MOVE_SPEED_CHANGES],
    failed: Virtual,
}

impl SpeedChangeSignals {
    /// How many changes the move under way, or the one about to be given, has.
    fn armed(&self, io: &Io) -> usize {
        usize::try_from(io.read(self.count)).unwrap_or(0).min(MOVE_SPEED_CHANGES)
    }

    /// Whether the armed changes fit a move from `start` to `end`: each has a speed, and they
    /// lie strictly between the two in the order the axis passes them.
    fn fit(&self, io: &Io, start: i32, end: i32) -> bool {
        let increasing = end > start;
        let mut previous = start;
        (0..self.armed(io)).all(|change| {
            let at = io.read(self.at[change]);
            let ahead = match increasing {
                true => previous < at && at < end,
                false => previous > at && at > end,
            };
            previous = at;
            ahead && io.read(self.speed[change]) > 0
        }) && start != end
    }

    fn drop_changes(&self, io: &Io) {
        io.set(self.count, 0);
    }
}

/// Speed changes of one move of an axis, at positions on its way: the block gives the axis the
/// same move again at a change's speed when the axis passes the change's position. The axis
/// does not stop for a change. A change starts the ramp to its speed; the speed is reached
/// later.
///
/// What a client writes and reads, each a virtual signal, positions and speeds in the axis's
/// unit:
/// - `name.at_1`, `name.speed_1`, `name.at_2`, `name.speed_2`: the changes, in the order the
///   axis passes them. They keep their values from move to move; `first` gives those they
///   start with.
/// - `name.count`: how many of them the next move has. A client writes it together with that
///   move, after the changes and before the move. The block sets it back to 0 when the move
///   ends, however it ends, so the changes are for that one move.
/// - `name.failed`, read-only: a change could not be made: the axis passed two of them within
///   one period, passed one before the drive had taken the move before it, or reached its
///   target with changes left. The block stopped the axis, and refuses every command that would
///   move it until it is homed again.
///
/// Refused as commands: a move whose changes do not lie strictly between where the axis is and
/// where the move ends, in travel order; a hold while a move with changes is under way; a write
/// to the changes or their count while such a move is under way or the axis moves.
pub fn speed_changes(
    config: &mut Config,
    name: &str,
    axis: &str,
    first: [(i32, u32); MOVE_SPEED_CHANGES],
) {
    let moved = config.axis(axis);
    let mut number = |part: String, first: i32| {
        config.virtual_signal(&format!("{name}.{part}"), first).client_writable()
    };
    let signals = SpeedChangeSignals {
        moved,
        count: number("count".to_owned(), 0),
        at: std::array::from_fn(|change| number(format!("at_{}", change + 1), first[change].0)),
        speed: std::array::from_fn(|change| {
            let speed = i32::try_from(first[change].1).unwrap_or(i32::MAX);
            number(format!("speed_{}", change + 1), speed)
        }),
        failed: config.virtual_signal(&format!("{name}.failed"), false).read_only(),
    };
    config.on_command(name, move |io, command| signals.on_command(io, command.target, command.value));
    // Where the move with changes ends, the changes it has made, and which way it goes.
    let mut under_way: Option<(i32, usize, bool)> = None;
    config.on_cycle(name, move |io| {
        let armed = signals.armed(io);
        let Some(axis) = io.read(signals.moved).filter(|_| armed > 0) else {
            under_way = under_way.filter(|_| armed > 0);
            return;
        };
        // A stop, a hold, a fault, the power stage going off and the end of the move all drop
        // what is left of the changes.
        let moving_to = axis.target.filter(|_| axis.state == AxisState::Moving && !axis.held);
        let Some(end) = moving_to else {
            signals.drop_changes(io);
            under_way = None;
            return;
        };
        let (_, made, increasing) = match under_way {
            Some(run) if run.0 == end => run,
            _ => (end, 0, end > axis.position),
        };
        let passed = |position: i32| match increasing {
            true => axis.position >= position,
            false => axis.position <= position,
        };
        let step = signals.step(io, end, made, armed, passed);
        match step {
            Ok(made) => under_way = Some((end, made, increasing)),
            Err(()) => {
                io.stop(signals.moved);
                io.set(signals.failed, true);
                signals.drop_changes(io);
                under_way = None;
            }
        }
    });
}

impl SpeedChangeSignals {
    /// One period of a move with changes of which `made` are made: how many are made after it,
    /// or that a change could not be made.
    fn step(
        &self,
        io: &Io,
        end: i32,
        made: usize,
        armed: usize,
        passed: impl Fn(i32) -> bool,
    ) -> Result<usize, ()> {
        if made == armed {
            return Ok(made);
        }
        if passed(end) {
            return Err(());
        }
        if !passed(io.read(self.at[made])) {
            return Ok(made);
        }
        let next_is_due_too = made + 1 < armed && passed(io.read(self.at[made + 1]));
        if next_is_due_too {
            return Err(());
        }
        let same_move_at = AxisCommand::MoveTo {
            position: end,
            speed: Some(io.read(self.speed[made]).unsigned_abs()),
            acceleration: None,
            direction: None,
        };
        // Refused where the drive has not yet taken the move before, and where the speed is
        // beyond what the axis may go.
        io.set(self.moved, same_move_at).map_err(|_| ())?;
        Ok(made + 1)
    }

    fn on_command(&self, io: &Io, target: TargetId, value: Value) -> Result<(), Refusal> {
        let armed = self.armed(io);
        let reading = io.read(self.moved);
        let moving = reading.is_some_and(|axis| axis.state == AxisState::Moving);
        let mut own = std::iter::once(&self.count).chain(&self.at).chain(&self.speed);
        if own.any(|signal| signal.id() == target) {
            if armed > 0 && moving {
                return Err(Refusal("a move with speed changes is under way"));
            }
            if moving && target == self.count.id() {
                return Err(Refusal("speed changes are given with their move, not during one"));
            }
            let fits = match value {
                Value::Number(count) if target == self.count.id() => {
                    (0..=MOVE_SPEED_CHANGES as i32).contains(&count)
                }
                _ => true,
            };
            return fits.then_some(()).ok_or(Refusal("more speed changes than a move can have"));
        }
        let Value::AxisCommand(command) = value else {
            return Ok(());
        };
        if target != self.moved.id() {
            return Ok(());
        }
        let moves = matches!(
            command,
            AxisCommand::MoveTo { .. }
                | AxisCommand::MoveBy { .. }
                | AxisCommand::Speed { .. }
                | AxisCommand::Torque { .. }
        );
        if io.read(self.failed) {
            if command == AxisCommand::Home {
                io.set(self.failed, false);
            } else if moves {
                return Err(Refusal("a speed change could not be made; home the axis"));
            }
        }
        if armed == 0 {
            return Ok(());
        }
        let refused = match (command, reading) {
            (AxisCommand::Hold, _) => Some("a move with speed changes is not held"),
            (AxisCommand::MoveTo { position, .. }, Some(axis)) => {
                (!self.fit(io, axis.position, position)).then_some("speed changes not on the way")
            }
            (AxisCommand::MoveBy { distance, .. }, Some(axis)) => {
                let from = axis.target.unwrap_or(axis.position);
                let fit = from.checked_add(distance).is_some_and(|end| self.fit(io, axis.position, end));
                (!fit).then_some("speed changes not on the way")
            }
            (AxisCommand::MoveTo { .. } | AxisCommand::MoveBy { .. }, None) => {
                Some("where the axis is is not known")
            }
            _ => None,
        };
        match refused {
            Some(why) => {
                // The changes were for this move. Those of a move under way stay.
                if moves && !moving {
                    self.drop_changes(io);
                }
                Err(Refusal(why))
            }
            None => Ok(()),
        }
    }
}
