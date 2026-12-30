//! `Io.Io`: the machine's signals by number. A number's name in the interface is the signal's
//! name in the machine file.

use super::machine::{MachineOf005, Signal, SignalUse};
use super::on_change::Changes;
use super::proto::io::io_server::Io;
use super::proto::io::{
    AnalogCurve, AnalogOutput, Empty, GetAnalogOutputRequest, GetAnalogOutputResponse, GetInputRequest,
    GetInputResponse, GetOutputRequest, GetOutputResponse, Input, Output, SetAnalogOutputRequest, SetOutputRequest,
};
use super::session_metadata::{answered, authority};
use tonic::{Request, Response, Status};

fn no_such_number<E>(_: E) -> Status {
    Status::invalid_argument("the interface has no signal of that number")
}

impl MachineOf005 {
    fn wired(&self, name: &str, used_as: SignalUse) -> Result<&Signal, Status> {
        let signal = self.signals.get(name).filter(|signal| signal.used_as == used_as);
        signal.ok_or_else(|| Status::not_found(format!("{name} is not wired")))
    }

    fn input(&self, request: &GetInputRequest) -> Result<&Signal, Status> {
        let input = Input::try_from(request.input).map_err(no_such_number)?;
        self.wired(input.as_str_name(), SignalUse::Input)
    }
}

#[tonic::async_trait]
impl Io for MachineOf005 {
    async fn get_input(&self, request: Request<GetInputRequest>) -> Result<Response<GetInputResponse>, Status> {
        let input = self.input(request.get_ref())?;
        Ok(Response::new(GetInputResponse { state: self.level_of(input) }))
    }

    type GetInputChangeStream = Changes<GetInputResponse>;

    async fn get_input_change(
        &self,
        request: Request<GetInputRequest>,
    ) -> Result<Response<Self::GetInputChangeStream>, Status> {
        let input = self.input(request.get_ref())?;
        Ok(Response::new(self.levels(input, |state| GetInputResponse { state })))
    }

    async fn set_output(&self, request: Request<SetOutputRequest>) -> Result<Response<Empty>, Status> {
        let authority = authority(&request)?;
        let request = request.into_inner();
        let name = Output::try_from(request.output).map_err(no_such_number)?.as_str_name();
        let output = self.wired(name, SignalUse::Output)?;
        let receipt = self.switched(&authority, name, output, request.state).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    async fn get_output(&self, request: Request<GetOutputRequest>) -> Result<Response<GetOutputResponse>, Status> {
        let output = Output::try_from(request.into_inner().output).map_err(no_such_number)?;
        // 0.0.5 reads an output the machine lacks as off.
        let state = self.wired(output.as_str_name(), SignalUse::Output).is_ok_and(|output| self.level_of(output));
        Ok(Response::new(GetOutputResponse { state }))
    }

    async fn set_analog_output(&self, request: Request<SetAnalogOutputRequest>) -> Result<Response<Empty>, Status> {
        let authority = authority(&request)?;
        let request = request.into_inner();
        let output = AnalogOutput::try_from(request.output).map_err(no_such_number)?;
        let output = self.wired(output.as_str_name(), SignalUse::PerMille)?;
        let receipt = self.dimmed(&authority, output, request.per_mille).await?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    async fn get_analog_output(
        &self,
        request: Request<GetAnalogOutputRequest>,
    ) -> Result<Response<GetAnalogOutputResponse>, Status> {
        let output = AnalogOutput::try_from(request.into_inner().output).map_err(no_such_number)?;
        let output = self.wired(output.as_str_name(), SignalUse::PerMille)?;
        Ok(Response::new(GetAnalogOutputResponse {
            per_mille: self.per_mille_of(output),
            // Per mille of the range, whatever the machine file makes of a count.
            curve: AnalogCurve::Linear.into(),
            curve_exponent: 1.0,
            reversible: true,
        }))
    }
}
