//! What a cycle tells of its own times: how late a period started, how long its exchange and its
//! functions took, how long the whole period worked, and the periods it missed.

mod common;

use common::{CLAMP, Rig, clamp, clamp_ring, devices};
use ethercat_port::Value;
use ethercat_port::bus_target::{
    CYCLE_LONGEST, CYCLE_TIME, EXCHANGE_LONGEST, EXCHANGE_TIME, FUNCTIONS_LONGEST, FUNCTIONS_TIME, OVERRUNS,
    WAKE_LATE_LONGEST, WAKE_LATE_TIME,
};
use ethercat_realtime::{Identity, RealtimeConfig, SimBus, SimDevice, Started, WakeUp, build};
use ethercat_testkit::SteppedClock;
use proptest::prelude::*;
use rstest::rstest;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Work of the cycle that takes as long as the test says, by the clock the cycle is timed by.
#[derive(Clone)]
struct Work {
    clock: SteppedClock,
    micros: Arc<AtomicU64>,
}

impl Work {
    fn timed_by(clock: &SteppedClock) -> Work {
        Work { clock: clock.clone(), micros: Arc::default() }
    }

    fn takes(&self, micros: u64) {
        self.micros.store(micros, Ordering::Relaxed);
    }

    fn is_done(&self) {
        self.clock.pass(Duration::from_micros(self.micros.load(Ordering::Relaxed)));
    }
}

/// A device whose exchange is this work.
struct Exchanging(Box<dyn SimDevice>, Work);

impl SimDevice for Exchanging {
    fn identity(&self) -> Identity {
        self.0.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.0.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.0.sdo_read(index, sub)
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        self.1.is_done();
        self.0.exchange(outputs, inputs, period);
    }
}

/// So long that a history of periods lasts longer than a second.
const PERIOD: Duration = Duration::from_millis(10);
const PERIODS_OF_A_SECOND: usize = 100;

/// Each time of a period, with the longest of it.
const TIMES: [[&str; 2]; 4] = [
    [WAKE_LATE_TIME, WAKE_LATE_LONGEST],
    [EXCHANGE_TIME, EXCHANGE_LONGEST],
    [FUNCTIONS_TIME, FUNCTIONS_LONGEST],
    [CYCLE_TIME, CYCLE_LONGEST],
];

/// Microseconds that are mostly none, so that a long one is the longest for a while.
fn micros() -> impl Strategy<Value = u64> {
    prop_oneof![3 => Just(0), 1 => 0..3000u64]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Per period how late it starts, and how long its exchange and its functions take.
    #[test]
    fn each_time_is_told_for_its_period_and_the_longest_of_the_last_second_beside_it(
        history in prop::collection::vec([micros(), micros(), micros()], 1..3 * PERIODS_OF_A_SECOND)
    ) {
        let clock = SteppedClock::new();
        let [exchange, functions] = [Work::timed_by(&clock), Work::timed_by(&clock)];
        let mut ring = clamp_ring();
        let coupler = ring.remove(0);
        ring.insert(0, Box::new(Exchanging(coupler, exchange.clone())));
        let mut config = devices(&CLAMP.replace("period_us = 1000", "period_us = 10000"));
        assert_eq!(config.period(), PERIOD);
        let done = functions.clone();
        config.on_cycle("Work", move |_| done.is_done());
        let mut rig = Rig::start(config, ring, &RealtimeConfig::default()).unwrap();
        let timed_by = clock.clone();
        rig.cycle.time_by(move || timed_by.now());

        // Per period what it tells of each of the times.
        let mut told: Vec<[u64; 4]> = Vec::new();
        let mut worked_before = 0;
        for [late, exchanging, working] in history {
            clock.pass(PERIOD);
            exchange.takes(exchanging);
            functions.takes(working);
            rig.cycle.step(WakeUp { late: Duration::from_micros(late), missed: 0 });
            rig.read();
            // How long a period worked is known at its end, so the next one tells it.
            told.push([late, exchanging, working, worked_before]);
            worked_before = exchanging + working;

            let last_second = &told[told.len().saturating_sub(PERIODS_OF_A_SECOND)..];
            for (which, names) in TIMES.into_iter().enumerate() {
                let longest = last_second.iter().map(|times| times[which]).max().unwrap();
                let expected = [told[told.len() - 1][which], longest].map(|time| Value::Float(Some(time as f64)));
                prop_assert_eq!(names.map(|name| rig.reading(name).value), expected, "{:?}, {}", names, told.len());
            }
        }
        for name in TIMES.as_flattened() {
            let target = rig.port.description.target(name).unwrap();
            prop_assert_eq!(rig.port.description.targets[usize::from(target)].unit.as_deref(), Some("us"));
            prop_assert_eq!(rig.changes(name), [], "a new time is no event: {}", name);
        }
    }
}

#[rstest]
#[case::counted(&[3, 0, 2], 5)]
#[case::up_to_the_largest_integer(&[i64::MAX as u64, 1], i64::MAX)]
#[case::more_at_once_than_an_integer_holds(&[u64::MAX], i64::MAX)]
fn the_periods_that_were_missed_are_counted(#[case] missed: &[u64], #[case] told: i64) {
    let mut rig = Rig::new(clamp());
    for missed in missed {
        rig.cycle.step(WakeUp { missed: *missed, ..WakeUp::ON_TIME });
        rig.read();
    }
    assert_eq!(rig.reading(OVERRUNS).value, Value::Integer(told));
}

#[test]
fn a_cycle_that_is_not_told_the_time_takes_its_times_from_the_computers_clock() {
    const SLOW: Duration = Duration::from_millis(2);
    let mut config = clamp();
    let mut first = true;
    config.on_cycle("Slow", move |_| {
        if std::mem::take(&mut first) {
            std::thread::sleep(SLOW);
        }
    });
    let (bus, _sim) = SimBus::with_ring(clamp_ring(), config.period());
    let started = build(config, bus, &RealtimeConfig::default()).unwrap();
    let Started { mut cycle, mut port, .. } = started;
    let mut after_a_period = |name: &str| {
        cycle.step(WakeUp::ON_TIME);
        let time = port.description.target(name).unwrap();
        match port.updates.wait().unwrap().state.readings[usize::from(time)].value {
            Value::Float(Some(time)) => time,
            other => panic!("{name} reads {other:?}"),
        }
    };
    let slow = SLOW.as_micros() as f64;
    assert!(after_a_period(FUNCTIONS_TIME) >= slow);
    assert!(after_a_period(CYCLE_TIME) >= slow);
}
