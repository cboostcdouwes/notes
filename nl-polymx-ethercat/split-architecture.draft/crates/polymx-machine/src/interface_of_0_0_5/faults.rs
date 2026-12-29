//! `Faults.Faults`: no history of faults is kept, so there is none to tell.

use super::machine::MachineOf005;
use super::proto::faults::faults_server::Faults;
use super::proto::faults::{Empty, SnapshotPart};
use tonic::{Request, Response, Status};

#[tonic::async_trait]
impl Faults for MachineOf005 {
    type GetFaultsStream = tokio_stream::Empty<Result<SnapshotPart, Status>>;

    async fn get_faults(&self, _: Request<Empty>) -> Result<Response<Self::GetFaultsStream>, Status> {
        Err(Status::unimplemented("this server keeps no history of faults"))
    }
}
