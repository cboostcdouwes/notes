//! The log of the set-ups of the ring.

use std::collections::HashSet;
use std::fmt::Arguments;
use tracing::Level;

/// Writes each line once until the ring was whole again, however often a set-up is tried: the
/// tries at a ring that cannot be set up say the same every time.
#[derive(Default)]
pub(crate) struct SetUpLog {
    /// With the position of the device a line is about, which the line itself does not say.
    written: HashSet<(Option<u16>, String)>,
}

impl SetUpLog {
    /// A line about the ring.
    pub fn line(&mut self, level: Level, line: Arguments) {
        self.line_of(None, level, line);
    }

    /// A line about the device at `position`, written within the device's span.
    pub fn line_of(&mut self, position: Option<u16>, level: Level, line: Arguments) {
        let line = line.to_string();
        if !self.written.insert((position, line.clone())) {
            return;
        }
        // The level is a part of the place a line is written at, so each has its own.
        match level {
            Level::ERROR => tracing::error!("{line}"),
            Level::WARN => tracing::warn!("{line}"),
            Level::INFO => tracing::info!("{line}"),
            Level::DEBUG => tracing::debug!("{line}"),
            Level::TRACE => tracing::trace!("{line}"),
        }
    }

    /// The ring was whole: what happens to it from now on is told anew.
    pub fn ring_was_whole(&mut self) {
        self.written.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::SetUpLog;
    use tracing::Level;

    fn writes(log: &mut SetUpLog, position: Option<u16>, line: &str) -> bool {
        let before = log.written.len();
        log.line_of(position, Level::INFO, format_args!("{line}"));
        log.written.len() > before
    }

    #[test]
    fn a_line_is_kept_back_until_the_ring_was_whole_again() {
        let mut log = SetUpLog::default();
        assert!(writes(&mut log, None, "refused"));
        assert!(writes(&mut log, None, "absent"));
        assert!(!writes(&mut log, None, "refused"));
        log.ring_was_whole();
        assert!(writes(&mut log, None, "refused"));
    }

    #[test]
    fn the_same_line_of_two_devices_is_written_for_both() {
        let mut log = SetUpLog::default();
        assert!(writes(&mut log, Some(1), "refused"));
        assert!(writes(&mut log, Some(2), "refused"));
        assert!(!writes(&mut log, Some(1), "refused"));
    }
}
