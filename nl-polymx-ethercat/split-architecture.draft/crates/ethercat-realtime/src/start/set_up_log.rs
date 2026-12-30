//! The log of the set-ups of the ring.

use std::collections::HashSet;
use std::fmt::Arguments;

/// Writes each line once until the ring was whole again, however often a set-up is tried: the
/// tries at a ring that cannot be set up say the same every time.
#[derive(Default)]
pub(crate) struct SetUpLog {
    written: HashSet<String>,
}

impl SetUpLog {
    pub fn line(&mut self, level: log::Level, line: Arguments) {
        let line = line.to_string();
        if self.written.insert(line.clone()) {
            log::log!(level, "{line}");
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

    #[test]
    fn a_line_is_kept_back_until_the_ring_was_whole_again() {
        let mut log = SetUpLog::default();
        let writes = |log: &mut SetUpLog, line: &str| {
            let before = log.written.len();
            log.line(log::Level::Info, format_args!("{line}"));
            log.written.len() > before
        };
        assert!(writes(&mut log, "refused"));
        assert!(writes(&mut log, "absent"));
        assert!(!writes(&mut log, "refused"));
        log.ring_was_whole();
        assert!(writes(&mut log, "refused"));
    }
}
