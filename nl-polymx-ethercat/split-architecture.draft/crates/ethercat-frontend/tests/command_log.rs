//! The line in the log for the commands of each call, on a machine whose cycle the test plays.

mod common;

use common::in_time;
use ethercat_frontend::{ClientLimits, Clients, start};
use ethercat_port::{
    AxisCommand, AxisRefusal, Capacities, CycleEnd, Description, FunctionInfo, Origin, Outcome, Reading, Reason, State,
    TargetId, TargetInfo, TargetKind, Value,
};
use ethercat_testkit::log_lines::{LogLine, ReadLog};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{Instrument, Level};

const ON: Value = Value::Boolean(true);

const VALVE: TargetId = 0;
const AXIS: TargetId = 1;
const HEARTBEAT: TargetId = 2;
/// An abstraction made of axes, and a part of it.
const LIFT: TargetId = 3;
const LIFT_SPEED: TargetId = 4;
/// The names of the targets above, in their order.
const NAMES: [&str; 5] = ["Valve", "Axis", "Heartbeat", "Lift", "Lift.move_speed"];
const NOBODYS: TargetId = NAMES.len() as TargetId;

const VALVE_AT: u16 = 1;
const AXIS_AT: u16 = 2;
const BLOCKS: [&str; 2] = ["Interlock", "Guard"];
/// The most commands the machine's queue holds.
const ROOM: usize = 4;

struct Played {
    clients: Clients,
    cycle: CycleEnd,
    period: u64,
}

impl Played {
    fn new() -> Played {
        let target = |id: TargetId, kind, device: Option<u16>, part_of| TargetInfo {
            writable: true,
            origin: if device.is_some() { Origin::Wired } else { Origin::Virtual },
            device,
            part_of,
            ..TargetInfo::new(NAMES[usize::from(id)], kind)
        };
        let targets = vec![
            target(VALVE, TargetKind::Boolean, Some(VALVE_AT), None),
            target(AXIS, TargetKind::Axis, Some(AXIS_AT), None),
            target(HEARTBEAT, TargetKind::Boolean, None, None),
            target(LIFT, TargetKind::Axis, None, None),
            target(LIFT_SPEED, TargetKind::Float, None, Some(LIFT)),
        ];
        let readings = vec![Reading { value: Value::Boolean(false), fresh_at: None }; targets.len()];
        let description = Description {
            machine: "played".into(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::from_millis(1),
            targets,
            devices: vec![],
            functions: BLOCKS.map(|name| FunctionInfo { name: name.to_owned() }).into(),
            ring_mismatches: vec![],
        };
        let initial = State { period: 0, at: Instant::now(), readings: readings.into() };
        let capacities = Capacities { commands: ROOM, ..Capacities::default() };
        let (port, cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, capacities);
        let limits = ClientLimits::default().queue_wait(Duration::ZERO);
        Played { clients: start(port, Vec::new(), limits).unwrap(), cycle, period: 0 }
    }

    /// One period, in which every queued command is read and comes to this.
    fn step(&mut self, outcomes: &[Outcome]) {
        self.period += 1;
        assert_eq!(self.cycle.read_commands(), outcomes.len());
        for outcome in outcomes {
            let queued = self.cycle.pop_command().expect("a queued command");
            self.cycle.outcome(queued.command.id, *outcome, self.period);
        }
        self.cycle.state_mut().period = self.period;
        self.cycle.publish();
    }

    /// A call that sends these commands through a handle of its own, and is answered once each
    /// has come to the outcome at its place.
    async fn call(&mut self, commands: &[(TargetId, Value)], outcomes: &[Outcome]) {
        let queued = in_time(self.clients.clone().send(commands)).await.unwrap();
        self.step(outcomes);
        in_time(queued.answer()).await.expect("the realtime part runs");
    }
}

fn name(target: TargetId) -> &'static str {
    NAMES[usize::from(target)]
}

fn speed(speed: f64) -> Value {
    Value::AxisCommand(AxisCommand::Speed { speed })
}

fn only(lines: Vec<LogLine>) -> LogLine {
    match &lines[..] {
        [line] => line.clone(),
        _ => panic!("not one line: {lines:?}"),
    }
}

/// The one line a call leaves in a log of its own.
async fn line_of(commands: &[(TargetId, Value)], outcomes: &[Outcome]) -> LogLine {
    let log = ReadLog::start();
    Played::new().call(commands, outcomes).await;
    only(log.lines())
}

#[tokio::test]
async fn a_call_is_one_line_that_tells_which_targets_were_sent_which_values() {
    let enable = Value::AxisCommand(AxisCommand::Enable);
    let line = line_of(&[(VALVE, ON), (AXIS, enable), (LIFT, enable)], &[Outcome::Applied; 3]).await;
    assert_eq!(line.field("target"), Some("Valve; Axis; Lift"));
    assert_eq!(line.field("value"), Some("Boolean(true); AxisCommand(Enable); AxisCommand(Enable)"));
    assert_eq!(line.field("position"), Some("1; 2; -"));
    assert_eq!(line.field("period"), Some("1"));
}

#[tokio::test]
async fn a_line_is_written_in_the_span_its_commands_were_sent_in_wherever_the_answer_is_awaited() {
    let log = ReadLog::start();
    let mut machine = Played::new();
    let [one, other] = ["one", "other"].map(|caller| tracing::error_span!("call", caller));
    let queued = in_time(machine.clients.send(&[(VALVE, ON)]).instrument(one.clone())).await.unwrap();
    machine.step(&[Outcome::Applied]);
    in_time(queued.answer().instrument(other)).await.unwrap();
    in_time(machine.clients.send(&[(NOBODYS, ON)]).instrument(one)).await.unwrap_err();
    let callers: Vec<_> = log.lines().iter().map(|line| line.field("caller").map(str::to_owned)).collect();
    assert_eq!(callers, [Some("one".to_owned()), Some("one".to_owned())]);
}

#[tokio::test]
async fn a_number_is_told_with_its_kind_an_integer_with_all_its_digits_and_a_float_with_its_decimals() {
    for (sent, told) in [
        (Value::Integer(i64::MAX), format!("Integer({})", i64::MAX)),
        (Value::Integer(i64::MIN), format!("Integer({})", i64::MIN)),
        (Value::Float(Some(7.5)), "Float(7.5)".to_owned()),
        (Value::Float(Some(40.0)), "Float(40.0)".to_owned()),
    ] {
        let line = line_of(&[(LIFT_SPEED, sent)], &[Outcome::Applied]).await;
        assert_eq!(line.field("value"), Some(told.as_str()));
    }
}

#[tokio::test]
async fn a_command_to_a_device_or_an_axis_is_information_and_one_of_a_steady_stream_is_for_debugging() {
    let move_to = Value::AxisCommand(AxisCommand::MoveTo { position: 1.0, direction: None });
    for (target, value, level) in [
        (VALVE, ON, Level::INFO),
        (AXIS, move_to, Level::INFO),
        (LIFT, move_to, Level::INFO),
        (LIFT_SPEED, Value::Float(Some(5.0)), Level::INFO),
        (AXIS, speed(1.0), Level::DEBUG),
        (AXIS, Value::AxisCommand(AxisCommand::Torque { torque: 1.0 }), Level::DEBUG),
        (HEARTBEAT, ON, Level::DEBUG),
    ] {
        let line = line_of(&[(target, value)], &[Outcome::Applied]).await;
        assert_eq!(line.level, level, "{}: {value:?}", name(target));
    }
    // One command that is in no stream is enough.
    let both = line_of(&[(HEARTBEAT, ON), (VALVE, ON)], &[Outcome::Applied; 2]).await;
    assert_eq!(both.level, Level::INFO);
}

#[tokio::test]
async fn a_rejected_command_is_a_warning_with_its_reason_and_the_function_block_that_rejected_it() {
    let by_block = |function| Reason::Refused { function, why: "not now" };
    for (reason, block) in
        [(Reason::Axis(AxisRefusal::Busy), None), (by_block(0), Some(BLOCKS[0])), (by_block(1), Some(BLOCKS[1]))]
    {
        // Commands of a steady stream, which are for debugging when they are applied.
        let outcomes = [Outcome::Applied, Outcome::Rejected(reason)];
        let line = line_of(&[(HEARTBEAT, ON), (AXIS, speed(1.0))], &outcomes).await;
        assert_eq!(line.level, Level::WARN);
        assert_eq!(line.field("rejected_target"), Some(name(AXIS)));
        assert_eq!(line.field("reason"), Some(format!("{reason:?}").as_str()));
        assert_eq!(line.field("function_block"), block);
    }
}

/// Of a call that was not queued its one line is a warning with this reason.
#[track_caller]
fn assert_not_queued(log: ReadLog, reason: &str) -> LogLine {
    let line = only(log.lines());
    assert_eq!((line.level, line.field("period")), (Level::WARN, None));
    assert!(line.field("reason").expect("a reason").contains(reason), "{line:?}");
    line
}

#[tokio::test]
async fn commands_that_are_not_queued_are_one_warning_with_the_reason() {
    let machine = Played::new();
    let log = ReadLog::start();
    in_time(machine.clients.send(&[(VALVE, ON), (NOBODYS, ON)])).await.unwrap_err();
    let line = assert_not_queued(log, "UnknownTarget");
    // A target nobody has is told by its place.
    assert_eq!(line.field("rejected_target"), Some(NOBODYS.to_string().as_str()));

    let log = ReadLog::start();
    in_time(machine.clients.send(&[(VALVE, ON); ROOM + 1])).await.unwrap_err();
    assert_not_queued(log, "QueueFull");

    let Played { clients, cycle, .. } = machine;
    drop(cycle);
    in_time(clients.ended()).await;
    let log = ReadLog::start();
    in_time(clients.send(&[(VALVE, ON)])).await.unwrap_err();
    assert_not_queued(log, "Ended");
}

#[tokio::test]
async fn a_call_whose_outcome_is_not_known_when_the_realtime_part_ends_is_a_warning() {
    let log = ReadLog::start();
    let Played { clients, cycle, .. } = Played::new();
    let queued = in_time(clients.send(&[(VALVE, ON)])).await.unwrap();
    drop(cycle);
    assert_eq!(in_time(queued.answer()).await, None);
    assert_not_queued(log, "ended");
}

#[tokio::test]
async fn a_call_whose_caller_left_before_the_answer_is_logged_and_stays_queued() {
    let log = ReadLog::start();
    let mut machine = Played::new();
    drop(in_time(machine.clients.send(&[(VALVE, ON)])).await.unwrap());
    assert_eq!(machine.cycle.read_commands(), 1);
    let line = only(log.lines());
    assert_eq!(line.field("target"), Some(name(VALVE)));
    assert_eq!((line.level, line.field("period")), (Level::INFO, None));
}

#[tokio::test]
async fn a_rejected_command_that_is_repeated_does_not_fill_the_log_and_hides_no_applied_one() {
    const REPEATED: usize = 500;
    let log = ReadLog::start();
    let mut machine = Played::new();
    // A heartbeat is sent over and over also where it is rejected.
    for target in [HEARTBEAT, VALVE] {
        for _ in 0..REPEATED {
            machine.call(&[(target, ON)], &[Outcome::Rejected(Reason::ReadOnly)]).await;
        }
        let rejected = log.lines_of(name(target));
        assert!(rejected.len() < REPEATED / 10, "{}: {} lines", name(target), rejected.len());
        assert_eq!(rejected.first().and_then(|line| line.field("next_held_back")), None);
        assert_eq!(rejected.last().and_then(|line| line.field("next_held_back")), Some("true"));
    }
    machine.call(&[(VALVE, ON)], &[Outcome::Applied]).await;
    assert_eq!(log.lines().last().map(|line| line.level), Some(Level::INFO));
}
