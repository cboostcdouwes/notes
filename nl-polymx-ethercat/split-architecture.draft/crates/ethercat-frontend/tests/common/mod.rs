//! What the tests of the front end share.
#![allow(dead_code)]

use ethercat_frontend::{Answer, Clients, FollowedReadings, Told};
use ethercat_port::{TargetId, Value};
use std::time::{Duration, Instant};

const GIVES_UP_AFTER: Duration = Duration::from_secs(60);

/// What comes of `awaited`. Panics when it does not come.
pub async fn in_time<T>(awaited: impl Future<Output = T>) -> T {
    tokio::time::timeout(GIVES_UP_AFTER, awaited).await.expect("it comes in time")
}

/// The answer to a call that gives these commands.
pub async fn answer(clients: &Clients, commands: &[(TargetId, Value)]) -> Answer {
    let given = in_time(clients.give(commands)).await.expect("the commands are given");
    in_time(given.answer()).await.expect("the realtime part runs")
}

pub async fn next(followed: &mut FollowedReadings) -> Told {
    in_time(followed.next()).await.expect("the follow goes on")
}

pub async fn next_ones(followed: &mut FollowedReadings, readings: usize) -> Vec<Told> {
    let mut told = Vec::new();
    while told.len() < readings {
        told.push(next(followed).await);
    }
    told
}

/// What is told until the readings end.
pub async fn rest(followed: &mut FollowedReadings) -> Vec<Told> {
    let mut told = Vec::new();
    while let Some(next) = in_time(followed.next()).await {
        told.push(next);
    }
    told
}

/// Waits until the pump has read `periods` more of the cycle's periods, however long the
/// computer takes over them. Panics when the cycle has stopped publishing.
pub fn pump_reads(clients: &Clients, periods: u64) {
    pump_is_at(clients, clients.readings(&[]).0 + periods);
}

/// Waits until the pump has come to this period of the cycle, as [`pump_reads`] does.
pub fn pump_is_at(clients: &Clients, period: u64) {
    let gives_up = Instant::now() + GIVES_UP_AFTER;
    while clients.readings(&[]).0 < period {
        assert!(Instant::now() < gives_up, "the cycle publishes its periods");
        std::thread::sleep(clients.description().period);
    }
}
