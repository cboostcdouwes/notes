//! Abstractions: targets the machine's crate makes of the machine's own targets, such as
//! several axes as one ([`combined_axis`](crate::combined_axis)). To a client such a target is
//! described, commanded and followed like any other.

use ethercat_port::{Description, Outcome, Reading, Reason, TargetId, TargetInfo, Value};

/// A target of the front end's own. It holds no state: what it needs to remember is a virtual
/// signal below the port.
///
/// `machine`, where a method is given it, is the machine's own targets as the realtime part
/// describes them once it has started: only there are the limits and the unit of every
/// target settled, an axis's move settings among them.
pub trait FrontTarget: Send + Sync {
    /// How clients see it: its name, kind, limits and unit. Asked before the front end has
    /// checked what the target is made of against the machine.
    fn info(&self, machine: &Description) -> TargetInfo;

    /// The targets it is made of, such as the two axes of a lift. The description clients get
    /// shows each as a part of this target, so a display can fold them under it; they stay
    /// targets a client reads and commands as before. A target can be a part of one target
    /// only.
    fn made_of(&self) -> Vec<TargetId> {
        Vec::new()
    }

    /// The group a display shows it in, where the machine wants it in one. What it is made
    /// of and its parts are shown with it, unless they have a group of their own.
    fn display_group(&self) -> Option<String> {
        None
    }

    /// The machine's commands that carry out a command to this target, read by one cycle
    /// together, or why it is refused before anything is sent. Runs on the caller's thread,
    /// with the readings of the latest published state, which can be one period old.
    fn commands(
        &self,
        value: Value,
        readings: &[Reading],
        machine: &Description,
    ) -> Result<Vec<(TargetId, Value)>, Reason>;

    /// What is sent when one of the commands that `value` became was rejected; `parts` are
    /// their targets with the outcome of each, those after the first rejection among them,
    /// which did not reach their targets. It is sent a moment later, as commands like any other.
    fn after_a_rejection(&self, _value: Value, _parts: &[(TargetId, Outcome)]) -> Vec<(TargetId, Value)> {
        Vec::new()
    }

    /// Its reading, made of the latest readings. Runs on the pump thread, only while a client
    /// follows the target or asked for it at an interval.
    fn reading(&self, readings: &[Reading]) -> Reading;
}
