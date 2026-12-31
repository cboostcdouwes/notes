//! The protection of the sled and the flipper against each other, a function block type of this
//! machine's own: `collision_protection`.

use ethercat_machine_file::{FunctionBlockTypes, Machine};
use ethercat_port::{AxisCommand, AxisState};
use ethercat_realtime::{Config, Refusal};
use schemars::JsonSchema;
use serde::Deserialize;

const COLLISION_PROTECTION: &str = "collision_protection";
const MOVE_PROFILE: &str = "move_profile";

/// Adds the function blocks the file names to the configuration, in the file's order.
pub fn add_function_blocks(file: &Machine, config: &mut Config) {
    let types = FunctionBlockTypes::every_machines()
        .block_type(COLLISION_PROTECTION, |config, name, keys: CollisionProtectionKeys| {
            collision_protection(config, name, &keys)
        });
    file.function_blocks(config, &types);

    // A profile sends its axis moves, over which the stop of the protection has to have the last word.
    for (place, protection) in file.functions.iter().enumerate() {
        let after = file.functions[place..].iter();
        let mut late = after
            .filter(|block| block.block_type == MOVE_PROFILE && block.keys.get("axis") == protection.keys.get("axis"));
        if protection.block_type == COLLISION_PROTECTION
            && let Some(profile) = late.next()
        {
            let (profile, protection) = (&profile.name, &protection.name);
            config.problem(format_args!("{profile}: it comes before {protection}, whose stop is the last word"));
        }
    }
}

/// Keeps an axis and an actuator that comes down on its path apart. A client lifts the protection by
/// switching `<name>.bypass` on.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CollisionProtectionKeys {
    /// The axis that passes under the actuator.
    axis: String,
    /// Where the axis is partly under it, so that the actuator would come down on its edge.
    partly_under: Stretch,
    /// The output that lowers the actuator.
    lowers: String,
    /// The input that is on while the actuator is out of the axis's path.
    confirms_clear: String,
}

/// A stretch of an axis's travel, in the axis's unit, both positions included.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Stretch {
    from: f64,
    to: f64,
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
///
/// - A client's command that switches `lowers` on is refused while the axis stands in
///   `partly_under`, while it moves, and while its position is not known. The position counts
///   as known while the axis stands and has its reference, also with its power stage off or
///   in a fault where its driver still holds the reference then
///   ([`AxisReading::referenced`](ethercat_realtime::AxisReading)).
/// - A client's command that makes the axis move is refused unless `confirms_clear` is on and
///   `lowers` off: an actuator that was told to lower is still confirmed clear until it has
///   left its switch.
/// - Every refusal names the bypass that lifts it, and the last also the signal it is for.
/// - In every period an axis that moves while `confirms_clear` is not on, or `lowers` is, is
///   stopped, whoever made it move. Add the block after every block that sends the axis a move,
///   so that its stop is the last word of the period.
///
/// The block never switches `lowers`.
///
/// It makes two levels:
/// - `name.bypass`, which a client writes: while it is on, none of the three holds. For a
///   machine on which the input cannot confirm, such as a simulated one.
/// - `<axis>.protection_bypassed` ([`PROTECTION_BYPASSED`]), read-only: a condition of the
///   axis, on for as long as the bypass is, so that whoever shows the axis's conditions shows
///   that it is not protected. One axis takes one such block.
fn collision_protection(config: &mut Config, name: &str, keys: &CollisionProtectionKeys) {
    let Stretch { from, to } = keys.partly_under;
    let partly_under = from..=to;
    if partly_under.is_empty() {
        config.problem(format_args!("{name}: partly under the actuator from {from} to {to}: it ends before it starts"));
    }
    let axis = config.axis(&keys.axis);
    let (lowers, confirms_clear) = (config.output(&keys.lowers), config.input(&keys.confirms_clear));
    let bypass_name = format!("{name}.bypass");
    let bypass = config.virtual_signal(&bypass_name, false).client_writable();
    let bypassed = config.condition_of(axis.id(), PROTECTION_BYPASSED);
    let unless_bypassed = |why: &str| Refusal::naming(format!("{why}; {bypass_name} lifts this"));
    let partly_under_it = unless_bypassed("the axis is partly under the actuator");
    let axis_moves = unless_bypassed("the axis moves");
    let position_not_known = unless_bypassed("the position of the axis is not known");
    let not_confirmed_clear = unless_bypassed(&format!("{} is not on", keys.confirms_clear));
    let told_to_lower = unless_bypassed(&format!("{} is on", keys.lowers));

    config.on_command(name, move |io, command| {
        if io.read(bypass) {
            return Ok(());
        }
        if lowers.commanded_by(command) == Some(true) {
            let Some(axis) = io.read(axis) else {
                return Err(position_not_known);
            };
            let stands_referenced = axis.state == AxisState::Idle || (axis.referenced && axis.speed == 0.0);
            return match axis.state {
                AxisState::Moving | AxisState::Homing => Err(axis_moves),
                _ if !stands_referenced => Err(position_not_known),
                _ if partly_under.contains(&axis.position) => Err(partly_under_it),
                _ => Ok(()),
            };
        }
        match axis.commanded_by(command).is_some_and(moves) {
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
}
