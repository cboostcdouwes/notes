//! What clients that follow targets are told, for any history of a machine and its clients. The tests
//! play both sides, the cycle and the clients, and run the pump one update at a time: there is
//! no other thread and no clock but the tests' own.

use super::*;
use crate::client::FollowedReadings;
use ethercat_port::{Capacities, CycleEnd, TargetKind};
use proptest::prelude::*;
use proptest::sample::Index;
use std::pin::{Pin, pin};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(2);

/// The machine's own targets, all numbers that start at 0 and that no exchange has brought yet.
const MACHINES: TargetId = 3;
/// Then the front end's, which reads as the machine's first.
const ABSTRACTION: TargetId = MACHINES;
/// A target nobody has.
const NOBODYS: TargetId = MACHINES + 1;

struct ReadsAsTheFirst;

impl FrontTarget for ReadsAsTheFirst {
    fn info(&self, _: &Description) -> TargetInfo {
        TargetInfo::new("Abstraction", TargetKind::Integer)
    }

    fn commands(&self, _: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        Ok(Vec::new())
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        readings[0]
    }
}

/// The cycle's end of the port, and a front end over it whose pump runs when the test says so.
struct Rig {
    /// `None` once the realtime part has ended.
    cycle: Option<CycleEnd>,
    clients: Clients,
    pump: Option<Pump>,
    updates: Updates,
}

impl Rig {
    fn new(limits: ClientLimits) -> Rig {
        let targets = (0..MACHINES).map(|target| TargetInfo::new(format!("Target{target}"), TargetKind::Integer));
        let description = Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: PERIOD,
            targets: targets.collect(),
            devices: vec![],
            functions: vec![],
            ring_mismatches: vec![],
        };
        let readings = [Reading { value: Value::Integer(0), fresh_at: None }; MACHINES as usize];
        let initial = State { period: 0, at: Instant::now(), readings: readings.into() };
        let capacities = Capacities { events: 10_000, ..Capacities::default() };
        let (port, cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, capacities);
        let own: Vec<Box<dyn FrontTarget>> = vec![Box::new(ReadsAsTheFirst)];
        let (clients, pump, updates) = prepared(port, own, limits).unwrap();
        Rig { cycle: Some(cycle), clients, pump: Some(pump), updates }
    }

    fn cycle(&mut self) -> &mut CycleEnd {
        self.cycle.as_mut().expect("the realtime part runs")
    }

    /// The cycle publishes these readings, and the pump tells what came since its last update.
    fn publish(&mut self, period: u64, readings: &[Reading]) {
        let state = self.cycle().state_mut();
        state.period = period;
        state.readings.copy_from_slice(readings);
        self.cycle().publish();
        assert!(self.pump.as_mut().unwrap().update(&mut self.updates));
    }

    fn realtime_part_ends(&mut self) {
        self.cycle = None;
        assert!(!self.pump.as_mut().unwrap().update(&mut self.updates));
        self.pump = None;
    }
}

/// What the future gives when it is asked once.
fn asked_once<F: Future + ?Sized>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

// -- what a client that follows targets is told --

/// How many readings a client may leave unread.
const UNREAD: usize = 6;

/// A value a target gets within a period.
#[derive(Debug, Clone)]
struct Change {
    target: TargetId,
    value: i64,
    /// Whether the cycle reports it as a change. It does not for a position, nor for one the
    /// port had no room for.
    reported: bool,
}

#[derive(Debug, Clone)]
struct CyclesPeriod {
    changes: Vec<Change>,
    /// Whether an exchange brings the readings, which are then as fresh as this period.
    exchanged: bool,
}

#[derive(Debug, Clone)]
enum ToFollowers {
    /// A client asks to be told of targets, each no more often than this many milliseconds.
    Follows(Vec<TargetId>, u64),
    /// A client reads all it was told; one that never does leaves it unread.
    Reads(Index),
    Leaves(Index),
    /// Periods pass before the pump looks again: more than one where it fell behind the cycle.
    Pass(Vec<CyclesPeriod>),
}

fn to_followers() -> impl Strategy<Value = ToFollowers> {
    let change = (0..MACHINES, 0..3i64, prop::bool::weighted(0.8));
    let change = change.prop_map(|(target, value, reported)| Change { target, value, reported });
    let period = (prop::collection::vec(change, 0..4), prop::bool::weighted(0.8));
    let period = period.prop_map(|(changes, exchanged)| CyclesPeriod { changes, exchanged });
    prop_oneof![
        2 => (prop::collection::vec(0..=NOBODYS, 0..5), 0..12u64)
            .prop_map(|(targets, at_most_every)| ToFollowers::Follows(targets, at_most_every)),
        3 => any::<Index>().prop_map(ToFollowers::Reads),
        1 => any::<Index>().prop_map(ToFollowers::Leaves),
        6 => prop::collection::vec(period, 1..4).prop_map(ToFollowers::Pass),
    ]
}

/// A client that follows, with what it has to be told.
struct Following {
    followed: FollowedReadings,
    targets: Vec<TargetId>,
    at_most_every: Duration,
    /// By target, what it was told last; empty until its first readings.
    last: BTreeMap<TargetId, Told>,
    unread: Vec<Told>,
    fell_behind: bool,
}

impl Following {
    fn every_change(&self) -> bool {
        self.at_most_every <= PERIOD
    }

    fn told(&mut self, told: Told) {
        self.fell_behind |= self.unread.len() == UNREAD;
        if !self.fell_behind {
            self.unread.push(told);
            self.last.insert(told.target, told);
        }
    }

    /// The first readings: every target asked for, as it was in this state.
    fn starts_from(&mut self, period: u64, readings: &[Reading]) {
        for target in self.targets.clone().into_iter().filter(|target| *target != NOBODYS) {
            self.told(Told { target, reading: reading_of(target, readings), period });
        }
    }

    /// A reading it is told if it follows the target and was told something else last.
    fn told_if_new(&mut self, now: Told) {
        let Some(last) = self.last.get(&now.target) else { return };
        let known = |told: &Told| told.reading.fresh_at.is_some();
        if last.reading.value != now.reading.value || known(last) != known(&now) {
            self.told(now);
        }
    }

    /// It has exactly these readings to read, and then no more or, where it fell behind, the end.
    fn reads(&mut self, ended: bool) -> Result<(), TestCaseError> {
        let mut read = Vec::new();
        let end = loop {
            match asked_once(pin!(self.followed.next())) {
                Poll::Ready(Some(told)) => read.push(told),
                Poll::Ready(None) => break true,
                Poll::Pending => break false,
            }
        };
        prop_assert_eq!(&read, &self.unread, "what the client read (left) is not what it is to be told (right)");
        prop_assert_eq!(end, ended || self.fell_behind, "whether its readings ended");
        prop_assert_eq!(self.followed.fell_behind(), self.fell_behind, "whether it is told it fell behind");
        self.unread.clear();
        Ok(())
    }
}

/// What a target reads, where the machine's own read this.
fn reading_of(target: TargetId, readings: &[Reading]) -> Reading {
    readings[if target == ABSTRACTION { 0 } else { usize::from(target) }]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, cases: 1000, ..ProptestConfig::default() })]

    /// Every client is told the present reading of each target it asked for, and from then on:
    /// - of every change where it asked for no time between readings, each reported change, one
    ///   by one, also those that came and went between two updates;
    /// - with a time, only how things are at an update, when that time is over;
    /// - in both cases what differs from what it was told last, once, in the order it came, and
    ///   what no change was reported of from the state;
    /// - nothing once it left too many unread, which it learns after those.
    ///
    /// No client's rate, silence or leaving changes what another is told.
    #[test]
    fn a_client_is_told_the_present_readings_and_then_once_whatever_differs_as_often_as_it_asked(
        history in prop::collection::vec(to_followers(), 1..40)
    ) {
        let mut rig = Rig::new(ClientLimits::default().unread(UNREAD));
        let mut clients: Vec<Following> = Vec::new();
        let mut asked: Vec<Following> = Vec::new();
        let mut period = 0;
        let mut readings = [Reading { value: Value::Integer(0), fresh_at: None }; MACHINES as usize];
        for happens in history {
            match happens {
                ToFollowers::Follows(targets, at_most_every) => {
                    let at_most_every = Duration::from_millis(at_most_every);
                    let followed = rig.clients.follow(&targets, at_most_every);
                    let (last, unread) = (BTreeMap::new(), Vec::new());
                    asked.push(Following { followed, targets, at_most_every, last, unread, fell_behind: false });
                }
                ToFollowers::Reads(_) | ToFollowers::Leaves(_) if clients.is_empty() => {}
                ToFollowers::Reads(client) => client.get_mut(&mut clients).reads(false)?,
                ToFollowers::Leaves(client) => drop(clients.swap_remove(client.index(clients.len()))),
                ToFollowers::Pass(periods) => {
                    let (before, readings_before) = (period, readings);
                    let mut changes = Vec::new();
                    for CyclesPeriod { changes: made, exchanged } in periods {
                        period += 1;
                        for Change { target, value, reported } in made {
                            let value = Value::Integer(value);
                            readings[usize::from(target)].value = value;
                            if reported {
                                rig.cycle().changed(target, value, period);
                                changes.push((target, value, period));
                            }
                        }
                        if exchanged {
                            readings.iter_mut().for_each(|reading| reading.fresh_at = Some(period));
                        }
                    }
                    rig.publish(period, &readings);

                    // Who wants every change starts from the state it asked in, so that it is told
                    // those that came after; before the first state there is none to start from.
                    let (after_these, with_these): (Vec<_>, Vec<_>) =
                        asked.drain(..).partition(|client| !client.every_change() || before == 0);
                    for mut client in with_these {
                        client.starts_from(before, &readings_before);
                        clients.push(client);
                    }
                    for (target, value, period) in changes {
                        // As fresh as its target is, and no fresher than the period it came in.
                        let fresh_at = readings[usize::from(target)].fresh_at.map(|fresh_at| fresh_at.min(period));
                        let change = Told { target, reading: Reading { value, fresh_at }, period };
                        let told = clients.iter_mut().filter(|client| client.every_change());
                        told.for_each(|client| client.told_if_new(change));
                    }
                    for mut client in after_these {
                        client.starts_from(period, &readings);
                        clients.push(client);
                    }
                    for client in &mut clients {
                        for (target, last) in client.last.clone() {
                            let since = PERIOD * (period - last.period) as u32;
                            if last.period < period && since >= client.at_most_every {
                                let reading = reading_of(target, &readings);
                                client.told_if_new(Told { target, reading, period });
                            }
                        }
                    }
                    let followed = clients.iter().filter(|client| !client.fell_behind).count();
                    prop_assert_eq!(rig.pump.as_ref().unwrap().followers.len(), followed, "follows the pump keeps");
                    let all: Vec<TargetId> = (0..=NOBODYS).collect();
                    let read = |target: &TargetId| (*target != NOBODYS).then(|| reading_of(*target, &readings));
                    prop_assert_eq!(rig.clients.readings(&all), (period, all.iter().map(read).collect()));
                }
            }
        }
        rig.realtime_part_ends();
        prop_assert!(asked_once(pin!(rig.clients.ended())).is_ready());
        for mut client in clients.into_iter().chain(asked) {
            client.reads(true)?;
        }
    }
}
