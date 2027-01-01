//! Keeps the flipper off the edge of the sled's carriage.

use ethercat_port::{AxisCommand, AxisState, Limits};
use ethercat_realtime::{AxisReading, Config, Refusal};
use schemars::JsonSchema;
use serde::Deserialize;

/// Slower than this an axis stands, in its unit per second: a fault ends the state of moving while
/// the axis still runs out.
const STANDS_BELOW: f64 = 1.0;

/// Refuses to lower the flipper where it would land on the edge of the sled's carriage, and to move
/// the sled while the flipper is not confirmed up. Stops a sled that moves all the same, and switches
/// the lowering valve off. A client switches it off and on with `<name>.bypass`; while it is off
/// `<sled>.flipper_protection_off` is on.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FlipperOverSledKeys {
    /// The axis.
    sled: String,
    /// The output that lowers the flipper.
    lower: String,
    /// The input that is on while the flipper is up.
    at_up: String,
    /// The input that is on while the flipper is down.
    at_down: String,
    /// The sled's positions where the flipper would land on the edge, both ends included.
    lands_on_edge: Limits,
}

fn moves(sled: &AxisReading<f64>) -> bool {
    matches!(sled.state, AxisState::Moving | AxisState::Homing) || sled.speed.abs() >= STANDS_BELOW
}

fn is_a_motion(command: AxisCommand) -> bool {
    command == AxisCommand::Home || command.feature().is_some() && command != AxisCommand::Hold
}

pub fn flipper_over_sled(config: &mut Config, name: &str, keys: &FlipperOverSledKeys) {
    let sled = config.axis(&keys.sled);
    let lower = config.output(&keys.lower);
    let (at_up, at_down) = (config.input(&keys.at_up), config.input(&keys.at_down));
    let edge = keys.lands_on_edge;
    let bypass = config.virtual_signal(&format!("{name}.bypass"), false).client_writable();
    let shown_off = config.condition_of(sled.id(), "flipper_protection_off");
    let is_up = move |io: &ethercat_realtime::Io| {
        io.read(at_up) == Some(true) && io.read(at_down) == Some(false) && !io.read(lower)
    };

    config.on_command(name, move |io, command| {
        if io.read(bypass) {
            return Ok(());
        }
        if sled.commanded_by(command).is_some_and(is_a_motion) && !is_up(io) {
            return Err(Refusal("the flipper is not confirmed up"));
        }
        if lower.commanded_by(command) == Some(true) {
            return match io.read(sled) {
                None => Err(Refusal("the sled's position is not known")),
                Some(sled) if !sled.referenced => Err(Refusal("the sled has no reference: its position is not known")),
                Some(sled) if moves(&sled) => Err(Refusal("the sled moves")),
                Some(sled) if edge.contains(sled.position) => {
                    Err(Refusal("the flipper would land on the edge of the sled's carriage"))
                }
                Some(_) => Ok(()),
            };
        }
        Ok(())
    });

    config.on_cycle(name, move |io| {
        io.set(shown_off, io.read(bypass));
        // Nothing is decided on a period whose exchange failed.
        let Some(reading) = io.read(sled).filter(|_| !io.read(bypass)) else {
            return;
        };
        if io.read(lower) && reading.referenced && edge.contains(reading.position) {
            io.set(lower, false);
        }
        if matches!(reading.state, AxisState::Moving | AxisState::Homing) && !is_up(io) {
            io.stop(sled);
        }
    });
}
