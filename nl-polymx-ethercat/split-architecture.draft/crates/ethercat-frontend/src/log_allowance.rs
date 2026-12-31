//! How many lines in the log one thing gets. Something that goes on and on, such as an output
//! that toggles in every period or a client that repeats a refused command, does not fill it.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How many lines one thing gets in [`STRETCH`].
const LINES: u32 = 10;
const STRETCH: Duration = Duration::from_secs(10);

/// What one thing may still write: [`LINES`] lines in a stretch of time. Any more are held back
/// and counted, and the next stretch then has room for one line, which tells how many. So what
/// goes on without end gets one line per stretch, and what happens now and then all of its own.
#[derive(Debug, Default)]
pub struct LogAllowance {
    /// The end of the stretch the last line was written in.
    until: Option<Instant>,
    left: u32,
    held_back: u64,
}

impl LogAllowance {
    /// Asks to write a line. `Some` where it may be written, with how many were held back
    /// since the one before; `None` where it is held back.
    pub fn line(&mut self, now: Instant) -> Option<u64> {
        if self.until.is_none_or(|until| now >= until) {
            self.until = Some(now + STRETCH);
            self.left = if self.held_back > 0 { 1 } else { LINES };
        }
        if self.left == 0 {
            self.held_back += 1;
            return None;
        }
        self.left -= 1;
        Some(std::mem::take(&mut self.held_back))
    }

    /// Whether the next line in this stretch would be held back.
    fn is_used_up(&self) -> bool {
        self.left == 0
    }

    /// Whether lines were held back and the next one may be written: whoever has nothing new
    /// to write then writes how things are now, with their count.
    pub fn owes_a_line(&self, now: Instant) -> bool {
        self.held_back > 0 && self.until.is_some_and(|until| now >= until)
    }
}

/// What a line says of the lines alike that are not written.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct HeldBack {
    /// How many there were since the one before.
    pub before: Option<u64>,
    /// True where the next one will be, if it comes soon.
    pub next: Option<bool>,
}

/// A [`LogAllowance`] for all lines that are alike: those with the same `Alike`.
#[derive(Debug)]
pub struct LogAllowances<Alike>(Mutex<HashMap<Alike, LogAllowance>>);

impl<Alike> Default for LogAllowances<Alike> {
    fn default() -> LogAllowances<Alike> {
        LogAllowances(Mutex::default())
    }
}

impl<Alike: Eq + Hash> LogAllowances<Alike> {
    /// `None` where the line is held back.
    pub fn may_write(&self, line: Alike) -> Option<HeldBack> {
        let mut allowances = self.0.lock().expect("no holder panics");
        let allowance = allowances.entry(line).or_default();
        let before = allowance.line(Instant::now())?;
        Some(HeldBack { before: (before > 0).then_some(before), next: allowance.is_used_up().then_some(true) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first stretch has room for `LINES`, and so has each after one that held nothing back;
    /// any other has room for one, which tells how many were held back.
    #[test]
    fn what_goes_on_and_on_gets_one_line_per_stretch_that_tells_how_many_were_held_back() {
        let mut allowance = LogAllowance::default();
        let start = Instant::now();
        let mut held_back = 0;
        for (stretch, (asked, written)) in
            (0..).zip([(LINES + 5, LINES), (2 * LINES, 1), (3, 1), (1, 1), (2 * LINES, LINES)])
        {
            let now = start + stretch * STRETCH;
            assert_eq!(allowance.owes_a_line(now), held_back > 0, "in stretch {stretch}");
            let lines: Vec<u64> = (0..asked).filter_map(|_| allowance.line(now)).collect();
            assert_eq!(lines.len() as u32, written, "in stretch {stretch}");
            assert_eq!(lines.iter().sum::<u64>(), held_back, "in stretch {stretch}");
            assert!(!allowance.owes_a_line(now), "in stretch {stretch}");
            held_back = u64::from(asked - written);
        }
    }

    #[test]
    fn lines_that_are_alike_share_one_allowance_whose_last_line_says_that_the_next_is_held_back() {
        let allowances = LogAllowances::default();
        let mut written: Vec<HeldBack> = (0..=LINES).filter_map(|_| allowances.may_write("one")).collect();
        assert_eq!(written.len(), LINES as usize);
        assert_eq!(written.pop(), Some(HeldBack { before: None, next: Some(true) }));
        assert!(written.iter().all(|line| *line == HeldBack::default()));
        assert_eq!(allowances.may_write("other"), Some(HeldBack::default()));
    }
}
