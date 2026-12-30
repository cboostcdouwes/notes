//! What a device crate's tests need: a cycle on a simulated ring that the test steps, and a
//! counter for allocations on the stepping thread.

#![deny(unsafe_code)]

pub mod log_lines;

use ethercat_port::{
    Command, CommandId, Event, FunctionId, Outcome, Port, Reading, State, TargetId, TargetKind,
    Value, axis_part,
};
pub use ethercat_realtime::SimDevice;
use ethercat_realtime::{
    AxisReading, Config, Cycle, MailboxServer, RealtimeConfig, SimBus, SimHandle, StartError,
    Started, WakeUp, build,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// A clock that stands still until a test tells it that time passed, to time a cycle by: what
/// the cycle does then depends on nothing the computer does meanwhile.
#[derive(Clone)]
pub struct SteppedClock {
    start: Instant,
    passed_ns: Arc<AtomicU64>,
}

impl SteppedClock {
    pub fn new() -> SteppedClock {
        SteppedClock { start: Instant::now(), passed_ns: Arc::default() }
    }

    pub fn now(&self) -> Instant {
        self.start + Duration::from_nanos(self.passed_ns.load(Ordering::Relaxed))
    }

    pub fn pass(&self, time: Duration) {
        self.passed_ns.fetch_add(time.as_nanos() as u64, Ordering::Relaxed);
    }
}

/// A cycle on a simulated ring, stepped by the test, with its port read after every step.
pub struct Rig {
    pub cycle: Cycle<SimBus>,
    /// The cycle's clock. Every step begins a period after the one before, and later after a
    /// [`stall`](Rig::stall).
    pub clock: SteppedClock,
    /// Carries out what was asked of the mailbox before every step, on the stepping thread.
    pub mailbox: MailboxServer<SimBus>,
    pub port: Port,
    pub sim: SimHandle,
    pub state: Option<State>,
    pub outcomes: HashMap<CommandId, (Outcome, u64)>,
    /// Every change event so far, in order.
    pub changes: Vec<(TargetId, Value)>,
    next_id: CommandId,
}

impl Rig {
    /// A configuration on the simulated ring the test built. Panics when it doesn't start.
    pub fn new(config: Config, ring: Vec<Box<dyn SimDevice>>) -> Rig {
        Rig::start(config, ring).expect("the machine starts")
    }

    pub fn start(config: Config, ring: Vec<Box<dyn SimDevice>>) -> Result<Rig, StartError> {
        Rig::start_with(config, ring, &RealtimeConfig::default())
    }

    pub fn start_with(
        config: Config,
        ring: Vec<Box<dyn SimDevice>>,
        realtime: &RealtimeConfig,
    ) -> Result<Rig, StartError> {
        let (bus, sim) = SimBus::with_ring(ring, config.period());
        let Started {
            mut cycle,
            port,
            mailbox,
        } = build(config, bus, realtime)?;
        let clock = SteppedClock::new();
        let timed_by = clock.clone();
        cycle.time_by(move || timed_by.now());
        Ok(Rig {
            cycle,
            clock,
            mailbox,
            port,
            sim,
            state: None,
            outcomes: HashMap::new(),
            changes: Vec::new(),
            next_id: 0,
        })
    }

    pub fn step(&mut self) {
        self.mailbox.serve_pending();
        self.clock.pass(self.port.description.period);
        self.cycle.step(WakeUp::ON_TIME);
        self.read();
    }

    /// The server is late for its next period by this time, in which the devices hear nothing.
    pub fn stall(&self, time: Duration) {
        self.clock.pass(time);
        self.sim.pass_without_a_frame(time);
    }

    pub fn steps(&mut self, count: usize) {
        for _ in 0..count {
            self.step();
        }
    }

    /// Steps until `done` holds, and panics with `what` when it doesn't within `limit` periods.
    pub fn step_until(&mut self, what: &str, limit: usize, mut done: impl FnMut(&Rig) -> bool) {
        for _ in 0..limit {
            self.step();
            if done(self) {
                return;
            }
        }
        panic!("not within {limit} periods: {what}");
    }

    pub fn read(&mut self) {
        let update = self.port.updates.wait().expect("the cycle is running");
        self.state = Some(update.state.clone());
        for event in update.events {
            match event {
                Event::Outcome {
                    id,
                    outcome,
                    period,
                    ..
                } => assert!(
                    self.outcomes.insert(id, (outcome, period)).is_none(),
                    "two outcomes for command {id}"
                ),
                Event::Changed { target, value, .. } => self.changes.push((target, value)),
                _ => {}
            }
        }
    }

    pub fn send(&mut self, name: &str, value: Value) -> CommandId {
        let target = self
            .port
            .description
            .target(name)
            .unwrap_or_else(|| panic!("no target {name}"));
        self.next_id += 1;
        self.port
            .commands
            .submit(Command {
                id: self.next_id,
                target,
                value,
            })
            .expect("queue has room");
        self.next_id
    }

    /// Sends a command and steps until its outcome is there: one period for a refusal, one
    /// more for the exchange that carries an accepted command.
    pub fn command(&mut self, name: &str, value: Value) -> Option<Outcome> {
        let id = self.send(name, value);
        for _ in 0..2 {
            self.step();
            if self.outcome(id).is_some() {
                break;
            }
        }
        self.outcome(id)
    }

    pub fn outcome(&self, id: CommandId) -> Option<Outcome> {
        self.outcomes.get(&id).map(|(outcome, _)| *outcome)
    }

    pub fn reading(&self, name: &str) -> Reading {
        let target = self.port.description.target(name).unwrap();
        self.state.as_ref().expect("stepped at least once").readings[usize::from(target)]
    }

    /// A whole number as the target named `name` takes it: as it is where the target takes
    /// whole numbers, as a value with decimals where it takes those. For a test that gives a
    /// whole amount to a target of either sort.
    pub fn number_for(&self, name: &str, number: i32) -> Value {
        let description = &self.port.description;
        let target = description.target(name).unwrap_or_else(|| panic!("no target named {name}"));
        match description.targets[usize::from(target)].kind {
            TargetKind::Decimal => Value::Decimal(Some(number.into())),
            _ => Value::Number(number),
        }
    }

    /// Everything an axis reports, put together from its state and its parts as a client reads
    /// them: for a test that looks at several of them at once. Each amount is rounded to a
    /// whole number of the axis's unit; a test of the decimals reads the part by its name. A
    /// measured part that holds none reads as 0 here, the torque and the end of the last move
    /// as `None`.
    pub fn axis(&self, name: &str) -> AxisReading {
        let Value::Axis(state) = self.reading(name).value else {
            panic!("{name} is no axis");
        };
        let part = |part: &str| self.reading(&format!("{name}.{part}")).value;
        let measured = |part_name: &str| match part(part_name) {
            Value::Decimal(amount) => amount.map(|amount| amount.round() as i32),
            other => panic!("{name}.{part_name} reads {other:?}"),
        };
        let code = match part(axis_part::FAULT_CODE) {
            Value::Number(code) => code as u32,
            other => panic!("{name}'s fault code reads {other:?}"),
        };
        let safe_torque_off = self.reading(&format!("{name}.{}", axis_part::SAFE_TORQUE_OFF));
        let safe_torque_off = safe_torque_off
            .fresh_at
            .map(|_| safe_torque_off.value == Value::Digital(true));
        AxisReading {
            state,
            position: measured(axis_part::POSITION).unwrap_or(0),
            speed: measured(axis_part::SPEED).unwrap_or(0),
            target: measured(axis_part::MOVE_END),
            torque: measured(axis_part::TORQUE),
            held: part(axis_part::HELD) == Value::Digital(true),
            fault_code: Some(code).filter(|code| *code != 0),
            safe_torque_off,
            referenced: part(axis_part::REFERENCED) == Value::Digital(true),
        }
    }

    /// The function block of this name, as an outcome names it.
    pub fn function(&self, name: &str) -> FunctionId {
        let functions = &self.port.description.functions;
        let index = functions.iter().position(|function| function.name == name);
        index.unwrap_or_else(|| panic!("no function {name}")) as FunctionId
    }

    /// Every value the change events reported for a target so far, in order.
    pub fn changes(&self, name: &str) -> Vec<Value> {
        let target = self.port.description.target(name).unwrap();
        self.changes
            .iter()
            .filter(|(changed, _)| *changed == target)
            .map(|(_, value)| *value)
            .collect()
    }

    /// How often a digital signal was reported true and false so far.
    pub fn edges(&self, name: &str) -> (usize, usize) {
        let changes = self.changes(name);
        let count = |level: bool| {
            changes
                .iter()
                .filter(|value| **value == Value::Digital(level))
                .count()
        };
        (count(true), count(false))
    }

    /// Runs one period and returns how many allocations its step made. The test binary must
    /// install [`CountingAllocator`] as its global allocator.
    pub fn step_counting_allocations(&mut self) -> u64 {
        self.mailbox.serve_pending();
        self.clock.pass(self.port.description.period);
        let allocations = count_allocations(|| self.cycle.step(WakeUp::ON_TIME));
        self.read();
        allocations
    }
}

/// Rules every axis driver keeps, for each driver's tests to run on a rig of its own drive.
pub mod axis_rules {
    use super::Rig;
    use ethercat_port::{
        AxisCommand, AxisRefusal, AxisState, CommandId, Outcome, Reason, Value, axis_part,
        bus_target,
    };
    use ethercat_realtime::{AxisReading, OUTPUTS_LET_GO_AFTER};
    use proptest::prelude::*;
    use proptest::test_runner::{Config, TestCaseError, TestRunner};
    use std::ops::RangeInclusive;
    use std::time::Duration;

    /// An axis of a driver's rig, as the rules need it. Positions and speeds are in the unit
    /// the axis is shown in.
    pub struct MovedAxis<'a> {
        pub name: &'a str,
        /// Positions a move may name: within the axis's travel.
        pub positions: RangeInclusive<i32>,
        /// Speeds a move may be made at: within the axis's limits.
        pub speeds: RangeInclusive<i32>,
        /// The speed of the set-point the simulated drive holds, while it holds one.
        pub set_point_speed: &'a dyn Fn(&Rig) -> Option<i32>,
    }

    /// How many sequences of moves [`moves_given_at_any_time_during_a_move`] tries.
    pub const SEQUENCES: u32 = 48;

    /// More periods than any move of the property takes.
    const LONGEST_MOVE: usize = 200_000;
    /// More periods than a drive takes to latch a set-point it was sent.
    const LATCHED_WITHIN: usize = 50;

    fn reading(rig: &Rig, axis: &str) -> AxisReading {
        rig.axis(axis)
    }

    /// Queues a move at a speed as a client gives it: the axis's speed setting, then the move.
    fn send_move(rig: &mut Rig, axis: &str, position: i32, speed: i32) -> CommandId {
        let setting = format!("{axis}.{}", axis_part::MOVE_SPEED);
        rig.send(&setting, Value::Decimal(Some(speed.into())));
        let to = AxisCommand::MoveTo {
            position: position.into(),
            direction: None,
        };
        rig.send(axis, Value::AxisCommand(to))
    }

    fn outcome_of(rig: &mut Rig, id: CommandId) -> Option<Outcome> {
        for _ in 0..2 {
            rig.step();
            if rig.outcome(id).is_some() {
                break;
            }
        }
        rig.outcome(id)
    }

    /// For moves to any positions at any speeds, given any number of periods apart, also while
    /// the move before is under way: every one is taken or refused as busy; one refused as
    /// busy leaves the axis on its way to where it was going; the drive gets the last one
    /// taken with its speed; and the axis ends where that one ends, without a fault.
    ///
    /// `homed` makes a rig whose axis is homed, powered and standing. Tries [`SEQUENCES`]
    /// sequences of up to four moves.
    pub fn moves_given_at_any_time_during_a_move(homed: &dyn Fn() -> Rig, axis: &MovedAxis) {
        let a_move = (0usize..80, axis.positions.clone(), axis.speeds.clone());
        let moves = prop::collection::vec(a_move, 1..=4);
        let config = Config {
            cases: SEQUENCES,
            failure_persistence: None,
            ..Config::default()
        };
        let held = TestRunner::new(config).run(&moves, |moves| {
            let mut rig = homed();
            sequence_holds(&mut rig, axis, &moves)
        });
        if let Err(broken) = held {
            panic!("{broken}");
        }
    }

    fn sequence_holds(
        rig: &mut Rig,
        axis: &MovedAxis,
        moves: &[(usize, i32, i32)],
    ) -> Result<(), TestCaseError> {
        let name = axis.name;
        let mut taken = None;
        for (later, position, speed) in moves.iter().copied() {
            rig.steps(later);
            let going_to = reading(rig, name).target;
            let id = send_move(rig, name, position, speed);
            match outcome_of(rig, id) {
                Some(Outcome::Applied) => taken = Some((position, speed)),
                Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Busy))) => {
                    prop_assert_eq!(reading(rig, name).target, going_to, "after a busy move");
                }
                other => prop_assert!(false, "a move to {position} came out as {other:?}"),
            }
        }
        let Some((end, speed)) = taken else {
            return Ok(());
        };
        let mut drive_has_it = false;
        for _ in 0..LATCHED_WITHIN {
            let ended = reading(rig, name).state != AxisState::Moving;
            drive_has_it = ended || (axis.set_point_speed)(rig) == Some(speed);
            if drive_has_it {
                break;
            }
            rig.step();
        }
        prop_assert!(drive_has_it, "the drive did not get the move to {end} at {speed}");
        let mut periods = 0;
        while reading(rig, name).state == AxisState::Moving {
            rig.step();
            periods += 1;
            prop_assert!(periods < LONGEST_MOVE, "the move to {end} never ended");
        }
        prop_assert_eq!(reading(rig, name).state, AxisState::Idle);
        prop_assert_eq!(reading(rig, name).position, end);
        Ok(())
    }

    /// A `Disable` and an `Enable` in one period end the move under way, on an axis whose
    /// machine states that a disable during a move is carried out at once: the stage goes off,
    /// comes on again, and the axis stays where it stood. The axis is on its way.
    pub fn a_disable_and_an_enable_in_one_period_end_the_move(rig: &mut Rig, axis: &str) {
        let end = reading(rig, axis).target.expect("the axis is on its way");
        rig.send(axis, Value::AxisCommand(AxisCommand::Disable));
        let enabled = rig.send(axis, Value::AxisCommand(AxisCommand::Enable));
        rig.step();
        assert_eq!(reading(rig, axis).state, AxisState::Disabled);
        rig.step_until("the stage is on again", LATCHED_WITHIN, |rig| {
            reading(rig, axis).state != AxisState::Disabled
        });
        assert_eq!(rig.outcome(enabled), Some(Outcome::Applied));
        assert_ne!(reading(rig, axis).state, AxisState::Moving);
        let stands_at = reading(rig, axis).position;
        rig.steps(LATCHED_WITHIN);
        assert_eq!((reading(rig, axis).position, reading(rig, axis).speed), (stands_at, 0));
        assert_ne!(stands_at, end);
    }

    /// How long an axis may go on without slowing down for a stop before it may be switched
    /// off in motion, with a few periods on top.
    fn a_stop_is_not_taken_after(rig: &Rig) -> usize {
        periods(rig, Duration::from_secs(1)) + 5
    }

    fn periods(rig: &Rig, time: Duration) -> usize {
        let period = rig.port.description.period;
        time.as_nanos().div_ceil(period.as_nanos()) as usize
    }

    /// The simulated drive of a moved axis, as [`a_loss_of_control_ends_a_move`] looks at it.
    pub struct DriveSeen<'a> {
        /// Its ring position, and that of a device that is another.
        pub position: u16,
        pub another: u16,
        /// Whether its power stage is on.
        pub powered: &'a dyn Fn(&Rig) -> bool,
        /// Whether the outputs of one exchange, per ring position, start a move.
        pub started_by: &'a dyn Fn(&[Vec<u8>]) -> bool,
    }

    /// Control of the machine lost in the middle of a move ends the move, whichever way it is
    /// lost: the axis brakes under power, is switched off once it stands, also where its
    /// machine refuses a disable in motion, takes no move before it is enabled anew, and is
    /// not sent the move again. That also holds where the drive went on with the move, or
    /// finished it, while it heard nothing.
    ///
    /// `moving` makes a rig whose axis is on its way.
    pub fn a_loss_of_control_ends_a_move(moving: &dyn Fn() -> Rig, axis: &str, drive: &DriveSeen) {
        const FINISHES_WITHIN: Duration = Duration::from_secs(30);
        let silent = |rig: &mut Rig, time| {
            rig.sim.set_failing(true);
            rig.steps(periods(rig, time));
            rig.sim.set_failing(false);
        };
        let off_the_ring = |rig: &mut Rig, more: usize| {
            rig.sim.set_silent(drive.position, true);
            rig.steps(periods(rig, OUTPUTS_LET_GO_AFTER) + more);
            rig.sim.set_silent(drive.position, false);
        };
        // Longer than any limit the start takes.
        let ways: [(&str, bool, &dyn Fn(&mut Rig)); 6] = [
            ("no frame comes back", false, &|rig| silent(rig, OUTPUTS_LET_GO_AFTER)),
            ("no frame comes back until the drive is done", true, &|rig| silent(rig, FINISHES_WITHIN)),
            ("the server is late", false, &|rig| rig.stall(OUTPUTS_LET_GO_AFTER)),
            ("the server is late until the drive is done", true, &|rig| rig.stall(FINISHES_WITHIN)),
            ("the drive is off the ring", false, &|rig| off_the_ring(rig, 0)),
            ("the drive is off the ring for longer than a stop gets", false, &|rig| {
                off_the_ring(rig, a_stop_is_not_taken_after(rig));
            }),
        ];
        for (way, finishes, loses) in ways {
            let mut rig = moving();
            let end = reading(&rig, axis).target.expect("the axis is on its way");
            rig.sim.record();
            loses(&mut rig);
            let mut speed = reading(&rig, axis).speed;
            assert_ne!(speed, 0, "{way}");
            rig.step_until(way, LONGEST_MOVE, |rig| {
                assert!((drive.powered)(rig) || speed == 0, "{way}: switched off at {speed}");
                speed = reading(rig, axis).speed;
                !(drive.powered)(rig)
            });
            stays_where_it_is(&mut rig, axis, drive, way);
            assert_eq!(reading(&rig, axis).position == end, finishes, "{way}");
        }

        // Without a whole exchange nobody sees the axis brake: it is switched off after the
        // time an axis gets that does not.
        let way = "another device is off the ring";
        let mut rig = moving();
        let end = reading(&rig, axis).target.expect("the axis is on its way");
        rig.sim.record();
        rig.sim.set_silent(drive.another, true);
        let limit = periods(&rig, OUTPUTS_LET_GO_AFTER) + a_stop_is_not_taken_after(&rig);
        rig.step_until(way, limit, |rig| !(drive.powered)(rig));
        rig.sim.set_silent(drive.another, false);
        stays_where_it_is(&mut rig, axis, drive, way);
        assert_ne!(reading(&rig, axis).position, end, "{way}");
    }

    /// The axis is switched off, takes no move, stands where it is for good, and was started
    /// by nothing since the rig records.
    fn stays_where_it_is(rig: &mut Rig, axis: &str, drive: &DriveSeen, way: &str) {
        rig.step_until(way, 5, |rig| rig.reading(bus_target::IN_CONTROL).value == Value::Digital(true));
        assert_eq!(reading(rig, axis).state, AxisState::Disabled, "{way}");
        let stands_at = reading(rig, axis).position;
        let to = AxisCommand::MoveTo { position: stands_at.into(), direction: None };
        let refused = Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled));
        assert_eq!(rig.command(axis, Value::AxisCommand(to)), Some(refused), "{way}");
        rig.steps(a_stop_is_not_taken_after(rig));
        assert_eq!((reading(rig, axis).position, reading(rig, axis).speed), (stands_at, 0), "{way}");
        assert!(!rig.sim.recorded().iter().any(|images| (drive.started_by)(images)), "{way}");
    }

    /// An axis whose machine refuses a disable in motion refuses it also while it brakes, and
    /// takes it once a stop did not slow it down for a second. The rig's axis is on its way,
    /// and its drive does not take a stop.
    pub fn an_axis_that_does_not_slow_down_for_a_stop_takes_a_disable(rig: &mut Rig, axis: &str) {
        let given = |rig: &mut Rig, command| rig.command(axis, Value::AxisCommand(command));
        let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
        assert_eq!(given(rig, AxisCommand::Stop), Some(Outcome::Applied));
        assert_eq!(given(rig, AxisCommand::Disable), Some(busy));
        rig.steps(a_stop_is_not_taken_after(rig));
        assert_ne!(reading(rig, axis).speed, 0, "the drive took the stop");
        assert_eq!(given(rig, AxisCommand::Disable), Some(Outcome::Applied));
    }

    /// A move given before the drive can have taken the move before it, in the same period,
    /// is refused as busy, and the move before it is made. The axis is homed, powered and
    /// standing; `first` and `then` are positions within its travel.
    pub fn a_move_given_before_the_drive_took_the_move_before_is_refused_as_busy(
        rig: &mut Rig,
        axis: &str,
        (first, then): (i32, i32),
        speed: i32,
    ) {
        let taken = send_move(rig, axis, first, speed);
        let too_early = send_move(rig, axis, then, speed);
        assert_eq!(outcome_of(rig, taken), Some(Outcome::Applied));
        let busy = Outcome::Rejected(Reason::Axis(AxisRefusal::Busy));
        assert_eq!(rig.outcome(too_early), Some(busy));
        rig.step_until("the move ends", LONGEST_MOVE, |rig| {
            reading(rig, axis).state != AxisState::Moving
        });
        assert_eq!(reading(rig, axis).position, first);
    }
}

/// Waits until a cycle that runs on its own thread, on this ring, takes commands to devices: it
/// has control of the machine from the period after the first exchange on.
pub fn wait_until_in_control(ring: &SimHandle) {
    while ring.exchanges() < 2 {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Runs `run` and returns how many allocations it made on this thread. The test binary must
/// install [`CountingAllocator`] as its global allocator.
pub fn count_allocations(run: impl FnOnce()) -> u64 {
    let before = ALLOCATIONS.with(Cell::get);
    COUNTING.with(|on| on.set(true));
    run();
    COUNTING.with(|on| on.set(false));
    ALLOCATIONS.with(Cell::get) - before
}

/// Counts the allocations of the thread that asks for it, only while it asks.
pub struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

// The one place the crate needs it: an allocator can only be written as `unsafe`.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// A simulated ring from simulated devices in ring order.
#[macro_export]
macro_rules! ring {
    ($($device:expr),* $(,)?) => {
        vec![$(Box::new($device) as Box<dyn $crate::SimDevice>),*]
    };
}
