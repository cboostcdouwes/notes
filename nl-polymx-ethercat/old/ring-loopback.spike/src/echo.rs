//! Follows one output wired back to one input: toggles the output, and measures how long each
//! new level takes to be read back.

use std::time::{Duration, Instant};

/// One measured edge. The signal's own latency lies between `at_least` and `at_most`: an
/// exchange samples the input and latches the output somewhere between its send and its receive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Echo {
    pub rising: bool,
    /// Exchanges after the one that carried the write, up to and including the one that read
    /// the level back.
    pub periods: u32,
    /// From receiving the exchange that carried the write to sending the last one that still
    /// read the old level.
    pub at_least: Duration,
    /// From sending the exchange that carried the write to receiving the one that read the
    /// level back.
    pub at_most: Duration,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Nothing,
    /// The input reads the starting level. Not a measurement: the input may have been there
    /// before the write.
    Synced,
    Echo(Echo),
    /// The level came back, but not as a clean edge: an exchange failed in between, or the
    /// input was not at the old level when the write went out.
    Discarded,
}

/// The level was not read back.
#[derive(Debug, PartialEq)]
pub struct NoEcho {
    pub level: bool,
    pub periods: u32,
}

enum State {
    /// The level goes out with the next exchange.
    Write {
        clean: bool,
    },
    Wait {
        periods: u32,
        clean: bool,
        write_sent: Instant,
        write_received: Instant,
        last_old_sent: Instant,
    },
    Hold {
        left: u32,
        clean: bool,
    },
}

pub struct Tracker {
    hold: u32,
    timeout: u32,
    level: bool,
    synced: bool,
    state: State,
}

impl Tracker {
    /// Starts with the output low. After each echo the level is held for `hold` periods; a
    /// level not read back within `timeout` periods ends the run.
    pub fn new(hold: u32, timeout: u32) -> Tracker {
        Tracker {
            hold,
            timeout,
            level: false,
            synced: false,
            state: State::Write { clean: false },
        }
    }

    /// The level the next exchange has to carry.
    pub fn level(&self) -> bool {
        self.level
    }

    /// One period's exchange: when it was sent and received, and the input it read, or `None`
    /// when it failed.
    pub fn exchanged(
        &mut self,
        sent: Instant,
        received: Instant,
        seen: Option<bool>,
    ) -> Result<Outcome, NoEcho> {
        match self.state {
            State::Write { clean } => {
                // A failed exchange may or may not have carried the write: it goes out again.
                let Some(seen) = seen else {
                    self.state = State::Write { clean: false };
                    return Ok(Outcome::Nothing);
                };
                self.state = State::Wait {
                    periods: 0,
                    clean: clean && seen != self.level,
                    write_sent: sent,
                    write_received: received,
                    last_old_sent: sent,
                };
                Ok(Outcome::Nothing)
            }
            State::Wait {
                periods,
                clean,
                write_sent,
                write_received,
                last_old_sent,
            } => {
                let periods = periods + 1;
                if seen == Some(self.level) {
                    let outcome = if !self.synced {
                        self.synced = true;
                        Outcome::Synced
                    } else if clean {
                        Outcome::Echo(Echo {
                            rising: self.level,
                            periods,
                            at_least: last_old_sent.saturating_duration_since(write_received),
                            at_most: received.saturating_duration_since(write_sent),
                        })
                    } else {
                        Outcome::Discarded
                    };
                    self.hold(self.hold, true);
                    return Ok(outcome);
                }
                if periods >= self.timeout {
                    return Err(NoEcho {
                        level: self.level,
                        periods,
                    });
                }
                self.state = State::Wait {
                    periods,
                    clean: clean && seen.is_some(),
                    write_sent,
                    write_received,
                    last_old_sent: if seen.is_some() { sent } else { last_old_sent },
                };
                Ok(Outcome::Nothing)
            }
            State::Hold { left, clean } => {
                // An input that leaves the level while it is held spoils the next edge.
                let clean = clean && seen.is_none_or(|seen| seen == self.level);
                self.hold(left - 1, clean);
                Ok(Outcome::Nothing)
            }
        }
    }

    fn hold(&mut self, left: u32, clean: bool) {
        if left == 0 {
            self.level = !self.level;
            self.state = State::Write { clean };
        } else {
            self.state = State::Hold { left, clean };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_millis(1);
    const FRAME: Duration = Duration::from_micros(100);

    /// Feeds a tracker one exchange per period, each sent at the period's start and received
    /// `FRAME` later.
    struct Ring {
        tracker: Tracker,
        start: Instant,
        period: u32,
    }

    impl Ring {
        fn new(hold: u32, timeout: u32) -> Ring {
            Ring {
                tracker: Tracker::new(hold, timeout),
                start: Instant::now(),
                period: 0,
            }
        }

        fn exchange(&mut self, seen: Option<bool>) -> Result<Outcome, NoEcho> {
            let sent = self.start + PERIOD * self.period;
            self.period += 1;
            self.tracker.exchanged(sent, sent + FRAME, seen)
        }

        /// Runs to the exchange that carries the first rising edge, the input still low.
        fn synced(hold: u32, timeout: u32) -> Ring {
            let mut ring = Ring::new(hold, timeout);
            ring.exchange(Some(false)).unwrap();
            assert_eq!(ring.exchange(Some(false)), Ok(Outcome::Synced));
            for _ in 0..hold {
                ring.exchange(Some(false)).unwrap();
            }
            assert!(ring.tracker.level());
            ring.exchange(Some(false)).unwrap();
            ring
        }

        fn echo(&mut self, seen: Option<bool>) -> Echo {
            match self.exchange(seen) {
                Ok(Outcome::Echo(echo)) => echo,
                other => panic!("no echo: {other:?}"),
            }
        }
    }

    #[test]
    fn the_starting_level_read_back_is_a_sync_not_a_measurement() {
        let mut ring = Ring::new(1, 10);
        assert!(!ring.tracker.level());
        ring.exchange(Some(false)).unwrap();
        assert_eq!(ring.exchange(Some(false)), Ok(Outcome::Synced));
    }

    #[test]
    fn an_echo_counts_the_exchanges_after_the_one_that_carried_the_write() {
        let mut ring = Ring::synced(1, 10);
        ring.exchange(Some(false)).unwrap();
        ring.exchange(Some(false)).unwrap();
        let echo = ring.echo(Some(true));
        assert!(echo.rising);
        assert_eq!(echo.periods, 3);
    }

    #[test]
    fn the_bounds_run_from_the_carrying_exchange_to_the_last_old_and_first_new_reading() {
        let mut ring = Ring::synced(1, 10);
        ring.exchange(Some(false)).unwrap();
        ring.exchange(Some(false)).unwrap();
        let echo = ring.echo(Some(true));
        assert_eq!(echo.at_least, PERIOD * 2 - FRAME);
        assert_eq!(echo.at_most, PERIOD * 3 + FRAME);
    }

    #[test]
    fn an_echo_in_the_next_exchange_has_no_lower_bound() {
        let mut ring = Ring::synced(1, 10);
        let echo = ring.echo(Some(true));
        assert_eq!(echo.periods, 1);
        assert_eq!(echo.at_least, Duration::ZERO);
    }

    #[test]
    fn the_level_is_held_for_the_hold_periods_after_its_echo() {
        let mut ring = Ring::synced(3, 10);
        ring.echo(Some(true));
        for _ in 0..2 {
            ring.exchange(Some(true)).unwrap();
            assert!(ring.tracker.level());
        }
        ring.exchange(Some(true)).unwrap();
        assert!(!ring.tracker.level());
    }

    #[test]
    fn an_edge_with_a_failed_exchange_before_its_echo_is_discarded() {
        let mut ring = Ring::synced(1, 10);
        ring.exchange(None).unwrap();
        assert_eq!(ring.exchange(Some(true)), Ok(Outcome::Discarded));
    }

    #[test]
    fn an_edge_whose_input_left_the_old_level_before_the_write_is_discarded() {
        let mut ring = Ring::synced(2, 10);
        ring.echo(Some(true));
        // The input drops while the output is still held high.
        ring.exchange(Some(false)).unwrap();
        ring.exchange(Some(false)).unwrap();
        ring.exchange(Some(false)).unwrap();
        assert_eq!(ring.exchange(Some(false)), Ok(Outcome::Discarded));
    }

    #[test]
    fn a_write_whose_exchange_failed_goes_out_again_and_its_edge_is_discarded() {
        let mut ring = Ring::synced(1, 10);
        ring.echo(Some(true));
        ring.exchange(Some(true)).unwrap();
        assert!(!ring.tracker.level());
        ring.exchange(None).unwrap();
        ring.exchange(Some(true)).unwrap();
        assert_eq!(ring.exchange(Some(false)), Ok(Outcome::Discarded));
    }

    #[test]
    fn a_level_not_read_back_within_the_timeout_ends_the_run() {
        let mut ring = Ring::synced(1, 3);
        ring.exchange(Some(false)).unwrap();
        ring.exchange(Some(false)).unwrap();
        assert_eq!(
            ring.exchange(Some(false)),
            Err(NoEcho {
                level: true,
                periods: 3
            })
        );
    }
}
