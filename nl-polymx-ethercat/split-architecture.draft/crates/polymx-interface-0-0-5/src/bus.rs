//! `Bus.Bus`: the cycle's counts, and the sessions.

use super::api_version;
use super::machine::{MachineOf005, level, number};
use super::proto::bus::bus_server::Bus;
use super::proto::bus::{
    Empty, HeartbeatRequest, HeartbeatResponse, HelloRequest, HelloResponse, OpenSessionResponse, OwnedOutput,
    ReleaseResponse, Session, Sessions, Status as BusStatus,
};
use super::session_metadata::{answered, authority, identity, refused};
use super::sessions::Place;
use ethercat_frontend::Clients;
use ethercat_grpc::version;
use ethercat_port::{Description, TargetId, bus_target};
use futures_util::stream::{self, Stream};
use std::pin::Pin;
use std::time::Instant;
use tokio::time::MissedTickBehavior;
use tonic::{Request, Response, Status};

/// How many periods apart `WatchStatus` sends, which each message tells its reader.
const TICK_PERIODS: u32 = 5;

/// How much of a client's stated version an answer repeats.
const SHOWN_OF_A_VERSION: usize = 128;

/// The most outputs a heartbeat may name, and the channels an output can have.
const MOST_HELD: usize = 256;
const CHANNELS: u32 = 32;

fn output(&(device, channel): &Place) -> OwnedOutput {
    OwnedOutput { device: device.into(), channel }
}

fn outputs<'a>(places: impl IntoIterator<Item = &'a Place>) -> Vec<OwnedOutput> {
    places.into_iter().map(output).collect()
}

fn place(output: OwnedOutput) -> Result<Place, Status> {
    let device = u16::try_from(output.device).map_err(|_| Status::invalid_argument("device exceeds uint16"))?;
    match output.channel < CHANNELS {
        true => Ok((device, output.channel)),
        false => Err(Status::invalid_argument("channel exceeds supported range")),
    }
}

fn period_us(machine: &Description) -> u32 {
    u32::try_from(machine.period.as_micros()).unwrap_or(u32::MAX)
}

fn cycles_own_targets(machine: &Description) -> Result<[TargetId; 3], Status> {
    let of = |name| machine.target(name).ok_or_else(|| Status::internal(format!("the cycle has no {name}")));
    Ok([of(bus_target::EXCHANGE_FAILED)?, of(bus_target::FAILED_EXCHANGES)?, of(bus_target::OVERRUNS)?])
}

fn status(clients: &Clients, targets: &[TargetId; 3]) -> BusStatus {
    let (period, readings) = super::on_change::readings(clients, targets);
    let count = |at: usize| u64::try_from(number(&readings[at])).unwrap_or(0);
    BusStatus {
        cycle: period,
        cycle_period_us: period_us(clients.description()),
        tick_cycles: TICK_PERIODS,
        // The cycle tells that the last exchange failed, not how many did in a row.
        consecutive_faults: level(&readings[0]).into(),
        total_faults: count(1),
        overruns: count(2),
    }
}

impl MachineOf005 {
    fn close_session(&self, request: &Request<Empty>) -> Result<Response<ReleaseResponse>, Status> {
        let authority = authority(request)?;
        let mut receipt = self.sessions.close(&authority, Instant::now()).map_err(refused)?;
        let released = std::mem::take(&mut receipt.owns);
        tracing::info!(
            generation = receipt.generation,
            "0.0.5 session closed; its outputs and axes stay as they are: {released:?}"
        );
        let reply = ReleaseResponse {
            released: outputs(&released),
            boot_id: self.sessions.boot_id().to_owned(),
            generation: receipt.generation,
            ownership_revision: receipt.revision,
        };
        Ok(answered(reply, &self.sessions, &receipt))
    }
}

#[tonic::async_trait]
impl Bus for MachineOf005 {
    async fn hello(&self, request: Request<HelloRequest>) -> Result<Response<HelloResponse>, Status> {
        let requested = request.into_inner().api_semver;
        let compatible = version::compatible(&requested, api_version());
        let detail = match compatible {
            true => format!("API {}", api_version()),
            false => {
                let shown: String = requested.chars().take(SHOWN_OF_A_VERSION).collect();
                format!("incompatible API: server {}, client {shown:?}", api_version())
            }
        };
        Ok(Response::new(HelloResponse {
            compatible,
            detail,
            api_semver: api_version().to_owned(),
            boot_id: self.sessions.boot_id().to_owned(),
            lease_ms: self.sessions.lease_ms(),
            server_version: env!("CARGO_PKG_VERSION").to_owned(),
            machine: self.clients.description().machine.clone(),
        }))
    }

    async fn get_status(&self, _: Request<Empty>) -> Result<Response<BusStatus>, Status> {
        let targets = cycles_own_targets(self.clients.description())?;
        Ok(Response::new(status(&self.clients, &targets)))
    }

    type WatchStatusStream = Pin<Box<dyn Stream<Item = Result<BusStatus, Status>> + Send>>;

    /// The status at once and then every [`TICK_PERIODS`] periods. While the cycle stands still
    /// nothing is sent, which is how a client notices.
    async fn watch_status(&self, _: Request<Empty>) -> Result<Response<Self::WatchStatusStream>, Status> {
        let targets = cycles_own_targets(self.clients.description())?;
        let clients = self.clients.clone();
        let mut looked_at = tokio::time::interval(clients.description().period);
        looked_at.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let ticks = stream::unfold((None, looked_at), move |(sent, mut looked_at)| {
            let clients = clients.clone();
            async move {
                loop {
                    looked_at.tick().await;
                    let status = status(&clients, &targets);
                    let due = sent.is_none_or(|sent: u64| status.cycle >= sent + u64::from(TICK_PERIODS));
                    if due {
                        return Some((Ok(status), (Some(status.cycle), looked_at)));
                    }
                }
            }
        });
        Ok(Response::new(Box::pin(ticks)))
    }

    async fn get_sessions(&self, _: Request<Empty>) -> Result<Response<Sessions>, Status> {
        let shown = self.sessions.all(Instant::now()).into_iter().map(|session| Session {
            id: session.id,
            age_ms: u64::try_from(session.age.as_millis()).unwrap_or(u64::MAX),
            generation: session.generation,
            owns: outputs(&session.owns),
        });
        let margin = self.sessions.closest_margin();
        Ok(Response::new(Sessions {
            sessions: shown.collect(),
            lease_ms: self.sessions.lease_ms(),
            closest_margin_ms: margin.map(|margin| u64::try_from(margin.as_millis()).unwrap_or(u64::MAX)),
        }))
    }

    async fn heartbeat(&self, request: Request<HeartbeatRequest>) -> Result<Response<HeartbeatResponse>, Status> {
        let authority = authority(&request)?;
        let holding = request.into_inner().holding;
        if holding.len() > MOST_HELD {
            return Err(Status::invalid_argument("too many held outputs"));
        }
        let holding = holding.into_iter().map(place).collect::<Result<Vec<Place>, Status>>()?;
        let renewed = self.sessions.renew(&authority, Instant::now()).map_err(refused);
        let receipt = renewed.inspect_err(|refusal| {
            tracing::warn!(
                generation = authority.generation,
                "0.0.5 session's heartbeat refused: {}",
                refusal.message()
            );
        })?;
        let owns = &receipt.owns;
        let reply = HeartbeatResponse {
            renewed: !owns.is_empty(),
            owns: outputs(owns),
            cycle_period_us: period_us(self.clients.description()),
            not_yours: outputs(holding.iter().filter(|held| !owns.contains(held))),
            unclaimed: outputs(owns.iter().filter(|owned| !holding.contains(owned))),
            boot_id: self.sessions.boot_id().to_owned(),
            generation: receipt.generation,
            ownership_revision: receipt.revision,
            lease_ms: self.sessions.lease_ms(),
            desired_output_revision: receipt.commanded,
            transmitted_output_revision: receipt.commanded,
        };
        Ok(answered(reply, &self.sessions, &receipt))
    }

    async fn release(&self, request: Request<Empty>) -> Result<Response<ReleaseResponse>, Status> {
        self.close_session(&request)
    }

    async fn close(&self, request: Request<Empty>) -> Result<Response<ReleaseResponse>, Status> {
        self.close_session(&request)
    }

    async fn open_session(&self, request: Request<HelloRequest>) -> Result<Response<OpenSessionResponse>, Status> {
        let id = identity(&request)?.to_owned();
        if !version::compatible(&request.get_ref().api_semver, api_version()) {
            return Err(Status::failed_precondition("incompatible session API"));
        }
        let receipt = self.sessions.open(&id, Instant::now()).map_err(refused)?;
        tracing::info!(generation = receipt.generation, id, "0.0.5 session opened");
        let reply = OpenSessionResponse {
            boot_id: self.sessions.boot_id().to_owned(),
            generation: receipt.generation,
            lease_ms: self.sessions.lease_ms(),
            ownership_revision: receipt.revision,
            api_semver: api_version().to_owned(),
            session_id: id,
        };
        Ok(answered(reply, &self.sessions, &receipt))
    }

    /// Nothing on this machine latches a lost session, so there is nothing to reset.
    async fn reset_health(&self, request: Request<Empty>) -> Result<Response<Empty>, Status> {
        let receipt = self.sessions.renew(&authority(&request)?, Instant::now()).map_err(refused)?;
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }
}
