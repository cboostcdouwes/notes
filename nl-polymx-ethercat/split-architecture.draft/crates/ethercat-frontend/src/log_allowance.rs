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

    /// Asks for this many lines at once; how many of them were written.
    fn written(allowance: &mut LogAllowance, asked: u32, now: Instant) -> u32 {
        (0..asked).filter_map(|_| allowance.line(now)).count() as u32
    }

    #[test]
    fn the_first_lines_of_a_stretch_are_written_and_any_more_are_held_back_and_counted() {
        let mut allowance = LogAllowance::default();
        let start = Instant::now();
        assert_eq!(written(&mut allowance, LINES + 5, start), LINES);
        assert!(allowance.is_used_up() && !allowance.owes_a_line(start));
        let next = start + STRETCH;
        assert!(allowance.owes_a_line(next));
        assert_eq!(allowance.line(next), Some(5));
        assert!(!allowance.owes_a_line(next + STRETCH));
    }

    #[test]
    fn what_goes_on_without_end_gets_one_line_per_stretch_after_the_first() {
        let mut allowance = LogAllowance::default();
        let start = Instant::now();
        written(&mut allowance, 2 * LINES, start);
        for stretch in 1..4 {
            assert_eq!(written(&mut allowance, 2 * LINES, start + stretch * STRETCH), 1);
        }
    }

    #[test]
    fn a_stretch_that_held_nothing_back_is_followed_by_one_of_as_many_lines_as_the_first() {
        let mut allowance = LogAllowance::default();
        let start = Instant::now();
        written(&mut allowance, 2 * LINES, start);
        written(&mut allowance, 1, start + STRETCH);
        assert_eq!(written(&mut allowance, 2 * LINES, start + 2 * STRETCH), LINES);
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
