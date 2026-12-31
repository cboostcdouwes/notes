//! `Safety.Safety`: the safety controller's function blocks, and the record of the latest stop.

use super::machine::{MachineOf005, Signal, SignalUse, level, milliseconds, number};
use super::on_change::{Changes, on_change, readings};
use super::proto::safety::safety_server::Safety;
use super::proto::safety::{Block, Blocks, Empty, StopRecord};
use crate::at_stop;
use ethercat_devices_beckhoff::BLOCK_DIAGNOSIS;
use ethercat_frontend::{Clients, FollowedReadings};
use ethercat_machine_file::Machine;
use ethercat_port::{Description, Reading, TargetId, bus_target};
use futures_util::stream;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tonic::{Request, Response, Status};

/// The latest stop, as the controller's driver latched it.
#[derive(Debug, Clone)]
struct LatestStop {
    /// 1 for the first stop since the server started.
    sequence: u64,
    /// The period of the stop.
    period: u64,
    /// Of each block its state and its diagnosis, and then the inputs, as [`SafetyController`]
    /// lists them.
    latched: Vec<Reading>,
}

pub(crate) struct SafetyController {
    /// The blocks' names, in the machine file's order.
    names: Arc<[String]>,
    /// Of each block its state and its diagnosis.
    blocks: Vec<TargetId>,
    /// The names of the controller's inputs.
    inputs: Arc<[String]>,
    exchange_failed: TargetId,
    latest_stop: watch::Receiver<Option<LatestStop>>,
}

/// Counts the controller's stops from now on, on a thread of its own that ends with the realtime
/// part. `stop` is the controller's stop condition, `latched` what its driver latches at a stop.
fn stops(clients: &Clients, stop: TargetId, latched: Vec<TargetId>) -> watch::Receiver<Option<LatestStop>> {
    let (latest, receiver) = watch::channel(None);
    let levels = clients.follow(&[stop], Duration::ZERO);
    let clients = clients.clone();
    let counting = move || count_the_stops_told(&clients, stop, levels, &latched, &latest);
    let thread = std::thread::Builder::new().name("safety stops".into());
    thread.spawn(counting).expect("the system starts a thread");
    receiver
}

/// Counts the stops by what is latched whenever `levels` tells of the stop condition, also where
/// it is clear: where that fell behind, a stop can be among what it did not tell. Several of
/// those count as one.
///
/// The condition is also raised where the controller was stopped from the start on; nothing is
/// latched then, and that is no stop 0.0.5 records.
fn count_the_stops_told(
    clients: &Clients,
    stop: TargetId,
    mut levels: FollowedReadings,
    latched: &[TargetId],
    latest: &watch::Sender<Option<LatestStop>>,
) {
    loop {
        while levels.next_blocking().is_some() {
            let (_, latched) = readings(clients, latched);
            let Some(period) = latched.first().and_then(|first| first.fresh_at) else { continue };
            latest.send_if_modified(|last| {
                if last.as_ref().is_some_and(|last| last.period == period) {
                    return false;
                }
                let sequence = last.as_ref().map_or(1, |last| last.sequence + 1);
                *last = Some(LatestStop { sequence, period, latched });
                true
            });
        }
        if !levels.fell_behind() {
            return;
        }
        levels = clients.follow(&[stop], Duration::ZERO);
    }
}

impl SafetyController {
    /// The device that has the machine's safety blocks, where one of its inputs marks a stop.
    pub fn of(clients: &Clients, file: &Machine, signals: &BTreeMap<String, Signal>) -> Option<SafetyController> {
        let machine = clients.description();
        let diagnosis = |block: &str| format!("{block}.{BLOCK_DIAGNOSIS}");
        let ids = |names: &[String]| names.iter().map(|name| machine.target(name)).collect::<Option<Vec<TargetId>>>();
        // Only a block has a diagnosis.
        let is_block = |name: &String| machine.target(&diagnosis(name)).is_some();
        let names: Vec<String> = file.signals.iter().map(|signal| signal.name.clone()).filter(is_block).collect();
        let of_the_blocks: Vec<String> = names.iter().flat_map(|block| [block.clone(), diagnosis(block)]).collect();
        let blocks = ids(&of_the_blocks)?;
        let device = machine.targets[usize::from(*blocks.first()?)].device;
        let on_it = |signal: &Signal| signal.used_as == SignalUse::Input && Some(signal.place.0) == device;
        let inputs: Vec<String> =
            signals.iter().filter(|(_, signal)| on_it(signal)).map(|(name, _)| name.clone()).collect();
        let latched: Vec<String> = of_the_blocks.iter().chain(&inputs).map(|name| at_stop(name)).collect();
        let latched = ids(&latched)?;
        let is_stop = |target: &ethercat_port::TargetInfo| target.device == device && target.name.ends_with(".stop");
        let stop = TargetId::try_from(machine.targets.iter().position(is_stop)?).ok()?;
        Some(SafetyController {
            names: names.into(),
            blocks,
            inputs: inputs.into(),
            exchange_failed: machine.target(bus_target::EXCHANGE_FAILED)?,
            latest_stop: stops(clients, stop, latched),
        })
    }
}

/// The blocks of these names, from the readings of the state and the diagnosis of each.
fn blocks<'a>(names: &'a [String], readings: &'a [Reading]) -> impl Iterator<Item = Block> + 'a {
    let (readings, _) = readings.as_chunks();
    names.iter().zip(readings).map(|(name, [state, diag])| Block {
        name: name.clone(),
        state: number(state),
        diag: number(diag) as u32,
    })
}

/// The blocks as the last exchange carried them. After one that failed, and before the first,
/// each is without data and nothing is dated.
fn current_blocks(machine: &Description, names: &[String], period: u64, readings: &[Reading]) -> Blocks {
    let read_at = readings.first().and_then(|first| first.fresh_at);
    let current = read_at == Some(period);
    let shown = blocks(names, readings).map(|block| match current {
        true => block,
        false => Block { name: block.name, ..Block::default() },
    });
    Blocks {
        cycle: read_at.unwrap_or(0),
        acquired_mono_ms: current.then(|| milliseconds(machine, period)),
        age_ms: current.then_some(0),
        blocks: shown.collect(),
    }
}

/// The record of a stop, or an empty one before the first.
fn record(
    machine: &Description,
    names: &[String],
    inputs: &[String],
    stop: Option<&LatestStop>,
    now: u64,
) -> StopRecord {
    let Some(stop) = stop else {
        return StopRecord::default();
    };
    let (of_the_blocks, levels) = stop.latched.split_at(stop.latched.len() - inputs.len());
    StopRecord {
        sequence: stop.sequence,
        at_edge: Some(Blocks {
            cycle: stop.period,
            acquired_mono_ms: Some(milliseconds(machine, stop.period)),
            age_ms: Some(milliseconds(machine, now.saturating_sub(stop.period))),
            blocks: blocks(names, of_the_blocks).collect(),
        }),
        signals: inputs.iter().cloned().zip(levels.iter().map(level)).collect(),
    }
}

impl MachineOf005 {
    fn safety(&self) -> Result<&SafetyController, Status> {
        let none = || Status::failed_precondition("this machine has no safety blocks with a stop trigger");
        self.safety.as_ref().ok_or_else(none)
    }
}

#[tonic::async_trait]
impl Safety for MachineOf005 {
    async fn get(&self, _: Request<Empty>) -> Result<Response<Blocks>, Status> {
        let safety = self.safety()?;
        let (period, blocks) = readings(&self.clients, &safety.blocks);
        Ok(Response::new(current_blocks(self.clients.description(), &safety.names, period, &blocks)))
    }

    type WatchStream = Changes<Blocks>;

    async fn watch(&self, _: Request<Empty>) -> Result<Response<Self::WatchStream>, Status> {
        let safety = self.safety()?;
        let (machine, names) = (self.clients.description().clone(), safety.names.clone());
        // A failed exchange changes no block; it makes them out of date.
        let targets = safety.blocks.iter().copied().chain([safety.exchange_failed]).collect();
        let message = move |period, readings: &[Reading]| current_blocks(&machine, &names, period, readings);
        let shows = |blocks: &Blocks| (blocks.blocks.clone(), blocks.acquired_mono_ms.is_some());
        Ok(Response::new(on_change(&self.clients, targets, message, shows)))
    }

    async fn get_stop(&self, _: Request<Empty>) -> Result<Response<StopRecord>, Status> {
        let safety = self.safety()?;
        let (now, _) = self.clients.readings(&[]);
        let latest = safety.latest_stop.borrow().clone();
        let machine = self.clients.description();
        Ok(Response::new(record(machine, &safety.names, &safety.inputs, latest.as_ref(), now)))
    }

    type WatchStopsStream = Changes<StopRecord>;

    async fn watch_stops(&self, _: Request<Empty>) -> Result<Response<Self::WatchStopsStream>, Status> {
        let safety = self.safety()?;
        let (names, inputs, clients) = (safety.names.clone(), safety.inputs.clone(), self.clients.clone());
        let mut latest = safety.latest_stop.clone();
        // The first message is the record there is.
        latest.mark_changed();
        let records = stream::unfold(Some(latest), move |latest| {
            let (names, inputs, clients) = (names.clone(), inputs.clone(), clients.clone());
            async move {
                let mut latest = latest?;
                if latest.changed().await.is_err() {
                    return Some((Err(Status::unavailable("the realtime part ended")), None));
                }
                let stop = latest.borrow_and_update().clone();
                let (now, _) = clients.readings(&[]);
                let record = record(clients.description(), &names, &inputs, stop.as_ref(), now);
                Some((Ok(record), Some(latest)))
            }
        });
        Ok(Response::new(Box::pin(records)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_frontend::ClientLimits;
    use ethercat_port::{TargetInfo, TargetKind, Value};
    use ethercat_testkit::played_cycle::{PlayedCycle, until};

    const STOP: TargetId = 0;
    const LATCHED: TargetId = 1;

    #[test]
    fn a_stop_among_changes_that_were_not_told_is_recorded_and_so_are_the_stops_after_it() {
        let level = |name: &str| (TargetInfo::new(name, TargetKind::Boolean), Value::Boolean(false));
        let (port, mut cycle) = PlayedCycle::new(vec![level("stop"), level("latched")]);
        let clients = ethercat_frontend::start(port, Vec::new(), ClientLimits::default().unread(1)).unwrap();
        let has_the_period = |cycle: &PlayedCycle| cycle.waits_for_the_reader(|| clients.readings(&[]).0);
        let (latest, receiver) = watch::channel(None);
        let stopped = |cycle: &mut PlayedCycle| {
            cycle.period_with(&[(STOP, Value::Boolean(true)), (LATCHED, Value::Boolean(true))]);
            has_the_period(cycle);
            cycle.period_with(&[(STOP, Value::Boolean(false))]);
            has_the_period(cycle);
        };
        let recorded = || receiver.borrow().as_ref().map(|stop: &LatestStop| (stop.sequence, stop.period));

        let levels = clients.follow(&[STOP], Duration::ZERO);
        cycle.period_with(&[(STOP, Value::Boolean(false))]);
        has_the_period(&cycle);
        stopped(&mut cycle);
        let told = clients.clone();
        std::thread::spawn(move || count_the_stops_told(&told, STOP, levels, &[LATCHED], &latest));
        until("the stop is recorded", || {
            cycle.period_with(&[]);
            recorded() == Some((1, 2))
        });

        stopped(&mut cycle);
        until("the next stop is recorded", || {
            cycle.period_with(&[]);
            recorded().is_some_and(|(sequence, _)| sequence == 2)
        });
    }
}
