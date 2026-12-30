//! `Signal.Signal`: the machine's signals by name. How a signal is read and set is here for
//! `Io.Io` too, which names the same signals by number.

use super::machine::{MachineOf005, Signal, SignalUse, level, measured, whole};
use super::on_change::{Changes, on_change};
use super::proto::signal::signal_server::Signal as SignalService;
use super::proto::signal::value::Value as Given;
use super::proto::signal::{Description, Direction, Empty, Kind, Selector, SignalInfo, Value as SignalValue};
use super::session_metadata::{answered, authority};
use super::sessions::{Authority, Place, Receipt};
use ethercat_port::{TargetId, Value};
use tonic::{Request, Response, Status};

/// The whole range of an analog output.
pub(super) const FULL_SCALE_PER_MILLE: i32 = 1000;

impl MachineOf005 {
    fn signal(&self, name: &str) -> Result<&Signal, Status> {
        let signal = self.signals.get(name);
        signal.ok_or_else(|| Status::not_found(format!("this machine declares no signal {name:?}")))
    }

    pub(super) fn level_of(&self, signal: &Signal) -> bool {
        level(&self.reading(signal.target))
    }

    pub(super) fn per_mille_of(&self, signal: &Signal) -> i32 {
        let value = measured(&self.reading(signal.target));
        let per_mille = signal.range.as_ref().zip(value).map(|(range, value)| range.per_mille_of(value));
        per_mille.map_or(0, whole)
    }

    /// Switches an output. On, the outputs an interlock keeps off with it are switched off
    /// first, in the same period.
    pub(super) async fn switched(
        &self,
        authority: &Authority,
        name: &str,
        output: &Signal,
        on: bool,
    ) -> Result<Receipt, Status> {
        let partners = output.interlocked_with.iter().filter(|_| on);
        let partners: Vec<&Signal> = partners.filter_map(|partner| self.signals.get(partner)).collect();
        let off = partners.iter().map(|partner| (partner.target, Value::Digital(false)));
        let commands: Vec<(TargetId, Value)> = off.chain([(output.target, Value::Digital(on))]).collect();
        let moved = partners.iter().copied().chain([output]).filter(|moved| moved.credited);
        let places: Vec<Place> = moved.map(|moved| moved.place).collect();
        let was_on = self.level_of(output);
        let receipt = self.commanded(authority, &places, &commands).await?;
        if was_on != on {
            tracing::info!(generation = authority.generation, "{name} set to {on} by a 0.0.5 session");
        }
        Ok(receipt)
    }

    /// Sets an analog output to a share of its range.
    pub(super) async fn dimmed(&self, authority: &Authority, output: &Signal, per_mille: i32) -> Result<Receipt, Status> {
        if !(0..=FULL_SCALE_PER_MILLE).contains(&per_mille) {
            let outside = format!("{per_mille} is outside 0-{FULL_SCALE_PER_MILLE} per-mille");
            return Err(Status::invalid_argument(outside));
        }
        let range = output.range.as_ref();
        let range = range.ok_or_else(|| Status::invalid_argument("no analog output with a range"))?;
        let places: &[Place] = if output.credited { &[output.place] } else { &[] };
        self.commanded(authority, places, &[(output.target, Value::Number(Some(range.value_at(per_mille))))]).await
    }

    /// The level of an input, on every change.
    pub(super) fn levels<M: PartialEq + Clone + Send + 'static>(
        &self,
        input: &Signal,
        message: impl Fn(bool) -> M + Send + 'static,
    ) -> Changes<M> {
        on_change(&self.clients, vec![input.target], move |_, readings| message(level(&readings[0])), M::clone)
    }
}

#[tonic::async_trait]
impl SignalService for MachineOf005 {
    async fn get(&self, request: Request<Selector>) -> Result<Response<SignalValue>, Status> {
        let name = request.into_inner().name;
        let signal = self.signal(&name)?;
        let value = match signal.used_as {
            SignalUse::Input | SignalUse::Output => Given::State(self.level_of(signal)),
            SignalUse::PerMille => Given::PerMille(self.per_mille_of(signal)),
        };
        Ok(Response::new(SignalValue { name, value: Some(value) }))
    }

    async fn set(&self, request: Request<SignalValue>) -> Result<Response<Empty>, Status> {
        let authority = authority(&request)?;
        let SignalValue { name, value } = request.into_inner();
        let signal = self.signal(&name)?;
        let receipt = match (signal.used_as, value) {
            (SignalUse::Output, Some(Given::State(on))) => self.switched(&authority, &name, signal, on).await?,
            (SignalUse::PerMille, Some(Given::PerMille(share))) => self.dimmed(&authority, signal, share).await?,
            (SignalUse::Input, _) => return Err(Status::invalid_argument(format!("{name} is an input"))),
            (_, None) => return Err(Status::invalid_argument(format!("{name}: no value was sent"))),
            (SignalUse::Output, _) => {
                return Err(Status::invalid_argument(format!("{name} takes a state, not a per-mille value")));
            }
            (SignalUse::PerMille, _) => {
                return Err(Status::invalid_argument(format!("{name} takes a per-mille value, not a state")));
            }
        };
        Ok(answered(Empty {}, &self.sessions, &receipt))
    }

    type WatchStream = Changes<SignalValue>;

    async fn watch(&self, request: Request<Selector>) -> Result<Response<Self::WatchStream>, Status> {
        let name = request.into_inner().name;
        let signal = self.signal(&name)?;
        if signal.used_as != SignalUse::Input {
            return Err(Status::unimplemented(format!("{name} is an output; only inputs have a change stream")));
        }
        let message = move |state| SignalValue { name: name.clone(), value: Some(Given::State(state)) };
        Ok(Response::new(self.levels(signal, message)))
    }

    async fn describe(&self, _: Request<Empty>) -> Result<Response<Description>, Status> {
        let signals = self.signals.iter().map(|(name, signal)| {
            let analog = signal.used_as == SignalUse::PerMille;
            SignalInfo {
                name: name.clone(),
                direction: if signal.used_as == SignalUse::Input { Direction::Input } else { Direction::Output }.into(),
                kind: if analog { Kind::Analog } else { Kind::Digital }.into(),
                full_scale: if analog { FULL_SCALE_PER_MILLE } else { 0 },
                interlocked_with: signal.interlocked_with.clone(),
                group: signal.group.clone(),
                reserved: false,
            }
        });
        Ok(Response::new(Description { signals: signals.collect() }))
    }
}
