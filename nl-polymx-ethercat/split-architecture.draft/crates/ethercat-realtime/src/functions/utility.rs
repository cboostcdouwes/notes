//! Function blocks every machine can use, as plain functions that add to a configuration.

use crate::{
    Axis, AxisReading, Config, Input, Io, NumberOutput, Output, Refusal, Virtual, VirtualNumber,
};
use ethercat_port::{
    AxisCommand, AxisRefusal, AxisState, Limits, Quantity, Reason, TargetId,
    TargetKind, Value, axis_part,
};
use std::time::Duration;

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

/// The most speed changes one move can have with [`move_profile`].
pub const MOVE_PROFILE_CHANGES: usize = 2;

/// The signals of [`move_profile`], as its two functions hold them.
#[derive(Clone, Copy)]
struct MoveProfileSignals {
    moved: Axis,
    /// The axis's [`axis_part::MOVE_SPEED`].
    move_speed: NumberOutput,
    count: VirtualNumber,
    at: [VirtualNumber; MOVE_PROFILE_CHANGES],
    speed: [VirtualNumber; MOVE_PROFILE_CHANGES],
    failed: Virtual,
}

/// The move with speed changes that is under way.
#[derive(Clone, Copy)]
struct ProfiledMove {
    end: i32,
    /// How many of its changes are made.
    made: usize,
    increasing: bool,
    /// What the axis's speed setting held when the move was given: written back when it ends.
    speed_before: i32,
    /// The axis was held in the period before.
    held: bool,
    /// The move was resumed, and the drive has yet to take it: a change the axis braked past
    /// is given again every period until the drive does.
    resuming: bool,
}

/// A move of an axis that changes its speed at positions on its way, without stopping: when
/// the axis passes a change's position, the block writes the change's speed to the axis's
/// speed setting and gives the axis the same move again, which replaces the move under way. A
/// change starts the ramp to its speed; the speed is reached later. When the move ends the
/// setting holds again what it held when the move was given.
///
/// Made for an axis with a travel; on a rotary axis the replacement would choose its way
/// round anew, so it is not for one.
///
/// What a client writes and reads, each a virtual signal, in the axis's unit:
/// - `name.at_1`, `name.speed_1`, `name.at_2`, `name.speed_2`: the changes, in the order the
///   axis passes them, held to the axis's travel and to the limits of its speed. They keep
///   their values from move to move; `first` gives those they start with.
/// - `name.count`: how many of them the next move has. A client writes it in one group with
///   that move: the changes, then the count, then the move. The block sets it back to 0 when
///   the move ends, however it ends, so the changes are for that one move.
/// - `name.failed`, read-only: a change could not be made: the axis passed two of them within
///   one period, passed one before the drive had taken the move before it, or reached its
///   target with changes left. The block stopped the axis, and refuses every command that
///   would move it until it is homed again.
///
/// Refused as commands: a move whose changes do not lie strictly between where the axis is
/// and where the move ends, in travel order, or one of whose changes was written in vain; a
/// move, and a write to the changes, their count or the axis's speed setting, while a move
/// with changes is under way; a write to the count while the axis moves. These are checks
/// of a client's commands: a move a function block gives the axis passes none of them.
///
/// A move with changes can be held: the changes still ahead are made after the resume, and
/// the axis goes on at the speed of the last one it braked past.
pub fn move_profile(
    config: &mut Config,
    name: &str,
    axis: &str,
    first: [(i32, u32); MOVE_PROFILE_CHANGES],
) {
    let moved = config.axis(axis);
    let mut number = |part: String, first: i32, quantity: Option<Quantity>| {
        let signal = config.virtual_signal(&format!("{name}.{part}"), first).client_writable();
        if let Some(quantity) = quantity {
            config.limit_as(signal, moved, quantity);
        }
        signal
    };
    let count = number("count".to_owned(), 0, None);
    let at = std::array::from_fn(|change| {
        number(format!("at_{}", change + 1), first[change].0, Some(Quantity::Position))
    });
    let speed = std::array::from_fn(|change| {
        let first = i32::try_from(first[change].1).unwrap_or(i32::MAX);
        number(format!("speed_{}", change + 1), first, Some(Quantity::Speed))
    });
    config.limit(count, Quantity::Value, Limits::between(0, MOVE_PROFILE_CHANGES as i64));
    let signals = MoveProfileSignals {
        moved,
        move_speed: config.number_output(&format!("{axis}.{}", axis_part::MOVE_SPEED)),
        count,
        at,
        speed,
        failed: config.virtual_signal(&format!("{name}.failed"), false).read_only(),
    };
    // What a client last wrote to each change, until the move they are for is given.
    let mut written = [[None; 2]; MOVE_PROFILE_CHANGES];
    config.on_command(name, move |io, command| {
        signals.on_command(io, command.target, command.value, &mut written)
    });
    let mut under_way: Option<ProfiledMove> = None;
    config.on_cycle(name, move |io| {
        let armed = signals.armed(io);
        if armed == 0 {
            under_way = None;
            return;
        }
        // Nothing is decided on a reading no exchange carried.
        let Some(axis) = io.read(signals.moved) else {
            return;
        };
        // A stop, a fault, the power stage going off and the end of the move end the changes;
        // so does a count that no move followed in its period.
        let moving_to = axis.target.filter(|_| axis.state == AxisState::Moving || axis.held);
        let run = match (under_way, moving_to) {
            (Some(run), Some(end)) if run.end == end => run,
            (None, Some(end)) => ProfiledMove {
                end,
                made: 0,
                increasing: end > axis.position,
                speed_before: io.read(signals.move_speed),
                held: false,
                resuming: false,
            },
            (run, _) => {
                signals.end(io, run);
                under_way = None;
                return;
            }
        };
        match signals.step(io, run, armed, &axis) {
            Ok(run) => under_way = Some(run),
            Err(()) => {
                io.stop(signals.moved);
                io.set(signals.failed, true);
                signals.end(io, Some(run));
                under_way = None;
            }
        }
    });
}

impl MoveProfileSignals {
    /// How many changes the move under way, or the one about to be given, has.
    fn armed(&self, io: &Io) -> usize {
        usize::try_from(io.read(self.count)).unwrap_or(0).min(MOVE_PROFILE_CHANGES)
    }

    /// Whether the armed changes fit a move from `start` to `end`: they lie strictly between
    /// the two in the order the axis passes them.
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
            ahead
        }) && start != end
    }

    /// The changes are over: none is armed, and the axis's speed setting holds what it held
    /// before the move, where one was under way.
    fn end(&self, io: &Io, run: Option<ProfiledMove>) {
        self.count_none(io);
        if let Some(run) = run {
            // What it held was within its limits.
            let _ = io.set(self.move_speed, run.speed_before);
        }
    }

    fn count_none(&self, io: &Io) {
        io.set(self.count, 0).expect("the count's limits start at 0");
    }

    /// One period of a move with changes: the move as it is after it, or that a change could
    /// not be made.
    fn step(
        &self,
        io: &Io,
        mut run: ProfiledMove,
        armed: usize,
        axis: &AxisReading,
    ) -> Result<ProfiledMove, ()> {
        if axis.held {
            run.held = true;
            return Ok(run);
        }
        let passed = |position: i32| match run.increasing {
            true => axis.position >= position,
            false => axis.position <= position,
        };
        if std::mem::take(&mut run.held) {
            run.resuming = true;
            // Of the changes the axis braked past, the last one counts.
            while run.made + 1 < armed && passed(io.read(self.at[run.made + 1])) {
                run.made += 1;
            }
        }
        if run.made == armed {
            return Ok(run);
        }
        if passed(run.end) {
            return Err(());
        }
        if !passed(io.read(self.at[run.made])) {
            run.resuming = false;
            return Ok(run);
        }
        let next_is_due_too = run.made + 1 < armed && passed(io.read(self.at[run.made + 1]));
        if next_is_due_too {
            return Err(());
        }
        io.set(self.move_speed, io.read(self.speed[run.made])).map_err(|_| ())?;
        let same_move = AxisCommand::MoveTo {
            position: run.end,
            direction: None,
        };
        match io.set(self.moved, same_move) {
            Ok(()) => {
                run.made += 1;
                run.resuming = false;
                Ok(run)
            }
            // The drive has yet to take the resumed move.
            Err(Reason::Axis(AxisRefusal::Busy)) if run.resuming => Ok(run),
            // Also where the drive has not yet taken the move before.
            Err(_) => Err(()),
        }
    }

    fn on_command(
        &self,
        io: &Io,
        target: TargetId,
        value: Value,
        written: &mut [[Option<i32>; 2]; MOVE_PROFILE_CHANGES],
    ) -> Result<(), Refusal> {
        let armed = self.armed(io);
        let reading = io.read(self.moved);
        let moving = reading.is_some_and(|axis| axis.state == AxisState::Moving || axis.held);
        let under_way = Refusal("a move with speed changes is under way");
        let changes = self.at.iter().zip(&self.speed).zip(written.iter_mut());
        for ((at, speed), written) in changes {
            for (signal, written) in [at, speed].into_iter().zip(written) {
                if signal.id() == target {
                    if armed > 0 && moving {
                        return Err(under_way);
                    }
                    if let Value::Number(number) = value {
                        *written = Some(number);
                    }
                    return Ok(());
                }
            }
        }
        if target == self.count.id() {
            return match moving {
                true if armed > 0 => Err(under_way),
                true => Err(Refusal("speed changes are given with their move, not during one")),
                false => Ok(()),
            };
        }
        if target == self.move_speed.id() {
            return match armed > 0 && moving {
                true => Err(under_way),
                false => Ok(()),
            };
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
        let end = match (command, reading) {
            (AxisCommand::MoveTo { position, .. }, Some(_)) => Some(position),
            (AxisCommand::MoveBy { distance }, Some(axis)) => {
                axis.target.unwrap_or(axis.position).checked_add(distance)
            }
            _ => None,
        };
        if armed == 0 || !matches!(command, AxisCommand::MoveTo { .. } | AxisCommand::MoveBy { .. }) {
            return Ok(());
        }
        if moving {
            return Err(under_way);
        }
        // A change a client wrote and the cycle rejected still holds its old value.
        let taken = self.at.iter().zip(&self.speed).zip(written.iter()).take(armed);
        let taken = taken.flat_map(|((at, speed), written)| [at, speed].into_iter().zip(written));
        let all_taken = taken.into_iter().all(|(signal, written)| {
            written.is_none_or(|written| io.read(*signal) == written)
        });
        *written = Default::default();
        let refused = match (reading, end) {
            _ if !all_taken => Some("a speed change was not taken"),
            (Some(axis), Some(end)) if self.fit(io, axis.position, end) => None,
            (Some(_), _) => Some("speed changes not on the way"),
            (None, _) => Some("where the axis is is not known"),
        };
        match refused {
            Some(why) => {
                // The changes were for this move.
                self.count_none(io);
                Err(Refusal(why))
            }
            None => Ok(()),
        }
    }
}

/// What an output is set to while the clients of a [`fallback`] block are quiet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackTo {
    /// It keeps what it has. A client's command to it is still refused while the clients are
    /// quiet.
    Hold,
    /// For a digital output.
    Level(bool),
    /// For an output that takes a number, such as an analog output's counts.
    Number(i32),
}

/// What happens to outputs and axes when the clients that command them go quiet.
///
/// The block makes two levels, named after it:
/// - `name.heartbeat`, which a client writes: a client toggles it for as long as it is there.
/// - `name.alive`, read-only: true until the heartbeat kept one level for `quiet`. `quiet` is
///   counted in periods, at least two.
///
/// While the clients are quiet, in every period each of `outputs` is set to its fallback, and a
/// client's command to one of `outputs` or `axes` is refused with this block's name. In the
/// period they go quiet each of `axes` is stopped, once; an axis that is not listed finishes
/// what it does. When the heartbeat toggles again commands are taken again, from the command
/// after the toggle in the same group on; the outputs stay where they are until a client
/// commands them.
///
/// It has the last word over the blocks added before it, and none over a block added after it:
/// add it last.
pub fn fallback(
    config: &mut Config,
    name: &str,
    quiet: Duration,
    outputs: &[(&str, FallbackTo)],
    axes: &[&str],
) {
    let quiet_periods = quiet.as_nanos().div_ceil(config.period().as_nanos().max(1));
    let quiet_periods = u32::try_from(quiet_periods).unwrap_or(u32::MAX).max(2);

    enum Held {
        Level(Output, Option<bool>),
        Number(NumberOutput, Option<i32>),
    }
    let mut held = Vec::new();
    let mut supervised = Vec::new();
    for (output, to) in outputs {
        let declared = config.targets().iter().find(|target| target.name == *output);
        let kind = declared.map(|target| target.kind);
        let declared_range = declared.and_then(|target| target.limits_of(Quantity::Value));
        match (kind, *to) {
            (Some(TargetKind::DigitalOut), FallbackTo::Level(_) | FallbackTo::Hold) => {
                let level = match to {
                    FallbackTo::Level(level) => Some(*level),
                    _ => None,
                };
                let output = config.output(output);
                supervised.push(output.id());
                held.push(Held::Level(output, level));
            }
            (Some(TargetKind::NumberOut), FallbackTo::Number(_) | FallbackTo::Hold) => {
                let number = match to {
                    FallbackTo::Number(number) => Some(*number),
                    _ => None,
                };
                let outside = number.zip(declared_range).is_some_and(|(number, range)| {
                    !range.contains(number.into())
                });
                if outside {
                    config.problem(format_args!(
                        "{name}: the fallback of {output} is outside what the output takes"
                    ));
                }
                let output = config.number_output(output);
                supervised.push(output.id());
                held.push(Held::Number(output, number));
            }
            (Some(kind), _) => config.problem(format_args!(
                "{name}: {output} is a {} and cannot fall back to {to:?}",
                kind.name()
            )),
            // The handle's own problem names the missing output.
            (None, _) => drop(config.target(output)),
        }
    }
    let axes: Vec<Axis> = axes.iter().map(|axis| config.axis(axis)).collect();
    supervised.extend(axes.iter().map(|axis| axis.id()));

    let heartbeat = config.virtual_signal(&format!("{name}.heartbeat"), false).client_writable();
    let alive = config.virtual_signal(&format!("{name}.alive"), true).read_only();

    config.on_command(name, move |io, command| {
        // A toggle revives at once, so that a command after it in the same group is taken.
        if command.target == heartbeat.id() {
            if command.value != Value::Digital(io.read(heartbeat)) {
                io.set(alive, true);
            }
            return Ok(());
        }
        match !io.read(alive) && supervised.contains(&command.target) {
            true => Err(Refusal("no heartbeat from a client")),
            false => Ok(()),
        }
    });

    let (mut last, mut unchanged, mut was_alive) = (false, 0_u32, true);
    config.on_cycle(name, move |io| {
        let beat = io.read(heartbeat);
        unchanged = if beat == last { unchanged.saturating_add(1) } else { 0 };
        last = beat;
        let is_alive = unchanged < quiet_periods;
        io.set(alive, is_alive);
        if !is_alive {
            for output in &held {
                match *output {
                    Held::Level(output, Some(level)) => io.set(output, level),
                    // A number the machine's own limits refuse leaves the output as it is.
                    Held::Number(output, Some(number)) => drop(io.set(output, number)),
                    Held::Level(_, None) | Held::Number(_, None) => {}
                }
            }
            if was_alive {
                for axis in &axes {
                    io.stop(*axis);
                }
            }
        }
        was_alive = is_alive;
    });
}
