mod common;

use common::{
    CLAMP, CLAMP_VALVES, EL2008, EL4002, KEEP_CLOSED, Rig, clamp, clamp_ring,
    clamp_without_its_coupler, devices,
};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_port::bus_target::{
    self, CYCLE_LONGEST, CYCLE_TIME, EXCHANGE_FAILED, EXCHANGE_LONGEST, EXCHANGE_TIME,
    FAILED_EXCHANGES, FUNCTIONS_LONGEST, FUNCTIONS_TIME, OVERRUNS, WAKE_LATE_LONGEST,
    WAKE_LATE_TIME,
};
use ethercat_port::{Limits, Origin, NotReached, Outcome, Quantity, Reason, TargetKind, Value};
use ethercat_machine_file::{LoadError, Machine};
use ethercat_realtime::*;
use ethercat_testkit::SteppedClock;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);

/// The bit of the clamp's lamp in the EL2008's output byte.
const LAMP: u8 = 0b1000_0000;

// -- machine file --

/// The problems a configuration has; the bus is never reached.
fn problems(config: Config) -> Vec<String> {
    match Rig::start(config, clamp_ring(), &RealtimeConfig::default()) {
        Err(StartError::Config(problems)) => problems,
        _ => panic!("expected a configuration error"),
    }
}

/// The problems a machine file has once its devices are bound.
fn binding_problems(text: &str) -> Vec<String> {
    problems(devices(text))
}

#[test]
fn a_machine_file_reports_every_problem_the_loader_can_see_at_once() {
    let text = CLAMP
        .replace(
            "[signal.Opened]\ndevice = 1\nchannel = 1",
            "[signal.Opened]\ndevice = 9\nchannel = 1",
        )
        .replace("period_us = 1000", "period_us = 0");
    let LoadError(problems) = Machine::parse(&text).unwrap_err();
    let mentions = |needle: &str| problems.iter().any(|p| p.contains(needle));
    assert!(mentions("Opened"), "{problems:?}");
    assert!(mentions("period_us"), "{problems:?}");
    assert_eq!(problems.len(), 2, "{problems:?}");
}

#[test]
fn a_machine_file_reports_every_problem_the_devices_see_at_once() {
    let text = CLAMP
        .replace(
            "[signal.Lamp]\ndevice = 2\nchannel = 7",
            "[signal.Lamp]\ndevice = 2\nchannel = 8",
        )
        .replace("[signal.Light]\ndevice = 3", "[signal.Light]\ndevice = 2")
        .replace(
            "[signal.Closed]\ndevice = 1\nchannel = 0",
            "[signal.Closed]\ndevice = 0\nchannel = 0",
        );
    let problems = binding_problems(&text);
    let mentions = |needle: &str| problems.iter().any(|p| p.contains(needle));
    assert!(mentions("Lamp: channel 8"), "{problems:?}");
    assert!(mentions("Light"), "{problems:?}");
    assert!(mentions("Closed"), "{problems:?}");
}

#[test]
fn an_unknown_field_in_the_machine_file_is_refused() {
    let text = CLAMP.replace("[signal.Lamp]\n", "[signal.Lamp]\nfallback = false\n");
    assert!(binding_problems(&text).iter().any(|p| p.contains("Lamp")));
    let text = CLAMP.replace("period_us = 1000", "period_us = 1000\nfallback = false");
    assert!(Machine::parse(&text).is_err());
}

#[test]
fn a_description_without_a_ring_has_the_started_machines_targets_and_blocks_and_nothing_of_the_ring() {
    let without_a_ring = ethercat_realtime::described(clamp()).unwrap();
    let started = Rig::new(clamp()).port.description.clone();
    assert_eq!(without_a_ring.targets, started.targets);
    assert_eq!(without_a_ring.functions, started.functions);
    assert_eq!((without_a_ring.fingerprint, without_a_ring.period), (started.fingerprint, started.period));
    assert!(!started.devices.is_empty());
    assert!(without_a_ring.devices.is_empty() && without_a_ring.ring_mismatches.is_empty());
}

#[test]
fn a_configuration_with_a_problem_has_no_description() {
    let mut config = clamp();
    config.problem(format_args!("a problem"));
    assert!(matches!(ethercat_realtime::described(config), Err(StartError::Config(_))));
}

#[test]
fn a_machine_file_that_leaves_a_ring_position_out_is_refused() {
    assert!(Machine::parse(&clamp_without_its_coupler()).is_err());
}

#[test]
fn a_machine_file_that_allows_undeclared_devices_may_leave_ring_positions_out() {
    let text = clamp_without_its_coupler()
        .replace("period_us = 1000", "period_us = 1000\nallow_undeclared_devices = true");
    let mut rig = Rig::new(devices(&text));
    assert!(rig.port.description.ring_mismatches.is_empty());

    rig.step();
    let lamp = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(lamp), Some(Outcome::Applied));
}

#[test]
fn a_machine_file_that_states_a_function_block_is_refused() {
    let text = format!("{CLAMP}\n[rule.ClampValves]\nkind = \"mutually_exclusive\"\n");
    assert!(Machine::parse(&text).is_err());
}

#[test]
fn names_the_configuration_cant_resolve_are_all_reported_at_start() {
    let mut config = clamp();
    config.output("Nope");
    config.output("Closed");
    config.number_input("Lamp");
    let problems = problems(config);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].contains("Nope"));
    assert!(problems[1].contains("Closed"));
    assert!(problems[2].contains("Lamp"));
}

// -- exchange and outcomes --

#[test]
fn a_command_is_applied_once_the_exchange_carrying_it_is_acknowledged() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.step();
    assert_eq!(rig.outcome(id), None, "encoded, not yet exchanged");
    assert_eq!(rig.sim.outputs(EL2008), [0]);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(
        rig.outcomes[&id].1, 3,
        "the period whose exchange carried it"
    );
    assert_eq!(rig.sim.outputs(EL2008), [0b1000_0000]);
}

// -- a group of commands --

/// Counts no analog output takes.
const BEYOND_THE_RANGE: Value = Value::whole(-1);

#[test]
fn a_command_after_a_rejected_one_of_its_group_is_rejected_and_does_not_reach_its_target() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let group = rig.send_group(&[("Light", BEYOND_THE_RANGE), ("Lamp", ON), ("Open", ON)]);
    rig.steps(2);
    assert_eq!(rig.outcome(group[0]), Some(Outcome::Rejected(Reason::OutOfRange)));
    for later in [1, 2] {
        let stopped = Outcome::Rejected(Reason::EarlierOfGroupRejected);
        assert_eq!(rig.outcome(group[later]), Some(stopped));
    }
    assert_eq!(rig.reading("Lamp").value, OFF);
    assert_eq!(rig.reading("Open").value, OFF);
}

#[test]
fn the_commands_of_a_group_before_its_first_rejection_stay_applied() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let group = rig.send_group(&[("Lamp", ON), ("Light", BEYOND_THE_RANGE)]);
    rig.steps(2);
    assert_eq!(rig.outcome(group[0]), Some(Outcome::Applied));
    assert_eq!(rig.reading("Lamp").value, ON);
}

#[test]
fn a_command_submitted_alone_is_taken_whatever_became_of_the_one_before_it() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let rejected = rig.send("Light", BEYOND_THE_RANGE);
    let alone = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(rejected), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(rig.outcome(alone), Some(Outcome::Applied));
}

#[test]
fn a_group_after_a_stopped_group_starts_anew() {
    let mut rig = Rig::new(clamp());
    rig.step();
    rig.send_group(&[("Light", BEYOND_THE_RANGE), ("Lamp", ON)]);
    let next = rig.send_group(&[("Lamp", ON), ("Open", ON)]);
    rig.steps(2);
    assert_eq!(rig.outcome(next[1]), Some(Outcome::Applied));
}

#[test]
fn analog_outputs_reach_the_terminal_and_out_of_range_counts_are_refused() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let ok = rig.send("Light", Value::whole(16384));
    let low = rig.send("Light", Value::whole(-1));
    let digital = rig.send("Light", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(ok), Some(Outcome::Applied));
    assert_eq!(
        rig.outcome(low),
        Some(Outcome::Rejected(Reason::OutOfRange))
    );
    assert_eq!(
        rig.outcome(digital),
        Some(Outcome::Rejected(Reason::WrongValueKind))
    );
    assert_eq!(rig.sim.outputs(EL4002), [0, 0, 0x00, 0x40]);
}

#[test]
fn inputs_are_decoded_with_their_polarity() {
    let mut rig = Rig::new(clamp());
    rig.set_input(1, 0, true);
    rig.step();
    assert_eq!(rig.reading("Closed").value, ON);
    assert_eq!(
        rig.reading("Opened").value,
        ON,
        "active low: a low channel reads true"
    );
    rig.set_input(1, 1, true);
    rig.step();
    assert_eq!(rig.reading("Opened").value, OFF);
}

#[test]
fn an_input_never_exchanged_is_never_fresh() {
    let mut rig = Rig::new(clamp());
    rig.sim.set_failing(true);
    rig.steps(3);
    assert_eq!(rig.reading("Closed").fresh_at, None);
}

#[test]
fn writing_an_input_is_refused() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let id = rig.send("Closed", ON);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::ReadOnly)));
}

// -- failures --

#[test]
fn after_a_failed_exchange_readings_age_and_commands_are_rejected() {
    let mut rig = Rig::new(clamp());
    rig.steps(2);
    rig.sim.set_failing(true);
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.reading("Closed").fresh_at, Some(2));
    assert_eq!(rig.reading("bus.exchange_failed").value, ON);
    assert_eq!(rig.reading("bus.failed_exchanges").value, Value::whole(3));
    assert_eq!(
        rig.outcome(id),
        Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::NoFrame)))
    );

    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(rig.reading("Closed").fresh_at, Some(6));
    assert_eq!(
        rig.changes("bus.exchange_failed"),
        [ON, OFF]
    );
}

#[test]
fn a_device_off_the_ring_fails_the_exchange_until_it_takes_part_again() {
    let mut rig = Rig::new(clamp());
    rig.steps(2);
    rig.sim.set_silent(EL2008, true);
    rig.step();
    let refused = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.reading("bus.exchange_failed").value, ON);
    assert_eq!(rig.reading("bus.failed_exchanges").value, Value::whole(3));
    assert_eq!(rig.outcome(refused), Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::DevicesMissing))));
    // No device's inputs count while one did not take part.
    assert_eq!(rig.reading("Closed").fresh_at, Some(2));

    rig.sim.set_silent(EL2008, false);
    rig.step();
    assert_eq!(rig.reading("bus.exchange_failed").value, OFF);
    assert_eq!(rig.reading("bus.failed_exchanges").value, Value::whole(3));
    assert_eq!(rig.changes("bus.exchange_failed"), [ON, OFF]);
    let taken = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(taken), Some(Outcome::Applied));
    assert_eq!(rig.sim.outputs(EL2008)[0] & LAMP, LAMP);
}

#[test]
fn a_device_that_is_on_the_ring_still_gets_its_outputs_while_another_is_off_it() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let lamp = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(lamp), Some(Outcome::Applied));
    let exchanges = rig.sim.exchanges();
    rig.sim.set_silent(EL4002, true);
    rig.steps(3);
    assert_eq!(rig.reading("bus.failed_exchanges").value, Value::whole(3));
    assert_eq!(rig.sim.exchanges(), exchanges + 3, "the frames went round");
    assert_eq!(rig.sim.outputs(EL2008)[0] & LAMP, LAMP);
}

#[test]
fn a_command_waits_for_an_acknowledged_exchange_when_the_next_one_fails() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.step();
    rig.sim.set_failing(true);
    rig.steps(3);
    assert_eq!(rig.outcome(id), None, "not carried yet, and not lost");
    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
}

#[test]
fn a_ring_that_differs_from_the_description_reports_every_difference_and_rejects_every_command() {
    let ring: Vec<Box<dyn SimDevice>> = ["EK1100", "EL2008", "EL1008", "EL4002", "EL1084"]
        .into_iter()
        .map(|model| Box::new(SimTerminal::new(model)) as Box<dyn SimDevice>)
        .collect();
    let mut rig = Rig::start(clamp(), ring, &RealtimeConfig::default()).unwrap();
    let mismatches = rig.port.description.ring_mismatches.clone();

    assert_eq!(mismatches.len(), 3, "{mismatches:?}");
    assert!(mismatches[0].starts_with("position 1"));
    assert!(mismatches[1].starts_with("position 2"));
    assert!(mismatches[2].contains("EL1084") && mismatches[2].contains("nothing declares"));

    rig.step();
    let lamp = rig.send("Lamp", ON);
    let guard = rig.send(KEEP_CLOSED, ON);
    rig.steps(2);
    assert_eq!(
        rig.outcome(lamp),
        Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::RingMismatch)))
    );
    assert_eq!(
        rig.outcome(guard),
        Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::RingMismatch)))
    );
    assert_eq!(rig.sim.exchanges(), 0, "the ring stays in PRE-OP");
}

/// A device that fails the start when it is asked for SAFE-OP, and counts its exchanges.
struct KeptInPreOp {
    exchanges: Arc<AtomicU64>,
}

impl SimDevice for KeptInPreOp {
    fn identity(&self) -> Identity {
        Identity {
            name: "KeptInPreOp".into(),
            vendor: 0,
            product: 0,
            revision: 0,
        }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (0, 0)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        Err("asked for SAFE-OP".into())
    }

    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: std::time::Duration) {
        self.exchanges.fetch_add(1, Ordering::Relaxed);
    }
}

/// The clamp, allowing undeclared devices, on its ring with one more device behind it. Also
/// gives that device's count of exchanges.
fn clamp_on_a_longer_ring() -> (Rig, Arc<AtomicU64>) {
    let exchanges = Arc::new(AtomicU64::new(0));
    let mut ring = clamp_ring();
    ring.push(Box::new(KeptInPreOp {
        exchanges: exchanges.clone(),
    }));
    let mut config = clamp();
    config.allow_undeclared_devices();
    let rig = Rig::start(config, ring, &RealtimeConfig::default()).unwrap();
    (rig, exchanges)
}

#[test]
fn with_undeclared_devices_allowed_the_declared_devices_go_operational() {
    let (mut rig, _) = clamp_on_a_longer_ring();
    assert!(rig.port.description.ring_mismatches.is_empty());

    rig.step();
    let lamp = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(lamp), Some(Outcome::Applied));
    assert_eq!(rig.sim.outputs(EL2008)[0] & LAMP, LAMP);
}

#[test]
fn the_description_lists_every_device_on_the_ring_also_an_undeclared_one() {
    let (rig, _) = clamp_on_a_longer_ring();
    let mut ring: Vec<Identity> = clamp_ring().iter().map(|device| device.identity()).collect();
    ring.push(KeptInPreOp { exchanges: Arc::default() }.identity());
    assert_eq!(rig.port.description.devices, ring);
}

#[test]
fn an_allowed_undeclared_device_is_neither_asked_for_safe_op_nor_exchanged() {
    let (mut rig, exchanges) = clamp_on_a_longer_ring();
    rig.steps(3);
    assert_eq!(rig.sim.exchanges(), 3);
    assert_eq!(exchanges.load(Ordering::Relaxed), 0);
}

#[test]
fn allowing_undeclared_devices_leaves_another_device_at_a_declared_position_a_mismatch() {
    let ring: Vec<Box<dyn SimDevice>> = ["EK1100", "EL2008", "EL1008", "EL4002", "EL1084"]
        .into_iter()
        .map(|model| Box::new(SimTerminal::new(model)) as Box<dyn SimDevice>)
        .collect();
    let mut config = clamp();
    config.allow_undeclared_devices();
    let mut rig = Rig::start(config, ring, &RealtimeConfig::default()).unwrap();
    let mismatches = rig.port.description.ring_mismatches.clone();

    assert!(mismatches.iter().any(|mismatch| mismatch.starts_with("position 1")));
    assert!(!mismatches.iter().any(|mismatch| mismatch.contains("EL1084")));

    rig.step();
    let lamp = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(
        rig.outcome(lamp),
        Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::RingMismatch)))
    );
    assert_eq!(rig.sim.exchanges(), 0, "the ring stays in PRE-OP");
}

#[test]
fn a_bus_finds_no_device_at_a_position_that_was_not_declared_at_its_discovery() {
    let (mut bus, _) = SimBus::with_ring(clamp_ring(), std::time::Duration::from_millis(1));
    bus.discover(&[EL2008]).unwrap();

    let mut mailbox = bus.mailbox();
    assert_eq!(mailbox.sdo_read(0, 0x1018, 1), Err(MailboxError::NoSuchDevice));
    assert_ne!(mailbox.sdo_read(EL2008, 0x1018, 1), Err(MailboxError::NoSuchDevice));
}

#[test]
fn failed_exchanges_are_counted_in_a_number_a_client_and_a_function_read() {
    let mut rig = Rig::new(clamp());
    rig.steps(2);
    assert_eq!(rig.reading(FAILED_EXCHANGES).value, Value::whole(0));
    rig.sim.set_failing(true);
    rig.steps(3);
    assert_eq!(rig.reading(FAILED_EXCHANGES).value, Value::whole(3));
    assert_eq!(rig.changes(FAILED_EXCHANGES), [1, 2, 3].map(Value::whole));
}

#[test]
fn missed_periods_are_counted_in_a_number_a_client_and_a_function_read() {
    let mut rig = Rig::new(clamp());
    rig.cycle.step(WakeUp { missed: 3, ..WakeUp::ON_TIME });
    rig.read();
    assert_eq!(rig.reading(OVERRUNS).value, Value::whole(3));
}

/// How long the functions of [`slow_in_its_first_period`] take in that period, and the first
/// exchange of [`slow_in_its_first_exchange`].
const SLOW: Duration = Duration::from_millis(2);

/// The clamp with a function that takes [`SLOW`] in the first period and no time in every
/// later one, by the clock the cycle is timed by.
fn slow_in_its_first_period() -> Rig {
    let clock = SteppedClock::new();
    let mut config = clamp();
    let mut first = true;
    let functions = clock.clone();
    config.on_cycle("Slow", move |_| {
        if std::mem::take(&mut first) {
            functions.pass(SLOW);
        }
    });
    let mut rig = Rig::new(config);
    rig.cycle.time_by(move || clock.now());
    rig
}

/// One of the cycle's own times, in microseconds.
fn microseconds(rig: &Rig, name: &str) -> f64 {
    match rig.reading(name).value {
        Value::Number(Some(time)) => time,
        other => panic!("{name} reads {other:?}"),
    }
}

#[test]
fn the_time_the_functions_took_is_that_of_the_last_period_in_microseconds() {
    let slow = SLOW.as_micros() as f64;
    let mut rig = slow_in_its_first_period();
    rig.step();
    assert_eq!(microseconds(&rig, FUNCTIONS_TIME), slow);
    rig.step();
    assert_eq!(microseconds(&rig, FUNCTIONS_TIME), 0.0);
    let described = &rig.port.description;
    let target = described.target(FUNCTIONS_TIME).unwrap();
    assert_eq!(described.targets[usize::from(target)].unit.as_deref(), Some("us"));
}

#[test]
fn the_longest_the_functions_took_is_kept_for_a_second_and_then_let_go() {
    let slow = SLOW.as_micros() as f64;
    let mut rig = slow_in_its_first_period();
    rig.steps(periods_of_a_second(&rig));
    assert_eq!(microseconds(&rig, FUNCTIONS_LONGEST), slow);
    rig.step();
    assert_eq!(microseconds(&rig, FUNCTIONS_LONGEST), 0.0);
}

/// How many periods the rig's machine has in a second.
fn periods_of_a_second(rig: &Rig) -> usize {
    let period = rig.port.description.period;
    (Duration::from_secs(1).as_micros() / period.as_micros()) as usize
}

#[test]
fn the_time_the_cycle_worked_is_that_of_the_period_before_in_microseconds() {
    let slow = SLOW.as_micros() as f64;
    let mut rig = slow_in_its_first_period();
    rig.step();
    assert_eq!(microseconds(&rig, CYCLE_TIME), 0.0);
    rig.step();
    assert_eq!(microseconds(&rig, CYCLE_TIME), slow);
    rig.step();
    assert_eq!(microseconds(&rig, CYCLE_TIME), 0.0);
    let described = &rig.port.description;
    let target = described.target(CYCLE_TIME).unwrap();
    assert_eq!(described.targets[usize::from(target)].unit.as_deref(), Some("us"));
}

#[test]
fn the_longest_the_cycle_worked_is_kept_for_a_second_and_then_let_go() {
    let slow = SLOW.as_micros() as f64;
    let mut rig = slow_in_its_first_period();
    // The first period's time is told from the second on.
    let told = 1 + periods_of_a_second(&rig);
    rig.steps(told);
    assert_eq!(microseconds(&rig, CYCLE_LONGEST), slow);
    rig.step();
    assert_eq!(microseconds(&rig, CYCLE_LONGEST), 0.0);
}

#[test]
fn a_cycle_that_is_not_told_the_time_takes_its_times_from_the_computers_clock() {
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
            Value::Number(Some(time)) => time,
            other => panic!("{name} reads {other:?}"),
        }
    };
    let slow = SLOW.as_micros() as f64;
    assert!(after_a_period(FUNCTIONS_TIME) >= slow);
    assert!(after_a_period(CYCLE_TIME) >= slow);
}

#[test]
fn the_longest_a_period_started_late_is_kept_for_a_second_and_then_let_go() {
    let late = Duration::from_millis(3);
    let mut rig = Rig::new(clamp());
    rig.cycle.step(WakeUp { late, ..WakeUp::ON_TIME });
    rig.read();
    assert_eq!(microseconds(&rig, WAKE_LATE_LONGEST), late.as_micros() as f64);
    rig.steps(periods_of_a_second(&rig) - 1);
    assert_eq!(microseconds(&rig, WAKE_LATE_LONGEST), late.as_micros() as f64);
    rig.step();
    assert_eq!(microseconds(&rig, WAKE_LATE_LONGEST), 0.0);
}

#[test]
fn how_late_a_period_started_is_told_for_that_period_only() {
    let late = Duration::from_millis(3);
    let mut rig = Rig::new(clamp());
    rig.cycle.step(WakeUp { late, ..WakeUp::ON_TIME });
    rig.read();
    assert_eq!(microseconds(&rig, WAKE_LATE_TIME), late.as_micros() as f64);
    rig.step();
    assert_eq!(microseconds(&rig, WAKE_LATE_TIME), 0.0);
    assert_eq!(microseconds(&rig, WAKE_LATE_LONGEST), late.as_micros() as f64);
}

/// A simulated device whose first exchange takes [`SLOW`] by `clock`.
struct SlowInItsFirstExchange {
    device: Box<dyn SimDevice>,
    exchanged: bool,
    clock: SteppedClock,
}

impl SimDevice for SlowInItsFirstExchange {
    fn identity(&self) -> Identity {
        self.device.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.device.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.device.sdo_read(index, sub)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        self.device.sdo_write(index, sub, data)
    }

    fn register_write(&mut self, address: u16, data: &[u8]) {
        self.device.register_write(address, data);
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        self.device.enter_safe_op()
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        if !std::mem::replace(&mut self.exchanged, true) {
            self.clock.pass(SLOW);
        }
        self.device.exchange(outputs, inputs, period);
    }
}

/// The clamp on a ring whose first exchange takes [`SLOW`] and every later one no time, by the
/// clock the cycle is timed by.
fn slow_in_its_first_exchange() -> Rig {
    let clock = SteppedClock::new();
    let mut ring = clamp_ring();
    let coupler = ring.remove(0);
    let slow = SlowInItsFirstExchange { device: coupler, exchanged: false, clock: clock.clone() };
    ring.insert(0, Box::new(slow));
    let mut rig = Rig::start(clamp(), ring, &RealtimeConfig::default()).unwrap();
    rig.cycle.time_by(move || clock.now());
    rig
}

#[test]
fn the_longest_an_exchange_took_is_kept_for_a_second_and_then_let_go() {
    let slow = SLOW.as_micros() as f64;
    let mut rig = slow_in_its_first_exchange();
    rig.steps(periods_of_a_second(&rig));
    assert_eq!(microseconds(&rig, EXCHANGE_LONGEST), slow);
    // The functions' time does not hold the exchange's.
    assert_eq!(microseconds(&rig, FUNCTIONS_LONGEST), 0.0);
    rig.step();
    assert_eq!(microseconds(&rig, EXCHANGE_LONGEST), 0.0);
}

#[test]
fn the_time_an_exchange_took_is_told_for_that_period_only() {
    let slow = SLOW.as_micros() as f64;
    let mut rig = slow_in_its_first_exchange();
    rig.step();
    assert_eq!(microseconds(&rig, EXCHANGE_TIME), slow);
    rig.step();
    assert_eq!(microseconds(&rig, EXCHANGE_TIME), 0.0);
    assert_eq!(microseconds(&rig, EXCHANGE_LONGEST), slow);
}

#[test]
fn a_new_time_of_the_cycle_is_no_event() {
    let mut rig = slow_in_its_first_period();
    rig.step();
    let first = microseconds(&rig, CYCLE_TIME);
    rig.step();
    assert_ne!(microseconds(&rig, CYCLE_TIME), first);
    // No count of the clamp's moves here.
    for target in &rig.port.description.targets {
        let changes = rig.changes(&target.name);
        assert!(!changes.iter().any(|value| matches!(value, Value::Number(_))), "{}: {changes:?}", target.name);
    }
}

#[test]
fn a_command_to_one_of_the_cycles_own_targets_is_rejected_as_read_only() {
    let mut rig = Rig::new(clamp());
    rig.step();
    for name in bus_target::ALL.iter().filter(|name| **name != EXCHANGE_FAILED) {
        let id = rig.send(name, Value::whole(0));
        rig.step();
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::ReadOnly)), "{name}");
    }
}

#[test]
fn missed_periods_are_counted_in_the_state() {
    let mut rig = Rig::new(clamp());
    rig.cycle.step(WakeUp { missed: 3, ..WakeUp::ON_TIME });
    rig.read();
    assert_eq!(rig.reading("bus.overruns").value, Value::whole(3));
}

#[test]
fn a_count_of_the_cycles_own_stops_at_the_largest_whole_number_of_32_bits() {
    let mut rig = Rig::new(clamp());
    for missed in [i32::MAX as u64, 1, u64::MAX] {
        rig.cycle.step(WakeUp { missed, ..WakeUp::ON_TIME });
        rig.read();
        assert_eq!(rig.reading("bus.overruns").value, Value::whole(i32::MAX));
    }
}

#[test]
fn a_period_takes_every_queued_command_and_the_queue_holds_no_more_than_one_period_takes() {
    let config = RealtimeConfig {
        max_commands_per_period: 4,
        ..RealtimeConfig::default()
    };
    let mut rig = Rig::start(clamp(), clamp_ring(), &config).unwrap();
    rig.step();
    let target = rig.port.description.target("Lamp").unwrap();
    let submit = |rig: &mut Rig, ids: std::ops::Range<u64>| -> Vec<u64> {
        let command = |id| ethercat_port::Command { id, target, value: ON };
        ids.filter(|id| rig.port.commands.submit(command(*id)).is_ok()).collect()
    };
    let first = submit(&mut rig, 0..100);
    assert_eq!(first.len(), config.max_commands_per_period, "the rest was refused with Full");

    rig.step();
    let second = submit(&mut rig, 100..200);
    assert_eq!(second.len(), config.max_commands_per_period, "the period emptied the queue");
    rig.steps(2);
    for together in [first, second] {
        let periods: Vec<u64> = together.iter().map(|id| rig.outcomes[id].1).collect();
        assert!(together.iter().all(|id| rig.outcome(*id) == Some(Outcome::Applied)));
        assert!(periods.iter().all(|period| *period == periods[0]), "{periods:?}");
    }
}

#[test]
fn the_event_queue_holds_every_change_of_the_periods_the_front_end_may_leave_unprocessed() {
    let realtime = RealtimeConfig {
        max_unprocessed_periods: 5,
        ..RealtimeConfig::default()
    };
    let lost_after = |unread: u64| {
        let mut config = clamp();
        let flag = config.virtual_signal("Flag", false).read_only();
        let mut level = false;
        config.on_cycle("Toggle", move |io| {
            level = !level;
            io.set(flag, level);
        });
        let mut rig = Rig::start(config, clamp_ring(), &realtime).unwrap();
        rig.step();
        for _ in 0..unread {
            rig.cycle.step(WakeUp::ON_TIME);
        }
        rig.port.updates.wait().expect("the cycle is running").events_lost
    };
    let allowed = realtime.max_unprocessed_periods as u64;
    assert_eq!(lost_after(allowed), 0);
    assert_ne!(lost_after(allowed * 40), 0);
}

// -- cycle functions --

#[test]
fn cycle_functions_still_run_in_a_period_whose_exchange_failed() {
    let calls = Arc::new(AtomicU64::new(0));
    let counted = calls.clone();
    let mut config = clamp();
    config.on_cycle("Counter", move |_| {
        counted.fetch_add(1, Ordering::Relaxed);
    });
    let mut rig = Rig::new(config);
    rig.sim.set_failing(true);
    rig.steps(5);
    assert_eq!(calls.load(Ordering::Relaxed), 5);
}

/// The clamp with a lamp that is on while the clamp reads closed.
fn lamp_follows_closed() -> Config {
    let mut config = clamp();
    let (closed, lamp) = (config.input("Closed"), config.output("Lamp"));
    config.on_cycle("LampFollowsClosed", move |io| {
        io.set(lamp, io.read(closed) == Some(true));
    });
    config
}

#[test]
fn an_output_a_function_sets_from_an_input_follows_it_one_period_later() {
    let mut rig = Rig::new(lamp_follows_closed());
    rig.steps(2);
    rig.set_input(1, 0, true);
    rig.step();
    assert_eq!(rig.reading("Closed").value, ON);
    assert_eq!(rig.reading("Lamp").value, ON, "set in the period that read the input");
    assert_eq!(rig.sim.outputs(EL2008), [0], "not exchanged yet");
    rig.step();
    assert_eq!(rig.sim.outputs(EL2008), [LAMP]);

    rig.set_input(1, 0, false);
    rig.steps(2);
    assert_eq!(rig.sim.outputs(EL2008), [0]);
}

#[test]
fn an_input_that_is_not_known_reads_as_none_to_a_function() {
    let mut config = clamp();
    let closed = config.input("Closed");
    let known = config.virtual_signal("ClosedKnown", true).read_only();
    config.on_cycle("Watch", move |io| io.set(known, io.read(closed).is_some()));
    let mut rig = Rig::new(config);
    rig.sim.set_failing(true);
    rig.step();
    assert_eq!(rig.reading("ClosedKnown").value, OFF, "never exchanged");
    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(rig.reading("ClosedKnown").value, ON);
    rig.sim.set_failing(true);
    rig.step();
    assert_eq!(rig.reading("ClosedKnown").value, OFF, "stale");
}

#[test]
fn an_output_and_a_virtual_signal_are_known_to_a_function_while_the_exchange_fails() {
    let mut config = clamp();
    let (close, lamp) = (config.output("Close"), config.output("Lamp"));
    let request = config.virtual_signal("Request", true).read_only();
    config.on_cycle("Copy", move |io| io.set(lamp, io.read(close) && io.read(request)));
    let mut rig = Rig::new(config);
    rig.step();
    rig.send("Close", ON);
    rig.step();
    rig.sim.set_failing(true);
    rig.steps(2);
    assert_eq!(rig.reading("Lamp").value, ON);
}

#[test]
fn functions_run_in_the_order_added_and_the_last_set_wins() {
    let in_order = |first: bool, second: bool| {
        let mut config = clamp();
        let lamp = config.output("Lamp");
        config.on_cycle("First", move |io| io.set(lamp, first));
        config.on_cycle("Second", move |io| io.set(lamp, second));
        let mut rig = Rig::new(config);
        rig.steps(2);
        rig.sim.outputs(EL2008)
    };
    assert_eq!(in_order(true, false), [0]);
    assert_eq!(in_order(false, true), [LAMP]);
}

#[test]
fn a_function_reads_in_the_same_period_what_a_function_added_before_it_set() {
    let mut config = clamp();
    let closed = config.input("Closed");
    let seen = config.virtual_signal("Seen", false).read_only();
    let copied = config.virtual_signal("Copied", false).read_only();
    config.on_cycle("See", move |io| io.set(seen, io.read(closed) == Some(true)));
    config.on_cycle("Copy", move |io| io.set(copied, io.read(seen)));
    let mut rig = Rig::new(config);
    rig.step();
    rig.set_input(1, 0, true);
    rig.step();
    assert_eq!(rig.reading("Copied").value, ON);
}

/// The clamp with a lamp a function keeps off while the clamp reads closed.
fn lamp_off_while_closed() -> Config {
    let mut config = clamp();
    let (closed, lamp) = (config.input("Closed"), config.output("Lamp"));
    config.on_cycle("LampOff", move |io| {
        if io.read(closed) == Some(true) {
            io.set(lamp, false);
        }
    });
    config
}

#[test]
fn a_command_whose_target_a_cycle_function_then_sets_to_another_value_is_applied_and_the_function_wins() {
    let mut rig = Rig::new(lamp_off_while_closed());
    rig.sim.record();
    rig.step();
    rig.set_input(1, 0, true);
    let id = rig.send("Lamp", ON);
    rig.steps(3);

    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.reading("Lamp").value, OFF);
    assert!(
        rig.sim
            .recorded()
            .iter()
            .all(|image| image[usize::from(EL2008)] == [0]),
        "the lamp never went out on"
    );
}

#[test]
fn a_command_whose_target_a_cycle_function_then_sets_to_the_same_value_is_applied() {
    let mut rig = Rig::new(lamp_off_while_closed());
    rig.step();
    rig.set_input(1, 0, true);
    let id = rig.send("Lamp", OFF);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
}

#[test]
fn no_function_owns_an_output_a_command_is_applied_once_the_function_stops_setting_it() {
    let mut rig = Rig::new(lamp_off_while_closed());
    rig.step();
    rig.set_input(1, 0, true);
    rig.steps(2);
    rig.set_input(1, 0, false);
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.sim.outputs(EL2008), [LAMP]);
}

#[test]
fn an_analog_set_outside_the_outputs_range_is_refused_to_the_function() {
    let mut config = clamp();
    let light = config.number_output("Light");
    let refused = config.virtual_signal("Refused", false).read_only();
    config.on_cycle("Light", move |io| {
        let low = io.set(light, -1.0);
        let ok = io.set(light, 1234.0);
        io.set(refused, low == Err(Reason::OutOfRange) && ok == Ok(()));
    });
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert_eq!(rig.reading("Refused").value, ON);
    assert_eq!(rig.reading("Light").value, Value::whole(1234));
}

#[test]
fn a_terminals_counts_refuse_a_number_that_is_not_whole_whoever_gives_it() {
    for not_whole in [40.5, -0.5, f64::NAN] {
        let mut config = clamp();
        let light = config.number_output("Light");
        let refused = config.virtual_signal("Refused", false).read_only();
        config.on_cycle("NotWhole", move |io| {
            io.set(refused, io.set(light, not_whole) == Err(Reason::WrongValueKind));
        });
        let mut rig = Rig::new(config);
        rig.step();
        rig.send("Light", Value::whole(1234));
        let id = rig.send("Light", Value::Number(Some(not_whole)));
        rig.steps(2);
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::WrongValueKind)), "{not_whole}");
        assert_eq!(rig.reading("Refused").value, ON, "{not_whole}");
        assert_eq!(rig.reading("Light").value, Value::whole(1234), "{not_whole}");
    }
}

#[test]
fn a_command_that_is_not_whole_to_a_terminals_counts_reaches_no_on_command_function() {
    let mut config = clamp();
    let asked = config.virtual_signal("Asked", false).read_only();
    config.on_command("Asks", move |io, _| {
        io.set(asked, true);
        Ok(())
    });
    let mut rig = Rig::new(config);
    rig.step();
    let id = rig.send("Light", Value::Number(Some(40.5)));
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::WrongValueKind)));
    assert_eq!(rig.reading("Asked").value, OFF);
}

// -- on_command functions --

/// The clamp with a function that refuses every command to the lamp.
fn lamp_refused() -> Config {
    let mut config = clamp();
    let lamp = config.output("Lamp");
    config.on_command("NoLamp", move |_, command| match command.target == lamp.id() {
        true => Err(Refusal("the lamp is not a client's")),
        false => Ok(()),
    });
    config
}

#[test]
fn a_refusal_names_the_function_and_carries_its_reason() {
    let mut rig = Rig::new(lamp_refused());
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.steps(2);
    let function = rig.function("NoLamp");
    assert_eq!(
        rig.outcome(id),
        Some(Outcome::Rejected(Reason::Refused {
            function,
            why: "the lamp is not a client's"
        }))
    );
    assert_eq!(rig.sim.outputs(EL2008), [0]);
}

#[test]
fn the_first_refusal_ends_a_command_a_later_on_command_function_does_not_run_for_it() {
    let mut config = lamp_refused();
    let later_ran = config.virtual_signal("LaterRan", false).read_only();
    config.on_command("Later", move |io, _| {
        io.set(later_ran, true);
        Ok(())
    });
    let mut rig = Rig::new(config);
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.step();
    assert!(rig.refused_by(id, "NoLamp"));
    assert_eq!(rig.reading("LaterRan").value, OFF);

    rig.send("Close", ON);
    rig.step();
    assert_eq!(rig.reading("LaterRan").value, ON, "it runs for a command nothing refused");
}

#[test]
fn what_an_on_command_function_set_stays_when_a_later_one_refuses_the_command() {
    let mut config = clamp();
    let asked = config.virtual_signal("Asked", false).read_only();
    config.on_command("Earlier", move |io, _| {
        io.set(asked, true);
        Ok(())
    });
    config.on_command("Refuser", |_, _| Err(Refusal("no")));
    let mut rig = Rig::new(config);
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.step();
    assert!(rig.refused_by(id, "Refuser"));
    assert_eq!(rig.reading("Asked").value, ON);
}

#[test]
fn a_command_that_is_not_refused_is_applied_over_what_an_on_command_function_set_on_its_target() {
    let mut config = clamp();
    let lamp = config.output("Lamp");
    config.on_command("LampOff", move |io, command| {
        if command.target == lamp.id() {
            io.set(lamp, false);
        }
        Ok(())
    });
    let mut rig = Rig::new(config);
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.sim.outputs(EL2008), [LAMP]);
}

#[test]
fn a_functions_set_passes_no_on_command_function() {
    let mut config = lamp_refused();
    let lamp = config.output("Lamp");
    config.on_cycle("LampOn", move |io| io.set(lamp, true));
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert_eq!(rig.sim.outputs(EL2008), [LAMP]);
}

// -- conversions --

#[test]
fn a_function_reads_a_converted_input_converted() {
    let mut config = devices(CLAMP);
    let (opened, lamp) = (config.input("Opened"), config.output("Lamp"));
    config.on_cycle("LampFollowsOpened", move |io| {
        io.set(lamp, io.read(opened) == Some(true));
    });
    let mut rig = Rig::new(config);
    rig.step();
    assert_eq!(rig.reading("Lamp").value, ON, "the wire is low");
    rig.set_input(1, 1, true);
    rig.step();
    assert_eq!(rig.reading("Lamp").value, OFF);
}

#[test]
fn a_change_of_a_converted_input_is_reported_converted() {
    let mut rig = Rig::new(devices(CLAMP));
    rig.step();
    rig.set_input(1, 1, true);
    rig.step();
    rig.set_input(1, 1, false);
    rig.step();
    assert_eq!(rig.changes("Opened"), [OFF, ON]);
}

/// The clamp with its lamp on when the terminal's channel is low.
fn lamp_active_low() -> Config {
    devices(&CLAMP.replace("channel = 7", "channel = 7\nactive_low = true"))
}

#[test]
fn a_converted_output_drives_its_wire_converted_and_reads_back_as_set() {
    let mut rig = Rig::new(lamp_active_low());
    rig.step();
    let id = rig.send("Lamp", OFF);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.reading("Lamp").value, OFF);
    assert_eq!(rig.sim.outputs(EL2008), [LAMP]);
}

#[test]
fn a_converted_output_starts_at_what_its_wires_start_level_means() {
    let mut rig = Rig::new(lamp_active_low());
    rig.steps(2);
    assert_eq!(rig.sim.outputs(EL2008), [0]);
    assert_eq!(rig.reading("Lamp").value, ON);
}

#[test]
fn a_functions_set_of_a_converted_output_is_converted() {
    let mut config = lamp_active_low();
    let lamp = config.output("Lamp");
    config.on_cycle("LampOff", move |io| io.set(lamp, false));
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert_eq!(rig.sim.outputs(EL2008), [LAMP]);
}

#[test]
fn a_kind_in_the_file_that_its_terminal_does_not_offer_is_a_configuration_problem() {
    for not_offered in ["decimal", "digital"] {
        let text = CLAMP.replace("kind = \"number\"", &format!("kind = \"{not_offered}\""));
        let problems = binding_problems(&text);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("Light"), "{problems:?}");
    }
}

#[test]
fn active_low_on_a_signal_that_is_not_digital_is_a_configuration_problem() {
    let text = CLAMP.replace("kind = \"number\"", "kind = \"number\"\nactive_low = true");
    let problems = binding_problems(&text);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Light"), "{problems:?}");
}

#[test]
fn an_active_low_that_is_not_a_boolean_is_refused() {
    let text = CLAMP.replace("active_low = true", "active_low = 1");
    let Err(LoadError(problems)) = Machine::parse(&text) else {
        panic!("the machine file loads");
    };
    assert!(problems[0].contains("Opened"), "{problems:?}");
}

#[test]
fn a_second_conversion_on_one_signal_is_a_configuration_problem() {
    let mut config = devices(CLAMP);
    let opened = config.input("Opened");
    config.convert(opened, Inverted);
    let problems = problems(config);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Opened"), "{problems:?}");
}

#[test]
fn a_conversion_on_a_virtual_signal_is_a_configuration_problem() {
    let mut config = devices(CLAMP);
    config.virtual_signal("Busy", false).read_only();
    let busy = config.input("Busy");
    config.convert(busy, Inverted);
    let problems = problems(config);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Busy"), "{problems:?}");
}

// -- limits a machine states --

/// The clamp with its light limited to `limits`, in counts.
fn light_limited(limits: Limits) -> Config {
    let mut config = devices(CLAMP);
    let light = config.number_output("Light");
    config.limit(light, Quantity::Value, limits);
    config
}

/// The limits of the light's counts, as the description of a configuration gives them.
fn light_limits(config: Config) -> Limits {
    let rig = Rig::new(config);
    let description = &rig.port.description;
    let light = &description.targets[usize::from(description.target("Light").unwrap())];
    light.limits_of(Quantity::Value).expect("the light has limits")
}

#[test]
fn stated_limits_are_described_narrowed_to_what_the_device_declared() {
    let declared = light_limits(devices(CLAMP));
    let half = declared.max.unwrap() / 2.0;
    let stated = Limits {
        min: declared.min.map(|min| min - 1.0),
        max: Some(half),
    };
    assert_eq!(
        light_limits(light_limited(stated)),
        Limits {
            min: declared.min,
            max: Some(half)
        }
    );
}

#[test]
fn a_command_outside_the_stated_limits_is_rejected_as_out_of_range() {
    let limit = 1000;
    let mut rig = Rig::new(light_limited(Limits { min: None, max: Some(limit.into()) }));
    rig.step();
    let at = rig.send("Light", Value::whole(limit));
    let beyond = rig.send("Light", Value::whole(limit + 1));
    rig.steps(2);
    assert_eq!(rig.outcome(at), Some(Outcome::Applied));
    assert_eq!(rig.outcome(beyond), Some(Outcome::Rejected(Reason::OutOfRange)));
}

#[test]
fn stated_limits_that_leave_none_of_the_devices_values_are_a_configuration_problem() {
    let declared = light_limits(devices(CLAMP));
    let above = Limits {
        min: declared.max.map(|max| max + 1.0),
        max: None,
    };
    let problems = problems(light_limited(above));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Light"), "{problems:?}");
}

#[test]
fn limits_stated_twice_for_one_quantity_are_a_configuration_problem() {
    let mut config = light_limited(Limits::between(0, 10));
    let light = config.number_output("Light");
    config.limit(light, Quantity::Value, Limits::between(0, 5));
    let problems = problems(config);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("Light"), "{problems:?}");
}

// -- virtual signals --

#[test]
fn a_clients_write_to_a_virtual_signal_that_is_not_client_writable_is_refused() {
    let mut config = clamp();
    config.virtual_signal("Busy", false).read_only();
    let mut rig = Rig::new(config);
    rig.step();
    let id = rig.send("Busy", ON);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::ReadOnly)));
    assert_eq!(rig.reading("Busy").value, OFF);
}

#[test]
fn a_clients_write_to_a_writable_virtual_signal_is_applied_and_a_function_reads_it_that_period() {
    let mut config = clamp();
    let lamp = config.output("Lamp");
    let request = config.virtual_signal("LampRequest", false).client_writable();
    config.on_cycle("Lamp", move |io| io.set(lamp, io.read(request)));
    let mut rig = Rig::new(config);
    rig.step();
    let id = rig.send("LampRequest", ON);
    rig.step();
    let period = rig.state.as_ref().unwrap().period;
    assert_eq!(rig.outcomes[&id], (Outcome::Applied, period));
    assert_eq!(rig.reading("LampRequest").value, ON);
    assert_eq!(rig.reading("Lamp").value, ON);
}

#[test]
fn a_clients_write_to_a_writable_virtual_signal_passes_the_on_command_functions() {
    let mut config = clamp();
    let request = config.virtual_signal("Request", false).client_writable();
    config.on_command("NoRequest", move |_, command| match command.target == request.id() {
        true => Err(Refusal("not now")),
        false => Ok(()),
    });
    let mut rig = Rig::new(config);
    rig.step();
    let id = rig.send("Request", ON);
    rig.step();
    assert!(rig.refused_by(id, "NoRequest"));
    assert_eq!(rig.reading("Request").value, OFF);
}

#[test]
fn a_virtual_signal_shows_to_a_client_as_an_output_when_writable_and_as_an_input_when_not() {
    let mut config = clamp();
    config.virtual_signal("Writable", false).client_writable();
    config.virtual_signal("ReadOnly", false).read_only();
    let rig = Rig::new(config);
    let description = &rig.port.description;
    let target = |name: &str| &description.targets[usize::from(description.target(name).unwrap())];
    assert!(target("Writable").writable);
    assert!(!target("ReadOnly").writable);
    for name in ["Writable", "ReadOnly", "bus.exchange_failed"] {
        assert_eq!(target(name).origin, Origin::Virtual, "{name}");
    }
    for name in ["Closed", "Lamp"] {
        assert_eq!(target(name).origin, Origin::Wired, "{name}");
    }
}

#[test]
fn a_virtual_signal_starts_at_its_initial_value_and_is_reported_when_a_function_changes_it() {
    let mut config = clamp();
    let closed = config.input("Closed");
    let seen = config.virtual_signal("Seen", true).read_only();
    config.on_cycle("Watch", move |io| io.set(seen, io.read(closed) != Some(true)));
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert_eq!(rig.reading("Seen").value, ON);
    rig.set_input(1, 0, true);
    rig.steps(2);
    rig.set_input(1, 0, false);
    rig.steps(2);
    assert_eq!(rig.changes("Seen"), [OFF, ON]);
}

#[test]
fn a_number_a_client_writes_is_read_by_a_function_that_period_and_a_function_sets_one() {
    let mut config = clamp();
    let given = config.virtual_signal("Given", 5).client_writable();
    let doubled = config.virtual_signal("Doubled", 0).read_only();
    config.on_cycle("Double", move |io| io.set(doubled, io.read(given) * 2).unwrap());
    let mut rig = Rig::new(config);
    rig.step();
    assert_eq!(rig.reading("Doubled").value, Value::whole(10));
    let id = rig.send("Given", Value::whole(-70_000));
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.reading("Given").value, Value::whole(-70_000));
    assert_eq!(rig.reading("Doubled").value, Value::whole(-140_000));
}

#[test]
fn a_whole_number_of_a_function_block_takes_every_one_of_32_bits_and_no_other_number() {
    let mut config = clamp();
    let given = config.virtual_signal("Given", 5).client_writable();
    let seen = config.virtual_signal("Seen", 0).read_only();
    config.on_cycle("See", move |io| io.set(seen, io.read(given)).unwrap());
    let mut rig = Rig::new(config);
    rig.step();
    for whole in [i32::MIN, i32::MAX] {
        let id = rig.send("Given", Value::whole(whole));
        rig.step();
        assert_eq!(rig.outcome(id), Some(Outcome::Applied), "{whole}");
        assert_eq!(rig.reading("Seen").value, Value::whole(whole));
    }
    for (other, why) in [
        (40.5, Reason::WrongValueKind),
        (f64::from(i32::MAX) + 1.0, Reason::OutOfRange),
        (f64::from(i32::MIN) - 1.0, Reason::OutOfRange),
    ] {
        let id = rig.send("Given", Value::Number(Some(other)));
        rig.step();
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(why)), "{other}");
        assert_eq!(rig.reading("Seen").value, Value::whole(i32::MAX), "{other}");
    }
}

#[test]
fn a_number_shows_to_a_client_as_writable_or_not_and_refuses_a_write_or_a_level_accordingly() {
    let mut config = clamp();
    config.virtual_signal("Writable", 0).client_writable();
    config.virtual_signal("ReadOnly", 0).read_only();
    let mut rig = Rig::new(config);
    let description = &rig.port.description;
    let kind = |name: &str| {
        let of = &description.targets[usize::from(description.target(name).unwrap())];
        (of.kind, of.writable)
    };
    assert_eq!(kind("Writable"), (TargetKind::Number, true));
    assert_eq!(kind("ReadOnly"), (TargetKind::Number, false));
    rig.step();
    let to_read_only = rig.send("ReadOnly", Value::whole(1));
    let a_level = rig.send("Writable", ON);
    rig.step();
    assert_eq!(rig.outcome(to_read_only), Some(Outcome::Rejected(Reason::ReadOnly)));
    assert_eq!(rig.outcome(a_level), Some(Outcome::Rejected(Reason::WrongValueKind)));
}

#[test]
fn a_number_that_changes_is_an_event_and_one_set_to_what_it_held_is_not() {
    let mut config = clamp();
    let pairs = config.virtual_signal("Pairs", 0).read_only();
    let mut periods = 0;
    config.on_cycle("Count", move |io| {
        periods += 1;
        io.set(pairs, periods / 2).unwrap();
    });
    let mut rig = Rig::new(config);
    rig.steps(5);
    assert_eq!(rig.reading("Pairs").value, Value::whole(2));
    assert_eq!(rig.changes("Pairs"), [Value::whole(1), Value::whole(2)]);
}

#[test]
fn a_number_outside_the_limits_stated_for_it_is_rejected_to_a_client_and_refused_to_a_function() {
    let mut config = clamp();
    let given = config.virtual_signal("Given", 5).client_writable();
    config.limit(given, Quantity::Value, Limits::between(0, 10));
    let refused = config.virtual_signal("Refused", false).read_only();
    config.on_cycle("Beyond", move |io| io.set(refused, io.set(given, 11).is_err()));
    let mut rig = Rig::new(config);
    let description = &rig.port.description;
    let stated = &description.targets[usize::from(description.target("Given").unwrap())];
    assert_eq!(stated.limits_of(Quantity::Value), Some(Limits::between(0, 10)));
    rig.step();
    assert_eq!(rig.reading("Refused").value, ON);
    assert_eq!(rig.reading("Given").value, Value::whole(5));
    let within = rig.send("Given", Value::whole(10));
    let beyond = rig.send("Given", Value::whole(-1));
    rig.step();
    assert_eq!(rig.outcome(within), Some(Outcome::Applied));
    assert_eq!(rig.outcome(beyond), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(rig.reading("Given").value, Value::whole(10));
}

#[test]
fn a_number_that_starts_outside_its_limits_and_limits_of_another_quantity_are_reported_at_start() {
    let mut config = clamp();
    let starts_outside = config.virtual_signal("StartsOutside", 11).read_only();
    config.limit(starts_outside, Quantity::Value, Limits::between(0, 10));
    assert_eq!(problems(config).len(), 1);

    let mut config = clamp();
    let number = config.virtual_signal("Number", 0).read_only();
    config.limit(number, Quantity::Speed, Limits::between(0, 10));
    assert_eq!(problems(config).len(), 1);
}

#[test]
fn a_virtual_number_is_a_written_one_to_a_client_that_writes_it_and_a_measurement_without_events_otherwise() {
    let mut config = clamp();
    let given = config.virtual_signal("Given", 1.5).client_writable();
    let halved = config.virtual_signal("Halved", 0.0).read_only();
    config.on_cycle("Halve", move |io| io.set(halved, io.read(given) / 2.0).unwrap());
    let mut rig = Rig::new(config);
    let description = &rig.port.description;
    let kind = |name: &str| {
        let of = &description.targets[usize::from(description.target(name).unwrap())];
        (of.kind, of.writable, of.measured)
    };
    assert_eq!(kind("Given"), (TargetKind::Number, true, false));
    assert_eq!(kind("Halved"), (TargetKind::Number, false, true));
    rig.step();
    assert_eq!(rig.reading("Halved").value, Value::Number(Some(0.75)));
    let id = rig.send("Given", Value::Number(Some(12.5)));
    let to_read_only = rig.send("Halved", Value::Number(Some(1.0)));
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.outcome(to_read_only), Some(Outcome::Rejected(Reason::ReadOnly)));
    assert_eq!(rig.reading("Halved").value, Value::Number(Some(6.25)));
    assert_eq!(rig.changes("Given"), [Value::Number(Some(12.5))]);
    assert_eq!(rig.changes("Halved"), []);
}

#[test]
fn a_value_that_is_no_finite_number_is_rejected_to_a_client_and_refused_to_a_function() {
    for no_number in [f64::NAN, f64::INFINITY] {
        let mut config = clamp();
        // Without limits, so that nothing but the value itself refuses it.
        let given = config.virtual_signal("Given", 1.5).client_writable();
        let measured = config.virtual_signal("Measured", 2.5).read_only();
        let refused = config.virtual_signal("Refused", false).read_only();
        config.on_cycle("NoNumber", move |io| {
            io.set(refused, io.set(given, no_number).is_err() && io.set(measured, no_number).is_err());
        });
        let mut rig = Rig::new(config);
        let id = rig.send("Given", Value::Number(Some(no_number)));
        rig.steps(2);
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::OutOfRange)), "{no_number}");
        assert_eq!(rig.reading("Refused").value, ON, "{no_number}");
        assert_eq!(rig.reading("Given").value, Value::Number(Some(1.5)));
        assert_eq!(rig.reading("Measured").value, Value::Number(Some(2.5)));
    }
}

#[test]
fn a_virtual_number_is_held_to_limits_with_decimals_whoever_writes_it() {
    let mut config = clamp();
    let given = config.virtual_signal("Given", 1.5).client_writable();
    let measured = config.virtual_signal("Measured", 1.5).read_only();
    config.limit(given, Quantity::Value, Limits::between(0, 37.5));
    config.limit(measured, Quantity::Value, Limits::between(0, 37.5));
    let refused = config.virtual_signal("Refused", false).read_only();
    config.on_cycle("Beyond", move |io| io.set(refused, io.set(measured, 37.6).is_err()));
    let mut rig = Rig::new(config);
    let (at, beyond) = (rig.send("Given", Value::Number(Some(37.5))), rig.send("Given", Value::Number(Some(37.6))));
    rig.steps(2);
    assert_eq!(rig.outcome(at), Some(Outcome::Applied));
    assert_eq!(rig.outcome(beyond), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(rig.reading("Refused").value, ON);
}

#[test]
fn a_limit_that_is_no_finite_number_is_reported_at_start() {
    let mut config = clamp();
    let given = config.virtual_signal("Given", 0.0).client_writable();
    config.limit(given, Quantity::Value, Limits::between(0, f64::NAN));
    assert_eq!(problems(config).len(), 1);
}

// -- sequences --

#[test]
fn a_sequence_runs_from_wait_to_wait_one_poll_per_period_and_ends() {
    let mut config = clamp();
    let lamp = config.output("Lamp");
    let closed = config.input("Closed");
    config.sequence("Blink", async move |io| {
        io.until(|io| io.read(closed) == Some(true)).await;
        io.set(lamp, true);
        io.wait_cycles(3).await;
        io.set(lamp, false);
    });
    let mut rig = Rig::new(config);
    rig.sim.record();
    rig.steps(3);
    rig.set_input(1, 0, true);
    rig.steps(8);
    let lit: Vec<usize> = (0..rig.sim.recorded().len())
        .filter(|&exchange| rig.sim.recorded()[exchange][usize::from(EL2008)] == [LAMP])
        .collect();
    // The input shows in the fourth exchange; the image set in that period goes out in the fifth.
    assert_eq!(lit, [4, 5, 6]);
}

#[test]
fn a_sequence_runs_at_its_place_among_the_cycle_functions() {
    let mut config = clamp();
    let lamp = config.output("Lamp");
    config.on_cycle("Before", move |io| io.set(lamp, false));
    config.sequence("On", async move |io| {
        loop {
            io.set(lamp, true);
            io.next_cycle().await;
        }
    });
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert_eq!(rig.sim.outputs(EL2008), [LAMP]);
}

// -- interlocks --

#[test]
fn an_interlock_never_lets_both_members_on_and_allows_switching_in_one_period() {
    let mut rig = Rig::new(clamp());
    rig.sim.record();
    rig.step();
    rig.send("Close", ON);
    rig.step();
    let both = rig.send("Open", ON);
    rig.step();
    assert!(rig.refused_by(both, CLAMP_VALVES));

    let off = rig.send("Close", OFF);
    let on = rig.send("Open", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(off), Some(Outcome::Applied));
    assert_eq!(rig.outcome(on), Some(Outcome::Applied));
    let both_on = |image: &Vec<Vec<u8>>| image[usize::from(EL2008)][0] & 0b11 == 0b11;
    assert!(!rig.sim.recorded().iter().any(both_on));
    assert_eq!(rig.sim.outputs(EL2008), [0b10]);
}

// -- change events and conditions --

#[test]
fn a_level_that_changes_is_reported_once_with_the_period_it_changed_in() {
    let mut rig = Rig::new(clamp());
    rig.steps(2);
    rig.set_input(1, 0, true);
    rig.steps(3);
    assert_eq!(rig.changes("Closed"), [ON]);
    assert_eq!(rig.change_periods("Closed"), [3]);
}

#[test]
fn a_function_acts_on_the_bus_s_exchange_failed_signal() {
    let mut config = clamp();
    let lamp = config.output("Lamp");
    let failed = config.input("bus.exchange_failed");
    config.on_cycle("LampOff", move |io| {
        if io.read(failed) == Some(true) {
            io.set(lamp, false);
        }
    });
    let mut rig = Rig::new(config);
    rig.step();
    rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.reading("Lamp").value, ON);

    rig.sim.set_failing(true);
    rig.steps(2);
    assert_eq!(rig.reading("Lamp").value, OFF);
}

#[test]
fn a_condition_stays_fresh_while_the_exchange_fails() {
    let mut rig = Rig::new(clamp());
    rig.steps(2);
    rig.sim.set_failing(true);
    rig.steps(3);
    let failed = rig.reading("bus.exchange_failed");
    assert_eq!((failed.value, failed.fresh_at), (ON, Some(5)));
    assert_eq!(rig.reading("Closed").fresh_at, Some(2));
}

#[test]
fn writing_a_condition_is_refused() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let id = rig.send("bus.exchange_failed", ON);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::ReadOnly)));
}

#[test]
fn two_targets_with_one_name_stop_the_start() {
    let text = format!("{CLAMP}\n[signal.\"bus.exchange_failed\"]\ndevice = 1\nchannel = 3\n");
    let problems = binding_problems(&text);
    assert!(
        problems.iter().any(|p| p.contains("bus.exchange_failed")),
        "{problems:?}"
    );
}

/// An EL1008 by its identity whose process image has another size.
struct Oversized(SimTerminal);

impl SimDevice for Oversized {
    fn identity(&self) -> Identity {
        self.0.identity()
    }
    fn image_sizes(&self) -> (usize, usize) {
        (2, 0)
    }
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.0.sdo_read(index, sub)
    }
    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: std::time::Duration) {}
}

#[test]
fn a_device_that_cant_work_with_the_image_the_ring_grants_stops_the_start_naming_it() {
    let mut ring = clamp_ring();
    ring[1] = Box::new(Oversized(SimTerminal::new("EL1008")));
    let Err(StartError::Bus(message)) = Rig::start(clamp(), ring, &RealtimeConfig::default())
    else {
        panic!("expected the start to fail on the bus")
    };
    assert!(message.contains("position 1"), "{message}");
}

// -- client-held guards --

fn closed_clamp() -> Rig {
    let mut rig = Rig::new(clamp());
    rig.step();
    rig.send("Close", ON);
    rig.set_input(1, 0, true);
    rig.steps(2);
    rig
}

#[test]
fn a_held_guard_whose_condition_is_met_refuses_commands_naming_the_guard() {
    let mut rig = closed_clamp();
    let apply = rig.send(KEEP_CLOSED, ON);
    rig.step();
    assert_eq!(rig.outcome(apply), Some(Outcome::Applied));
    assert_eq!(rig.reading(KEEP_CLOSED).value, ON);

    let open = rig.send("Close", OFF);
    rig.step();
    assert!(rig.refused_by(open, KEEP_CLOSED));
}

#[test]
fn a_held_guard_whose_condition_is_not_met_stays_inactive() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let apply = rig.send(KEEP_CLOSED, ON);
    rig.step();
    assert!(rig.refused_by(apply, KEEP_CLOSED));
    assert_eq!(rig.reading(KEEP_CLOSED).value, OFF);
    let lamp = rig.send("Close", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(lamp), Some(Outcome::Applied));
}

#[test]
fn a_held_guard_applied_after_a_command_that_breaks_its_condition_is_rejected() {
    let mut rig = closed_clamp();
    let release = rig.send("Close", OFF);
    let apply = rig.send(KEEP_CLOSED, ON);
    rig.steps(2);
    assert_eq!(rig.outcome(release), Some(Outcome::Applied));
    assert!(rig.refused_by(apply, KEEP_CLOSED));
}

#[test]
fn applying_an_applied_guard_or_releasing_a_free_one_is_rejected() {
    let mut rig = closed_clamp();
    let release = rig.send(KEEP_CLOSED, OFF);
    let first = rig.send(KEEP_CLOSED, ON);
    let second = rig.send(KEEP_CLOSED, ON);
    rig.step();
    assert!(rig.refused_by(release, KEEP_CLOSED));
    assert_eq!(rig.outcome(first), Some(Outcome::Applied));
    assert!(rig.refused_by(second, KEEP_CLOSED));
}

#[test]
fn releasing_a_refusing_guard_changes_no_output_and_refused_commands_stay_refused() {
    let mut rig = closed_clamp();
    rig.send(KEEP_CLOSED, ON);
    rig.step();
    rig.send("Close", OFF);
    rig.send("Open", ON);
    rig.step();
    rig.sim.record();
    let release = rig.send(KEEP_CLOSED, OFF);
    rig.steps(3);
    assert_eq!(rig.outcome(release), Some(Outcome::Applied));
    assert!(
        rig.sim
            .recorded()
            .iter()
            .all(|image| image[usize::from(EL2008)] == [0b01])
    );
}

// -- determinism --

fn scenario() -> Vec<Vec<Vec<u8>>> {
    let mut rig = Rig::new(clamp());
    rig.sim.record();
    rig.step();
    rig.send("Close", ON);
    rig.send("Light", Value::whole(1234));
    rig.steps(3);
    rig.set_input(1, 0, true);
    rig.send(KEEP_CLOSED, ON);
    rig.send("Lamp", ON);
    rig.steps(3);
    rig.sim.recorded()
}

#[test]
fn two_runs_of_one_scenario_produce_the_same_output_images() {
    let first = scenario();
    assert!(!first.is_empty());
    assert_eq!(first, scenario());
}
