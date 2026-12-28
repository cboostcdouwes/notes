//! The machine's server, as this program calls it.

use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{
    Commands, DescribeRequest, Description, FollowRequest, HelloRequest, ObjectReply, ObjectRequest,
    ObjectWrite, Outcomes, Readings, TargetNames, TargetValue, Told, Welcome,
};
use ethercat_grpc::{VERSION_KEY, version};
use std::time::Duration;
use tonic::transport::{Channel, Endpoint};
use tonic::{Request, Status, Streaming};

/// How long a call that is answered at once may take before the server counts as away.
const ANSWERED_WITHIN: Duration = Duration::from_secs(5);
/// How long a connection may take to come up.
const CONNECTED_WITHIN: Duration = Duration::from_secs(2);

/// One machine's server. Connects when it is first called and again after the server was away.
#[derive(Clone)]
pub struct Machine {
    client: MachineClient<Channel>,
    address: String,
}

impl Machine {
    /// The server at `address`, as `host:port`. Nothing is connected yet.
    pub fn at(address: &str) -> Result<Machine, tonic::transport::Error> {
        let endpoint = Endpoint::from_shared(format!("http://{address}"))?
            .connect_timeout(CONNECTED_WITHIN)
            .tcp_nodelay(true);
        Ok(Machine { client: MachineClient::new(endpoint.connect_lazy()), address: address.to_owned() })
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// The version of the interface this program was built with.
    pub fn panel_version() -> &'static str {
        version::current()
    }

    /// A call that carries this program's version of the interface, as a command has to.
    fn versioned<T>(message: T) -> Request<T> {
        let mut request = Request::new(message);
        let version = Machine::panel_version().parse().expect("a version is plain text");
        request.metadata_mut().insert(VERSION_KEY, version);
        request.set_timeout(ANSWERED_WITHIN);
        request
    }

    fn timed<T>(message: T) -> Request<T> {
        let mut request = Request::new(message);
        request.set_timeout(ANSWERED_WITHIN);
        request
    }

    pub async fn describe(&self) -> Result<Description, Status> {
        let described = self.client.clone().describe(Machine::timed(DescribeRequest {})).await?;
        Ok(described.into_inner())
    }

    /// Whether this program's version may command the server.
    pub async fn welcome(&self) -> Result<Welcome, Status> {
        let welcome = self.client.clone().hello(Machine::versioned(HelloRequest {})).await?;
        Ok(welcome.into_inner())
    }

    /// One group of commands. Answered at its outcome.
    pub async fn command(&self, commands: Vec<TargetValue>) -> Result<Outcomes, Status> {
        let given = Machine::versioned(Commands { commands });
        Ok(self.client.clone().command(given).await?.into_inner())
    }

    pub async fn read(&self, targets: Vec<String>) -> Result<Readings, Status> {
        let asked = Machine::timed(TargetNames { targets });
        Ok(self.client.clone().read(asked).await?.into_inner())
    }

    /// The readings of `targets` from now on, no more often than `at_most_every` each.
    pub async fn follow(
        &self,
        targets: Vec<String>,
        at_most_every: Duration,
    ) -> Result<Streaming<Told>, Status> {
        let at_most_every_ms = u32::try_from(at_most_every.as_millis()).unwrap_or(u32::MAX);
        let asked = FollowRequest { targets, at_most_every_ms };
        Ok(self.client.clone().follow(asked).await?.into_inner())
    }

    pub async fn read_object(&self, object: ObjectRequest) -> Result<ObjectReply, Status> {
        Ok(self.client.clone().read_object(Machine::timed(object)).await?.into_inner())
    }

    pub async fn write_object(&self, write: ObjectWrite) -> Result<ObjectReply, Status> {
        Ok(self.client.clone().write_object(Machine::versioned(write)).await?.into_inner())
    }
}
