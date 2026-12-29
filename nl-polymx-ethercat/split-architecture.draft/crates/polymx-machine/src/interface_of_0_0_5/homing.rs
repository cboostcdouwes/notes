//! `Home` as 0.0.5's clients give it: the axis's power stage is switched on first where it is
//! off, which 0.0.5 does by itself.

use super::commands::GivenCommands;
use super::machine::MachineOf005;
use super::sessions::{Authority, Place, Receipt};
use ethercat_frontend::Message;
use ethercat_port::{AxisCommand, AxisState, TargetId, Value};
use std::time::Duration;
use tokio::sync::{Mutex, watch};
use tonic::Status;

/// How long a `Home` waits for the power stage. A client of 0.0.5 gives up its call after a
/// second (`client/ethercat_client/client.py`, `DEFAULT_RPC_TIMEOUT_S`).
const POWER_STAGE_ON_WITHIN: Duration = Duration::from_millis(700);

/// An axis that is homed and stopped, as a client names it: the sled or the lift.
pub(super) struct HomedAxis {
    pub axis: TargetId,
    pub place: Place,
    /// Counts the commands that end a homing that still waits for the power stage.
    ended: watch::Sender<u64>,
    /// Held while a homing that has waited, or a command that ends one, is given: of the two,
    /// the one given last is the one that holds.
    giving: Mutex<()>,
}

impl HomedAxis {
    pub fn new(axis: TargetId, place: Place) -> HomedAxis {
        HomedAxis { axis, place, ended: watch::Sender::new(0), giving: Mutex::new(()) }
    }

    pub fn command(&self, command: AxisCommand) -> (TargetId, Value) {
        (self.axis, Value::AxisCommand(command))
    }
}

impl MachineOf005 {
    fn is_off(&self, axis: &HomedAxis) -> bool {
        let (_, readings) = self.clients.readings(&[axis.axis]);
        readings[0].is_some_and(|reading| reading.value == Value::Axis(AxisState::Disabled))
    }

    /// Completes once the axis no longer reads as switched off.
    async fn powered(&self, axis: &HomedAxis) -> Result<(), Status> {
        let mut client = self.clients.client();
        client.follow(axis.axis, Duration::ZERO);
        loop {
            match client.next().await {
                Some(Message::Reading { reading, .. }) if reading.value != Value::Axis(AxisState::Disabled) => {
                    return Ok(());
                }
                Some(_) => {}
                None => return Err(Status::unavailable("the realtime part ended")),
            }
        }
    }

    /// Homes the axis, once its power stage is on. The answer comes when the homing was taken.
    pub(super) async fn home(&self, authority: &Authority, axis: &HomedAxis) -> Result<Receipt, Status> {
        self.renewed(authority)?;
        let stopped = || Status::aborted("the homing was stopped before the power stage was on");
        let mut ended = axis.ended.subscribe();
        if self.is_off(axis) {
            self.give(&[axis.command(AxisCommand::Enable)]).await?.applied().await?;
            tokio::select! {
                powered = tokio::time::timeout(POWER_STAGE_ON_WITHIN, self.powered(axis)) => {
                    let late = || Status::failed_precondition("the power stage did not come on in time");
                    powered.map_err(|_| late())??;
                }
                _ = ended.changed() => return Err(stopped()),
            }
        }
        let given = {
            let _giving = axis.giving.lock().await;
            if ended.has_changed().unwrap_or(true) {
                return Err(stopped());
            }
            self.give(&[axis.command(AxisCommand::Home)]).await?
        };
        let command = given.applied().await?;
        self.credited(authority, &[axis.place], command)
    }

    /// Gives a command after which no homing given before it may start.
    pub(super) async fn end_homing_with(
        &self,
        authority: &Authority,
        axis: &HomedAxis,
        command: AxisCommand,
    ) -> Result<Receipt, Status> {
        self.renewed(authority)?;
        let given: GivenCommands = {
            let _giving = axis.giving.lock().await;
            axis.ended.send_modify(|count| *count += 1);
            self.give(&[axis.command(command)]).await?
        };
        let command = given.applied().await?;
        self.credited(authority, &[axis.place], command)
    }
}
