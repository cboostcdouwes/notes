//! What holds for any machine that is recorded and played back.

use crate::clock::Control;
use crate::play::{Follower, Playback};
use crate::readings::{MACHINE, REACHED, ReadingLine, Recorded, as_json, read_line};
use crate::recording::{ReadError, Recording};
use ethercat_grpc::proto::{
    AxisState, Description, Float, FollowRequest, Reading, Target, TargetValue, Told, Value, value::Is,
};
use ethercat_grpc::version;
use flate2::{Compression, write::GzEncoder};
use proptest::prelude::*;
use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(1);
/// The period the recorder comes in.
const FIRST: u64 = 1000;
/// The least time between two readings for a follower that does not want every change.
const APART: Duration = Duration::from_millis(5);

/// What a period does to a target.
#[derive(Debug, Clone, Copy)]
enum Happens {
    Carried(i64),
    NoExchange,
    Forgotten,
}

fn happens() -> impl Strategy<Value = Happens> {
    prop_oneof![
        6 => (0..3i64).prop_map(Happens::Carried),
        3 => Just(Happens::NoExchange),
        1 => Just(Happens::Forgotten),
    ]
}

/// Per period from [`FIRST`] on, what every target of a machine reads.
fn histories(periods: usize) -> impl Strategy<Value = Vec<Vec<Reading>>> {
    (1..4usize).prop_flat_map(move |targets| {
        let period = prop::collection::vec(happens(), targets);
        prop::collection::vec(period, 1..periods).prop_map(move |history| {
            let mut now = vec![(0, None); targets];
            let reading = |(value, fresh_at)| Reading { value: Some(Value { is: Some(Is::Integer(value)) }), fresh_at };
            let periods = (FIRST..).zip(history).map(|(period, happens)| {
                for (now, happens) in now.iter_mut().zip(happens) {
                    match happens {
                        Happens::Carried(value) => *now = (value, Some(period)),
                        Happens::NoExchange => {}
                        Happens::Forgotten => *now = (0, None),
                    }
                }
                now.iter().copied().map(reading).collect()
            });
            periods.collect()
        })
    })
}

fn name(target: usize) -> String {
    format!("Target{target}")
}

/// Whether `Follow` tells the one reading after the other, as `machine.proto` has it.
fn differ(one: &Reading, other: &Reading) -> bool {
    one.value != other.value || one.fresh_at.is_some() != other.fresh_at.is_some()
}

/// The lines the recorder writes of a machine it reads every so many periods, where what it follows is
/// told `late` periods after it happened. The history begins in the period `first`.
pub(crate) fn lines(first: u64, history: &[Vec<Reading>], read_every: usize, late: usize) -> Vec<String> {
    let targets = 0..history[0].len();
    let described = targets.clone().map(|target| Target { name: name(target), ..Target::default() });
    let machine = Description {
        machine: "machine".to_owned(),
        interface_version: version::current().to_owned(),
        period_us: PERIOD.as_micros() as u64,
        targets: described.collect(),
        ..Description::default()
    };
    let mut lines = vec![format!("0 - {MACHINE} {}", as_json(&machine))];
    let mut recorded = Recorded::default();
    let line = |target, reading, period| format!("{period} - {}", ReadingLine { name: &name(target), reading, period });
    for at in 0..history.len() + late {
        if let Some(of) = at.checked_sub(late) {
            let (now, period) = (&history[of], first + of as u64);
            for target in targets.clone() {
                if of == 0 || differ(&now[target], &history[of - 1][target]) {
                    recorded.followed(target as u16, &now[target], period);
                    lines.push(line(target, &now[target], period));
                }
            }
        }
        if let Some(now) = history.get(at).filter(|_| at % read_every == 0) {
            let period = first + at as u64;
            for target in targets.clone() {
                if recorded.is_news(target as u16, &now[target], period) {
                    lines.push(line(target, &now[target], period));
                }
            }
            lines.push(format!("{period} - {REACHED}"));
        }
    }
    lines
}

pub(crate) fn file(lines: &[String]) -> Vec<u8> {
    let mut file = GzEncoder::new(Vec::new(), Compression::default());
    lines.iter().for_each(|line| writeln!(file, "{line}").unwrap());
    file.finish().unwrap()
}

fn any_value() -> impl Strategy<Value = Option<Is>> {
    let states = (AxisState::Unspecified as i32..).map_while(|state| AxisState::try_from(state).ok());
    let is = prop_oneof![
        any::<bool>().prop_map(Is::Boolean),
        any::<i64>().prop_map(Is::Integer),
        prop::option::of(prop::num::f64::ANY.prop_filter("one NaN is as good as another", |float| !float.is_nan()))
            .prop_map(|value| Is::Float(Float { value })),
        prop::sample::select(states.collect::<Vec<_>>()).prop_map(|state| Is::Axis(state.into())),
    ];
    prop::option::of(is)
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever a target is named and reads, its line tells exactly that.
    #[test]
    fn a_reading_comes_back_from_its_line_as_it_was(
        name in "[^\\n]{1,20}| = | = 1 never-carried",
        value in any_value(),
        period in 0..1000u64,
        fresh_at in prop::option::of(0..1000u64),
    ) {
        let fresh_at = fresh_at.map(|fresh_at| fresh_at.min(period));
        let reading = Reading { value: value.map(|is| Value { is: Some(is) }), fresh_at };
        let line = ReadingLine { name: &name, reading: &reading, period }.to_string();
        let (_, line) = line.split_once(' ').unwrap();
        prop_assert_eq!(read_line(line, period), Some((name.as_str(), reading)));
    }

    /// The value in every period, and how old it is in every period all targets were read in. A value
    /// that was stale by the next of those is not shown as fresher before it.
    #[test]
    fn a_recording_tells_what_every_target_read(
        history in histories(80),
        read_every in 1..10usize,
        late in 0..4usize,
    ) {
        let recording = Recording::read(file(&lines(FIRST, &history, read_every, late)).as_slice()).unwrap();
        prop_assert_eq!(recording.start, FIRST);
        for (at, readings) in history.iter().enumerate().take((recording.end - FIRST) as usize + 1) {
            for (target, read) in readings.iter().enumerate() {
                let recorded = recording.reading(target, FIRST + at as u64);
                prop_assert!(!differ(&recorded, read), "{target} in {at}: {recorded:?}, not {read:?}");
                if late == 0 && at % read_every == 0 {
                    prop_assert_eq!(recorded.fresh_at, read.fresh_at, "{} in {}", target, at);
                }
                let next_read = history.get(at.next_multiple_of(read_every));
                if late == 0 && next_read.is_some_and(|next| next[target].fresh_at == read.fresh_at) {
                    prop_assert!(recorded.fresh_at <= read.fresh_at, "{target} in {at} is shown as fresher");
                }
            }
        }
    }

    /// Of a file that ends anywhere, what was written before is there.
    #[test]
    fn a_file_that_is_cut_off_reads_up_to_there(
        history in histories(40),
        cut in any::<prop::sample::Index>(),
    ) {
        let whole = file(&lines(FIRST, &history, 5, 0));
        match Recording::read(&whole[..cut.index(whole.len())]) {
            // What was told of the last period may be cut off itself.
            Ok(recording) => for period in recording.start..recording.end {
                for (target, read) in history[(period - FIRST) as usize].iter().enumerate() {
                    prop_assert!(!differ(&recording.reading(target, period), read));
                }
            },
            Err(error) => prop_assert!(
                matches!(error, ReadError::NoDescription | ReadError::NothingWhole),
                "{error}"
            ),
        }
    }

    /// Whatever is done to the replay, a client reads and is told what the machine's clients were at
    /// that moment: the values, how old they are, and for one that follows every change, each of them.
    #[test]
    fn what_is_played_is_what_was_recorded(
        history in histories(120),
        done in prop::collection::vec((done(), 3..25u64), 1..20),
    ) {
        let recording = Recording::read(file(&lines(FIRST, &history, 1, 0)).as_slice()).unwrap();
        let mut now = Instant::now();
        let playback = Arc::new(Playback::new(recording, now).unwrap());
        let targets: Vec<String> = playback.description.targets.iter().map(|target| target.name.clone()).collect();
        let follower = |at_most_every_ms| {
            let asked = FollowRequest { targets: targets.clone(), at_most_every_ms };
            Follower::new(playback.clone(), &asked).unwrap()
        };
        let mut followers = [0, APART.as_millis() as u32].map(|apart| (follower(apart), HashMap::new()));

        let last = history.len() as u64 - 1;
        let (mut at, mut playing, mut speed) = (0, true, 1.0);
        let mut period = 0;
        for (place, (done, half_wait)) in done.into_iter().enumerate() {
            let before = at;
            let mut jumped = place == 0;
            let (target, value) = done.command(last);
            match done {
                Done::Plays(plays) => {
                    if plays && at == last {
                        (at, jumped) = (0, true);
                    }
                    playing = plays;
                }
                Done::Jumps(to) => (at, jumped) = (to.index(last as usize + 1) as u64, true),
                Done::Speed(to) => speed = to,
                Done::Refused(_) => {}
            }
            let command = TargetValue { target, value: Some(Value { is: Some(value) }) };
            let outcome = playback.command(&[command], now).unwrap();
            prop_assert_eq!(outcome.rejection.is_some(), matches!(done, Done::Refused(_)));
            prop_assert!(outcome.period.unwrap() >= period + u64::from(outcome.rejection.is_none()));

            // An even number of periods: also at half the speed the playback is at a whole one.
            now += PERIOD * 2 * half_wait as u32;
            if playing {
                at = last.min(at + ((2 * half_wait) as f64 * speed) as u64);
                playing = at < last;
            }

            let read = playback.read(&targets, now).unwrap();
            period = read[0].period;
            prop_assert!(period >= outcome.period.unwrap());
            let position = read.iter().find(|told| told.target == Control::Position.name()).unwrap();
            let Some(Is::Float(Float { value: Some(position) })) = is(position) else { panic!("no position") };
            prop_assert_eq!((position / PERIOD.as_secs_f64()).round() as u64, at);
            for (control, value) in [(Control::Playing, Is::Boolean(playing)), (Control::Speed, float(speed))] {
                let told = read.iter().find(|told| told.target == control.name()).unwrap();
                prop_assert_eq!(is(told), Some(value));
            }
            let age = |period: u64, reading: &Reading| reading.fresh_at.map(|fresh_at| period - fresh_at);
            for (told, recorded) in read.iter().zip(&history[at as usize]) {
                let shown = told.reading.unwrap();
                prop_assert_eq!(shown.value, recorded.value);
                prop_assert_eq!(age(told.period, &shown), age(FIRST + at, recorded));
            }

            for (which, (follower, kept)) in followers.iter_mut().enumerate() {
                let told = follower.due(now);
                for told in &told {
                    let older = kept.insert(told.target.clone(), told.clone());
                    prop_assert!(older.is_none_or(|older: Told| older.period <= told.period));
                }
                for told in &read {
                    let kept = kept[&told.target].reading.unwrap();
                    prop_assert!(!differ(&kept, &told.reading.unwrap()), "{} of {which}", told.target);
                }
                if which == 0 {
                    for target in 0..history[0].len() {
                        let value = |at: u64| history[at as usize][target];
                        let expected: Vec<_> = match jumped {
                            true => vec![value(at).value],
                            false => {
                                let changes = (before + 1..=at).filter(|at| differ(&value(*at), &value(at - 1)));
                                changes.map(|at| value(at).value).collect()
                            }
                        };
                        let told = told.iter().filter(|told| told.target == name(target));
                        let told: Vec<_> = told.map(|told| told.reading.unwrap().value).collect();
                        prop_assert_eq!(told, expected);
                    }
                }
            }
        }
    }
}

fn is(told: &Told) -> Option<Is> {
    told.reading?.value?.is
}

fn float(value: f64) -> Is {
    Is::Float(Float { value: Some(value) })
}

/// What a client does to the replay.
#[derive(Debug, Clone, Copy)]
enum Done {
    Plays(bool),
    Jumps(prop::sample::Index),
    Speed(f64),
    /// One of the commands that change nothing.
    Refused(prop::sample::Index),
}

fn done() -> impl Strategy<Value = Done> {
    prop_oneof![
        any::<bool>().prop_map(Done::Plays),
        any::<prop::sample::Index>().prop_map(Done::Jumps),
        prop::sample::select(vec![0.5, 1.0, 2.0, 4.0]).prop_map(Done::Speed),
        any::<prop::sample::Index>().prop_map(Done::Refused),
    ]
}

impl Done {
    /// The command for it, on a recording with this last period after its first.
    fn command(self, last: u64) -> (String, Is) {
        let seconds = |periods: u64| periods as f64 * PERIOD.as_secs_f64();
        match self {
            Done::Plays(plays) => (Control::Playing.name().to_owned(), Is::Boolean(plays)),
            Done::Jumps(to) => {
                (Control::Position.name().to_owned(), float(seconds(to.index(last as usize + 1) as u64)))
            }
            Done::Speed(speed) => (Control::Speed.name().to_owned(), float(speed)),
            Done::Refused(which) => {
                let (target, value) = *which.get(&[
                    (Control::Playing.name(), Is::Integer(1)),
                    (Control::Position.name(), Is::Boolean(true)),
                    (Control::Position.name(), float(seconds(last + 1))),
                    (Control::Position.name(), float(-seconds(1))),
                    (Control::Position.name(), float(f64::NAN)),
                    (Control::Speed.name(), float(0.0)),
                    (Control::Speed.name(), float(f64::INFINITY)),
                    ("Target0", Is::Integer(1)),
                ]);
                (target.to_owned(), value)
            }
        }
    }
}
