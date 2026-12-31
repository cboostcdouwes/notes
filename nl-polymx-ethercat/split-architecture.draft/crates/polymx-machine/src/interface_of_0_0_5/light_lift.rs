//! `LightLift.LightLift`, over the machine's light lift.

use super::machine::{LightLift, MachineOf005, axis_state, fault, measured, whole};
use super::on_change::{Changes, on_change, readings};
use super::proto::light_lift::light_lift_server::LightLift as LightLiftService;
use super::proto::light_lift::{Empty, GetStateResponse, MoveRequest, SetOffsetRequest, State};
use super::session_metadata::{answered, authority};
use super::sessions::Authority;
use ethercat_port::{AxisCommand, AxisState, Description, Reading, TargetId};
use tonic::{Request, Response, Status};

/// A lift that is switched off reads as that, also where it has to be homed.
fn state(lift: AxisState) -> State {
    match lift {
        AxisState::Disabled => State::Disabled,
        AxisState::NotHomed => State::NotHomed,
        AxisState::Idle => State::Idle,
        AxisState::Homing => State::Homing,
        AxisState::Moving => State::Moving,
        AxisState::Error => State::Error,
    }
}

impl LightLift {
    fn shown(&self) -> Vec<TargetId> {
        [self.homed.axis, self.height].into_iter().chain(self.fault_codes).collect()
    }

    /// What makes the answer from the readings of [`LightLift::shown`].
    fn answers(&self) -> impl Fn(&Description, &[Reading]) -> GetStateResponse + Send + 'static {
        let (fault_codes, offset_um) = (self.fault_codes, self.offset_um);
        move |machine, readings| {
            let [lift, height, codes @ ..] = readings else {
                unreachable!("one reading for each target");
            };
            let mut faults = (1..).zip(fault_codes.iter().zip(codes)).filter_map(|(light, (part, code))| {
                let (code, text) = fault(machine, *part, code)?;
                Some((code, format!("light {light}: {text}")))
            });
            let first_fault = faults.next();
            GetStateResponse {
                state: state(axis_state(lift)).into(),
                position_um: measured(height).map(whole),
                fault_code: first_fault.as_ref().map(|(code, _)| *code),
                fault_text: first_fault.map(|(_, text)| text).unwrap_or_default(),
                offset_um,
            }
        }
    }
}

impl MachineOf005 {
    fn lift(&self) -> Result<&LightLift, Status> {
        self.light_lift.as_ref().ok_or_else(|| Status::not_found("this machine has no light lift"))
    }

    async fn lift_commanded(&self, authority: &Authority, command: AxisCommand) -> Result<Response<Empty>, Status> {
        let lift = &self.lift()?.homed;
        let receipt = self.commanded(authority, &[lift.place], &[lift.command(command)]).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }
}

#[tonic::async_trait]
impl LightLiftService for MachineOf005 {
    async fn home(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let receipt = MachineOf005::home(self, &authority(&request)?, &self.lift()?.homed).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    async fn r#move(&self, request: Request<MoveRequest>) -> Result<Response<Empty>, Status> {
        let position = request.get_ref().position_um.into();
        self.lift_commanded(&authority(&request)?, AxisCommand::MoveTo { position, direction: None }).await
    }

    async fn set_offset(&self, request: Request<SetOffsetRequest>) -> Result<Response<Empty>, Status> {
        authority(&request)?;
        Err(Status::failed_precondition("the offset is set in the machine file, not by a client"))
    }

    async fn enable(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        self.lift_commanded(&authority(&request)?, AxisCommand::Enable).await
    }

    async fn disable(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let authority = authority(&request)?;
        let receipt = self.end_homing_with(&authority, &self.lift()?.homed, AxisCommand::Disable).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    async fn stop(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let authority = authority(&request)?;
        let receipt = self.end_homing_with(&authority, &self.lift()?.homed, AxisCommand::Stop).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    async fn reset_fault(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        self.lift_commanded(&authority(&request)?, AxisCommand::ResetFault).await
    }

    async fn get_state(&self, _: Request<Empty>) -> Result<Response<GetStateResponse>, Status> {
        let lift = self.lift()?;
        let (_, readings) = readings(&self.clients, &lift.shown());
        Ok(Response::new(lift.answers()(self.clients.description(), &readings)))
    }

    type GetStateChangeStream = Changes<GetStateResponse>;

    async fn get_state_change(&self, _: Request<Empty>) -> Result<Response<Self::GetStateChangeStream>, Status> {
        let lift = self.lift()?;
        let (machine, answer) = (self.clients.description().clone(), lift.answers());
        let message = move |_, readings: &[Reading]| answer(&machine, readings);
        Ok(Response::new(on_change(&self.clients, lift.shown(), message, GetStateResponse::clone)))
    }
}
