//! The streams that send a message whenever what it shows has changed.

use ethercat_frontend::{Client, Clients};
use ethercat_port::{Reading, TargetId};
use futures_util::stream::{self, Stream};
use std::pin::Pin;
use std::time::Duration;
use tonic::Status;

pub(super) type Changes<M> = Pin<Box<dyn Stream<Item = Result<M, Status>> + Send>>;

/// The readings of `targets`, all of one state, and the period it is of.
pub(super) fn readings(clients: &Clients, targets: &[TargetId]) -> (u64, Vec<Reading>) {
    let (period, readings) = clients.readings(targets);
    let there = readings.into_iter().map(|reading| reading.expect("a target of the description"));
    (period, there.collect())
}

struct Following<Shown> {
    client: Client,
    /// Whether this client was sent something since it was made.
    told: bool,
    /// What the last message showed.
    sent: Option<Shown>,
}

fn following(clients: &Clients, targets: &[TargetId]) -> Client {
    let client = clients.client();
    for target in targets {
        client.follow(*target, Duration::ZERO);
    }
    client
}

/// A message made of the readings of `targets`: at once, and again whenever what it `shows`
/// differs from the message before. A caller that reads slowly misses changes and gets the
/// latest. The stream ends with the realtime part.
pub(super) fn on_change<M, Shown>(
    clients: &Clients,
    targets: Vec<TargetId>,
    message: impl Fn(u64, &[Reading]) -> M + Send + 'static,
    shows: impl Fn(&M) -> Shown + Send + 'static,
) -> Changes<M>
where
    M: Send + 'static,
    Shown: PartialEq + Send + 'static,
{
    let clients = clients.clone();
    let start = Following { client: following(&clients, &targets), told: false, sent: None };
    let messages = stream::unfold((Some(start), message, shows), move |(at, message, shows)| {
        let (clients, targets) = (clients.clone(), targets.clone());
        async move {
            let mut at = at?;
            loop {
                let (period, readings) = readings(&clients, &targets);
                let latest = message(period, &readings);
                let shown = shows(&latest);
                if at.sent.as_ref() != Some(&shown) {
                    at.sent = Some(shown);
                    return Some((Ok(latest), (Some(at), message, shows)));
                }
                match at.client.next().await {
                    Some(_) => at.told = true,
                    // Disconnected for not reading: its caller has only now read on.
                    None if at.told => {
                        at.client = following(&clients, &targets);
                        at.told = false;
                    }
                    None => {
                        let ended = Status::unavailable("the realtime part ended");
                        return Some((Err(ended), (None, message, shows)));
                    }
                }
            }
        }
    });
    Box::pin(messages)
}
