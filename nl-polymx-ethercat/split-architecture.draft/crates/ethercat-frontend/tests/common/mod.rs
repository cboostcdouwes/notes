//! What the tests of the front end share.

use std::time::Duration;

const GIVES_UP_AFTER: Duration = Duration::from_secs(60);

/// What comes of `awaited`. Panics when it does not come.
pub async fn in_time<T>(awaited: impl Future<Output = T>) -> T {
    tokio::time::timeout(GIVES_UP_AFTER, awaited).await.expect("it comes in time")
}
