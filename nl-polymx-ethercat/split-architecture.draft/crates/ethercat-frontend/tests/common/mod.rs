//! What the tests on a real cycle thread share.

use ethercat_frontend::Clients;
use std::time::{Duration, Instant};

/// Waits until the pump has read `periods` more of the cycle's periods, however long the
/// computer takes over them. Panics when the cycle has stopped publishing.
pub fn pump_reads(clients: &Clients, periods: u64) {
    let period_read = || clients.readings(&[]).0;
    let until = period_read() + periods;
    let gives_up = Instant::now() + Duration::from_secs(60);
    while period_read() < until {
        assert!(Instant::now() < gives_up, "the cycle publishes its periods");
        std::thread::sleep(clients.description().period);
    }
}
