mod common;

use common::{
    CLAMP, CLAMP_VALVES, EL2008, EL4002, KEEP_CLOSED, Rig, clamp, clamp_ring, clamp_without_its_coupler, devices,
};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_machine_file::Machine;
use ethercat_port::bus_target::{self, EXCHANGE_FAILED};
use ethercat_port::{Limits, NotReached, Origin, Outcome, Quantity, Reason, TargetKind, Value};
use ethercat_realtime::*;
use proptest::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const ON: Value = Value::Boolean(true);
const OFF: Value = Value::Boolean(false);

/// The bit of the clamp's lamp in the EL2008's output byte.
const LAMP: u8 = 0b1000_0000;

// -- machine file --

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
    let text =
        clamp_without_its_coupler().replace("period_us = 1000", "period_us = 1000\nallow_undeclared_devices = true");
    let mut rig = Rig::new(devices(&text));
    assert!(rig.port.description.ring_mismatches.is_empty());

    rig.step();
    let lamp = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(lamp), Some(Outcome::Applied));
}

// -- a group of commands --

/// Every order of accepted and refused commands in two submissions of up to three, the second one
/// right behind the first. A submission of one is a command sent alone.
#[test]
fn a_command_is_rejected_when_an_earlier_one_of_its_group_was_and_whatever_came_of_any_other() {
    const NAMES: [&str; 6] = ["A", "B", "C", "D", "E", "F"];
    let mut config = clamp();
    for name in NAMES {
        config.virtual_signal(name, 0).client_writable();
    }
    let mut rig = Rig::new(config);
    rig.step();
    let sizes = (1..=3).flat_map(|first| (1..=3).map(move |second| (first, second)));
    let cases = sizes.flat_map(|sizes| (0..1 << (sizes.0 + sizes.1)).map(move |accepted: usize| (sizes, accepted)));
    for (value, ((first, second), accepted)) in (1..).zip(cases) {
        let is_accepted = |place: usize| accepted >> place & 1 == 1;
        // A level is no value of a number.
        let commands: Vec<(&str, Value)> = (0..first + second)
            .map(|place| (NAMES[place], if is_accepted(place) { Value::Integer(value) } else { ON }))
            .collect();
        let before = NAMES.map(|name| rig.reading(name).value);
        let ids: Vec<_> = [&commands[..first], &commands[first..]]
            .into_iter()
            .flat_map(|group| match group {
                [(name, value)] => vec![rig.send(name, *value)],
                group => rig.send_group(group),
            })
            .collect();
        rig.step();
        for (place, id) in ids.into_iter().enumerate() {
            let its_first = if place < first { 0 } else { first };
            let expected = match (its_first..place).all(is_accepted) {
                false => Outcome::Rejected(Reason::EarlierOfGroupRejected),
                true if is_accepted(place) => Outcome::Applied,
                true => Outcome::Rejected(Reason::WrongValueKind),
            };
            let case = format!("command {place} of {first} and {second}, accepted {accepted:b}");
            assert_eq!(rig.outcome(id), Some(expected), "{case}");
            let now = if expected == Outcome::Applied { Value::Integer(value) } else { before[place] };
            assert_eq!(rig.reading(NAMES[place]).value, now, "{case}");
        }
    }
}

#[test]
fn analog_outputs_reach_the_terminal_and_out_of_range_counts_are_refused() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let ok = rig.send("Light", Value::Integer(16384));
    let low = rig.send("Light", Value::Integer(-1));
    let digital = rig.send("Light", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(ok), Some(Outcome::Applied));
    assert_eq!(rig.outcome(low), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(rig.outcome(digital), Some(Outcome::Rejected(Reason::WrongValueKind)));
    assert_eq!(rig.sim.outputs(EL4002), [0, 0, 0x00, 0x40]);
}

#[test]
fn inputs_are_decoded_with_their_polarity() {
    let mut rig = Rig::new(clamp());
    rig.set_input(1, 0, true);
    rig.step();
    assert_eq!(rig.reading("Closed").value, ON);
    assert_eq!(rig.reading("Opened").value, ON, "active low: a low channel reads true");
    rig.set_input(1, 1, true);
    rig.step();
    assert_eq!(rig.reading("Opened").value, OFF);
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
    assert_eq!(rig.outcome(lamp), Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::RingMismatch))));
    assert_eq!(rig.outcome(guard), Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::RingMismatch))));
    assert_eq!(rig.sim.exchanges(), 0, "the ring stays in PRE-OP");
}

/// A device that fails the start when it is asked for SAFE-OP, and counts its exchanges.
struct KeptInPreOp {
    exchanges: Arc<AtomicU64>,
}

impl SimDevice for KeptInPreOp {
    fn identity(&self) -> Identity {
        Identity { name: "KeptInPreOp".into(), vendor: 0, product: 0, revision: 0 }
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
    ring.push(Box::new(KeptInPreOp { exchanges: exchanges.clone() }));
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
    assert_eq!(rig.outcome(lamp), Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::RingMismatch))));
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
fn a_command_to_one_of_the_cycles_own_targets_is_rejected_as_read_only() {
    let mut rig = Rig::new(clamp());
    rig.step();
    for name in bus_target::ALL.iter().filter(|name| **name != EXCHANGE_FAILED) {
        let id = rig.send(name, Value::Integer(0));
        rig.step();
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::ReadOnly)), "{name}");
    }
}

#[test]
fn a_period_reads_every_queued_command_and_the_queue_holds_no_more_than_one_period_reads() {
    let config = RealtimeConfig { max_commands_per_period: 4, ..RealtimeConfig::default() };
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
    let realtime = RealtimeConfig { max_unprocessed_periods: 5, ..RealtimeConfig::default() };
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
    assert!(rig.sim.recorded().iter().all(|image| image[usize::from(EL2008)] == [0]), "the lamp never went out on");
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
    let light = config.integer_output("Light");
    let refused = config.virtual_signal("Refused", false).read_only();
    config.on_cycle("Light", move |io| {
        let low = io.set(light, -1);
        let ok = io.set(light, 1234);
        io.set(refused, low == Err(Reason::OutOfRange) && ok == Ok(()));
    });
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert_eq!(rig.reading("Refused").value, ON);
    assert_eq!(rig.reading("Light").value, Value::Integer(1234));
}

#[test]
fn a_terminals_counts_refuse_a_float_also_one_without_decimals() {
    for float in [40.0, 40.5, f64::NAN] {
        let mut rig = Rig::new(clamp());
        rig.step();
        rig.send("Light", Value::Integer(1234));
        let id = rig.send("Light", Value::Float(Some(float)));
        rig.steps(2);
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::WrongValueKind)), "{float}");
        assert_eq!(rig.reading("Light").value, Value::Integer(1234), "{float}");
    }
}

#[test]
fn a_command_of_another_kind_than_its_targets_reaches_no_on_command_function() {
    let mut config = clamp();
    let asked = config.virtual_signal("Asked", false).read_only();
    config.on_command("Asks", move |io, _| {
        io.set(asked, true);
        Ok(())
    });
    let mut rig = Rig::new(config);
    rig.step();
    let id = rig.send("Light", Value::Float(Some(40.5)));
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
        Some(Outcome::Rejected(Reason::Refused { function, why: "the lamp is not a client's" }))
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

// -- limits a machine states --

/// The clamp with its light limited to `limits`, in counts.
fn light_limited(limits: Limits) -> Config {
    let mut config = devices(CLAMP);
    let light = config.integer_output("Light");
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
    let stated = Limits { min: declared.min.map(|min| min - 1.0), max: Some(half) };
    assert_eq!(light_limits(light_limited(stated)), Limits { min: declared.min, max: Some(half) });
}

#[test]
fn a_command_outside_the_stated_limits_is_rejected_as_out_of_range() {
    let limit = 1000;
    let mut rig = Rig::new(light_limited(Limits { min: None, max: Some(limit as f64) }));
    rig.step();
    let at = rig.send("Light", Value::Integer(limit));
    let beyond = rig.send("Light", Value::Integer(limit + 1));
    rig.steps(2);
    assert_eq!(rig.outcome(at), Some(Outcome::Applied));
    assert_eq!(rig.outcome(beyond), Some(Outcome::Rejected(Reason::OutOfRange)));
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
    let setpoint = config.virtual_signal("Setpoint", 5).client_writable();
    let doubled = config.virtual_signal("Doubled", 0).read_only();
    config.on_cycle("Double", move |io| io.set(doubled, io.read(setpoint) * 2).unwrap());
    let mut rig = Rig::new(config);
    rig.step();
    assert_eq!(rig.reading("Doubled").value, Value::Integer(10));
    let id = rig.send("Setpoint", Value::Integer(-70_000));
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.reading("Setpoint").value, Value::Integer(-70_000));
    assert_eq!(rig.reading("Doubled").value, Value::Integer(-140_000));
}

#[test]
fn an_integer_of_a_function_block_takes_every_one_of_64_bits_and_no_float() {
    let mut config = clamp();
    let setpoint = config.virtual_signal("Setpoint", 5).client_writable();
    let seen = config.virtual_signal("Seen", 0).read_only();
    config.on_cycle("See", move |io| io.set(seen, io.read(setpoint)).unwrap());
    let mut rig = Rig::new(config);
    rig.step();
    for integer in [i64::MIN, i64::MAX] {
        let id = rig.send("Setpoint", Value::Integer(integer));
        rig.step();
        assert_eq!(rig.outcome(id), Some(Outcome::Applied), "{integer}");
        assert_eq!(rig.reading("Seen").value, Value::Integer(integer));
    }
    for float in [40.0, 40.5] {
        let id = rig.send("Setpoint", Value::Float(Some(float)));
        rig.step();
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::WrongValueKind)), "{float}");
        assert_eq!(rig.reading("Seen").value, Value::Integer(i64::MAX), "{float}");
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
    assert_eq!(kind("Writable"), (TargetKind::Integer, true));
    assert_eq!(kind("ReadOnly"), (TargetKind::Integer, false));
    rig.step();
    let to_read_only = rig.send("ReadOnly", Value::Integer(1));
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
    assert_eq!(rig.reading("Pairs").value, Value::Integer(2));
    assert_eq!(rig.changes("Pairs"), [Value::Integer(1), Value::Integer(2)]);
}

#[test]
fn a_number_outside_the_limits_stated_for_it_is_rejected_to_a_client_and_refused_to_a_function() {
    let mut config = clamp();
    let setpoint = config.virtual_signal("Setpoint", 5).client_writable();
    config.limit(setpoint, Quantity::Value, Limits::between(0, 10));
    let refused = config.virtual_signal("Refused", false).read_only();
    config.on_cycle("Beyond", move |io| io.set(refused, io.set(setpoint, 11).is_err()));
    let mut rig = Rig::new(config);
    let description = &rig.port.description;
    let stated = &description.targets[usize::from(description.target("Setpoint").unwrap())];
    assert_eq!(stated.limits_of(Quantity::Value), Some(Limits::between(0, 10)));
    rig.step();
    assert_eq!(rig.reading("Refused").value, ON);
    assert_eq!(rig.reading("Setpoint").value, Value::Integer(5));
    let within = rig.send("Setpoint", Value::Integer(10));
    let beyond = rig.send("Setpoint", Value::Integer(-1));
    rig.step();
    assert_eq!(rig.outcome(within), Some(Outcome::Applied));
    assert_eq!(rig.outcome(beyond), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(rig.reading("Setpoint").value, Value::Integer(10));
}

#[test]
fn a_virtual_float_is_a_written_one_to_a_client_that_writes_it_and_a_measurement_without_events_otherwise() {
    let mut config = clamp();
    let setpoint = config.virtual_signal("Setpoint", 1.5).client_writable();
    let halved = config.virtual_signal("Halved", 0.0).read_only();
    config.on_cycle("Halve", move |io| io.set(halved, io.read(setpoint) / 2.0).unwrap());
    let mut rig = Rig::new(config);
    let description = &rig.port.description;
    let kind = |name: &str| {
        let of = &description.targets[usize::from(description.target(name).unwrap())];
        (of.kind, of.writable, of.is_measurement())
    };
    assert_eq!(kind("Setpoint"), (TargetKind::Float, true, false));
    assert_eq!(kind("Halved"), (TargetKind::Float, false, true));
    rig.step();
    assert_eq!(rig.reading("Halved").value, Value::Float(Some(0.75)));
    let id = rig.send("Setpoint", Value::Float(Some(12.5)));
    let to_read_only = rig.send("Halved", Value::Float(Some(1.0)));
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.outcome(to_read_only), Some(Outcome::Rejected(Reason::ReadOnly)));
    assert_eq!(rig.reading("Halved").value, Value::Float(Some(6.25)));
    assert_eq!(rig.changes("Setpoint"), [Value::Float(Some(12.5))]);
    assert_eq!(rig.changes("Halved"), []);
}

#[test]
fn a_value_that_is_no_finite_number_is_rejected_to_a_client_and_refused_to_a_function() {
    for no_number in [f64::NAN, f64::INFINITY] {
        let mut config = clamp();
        // Without limits, so that nothing but the value itself refuses it.
        let setpoint = config.virtual_signal("Setpoint", 1.5).client_writable();
        let measured = config.virtual_signal("Measured", 2.5).read_only();
        let refused = config.virtual_signal("Refused", false).read_only();
        config.on_cycle("NoNumber", move |io| {
            io.set(refused, io.set(setpoint, no_number).is_err() && io.set(measured, no_number).is_err());
        });
        let mut rig = Rig::new(config);
        let id = rig.send("Setpoint", Value::Float(Some(no_number)));
        rig.steps(2);
        assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::OutOfRange)), "{no_number}");
        assert_eq!(rig.reading("Refused").value, ON, "{no_number}");
        assert_eq!(rig.reading("Setpoint").value, Value::Float(Some(1.5)));
        assert_eq!(rig.reading("Measured").value, Value::Float(Some(2.5)));
    }
}

#[test]
fn a_virtual_number_is_held_to_limits_with_decimals_whoever_writes_it() {
    let mut config = clamp();
    let setpoint = config.virtual_signal("Setpoint", 1.5).client_writable();
    let measured = config.virtual_signal("Measured", 1.5).read_only();
    config.limit(setpoint, Quantity::Value, Limits::between(0, 37.5));
    config.limit(measured, Quantity::Value, Limits::between(0, 37.5));
    let refused = config.virtual_signal("Refused", false).read_only();
    config.on_cycle("Beyond", move |io| io.set(refused, io.set(measured, 37.6).is_err()));
    let mut rig = Rig::new(config);
    let (at, beyond) = (rig.send("Setpoint", Value::Float(Some(37.5))), rig.send("Setpoint", Value::Float(Some(37.6))));
    rig.steps(2);
    assert_eq!(rig.outcome(at), Some(Outcome::Applied));
    assert_eq!(rig.outcome(beyond), Some(Outcome::Rejected(Reason::OutOfRange)));
    assert_eq!(rig.reading("Refused").value, ON);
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
fn writing_a_condition_is_refused() {
    let mut rig = Rig::new(clamp());
    rig.step();
    let id = rig.send("bus.exchange_failed", ON);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::ReadOnly)));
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
    let Err(StartError::Bus(message)) = Rig::start(clamp(), ring, &RealtimeConfig::default()) else {
        panic!("expected the start to fail on the bus")
    };
    assert!(message.contains("position 1"), "{message}");
}

// -- what the clamp's function blocks refuse --

/// The clamp's valves and its guard, as the rules of its interlock and its guard have them.
#[derive(Default)]
struct Clamp {
    /// Close, then open.
    valves: [bool; 2],
    /// The end switch that reads it closed, as the last period's exchange carried it.
    is_closed: bool,
    held: bool,
}

#[derive(Debug, Clone, Copy)]
enum Clamps {
    /// The first or the second of the valves.
    Valve(usize, bool),
    /// A client applies the guard or releases it.
    Hold(bool),
}

impl Clamp {
    /// The block that refuses a command, by the first rule that does.
    fn refused_by(&self, command: Clamps) -> Option<&'static str> {
        match command {
            Clamps::Valve(valve, true) if self.valves[1 - valve] => Some(CLAMP_VALVES),
            Clamps::Valve(..) if self.held => Some(KEEP_CLOSED),
            Clamps::Hold(on) if on == self.held => Some(KEEP_CLOSED),
            Clamps::Hold(true) if !(self.valves[0] && self.is_closed) => Some(KEEP_CLOSED),
            _ => None,
        }
    }

    fn accept(&mut self, command: Clamps) {
        match command {
            Clamps::Valve(valve, level) => self.valves[valve] = level,
            Clamps::Hold(on) => self.held = on,
        }
    }
}

fn clamps() -> impl Strategy<Value = Clamps> {
    prop_oneof![
        (0..2usize, any::<bool>()).prop_map(|(valve, level)| Clamps::Valve(valve, level)),
        any::<bool>().prop_map(Clamps::Hold),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Per period the level of the end switch and the commands sent.
    #[test]
    fn the_valves_are_never_both_on_and_a_client_holds_the_clamp_closed_until_it_releases_it(
        history in prop::collection::vec((prop::bool::weighted(0.8), prop::collection::vec(clamps(), 0..4)), 1..30)
    ) {
        let mut rig = Rig::new(clamp());
        rig.step();
        let mut clamp = Clamp::default();
        for (is_closed, commands) in history {
            rig.set_input(1, 0, is_closed);
            let sent: Vec<_> = commands
                .into_iter()
                .map(|command| match command {
                    Clamps::Valve(valve, level) => (command, rig.send(["Close", "Open"][valve], Value::Boolean(level))),
                    Clamps::Hold(on) => (command, rig.send(KEEP_CLOSED, Value::Boolean(on))),
                })
                .collect();
            rig.step();
            clamp.is_closed = is_closed;
            for (command, id) in sent {
                let refused_by = clamp.refused_by(command);
                match refused_by {
                    Some(block) => prop_assert!(rig.refused_by(id, block), "{:?} is not refused by {}", command, block),
                    // A valve's waits for the next exchange.
                    None => prop_assert!(matches!(rig.outcome(id), Some(Outcome::Applied) | None), "{:?}", command),
                }
                if refused_by.is_none() {
                    clamp.accept(command);
                }
            }
            let shown = ["Close", "Open", KEEP_CLOSED].map(|name| rig.reading(name).value);
            let [close, open] = clamp.valves;
            prop_assert_eq!(shown, [close, open, clamp.held].map(Value::Boolean), "the valves and the guard");
        }
    }
}

// -- determinism --

fn scenario() -> Vec<Vec<Vec<u8>>> {
    let mut rig = Rig::new(clamp());
    rig.sim.record();
    rig.step();
    rig.send("Close", ON);
    rig.send("Light", Value::Integer(1234));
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
