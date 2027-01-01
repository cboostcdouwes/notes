//! What went over the ring, and which of its lines the playback is at.

use crate::clock::Moment;
use crate::play::Playback;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The lines of the ring, by period.
pub(crate) struct RingLines {
    lines: Vec<RingLine>,
}

pub(crate) struct RingLine {
    pub(crate) period: u64,
    pub(crate) text: String,
}

impl RingLine {
    /// The text after the period: the ring position, the call and the rest.
    fn words(&self) -> impl Iterator<Item = &str> {
        self.text.split(' ').skip(1)
    }

    /// What this line tells the present state of until the next one of the same: an image of a
    /// device, or whether the exchanges succeed.
    fn state_of(&self) -> Option<(&str, &str)> {
        let mut words = self.words();
        let (position, call) = (words.next()?, words.next()?);
        matches!(call, "inputs" | "outputs" | "exchange").then_some((position, call))
    }
}

impl RingLines {
    pub(crate) fn new(mut lines: Vec<RingLine>) -> RingLines {
        // Two threads write them, each in its own order.
        lines.sort_by_key(|line| line.period);
        RingLines { lines }
    }

    fn up_to(&self, period: u64) -> usize {
        self.lines.partition_point(|line| line.period <= period)
    }

    /// The last image of every device, and what came of the exchanges, in a period.
    fn state(&self, period: u64) -> Vec<&RingLine> {
        let lines = &self.lines[..self.up_to(period)];
        let last: BTreeMap<_, usize> =
            lines.iter().enumerate().filter_map(|(place, line)| Some((line.state_of()?, place))).collect();
        let mut places: Vec<usize> = last.into_values().collect();
        places.sort_unstable();
        places.into_iter().map(|place| &lines[place]).collect()
    }
}

/// Follows a playback through the lines of the ring.
pub(crate) struct RingFollower {
    playback: Arc<Playback>,
    jumps: Option<u64>,
    told_up_to: u64,
}

impl RingFollower {
    pub(crate) fn new(playback: Arc<Playback>) -> RingFollower {
        RingFollower { playback, jumps: None, told_up_to: 0 }
    }

    /// The lines from the last moment to this one. At the start and after a jump, the state the ring is
    /// in there.
    pub(crate) fn due(&mut self, moment: &Moment) -> Vec<String> {
        let ring = &self.playback.recording.ring;
        let present = moment.recorded;
        let told: Vec<String> = if self.jumps == Some(moment.jumps) {
            let new = &ring.lines[ring.up_to(self.told_up_to)..ring.up_to(present)];
            new.iter().map(|line| line.text.clone()).collect()
        } else {
            let state = ring.state(present).into_iter().map(|line| line.text.clone());
            std::iter::once(format!("-- period {present}")).chain(state).collect()
        };
        (self.jumps, self.told_up_to) = (Some(moment.jumps), present);
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Clock;
    use crate::properties::{file, lines as of_clients};
    use crate::recording::Recording;
    use ethercat_grpc::proto::{Float, Reading, value::Is};
    use proptest::prelude::*;
    use std::time::{Duration, Instant};

    const PERIOD: Duration = Duration::from_millis(1);
    const LAST: u64 = 60;

    /// A line of a device: its position, whether it is an image, and its period.
    fn lines() -> impl Strategy<Value = Vec<(u64, u8, bool)>> {
        prop::collection::vec((0..LAST, 0..3u8, any::<bool>()), 0..40)
    }

    /// A playback of these lines of the ring, among those of a target that is read from period 0 on.
    fn played(lines: &[(u64, u8, bool)]) -> RingFollower {
        let mut all = of_clients(0, &vec![vec![Reading::default()]; LAST as usize + 1], 1, 0);
        all.extend(lines.iter().enumerate().map(|(number, (period, position, image))| {
            let call = if *image { "inputs" } else { "sdo-read" };
            format!("{period} {position} {call} {number}")
        }));
        let recording = Recording::read(file(&all).as_slice()).unwrap();
        RingFollower::new(Arc::new(Playback::new(recording, Instant::now()).unwrap()))
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

        /// Whoever reads what is printed knows the last image of every device at any moment, and missed
        /// no line since the last jump.
        #[test]
        fn what_was_told_since_a_jump_is_the_rings_state_there_and_every_line_after_it(
            lines in lines(),
            goes in prop::collection::vec((0..20u32, prop::option::of(0..LAST)), 1..12),
        ) {
            let mut ring = played(&lines);
            let mut now = Instant::now();
            let mut clock = Clock::new((0, LAST), PERIOD, now);
            let mut in_order: Vec<(usize, &(u64, u8, bool))> = lines.iter().enumerate().collect();
            in_order.sort_by_key(|(_, (period, ..))| *period);
            let number = |line: &String| line.rsplit(' ').next().unwrap().parse::<usize>().unwrap();

            let mut jumped_to = 0;
            let mut told = ring.due(&clock.moment(now));
            for (periods, jump) in goes {
                now += PERIOD * periods;
                if let Some(to) = jump {
                    let to_there = Is::Float(Float { value: Some(to as f64 * PERIOD.as_secs_f64()) });
                    clock.command(crate::Control::Position, to_there, now).unwrap();
                    (jumped_to, told) = (to, Vec::new());
                }
                let moment = clock.moment(now);
                told.extend(ring.due(&moment));

                prop_assert_eq!(&told[0], &format!("-- period {jumped_to}"));
                let last_image = |position: u8| {
                    let of_it = |(_, line): &&(usize, &(u64, u8, bool))| line.0 <= jumped_to && line.1 == position && line.2;
                    in_order.iter().rev().find(of_it).map(|(number, _)| *number)
                };
                let mut state: Vec<usize> = (0..3).filter_map(last_image).collect();
                state.sort_by_key(|number| in_order.iter().position(|(of, _)| of == number));
                let after = in_order.iter().filter(|(_, line)| line.0 > jumped_to && line.0 <= moment.recorded);
                let expected: Vec<usize> = state.into_iter().chain(after.map(|(number, _)| *number)).collect();
                prop_assert_eq!(told[1..].iter().map(number).collect::<Vec<_>>(), expected);
            }
        }
    }
}
