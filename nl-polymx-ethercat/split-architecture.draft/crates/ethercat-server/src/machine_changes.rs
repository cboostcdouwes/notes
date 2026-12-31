//! A line in the log when a condition is raised or clears, an axis or another part of a device,
//! such as a safety function block, goes to another state, an output of a device is switched,
//! whoever caused it, or a function block or the cycle states something else than before; at `debug`
//! also when an input changes. A line about a device stands in that device's span, by which
//! `RUST_LOG` chooses. They are written beside the cycle, by a task that follows the machine as any client does: the cycle
//! thread itself logs nothing.

use crate::falling_behind::LOOKED_AT_EVERY;
use ethercat_frontend::{Clients, LogAllowance, Told, fault_code};
use ethercat_port::{Origin, Reading, TargetId, TargetInfo, TargetKind, Value, axis_condition, axis_part};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// What a change of a target is to the log.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LoggedAs {
    Condition,
    AxisState,
    /// The state of something else than an axis, which a device tells by a code: what the safety
    /// logic says of one of its function blocks.
    State,
    Output,
    /// A level a device tells. Many change in normal work, so these are for whoever asks for them.
    Input,
    /// A level clients only read and no device has, such as whether a fallback block hears its
    /// clients.
    StatedLevel,
}

impl LoggedAs {
    /// `None` for a target whose changes are not logged: a reading, or a signal clients write
    /// that no device has.
    fn of(target: &TargetInfo) -> Option<LoggedAs> {
        match target.kind {
            _ if is_condition(target) => Some(LoggedAs::Condition),
            TargetKind::Axis => Some(LoggedAs::AxisState),
            TargetKind::Integer if is_state(target) => Some(LoggedAs::State),
            TargetKind::Boolean if target.writable && target.origin == Origin::Wired => Some(LoggedAs::Output),
            TargetKind::Boolean if target.origin == Origin::Wired => Some(LoggedAs::Input),
            TargetKind::Boolean if !target.writable && target.origin == Origin::Virtual => Some(LoggedAs::StatedLevel),
            _ => None,
        }
    }
}

/// Whether it is a condition: something that goes on about a device or one of its targets, such
/// as a fault, which a driver or a function block states as a level that is on while it lasts.
fn is_condition(target: &TargetInfo) -> bool {
    let read_level = target.kind == TargetKind::Boolean && !target.writable;
    read_level && target.origin == Origin::Virtual && target.device.is_some()
}

/// Whether it is an integer of a device whose codes have names and that no other line tells: an
/// axis's fault code is told with its fault.
fn is_state(target: &TargetInfo) -> bool {
    let of_a_fault = target.name.ends_with(axis_part::FAULT_CODE);
    target.origin == Origin::Wired && !target.codes.is_empty() && !of_a_fault
}

struct Followed {
    logged_as: LoggedAs,
    /// As it was read last, and in which period. `None` before the first reading.
    last: Option<(Value, u64)>,
    lines: LogAllowance,
}

/// The targets whose changes are logged, as they were read last.
struct MachineChanges {
    clients: Clients,
    followed: BTreeMap<TargetId, Followed>,
}

impl MachineChanges {
    fn new(clients: Clients) -> MachineChanges {
        let targets = (0..).zip(&clients.description().targets);
        let followed = targets.filter_map(|(id, target)| {
            let logged_as = LoggedAs::of(target)?;
            Some((id, Followed { logged_as, last: None, lines: LogAllowance::default() }))
        });
        MachineChanges { followed: followed.collect(), clients }
    }

    /// Takes a reading of a followed target, and writes its line where it is a change. What an
    /// axis or an output reads first is what it starts with, which is no change; a condition
    /// that is raised then is one.
    fn read(&mut self, target: TargetId, reading: Reading, period: u64, now: Instant) {
        let Some(followed) = self.followed.get_mut(&target) else { return };
        // Not known yet.
        if reading.fresh_at.is_none() {
            return;
        }
        let changed = match followed.last.replace((reading.value, period)) {
            Some((before, _)) => reading.value != before,
            None => followed.logged_as == LoggedAs::Condition && reading.value == Value::Boolean(true),
        };
        if changed {
            self.write(target, now);
        }
    }

    /// Writes how each target is now whose last changes were held back, once it may.
    fn write_held_back(&mut self, now: Instant) {
        let owing = self.followed.iter().filter(|(_, followed)| followed.lines.owes_a_line(now));
        let owing: Vec<TargetId> = owing.map(|(target, _)| *target).collect();
        for target in owing {
            self.write(target, now);
        }
    }

    /// Writes the line of how the target was read last, or holds it back.
    fn write(&mut self, target: TargetId, now: Instant) {
        let Some(followed) = self.followed.get_mut(&target) else { return };
        let Some((value, period)) = followed.last else { return };
        let Some(held_back) = followed.lines.line(now) else { return };
        let held_back = (held_back > 0).then_some(held_back);
        let of = &self.clients.description().targets[usize::from(target)];
        let _device = of.device.map(|position| {
            let device = self.clients.description().devices.get(usize::from(position));
            tracing::error_span!("device", position, model = device.map(|device| device.name.as_str())).entered()
        });
        let target = of.name.as_str();
        // Only a state's code has one.
        let code = value.integer().ok().and_then(|code| u32::try_from(code).ok());
        let meaning = code.and_then(|code| of.meaning_of(code));
        let change = match (followed.logged_as, value) {
            (LoggedAs::Condition, Value::Boolean(true)) => {
                let fault = self.fault(of);
                let fault_code = fault.map(|(code, _)| tracing::field::display(format!("{code:#X}")));
                let fault = fault.and_then(|(_, meaning)| meaning);
                tracing::warn!(target, ?value, period, held_back, fault_code, fault, "condition raised");
                return;
            }
            (LoggedAs::Condition, _) => "condition cleared",
            (LoggedAs::AxisState, _) => "axis changed state",
            (LoggedAs::State, _) => "state changed",
            (LoggedAs::Output, _) => "output switched",
            (LoggedAs::Input, _) => {
                tracing::debug!(target, ?value, period, held_back, "input changed");
                return;
            }
            (LoggedAs::StatedLevel, _) => "the server states",
        };
        tracing::info!(target, ?value, meaning, period, held_back, "{change}");
    }

    /// Of an axis's drive fault, the code the drive reports now and what it means.
    fn fault(&self, condition: &TargetInfo) -> Option<(u32, Option<&str>)> {
        let machine = self.clients.description();
        let axis = condition.name.strip_suffix(axis_condition::DRIVE_FAULT)?;
        let part = machine.target(&format!("{axis}{}", axis_part::FAULT_CODE))?;
        let reading = self.clients.readings(&[part]).1.first().copied().flatten()?;
        let code = fault_code(reading.value)?;
        Some((code, machine.targets[usize::from(part)].meaning_of(code)))
    }
}

/// Writes a line for every change, down to one that lasts a single period, until the realtime
/// part ends. Where one target changes without end its lines are held back, as
/// [`LogAllowance`] says.
pub(crate) async fn log_machine_changes(clients: Clients) {
    let mut changes = MachineChanges::new(clients.clone());
    let logged: Vec<TargetId> = changes.followed.keys().copied().collect();
    loop {
        let mut readings = clients.follow(&logged, Duration::ZERO);
        let mut looks = tokio::time::interval(LOOKED_AT_EVERY);
        loop {
            tokio::select! {
                told = readings.next() => match told {
                    Some(Told { target, reading, period }) => changes.read(target, reading, period, Instant::now()),
                    None => break,
                },
                _ = looks.tick() => changes.write_held_back(Instant::now()),
            }
        }
        if !readings.fell_behind() {
            return;
        }
        tracing::warn!(
            "the log fell behind the machine: changes are missing here; in {LOOKED_AT_EVERY:?} it \
             goes on with those that still last"
        );
        tokio::time::sleep(LOOKED_AT_EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_frontend::ClientLimits;
    use ethercat_port::{AxisState, Capacities, CycleEnd, Description, State};
    use ethercat_testkit::log_lines::{LogLine, ReadLog};
    use std::sync::Arc;
    use tracing::Level;

    const ON: Value = Value::Boolean(true);
    const OFF: Value = Value::Boolean(false);
    const AXIS_AT: u16 = 2;
    const FAULT: (u32, &str) = (0x2310, "overcurrent");
    const DOOR_OPEN: (u32, &str) = (2, "stop");

    const AXIS: TargetId = 0;
    const DRIVE_FAULT: TargetId = 1;
    const FAULT_CODE: TargetId = 2;
    const VALVE: TargetId = 3;
    const SWITCH: TargetId = 4;
    const HEARTBEAT: TargetId = 5;
    const ALIVE: TargetId = 6;
    const DOOR: TargetId = 7;
    /// The names of the targets above, in their order.
    const NAMES: [&str; 8] =
        ["Axis", "Axis.drive_fault", "Axis.fault_code", "Valve", "Switch", "Heartbeat", "Alive", "Door"];

    /// The cycle, played by the test.
    struct Cycle {
        port: CycleEnd,
        period: u64,
        readings: [Reading; NAMES.len()],
    }

    impl Cycle {
        /// One period, in which these targets change one after the other.
        fn step(&mut self, changes: &[(TargetId, Value)]) {
            self.period += 1;
            for (target, value) in changes {
                self.readings[usize::from(*target)].value = *value;
                self.port.changed(*target, *value, self.period);
            }
            let state = self.port.state_mut();
            state.period = self.period;
            state.readings.copy_from_slice(&self.readings);
            self.port.publish();
        }
    }

    /// The front end over a machine with an axis, its drive fault and its fault code, an
    /// output, an input, a virtual signal a client writes, one a function block states, and a
    /// safety function block.
    fn machine(limits: ClientLimits) -> (Clients, Cycle) {
        let target = |id: TargetId, kind, writable, origin, device| TargetInfo {
            writable,
            origin,
            device,
            codes: match id {
                FAULT_CODE => vec![(FAULT.0, FAULT.1.to_owned())],
                DOOR => vec![(DOOR_OPEN.0, DOOR_OPEN.1.to_owned())],
                _ => Vec::new(),
            },
            ..TargetInfo::new(NAMES[usize::from(id)], kind)
        };
        let (axis_at, terminal_at) = (Some(AXIS_AT), Some(1));
        let targets = vec![
            target(AXIS, TargetKind::Axis, true, Origin::Wired, axis_at),
            target(DRIVE_FAULT, TargetKind::Boolean, false, Origin::Virtual, axis_at),
            target(FAULT_CODE, TargetKind::Integer, false, Origin::Wired, axis_at),
            target(VALVE, TargetKind::Boolean, true, Origin::Wired, terminal_at),
            target(SWITCH, TargetKind::Boolean, false, Origin::Wired, terminal_at),
            target(HEARTBEAT, TargetKind::Boolean, true, Origin::Virtual, None),
            target(ALIVE, TargetKind::Boolean, false, Origin::Virtual, None),
            target(DOOR, TargetKind::Integer, false, Origin::Wired, terminal_at),
        ];
        let first = [Value::Axis(AxisState::Disabled), OFF, Value::Integer(0), OFF, OFF, OFF, ON, Value::Integer(1)];
        let readings = first.map(|value| Reading { value, fresh_at: Some(0) });
        let description = Description {
            machine: String::new(),
            simulated: true,
            boot_id: 0,
            fingerprint: 0,
            period: Duration::from_millis(1),
            targets,
            devices: vec![],
            functions: vec![],
            ring_mismatches: vec![],
        };
        let initial = State { period: 0, at: Instant::now(), readings: readings.into() };
        let (port, cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
        let clients = ethercat_frontend::start(port, Vec::new(), limits).unwrap();
        (clients, Cycle { port: cycle, period: 0, readings })
    }

    /// The log's lines once it has as many of the target, while the cycle goes on.
    async fn lines_with(log: &ReadLog, cycle: &mut Cycle, target: TargetId, count: usize) -> Vec<LogLine> {
        let until = Instant::now() + Duration::from_secs(20);
        while log.lines_of(NAMES[usize::from(target)]).len() < count {
            assert!(Instant::now() < until, "{:?}", log.lines());
            cycle.step(&[]);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        log.lines()
    }

    /// Starts the task that writes the lines. What changes from here on is a change to it.
    async fn logged(clients: &Clients, cycle: &mut Cycle) {
        tokio::spawn(log_machine_changes(clients.clone()));
        // It asks for its targets, and the pump gives it the first readings with this period.
        tokio::task::yield_now().await;
        cycle.step(&[]);
        until_the_pump_is_at(clients, cycle);
    }

    /// Holds this thread, and with it the task that writes the lines, until the pump has come
    /// to the cycle's last period.
    fn until_the_pump_is_at(clients: &Clients, cycle: &Cycle) {
        let until = Instant::now() + Duration::from_secs(20);
        while clients.readings(&[]).0 < cycle.period {
            assert!(Instant::now() < until, "the pump reads the periods");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Of every line its target, its level and its value.
    fn told(lines: &[LogLine]) -> Vec<(&str, Level, &str)> {
        lines.iter().map(|line| (line.field("target").unwrap(), line.level, line.field("value").unwrap())).collect()
    }

    #[test]
    fn a_level_of_a_device_that_a_client_writes_is_no_condition() {
        let target =
            TargetInfo { origin: Origin::Virtual, device: Some(1), ..TargetInfo::new("Bypass", TargetKind::Boolean) };
        let [stated, written] = [false, true].map(|writable| TargetInfo { writable, ..target.clone() });
        assert!(is_condition(&stated) && !is_condition(&written));
    }

    #[tokio::test]
    async fn a_condition_is_a_warning_when_it_is_raised_and_information_when_it_clears_also_within_one_period() {
        let log = ReadLog::start();
        let (clients, mut cycle) = machine(ClientLimits::default());
        logged(&clients, &mut cycle).await;
        cycle.step(&[(DRIVE_FAULT, ON), (DRIVE_FAULT, OFF)]);
        let lines = lines_with(&log, &mut cycle, DRIVE_FAULT, 2).await;
        let name = NAMES[usize::from(DRIVE_FAULT)];
        assert_eq!(told(&lines), [(name, Level::WARN, "Boolean(true)"), (name, Level::INFO, "Boolean(false)")]);
        assert_eq!(lines[0].field("position"), Some(AXIS_AT.to_string().as_str()));
    }

    #[tokio::test]
    async fn a_raised_drive_fault_tells_the_code_the_drive_reports_and_what_it_means() {
        let log = ReadLog::start();
        let (clients, mut cycle) = machine(ClientLimits::default());
        logged(&clients, &mut cycle).await;
        let (code, meaning) = FAULT;
        cycle.step(&[(DRIVE_FAULT, ON), (FAULT_CODE, Value::Integer(code.into()))]);
        let lines = lines_with(&log, &mut cycle, DRIVE_FAULT, 1).await;
        assert_eq!(lines[0].field("fault_code"), Some("0x2310"));
        assert_eq!(lines[0].field("fault"), Some(meaning));
    }

    #[tokio::test]
    async fn the_largest_fault_code_is_logged_as_the_drive_reports_it() {
        let log = ReadLog::start();
        let (clients, mut cycle) = machine(ClientLimits::default());
        logged(&clients, &mut cycle).await;
        cycle.step(&[(DRIVE_FAULT, ON), (FAULT_CODE, Value::Integer(u32::MAX.into()))]);
        let lines = lines_with(&log, &mut cycle, DRIVE_FAULT, 1).await;
        assert_eq!(lines[0].field("fault_code"), Some("0xFFFFFFFF"));
    }

    #[tokio::test]
    async fn a_condition_raised_before_the_first_reading_is_logged_and_what_an_axis_and_an_output_start_with_is_not() {
        let log = ReadLog::start();
        let (clients, mut cycle) = machine(ClientLimits::default());
        cycle.step(&[(AXIS, Value::Axis(AxisState::Idle)), (VALVE, ON), (DRIVE_FAULT, ON)]);
        until_the_pump_is_at(&clients, &cycle);
        logged(&clients, &mut cycle).await;
        // A change of the valve after it, by which every first reading was taken.
        cycle.step(&[(VALVE, OFF)]);
        let lines = lines_with(&log, &mut cycle, VALVE, 1).await;
        let [fault, valve] = [DRIVE_FAULT, VALVE].map(|target| NAMES[usize::from(target)]);
        assert_eq!(told(&lines), [(fault, Level::WARN, "Boolean(true)"), (valve, Level::INFO, "Boolean(false)")]);
    }

    #[tokio::test]
    async fn a_change_of_an_input_is_logged_for_who_asks_for_it_and_one_of_a_level_a_client_writes_or_a_fault_code_never()
     {
        let log = ReadLog::start();
        let (clients, mut cycle) = machine(ClientLimits::default());
        logged(&clients, &mut cycle).await;
        let moving = Value::Axis(AxisState::Moving);
        let [fault, open] = [FAULT, DOOR_OPEN].map(|(code, _)| Value::Integer(code.into()));
        cycle.step(&[(HEARTBEAT, ON), (FAULT_CODE, fault)]);
        cycle.step(&[(SWITCH, ON), (AXIS, moving), (ALIVE, OFF), (DOOR, open), (VALVE, ON)]);
        let lines = lines_with(&log, &mut cycle, VALVE, 1).await;
        let [switch, axis, alive, door, valve] =
            [SWITCH, AXIS, ALIVE, DOOR, VALVE].map(|target| NAMES[usize::from(target)]);
        let open = format!("{open:?}");
        let changes = [
            (switch, Level::DEBUG, "Boolean(true)"),
            (axis, Level::INFO, "Axis(Moving)"),
            (alive, Level::INFO, "Boolean(false)"),
            (door, Level::INFO, open.as_str()),
            (valve, Level::INFO, "Boolean(true)"),
        ];
        assert_eq!(told(&lines), changes);
        assert_eq!(lines[3].field("meaning"), Some(DOOR_OPEN.1));
    }

    #[tokio::test]
    async fn an_output_that_toggles_in_every_period_does_not_fill_the_log_and_its_last_line_tells_how_it_is() {
        const TOGGLED: u64 = 1001;
        let log = ReadLog::start();
        let (clients, _cycle) = machine(ClientLimits::default());
        let mut changes = MachineChanges::new(clients);
        let start = Instant::now();
        for period in 0..=TOGGLED {
            let value = Value::Boolean(period % 2 == 1);
            changes.read(VALVE, Reading { value, fresh_at: Some(period) }, period, start);
        }
        let at_once = log.lines();
        assert!(!at_once.is_empty() && at_once.len() < TOGGLED as usize / 10, "{} lines", at_once.len());
        assert_eq!(at_once[0].field("held_back"), None);
        changes.write_held_back(start + Duration::from_secs(3600));
        let last = log.lines().pop().unwrap();
        assert_eq!(told(&[last.clone()]), [(NAMES[usize::from(VALVE)], Level::INFO, "Boolean(true)")]);
        let held_back = TOGGLED - at_once.len() as u64;
        assert_eq!(last.field("held_back"), Some(held_back.to_string().as_str()));
    }

    #[tokio::test]
    async fn a_log_that_falls_behind_says_so_and_goes_on_with_what_still_lasts() {
        let log = ReadLog::start();
        // Room for the first readings and little more.
        let (clients, mut cycle) = machine(ClientLimits::default().unread(4));
        logged(&clients, &mut cycle).await;
        // While this thread is held the task reads nothing.
        for _ in 0..3 {
            cycle.step(&[(VALVE, ON), (VALVE, OFF)]);
            until_the_pump_is_at(&clients, &cycle);
        }
        cycle.step(&[(DRIVE_FAULT, ON)]);
        let lines = lines_with(&log, &mut cycle, DRIVE_FAULT, 1).await;
        let behind = lines.iter().position(|line| line.level == Level::WARN && line.field("target").is_none());
        let fault = lines.iter().position(|line| line.field("target") == Some(NAMES[usize::from(DRIVE_FAULT)]));
        assert!(behind.expect("it says so") < fault.expect("it goes on"), "{lines:?}");
    }
}
