//! Function blocks every machine can use, as plain functions that add to a configuration.

use crate::{
    Axis, AxisReading, Config, DecimalOutput, Input, Io, NumberOutput, Output, Refusal, Virtual,
    VirtualDecimal, VirtualNumber,
};
use ethercat_port::{
    AxisCommand, AxisFeature, AxisRefusal, AxisState, Limits, Quantity, Reason, TargetId,
    TargetKind, Value, axis_part,
};
use std::ops::RangeInclusive;
use std::time::Duration;

/// At most one of the member outputs is on at a time: a command that switches a member on while
/// another is on is refused. Switching from one member to another takes two commands: the first
/// off, then the other on. The start refuses a [`fallback`] that switches a member on.
pub fn mutually_exclusive(config: &mut Config, name: &str, members: &[&str]) {
    if members.len() < 2 {
        config.problem(format_args!("{name}: needs at least two members"));
    }
    let members: Vec<Output> = members.iter().map(|member| config.output(member)).collect();
    config.never_on_together(&members, name);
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

/// The code of the condition a [`collision_protection`] block reports of its axis while its
/// bypass is on: the level named `<axis>.protection_bypassed`.
pub const PROTECTION_BYPASSED: &str = "protection_bypassed";

/// Whether a command to an axis makes it move.
fn moves(command: AxisCommand) -> bool {
    match command {
        AxisCommand::Home
        | AxisCommand::MoveTo { .. }
        | AxisCommand::MoveBy { .. }
        | AxisCommand::Speed { .. }
        | AxisCommand::Torque { .. }
        | AxisCommand::Resume => true,
        AxisCommand::Enable
        | AxisCommand::Disable
        | AxisCommand::Stop
        | AxisCommand::Hold
        | AxisCommand::ResetFault => false,
    }
}

/// Keeps an axis and an actuator that lowers into the axis's path from hitting each other.
/// `partly_under` are the positions, in the axis's unit, at which the axis is partly under the
/// actuator; `lowers` is the output that lowers the actuator, and `confirms_clear` the input
/// that is on while the actuator is out of the axis's path.
///
/// - A client's command that switches `lowers` on is refused while the axis stands in
///   `partly_under`, while it moves, and while its position is not known. The position counts
///   as known while the axis stands and has its reference, also with its power stage off or
///   in a fault where its driver still holds the reference then
///   ([`AxisReading::referenced`](crate::AxisReading)).
/// - A client's command that makes the axis move is refused unless `confirms_clear` is on and
///   `lowers` off: an actuator that was told to lower is still confirmed clear until it has
///   left its switch.
/// - Every refusal names the bypass that lifts it, and the last also the signal it is for.
/// - In every period an axis that moves while `confirms_clear` is not on, or `lowers` is, is
///   stopped, whoever made it move. Add the block after every block that gives the axis a move,
///   so that its stop is the last word of the period.
///
/// The block never switches `lowers`.
///
/// It makes two levels:
/// - `name.bypass`, which a client writes: while it is on, none of the three holds. For a
///   machine on which the input cannot confirm, such as a simulated one. It is returned.
/// - `<axis>.protection_bypassed` ([`PROTECTION_BYPASSED`]), read-only: a condition of the
///   axis, on for as long as the bypass is, so that whoever shows the axis's conditions shows
///   that it is not protected. One axis takes one such block.
pub fn collision_protection(
    config: &mut Config,
    name: &str,
    axis: &str,
    partly_under: RangeInclusive<f64>,
    lowers: &str,
    confirms_clear: &str,
) -> Virtual {
    if partly_under.is_empty() {
        config.problem(format_args!(
            "{name}: partly under the actuator from {} to {}: it ends before it starts",
            partly_under.start(),
            partly_under.end()
        ));
    }
    let axis = config.axis(axis);
    let (lowers_name, confirms_clear_name) = (lowers, confirms_clear);
    let (lowers, confirms_clear) = (config.output(lowers), config.input(confirms_clear));
    let bypass_name = format!("{name}.bypass");
    let bypass = config.virtual_signal(&bypass_name, false).client_writable();
    let bypassed = config.condition_of(axis.id(), PROTECTION_BYPASSED);
    let unless_bypassed = |why: &str| Refusal::naming(format!("{why}; {bypass_name} lifts this"));
    let partly_under_it = unless_bypassed("the axis is partly under the actuator");
    let axis_moves = unless_bypassed("the axis moves");
    let position_not_known = unless_bypassed("the position of the axis is not known");
    let not_confirmed_clear = unless_bypassed(&format!("{confirms_clear_name} is not on"));
    let told_to_lower = unless_bypassed(&format!("{lowers_name} is on"));

    config.on_command(name, move |io, command| {
        if io.read(bypass) {
            return Ok(());
        }
        if command.target == lowers.id() && command.value == Value::Digital(true) {
            let Some(axis) = io.read(axis) else {
                return Err(position_not_known);
            };
            let stands_referenced = axis.state == AxisState::Idle
                || (axis.referenced && axis.speed == 0.0);
            return match axis.state {
                AxisState::Moving | AxisState::Homing => Err(axis_moves),
                _ if !stands_referenced => Err(position_not_known),
                _ if partly_under.contains(&axis.position) => Err(partly_under_it),
                _ => Ok(()),
            };
        }
        let makes_the_axis_move = command.target == axis.id()
            && matches!(command.value, Value::AxisCommand(command) if moves(command));
        match makes_the_axis_move {
            true if io.read(lowers) => Err(told_to_lower),
            true if io.read(confirms_clear) != Some(true) => Err(not_confirmed_clear),
            _ => Ok(()),
        }
    });

    config.on_cycle(name, move |io| {
        let is_bypassed = io.read(bypass);
        io.set(bypassed, is_bypassed);
        let state = io.read(axis).map(|axis| axis.state);
        let axis_moves = matches!(state, Some(AxisState::Moving | AxisState::Homing));
        let clear = io.read(confirms_clear) == Some(true) && !io.read(lowers);
        if !is_bypassed && axis_moves && !clear {
            io.stop(axis);
        }
    });
    bypass
}

/// The most speed changes one move can have with [`move_profile`].
pub const MOVE_PROFILE_CHANGES: usize = 2;

/// The signals of [`move_profile`], as its two functions hold them.
#[derive(Clone, Copy)]
struct MoveProfileSignals {
    moved: Axis,
    /// The axis's [`axis_part::MOVE_SPEED`].
    move_speed: DecimalOutput,
    count: VirtualNumber,
    at: [VirtualDecimal; MOVE_PROFILE_CHANGES],
    speed: [VirtualDecimal; MOVE_PROFILE_CHANGES],
    failed: Virtual,
}

/// The move with speed changes that is under way.
#[derive(Clone, Copy)]
struct ProfiledMove {
    end: f64,
    /// How many of its changes are made.
    made: usize,
    increasing: bool,
    /// What the axis's speed setting held when the move was given: written back when it ends.
    speed_before: f64,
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
/// The start refuses the block on an axis that does not offer moves, and on a rotary axis:
/// the block tells a change as passed by comparing positions, and the replacement, given
/// without a direction, would choose its way round anew.
///
/// What a client writes and reads, each a virtual signal, in the axis's unit:
/// - `name.at_1`, `name.speed_1`, `name.at_2`, `name.speed_2`: the changes, in the order the
///   axis passes them, held to the axis's travel and to the limits of its speed. They keep
///   their values from move to move, and start at 0: a client gives them, the machine does
///   not. A change whose speed is still 0 fits no move.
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
/// of a client's commands: a move a function block gives the axis passes none of them. While
/// the axis cannot be read, because the exchange failed, it counts as moving.
///
/// A move with changes can be held: the changes still ahead are made after the resume, and
/// the axis goes on at the speed of the last one it braked past.
pub fn move_profile(config: &mut Config, name: &str, axis: &str) {
    let moved = config.axis(axis);
    config.will_use(moved, AxisFeature::Positioning, name);
    config.will_go_by_travel_order(moved, name);
    // In the axis's unit, with decimals, as the axis's own positions and speeds are.
    let mut of_the_axis = |part: String, quantity: Quantity| {
        let signal = config.virtual_signal(&format!("{name}.{part}"), 0.0).client_writable();
        config.limit_as(signal, moved, quantity);
        signal
    };
    let at: [_; MOVE_PROFILE_CHANGES] =
        std::array::from_fn(|change| of_the_axis(format!("at_{}", change + 1), Quantity::Position));
    let speed: [_; MOVE_PROFILE_CHANGES] =
        std::array::from_fn(|change| of_the_axis(format!("speed_{}", change + 1), Quantity::Speed));
    let count = config.virtual_signal(&format!("{name}.count"), 0).client_writable();
    config.limit(count, Quantity::Value, Limits::between(0, MOVE_PROFILE_CHANGES as f64));
    let signals = MoveProfileSignals {
        moved,
        move_speed: config.decimal_output(&format!("{axis}.{}", axis_part::MOVE_SPEED)),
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
    let mut homing_since_failed = false;
    config.on_cycle(name, move |io| {
        signals.take_back_failed_once_homed(io, &mut homing_since_failed);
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

    /// Clears `failed` when a homing that ran since it was raised, which `homing_since` tells
    /// from period to period, has ended with the axis at its reference. One that was stopped or
    /// failed leaves the axis without it.
    fn take_back_failed_once_homed(&self, io: &Io, homing_since: &mut bool) {
        let Some(axis) = io.read(self.moved).filter(|_| io.read(self.failed)) else {
            return;
        };
        if axis.state == AxisState::Homing {
            *homing_since = true;
        } else if std::mem::take(homing_since) && axis.state == AxisState::Idle {
            io.set(self.failed, false);
        }
    }

    /// Whether the armed changes fit a move from `start` to `end`: they lie strictly between
    /// the two in the order the axis passes them, and each has a speed.
    fn fit(&self, io: &Io, start: f64, end: f64) -> bool {
        let increasing = end > start;
        let mut previous = start;
        (0..self.armed(io)).all(|change| {
            let at = io.read(self.at[change]);
            let ahead = match increasing {
                true => previous < at && at < end,
                false => previous > at && at > end,
            };
            previous = at;
            ahead && io.read(self.speed[change]) > 0.0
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
        axis: &AxisReading<f64>,
    ) -> Result<ProfiledMove, ()> {
        if axis.held {
            run.held = true;
            return Ok(run);
        }
        let passed = |position: f64| match run.increasing {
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
        written: &mut [[Option<f64>; 2]; MOVE_PROFILE_CHANGES],
    ) -> Result<(), Refusal> {
        let armed = self.armed(io);
        let reading = io.read(self.moved);
        // An axis nobody can read may be on its way.
        let moving = reading.is_none_or(|axis| axis.state == AxisState::Moving || axis.held);
        let under_way = Refusal("a move with speed changes is under way");
        let changes = self.at.iter().zip(&self.speed).zip(written.iter_mut());
        for ((at, speed), written) in changes {
            for (signal, written) in [at, speed].into_iter().zip(written) {
                if signal.id() == target {
                    if armed > 0 && moving {
                        return Err(under_way);
                    }
                    if let Value::Decimal(given) = value {
                        *written = Some(given);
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
        if io.read(self.failed) && command.feature().is_some() {
            return Err(Refusal("a speed change could not be made; home the axis"));
        }
        let a_move = matches!(command, AxisCommand::MoveTo { .. } | AxisCommand::MoveBy { .. });
        if armed == 0 || !a_move {
            return Ok(());
        }
        let end = io.move_end(self.moved, command);
        let Some(axis) = reading.filter(|_| !moving) else {
            return Err(under_way);
        };
        // A change a client wrote and the cycle rejected still holds its old value.
        let taken = self.at.iter().zip(&self.speed).zip(written.iter()).take(armed);
        let taken = taken.flat_map(|((at, speed), written)| [at, speed].into_iter().zip(written));
        let all_taken = taken.into_iter().all(|(signal, written)| {
            written.is_none_or(|written| io.read(*signal) == written)
        });
        *written = Default::default();
        let refused = match end {
            _ if !all_taken => Some("a speed change was not taken"),
            Some(end) if self.fit(io, axis.position, end) => None,
            _ => Some("speed changes not on the way"),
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
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FallbackTo {
    /// It keeps what it has. A client's command to it is still refused while the clients are
    /// quiet.
    Hold,
    /// For a digital output.
    Level(bool),
    /// For an output that takes a whole number, such as an analog output's counts, and for one
    /// that takes a value with decimals.
    Number(i32),
    /// For an output that takes a value with decimals, such as a brightness in percent.
    Decimal(f64),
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
        Decimal(DecimalOutput, Option<f64>),
    }
    let mut held = Vec::new();
    let mut supervised = Vec::new();
    for (output, to) in outputs {
        let declared = config.targets().iter().find(|target| target.name == *output);
        match (declared.map(|target| target.kind), *to) {
            (Some(TargetKind::DigitalOut), FallbackTo::Level(_) | FallbackTo::Hold) => {
                let level = match to {
                    FallbackTo::Level(level) => Some(*level),
                    _ => None,
                };
                let output = config.output(output);
                if level == Some(true) {
                    config.will_switch_on(output, name);
                }
                supervised.push(output.id());
                held.push(Held::Level(output, level));
            }
            (Some(TargetKind::NumberOut), FallbackTo::Number(_) | FallbackTo::Hold) => {
                let number = match to {
                    FallbackTo::Number(number) => Some(*number),
                    _ => None,
                };
                let named = *output;
                let output = config.number_output(named);
                if let Some(number) = number {
                    let outside = format!("{name}: the fallback of {named}, {number}, is outside its limits");
                    config.will_set(output, number, outside);
                }
                supervised.push(output.id());
                held.push(Held::Number(output, number));
            }
            (
                Some(TargetKind::DecimalOut),
                FallbackTo::Decimal(_) | FallbackTo::Number(_) | FallbackTo::Hold,
            ) => {
                let value = match *to {
                    FallbackTo::Decimal(value) => Some(value),
                    FallbackTo::Number(whole) => Some(whole.into()),
                    _ => None,
                };
                let named = *output;
                let output = config.decimal_output(named);
                if let Some(value) = value {
                    let outside = format!("{name}: the fallback of {named}, {value}, is outside its limits");
                    config.will_set(output, value, outside);
                }
                supervised.push(output.id());
                held.push(Held::Decimal(output, value));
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
                    // The start checked the number against the output's limits; what is left
                    // to refuse it is the device, which then keeps what it has.
                    Held::Number(output, Some(number)) => drop(io.set(output, number)),
                    Held::Decimal(output, Some(value)) => drop(io.set(output, value)),
                    Held::Level(_, None) | Held::Number(_, None) | Held::Decimal(_, None) => {}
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
