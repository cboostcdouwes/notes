//! `Sled.Sled`, in millimetres; the machine's sled is in micrometres.

use super::machine::{MachineOf005, Sled, axis_state, fault, level, measured, whole};
use super::on_change::{Changes, on_change, readings};
use super::proto::sled::sled_server::Sled as SledService;
use super::proto::sled::{
    Empty, GetStateResponse, MoveProfileRequest, MoveRequest, ProfileCapabilities, SpeedTransition, State,
};
use super::session_metadata::{answered, authority};
use super::sessions::Authority;
use crate::UM_PER_MM;
use ethercat_port::{AxisCommand, AxisState, Description, Reading, TargetId, Value};
use tonic::{Request, Response, Status};

/// The version of the moves with speed changes that 0.0.5's clients ask for.
const PROFILE_VERSION: u32 = 1;

/// 0.0.5 tells the torque in the drive's own steps, of a tenth of a percent.
const TORQUE_STEPS_PER_PERCENT: f64 = 10.0;

fn um(mm: impl Into<f64>) -> f64 {
    mm.into() * f64::from(UM_PER_MM)
}

fn mm(reading: &Reading) -> i32 {
    measured(reading).map_or(0, |um| whole(um / f64::from(UM_PER_MM)))
}

/// 0.0.5 has no state for a sled that is switched off. One that has to be homed says what its
/// client has to do, and a `Home` switches it on.
fn state(axis: AxisState) -> State {
    match axis {
        AxisState::Disabled | AxisState::NotHomed => State::NotHomed,
        AxisState::Idle => State::Idle,
        AxisState::Homing => State::Homing,
        AxisState::Moving => State::Moving,
        _ => State::Error,
    }
}

impl Sled {
    fn shown(&self) -> [TargetId; 7] {
        [self.homed.axis, self.position, self.speed, self.torque, self.held, self.fault_code, self.safe_torque_off]
    }
}

/// The answer from the readings of [`Sled::shown`].
fn answer(machine: &Description, fault_code: TargetId, readings: &[Reading]) -> GetStateResponse {
    let [axis, position, speed, torque, held, code, safe_torque_off] = readings else {
        unreachable!("one reading for each target");
    };
    let fault = fault(machine, fault_code, code);
    GetStateResponse {
        state: state(axis_state(axis)).into(),
        position_mm: mm(position),
        speed_mm_s: mm(speed),
        torque: measured(torque).map_or(0, |percent| whole(percent * TORQUE_STEPS_PER_PERCENT)),
        held: level(held),
        fault_code: fault.as_ref().map(|(code, _)| *code),
        fault_text: fault.map(|(_, text)| text).unwrap_or_default(),
        safe_torque_off: safe_torque_off.fresh_at.map(|_| level(safe_torque_off)),
    }
}

impl MachineOf005 {
    fn sled(&self) -> Result<&Sled, Status> {
        self.sled.as_ref().ok_or_else(|| Status::not_found("this machine has no sled"))
    }

    async fn sled_commanded(
        &self,
        authority: &Authority,
        commands: &[(TargetId, Value)],
    ) -> Result<Response<Empty>, Status> {
        let receipt = self.commanded(authority, &[self.sled()?.homed.place], commands).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    async fn sled_moved(
        &self,
        authority: &Authority,
        to: MoveRequest,
        changes: &[SpeedTransition],
    ) -> Result<Response<Empty>, Status> {
        let sled = self.sled()?;
        let mut commands = Vec::new();
        if !changes.is_empty() {
            let no_profile = || Status::unimplemented("this machine's sled makes no moves with speed changes");
            let profile = sled.profile.as_ref().ok_or_else(no_profile)?;
            let count = i32::try_from(changes.len()).ok().filter(|_| changes.len() <= profile.changes.len());
            let count = count.ok_or_else(|| Status::invalid_argument("more speed changes than a move takes"))?;
            for (change, (at, speed)) in changes.iter().zip(profile.changes) {
                commands.push((at, Value::Decimal(Some(um(change.position_mm)))));
                commands.push((speed, Value::Decimal(Some(um(change.speed_mm_s)))));
            }
            commands.push((profile.count, Value::Number(count)));
        }
        let position = um(to.position_mm);
        commands.extend([
            (sled.move_speed, Value::Decimal(Some(um(to.speed_mm_s)))),
            (sled.move_acceleration, Value::Decimal(Some(um(to.acceleration_mm_s2)))),
            sled.homed.command(AxisCommand::MoveTo { position, direction: None }),
        ]);
        self.sled_commanded(authority, &commands).await
    }
}

#[tonic::async_trait]
impl SledService for MachineOf005 {
    async fn home(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let receipt = MachineOf005::home(self, &authority(&request)?, &self.sled()?.homed).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    async fn r#move(&self, request: Request<MoveRequest>) -> Result<Response<Empty>, Status> {
        let authority = authority(&request)?;
        self.sled_moved(&authority, request.into_inner(), &[]).await
    }

    async fn move_profile(&self, request: Request<MoveProfileRequest>) -> Result<Response<Empty>, Status> {
        let authority = authority(&request)?;
        let MoveProfileRequest { position_mm, speed_mm_s, acceleration_mm_s2, transitions } = request.into_inner();
        if transitions.is_empty() {
            return Err(Status::invalid_argument("a move with speed changes needs one"));
        }
        let to = MoveRequest { position_mm, speed_mm_s, acceleration_mm_s2 };
        self.sled_moved(&authority, to, &transitions).await
    }

    async fn get_profile_capabilities(&self, _: Request<Empty>) -> Result<Response<ProfileCapabilities>, Status> {
        let changes = self.sled()?.profile.as_ref().map_or(0, |profile| profile.changes.len());
        let max_transitions = u32::try_from(changes).unwrap_or(u32::MAX);
        Ok(Response::new(ProfileCapabilities { version: PROFILE_VERSION, max_transitions }))
    }

    async fn stop(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let authority = authority(&request)?;
        let receipt = self.end_homing_with(&authority, &self.sled()?.homed, AxisCommand::Stop).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    async fn hold(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let hold = self.sled()?.homed.command(AxisCommand::Hold);
        self.sled_commanded(&authority(&request)?, &[hold]).await
    }

    async fn resume(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let resume = self.sled()?.homed.command(AxisCommand::Resume);
        self.sled_commanded(&authority(&request)?, &[resume]).await
    }

    async fn reset_fault(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let reset = self.sled()?.homed.command(AxisCommand::ResetFault);
        self.sled_commanded(&authority(&request)?, &[reset]).await
    }

    async fn get_state(&self, _: Request<Empty>) -> Result<Response<GetStateResponse>, Status> {
        let sled = self.sled()?;
        let (_, readings) = readings(&self.clients, &sled.shown());
        Ok(Response::new(answer(self.clients.description(), sled.fault_code, &readings)))
    }

    type GetStateChangeStream = Changes<GetStateResponse>;

    async fn get_state_change(&self, _: Request<Empty>) -> Result<Response<Self::GetStateChangeStream>, Status> {
        let sled = self.sled()?;
        let (machine, fault_code) = (self.clients.description().clone(), sled.fault_code);
        let message = move |_, readings: &[Reading]| answer(&machine, fault_code, readings);
        // The torque of a sled under load differs in nearly every period; it is in every message
        // and makes none.
        let shows = |answer: &GetStateResponse| GetStateResponse { torque: 0, ..answer.clone() };
        Ok(Response::new(on_change(&self.clients, sled.shown().into(), message, shows)))
    }
}
