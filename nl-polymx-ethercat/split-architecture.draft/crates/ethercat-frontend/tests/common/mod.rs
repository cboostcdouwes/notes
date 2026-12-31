//! What the tests of the front end share.
#![allow(dead_code)]

use ethercat_frontend::{Answer, Clients, FollowedReadings, Told};
use ethercat_port::{TargetId, Value};
use std::time::Duration;

const GIVES_UP_AFTER: Duration = Duration::from_secs(60);

/// What comes of `awaited`. Panics when it does not come.
pub async fn in_time<T>(awaited: impl Future<Output = T>) -> T {
    tokio::time::timeout(GIVES_UP_AFTER, awaited).await.expect("it comes in time")
}

/// The answer to a call that sends these commands.
pub async fn answer(clients: &Clients, commands: &[(TargetId, Value)]) -> Answer {
    let queued = in_time(clients.send(commands)).await.expect("the commands are queued");
    in_time(queued.answer()).await.expect("the realtime part runs")
}

pub async fn next(followed: &mut FollowedReadings) -> Told {
    in_time(followed.next()).await.expect("the follow goes on")
}
