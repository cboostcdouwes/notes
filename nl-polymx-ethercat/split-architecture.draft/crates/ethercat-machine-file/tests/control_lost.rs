//! Losing control of the machine: a ring that is silent or lacks a device for too long, a
//! server that is late, a function block that asks for the start state. One test per rule, on
//! the clamp's simulated ring.

mod common;

use common::{CLAMP, EL2008, EL4002, Rig, clamp, clamp_ring, devices};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_port::bus_target::{CONTROL_LOSS, EXCHANGE_FAILED};
use ethercat_port::{CommandId, NotReached, Outcome, Reason, Value};
use ethercat_realtime::{Config, OUTPUTS_LET_GO_AFTER, RealtimeConfig, StartError, check};
use proptest::prelude::*;
use std::time::Duration;

const ON: Value = Value::Boolean(true);
const OFF: Value = Value::Boolean(false);

/// When the tests' machine loses control, and in how many of its periods of a millisecond.
const LIMIT: Duration = Duration::from_millis(LIMIT_PERIODS as u64);
const LIMIT_PERIODS: usize = 50;

/// Started in control, with the tests' limit.
fn started(mut config: Config) -> Rig {
    config.control_lost_after(LIMIT);
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert!(rig.in_control());
    rig
}

/// The clamp with a second analog output, in volts, whose limits do not hold the 0 it starts
/// with.
fn clamp_with_a_dimmer() -> Config {
    let dimmer = "[signal.Dimmer]\ndevice = 3\nchannel = 0\nunit = \"V\"\nscale = { device = 1000 }\n\
                  limits.value = { min = 1, max = 5 }\n";
    devices(&format!("{CLAMP}\n{dimmer}"))
}

/// Everything the clamp's two output terminals got in the last exchange.
fn outputs(rig: &Rig) -> (Vec<u8>, Vec<u8>) {
    (rig.sim.outputs(EL2008), rig.sim.outputs(EL4002))
}

/// So many failed exchanges, then the ring is back.
fn silent_for(rig: &mut Rig, periods: usize) {
    rig.sim.set_failing(true);
    rig.steps(periods);
    rig.sim.set_failing(false);
}

fn applied(rig: &mut Rig, name: &str, value: Value) {
    let id = rig.send(name, value);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied), "{name}");
}

fn rejected(rig: &mut Rig, name: &str, value: Value) -> Reason {
    let id = rig.send(name, value);
    rig.step();
    match rig.outcome(id) {
        Some(Outcome::Rejected(reason)) => reason,
        other => panic!("{name}: {other:?}"),
    }
}

// -- the start state --

#[test]
fn after_a_loss_of_control_every_sort_of_output_is_at_the_value_it_starts_with_until_its_next_command() {
    let mut rig = started(clamp_with_a_dimmer());
    let at_the_start = outputs(&rig);
    let commanded = [("Lamp", ON), ("Light", Value::Integer(5000)), ("Dimmer", Value::Float(Some(2.5)))];
    let first = ["Lamp", "Light", "Dimmer"].map(|name| rig.reading(name).value);
    for (name, value) in commanded {
        applied(&mut rig, name, value);
    }
    let on = outputs(&rig);
    assert_ne!((&on.0, &on.1), (&at_the_start.0, &at_the_start.1));

    silent_for(&mut rig, 2 * LIMIT_PERIODS);
    for _ in 0..2 * LIMIT_PERIODS {
        rig.step();
        assert_eq!(outputs(&rig), at_the_start);
    }
    assert_eq!(["Lamp", "Light", "Dimmer"].map(|name| rig.reading(name).value), first);
    for (name, value) in commanded {
        applied(&mut rig, name, value);
    }
    assert_eq!(outputs(&rig), on);
}

#[test]
fn a_disturbance_shorter_than_the_limit_changes_nothing() {
    let mut rig = started(clamp());
    applied(&mut rig, "Lamp", ON);
    let lit = outputs(&rig);
    let waits = rig.send("Close", ON);
    rig.step();
    // With the exchange that is whole again as many periods passed since the last whole one.
    silent_for(&mut rig, LIMIT_PERIODS - 2);
    rig.step();
    assert_eq!(rig.outcome(waits), Some(Outcome::Applied));
    assert_eq!(outputs(&rig).0[0] & lit.0[0], lit.0[0]);
    assert_eq!(rig.changes(CONTROL_LOSS), [Value::Integer(0)]);
}

#[test]
fn after_a_stall_the_first_exchange_carries_the_start_values_and_a_command_queued_before_it_is_refused() {
    let mut rig = started(clamp());
    let at_the_start = outputs(&rig);
    applied(&mut rig, "Lamp", ON);
    let queued = rig.send("Close", ON);
    rig.stall(LIMIT);
    rig.sim.record();
    rig.steps(3);
    let images = rig.sim.recorded();
    assert!(images.iter().all(|image| image[usize::from(EL2008)] == at_the_start.0), "{images:?}");
    assert_eq!(rig.outcome(queued), Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::ServerLate))));
}

#[test]
fn a_command_that_waits_for_its_exchange_when_control_is_lost_is_refused() {
    let mut rig = started(clamp());
    let waits = rig.send("Lamp", ON);
    rig.step();
    silent_for(&mut rig, LIMIT_PERIODS - 1);
    assert_eq!(rig.outcome(waits), None);
    rig.sim.set_failing(true);
    rig.step();
    assert_eq!(rig.outcome(waits), Some(Outcome::Rejected(Reason::DevicesNotReached(NotReached::NoFrame))));
    // The rig takes no second outcome of a command.
    rig.sim.set_failing(false);
    rig.steps(3);
    assert_eq!(outputs(&rig).0, [0]);
}

#[test]
fn the_devices_that_still_hear_the_server_get_their_start_values_while_another_is_silent() {
    let mut rig = started(clamp());
    let at_the_start = outputs(&rig);
    applied(&mut rig, "Lamp", ON);
    rig.sim.set_silent(EL4002, true);
    rig.steps(LIMIT_PERIODS - 1);
    assert_ne!(outputs(&rig).0, at_the_start.0);
    rig.step();
    assert_eq!(outputs(&rig).0, at_the_start.0);
}

/// Whether the output terminal's outputs are on, as the terminal has them and not as its last
/// frame carried them.
fn is_on(rig: &Rig) -> bool {
    rig.sim.with_device::<SimTerminal, _>(EL2008, |terminal| terminal.outputs() != [0])
}

#[test]
fn an_output_that_its_terminal_let_go_of_by_itself_does_not_come_on_again_when_frames_return() {
    let ways: [(&str, fn(&mut Rig, usize)); 2] = [
        ("no frame comes back", |rig, periods| {
            rig.sim.set_failing(true);
            rig.steps(periods);
            rig.sim.set_failing(false);
        }),
        ("the server is late", |rig, periods| rig.stall(rig.port.description.period * periods as u32)),
    ];
    let let_go_after = OUTPUTS_LET_GO_AFTER.as_millis() as usize;
    for (way, loses) in ways {
        // Around the time the terminal takes, with the longest limit the start takes.
        for periods in let_go_after - 5..let_go_after + 5 {
            let mut config = clamp();
            config.control_lost_after(OUTPUTS_LET_GO_AFTER - MS);
            let mut rig = Rig::new(config);
            rig.steps(2);
            applied(&mut rig, "Lamp", ON);
            assert!(is_on(&rig));
            loses(&mut rig, periods);
            let let_go = !is_on(&rig);
            assert_eq!(let_go, periods >= let_go_after, "{way} for {periods} periods");
            for _ in 0..5 {
                rig.step();
                assert!(!(let_go && is_on(&rig)), "{way} for {periods} periods");
            }
        }
    }
}

// -- while it lasts --

#[test]
fn while_control_is_lost_a_command_to_a_device_is_refused_and_a_virtual_signal_takes_its_own() {
    let mut config = clamp();
    let _note = config.virtual_signal("Note", 0).client_writable();
    let mut rig = started(config);
    rig.sim.set_failing(true);
    rig.steps(LIMIT_PERIODS);
    for (output, value) in [("Lamp", ON), ("Lamp", OFF), ("Light", Value::Integer(1))] {
        assert_eq!(rejected(&mut rig, output, value), Reason::DevicesNotReached(NotReached::NoFrame), "{output}");
    }
    applied(&mut rig, "Note", Value::Integer(7));
    assert_eq!(rig.reading("Note").value, Value::Integer(7));
}

#[test]
fn the_period_in_which_control_is_found_lost_is_without_it_to_its_end_though_its_exchange_is_whole() {
    let mut config = clamp();
    let control_loss = config.integer_input(CONTROL_LOSS);
    let without = config.virtual_signal("Without", 0).read_only();
    config.on_cycle("Counts", move |io| {
        if io.read(control_loss) != Some(0) {
            io.set(without, io.read(without) + 1).unwrap();
        }
    });
    let mut rig = started(config);
    let before = rig.reading("Without").value.integer().unwrap();
    rig.stall(LIMIT);
    assert_eq!(rejected(&mut rig, "Lamp", ON), Reason::DevicesNotReached(NotReached::ServerLate));
    assert_eq!(rig.reading(EXCHANGE_FAILED).value, OFF);
    assert!(!rig.in_control());
    assert_eq!(rig.reading("Without").value, Value::Integer(before + 1));
    applied(&mut rig, "Lamp", ON);
    assert_eq!(rig.reading("Without").value, Value::Integer(before + 1));
}

#[test]
fn what_a_function_sets_on_an_output_while_control_is_lost_stands() {
    let mut config = clamp();
    let (failed, lamp) = (config.input(EXCHANGE_FAILED), config.output("Lamp"));
    config.on_cycle("LampTellsAFailure", move |io| {
        if io.read(failed) == Some(true) {
            io.set(lamp, true);
        }
    });
    let mut rig = started(config);
    silent_for(&mut rig, 2 * LIMIT_PERIODS);
    rig.steps(3);
    assert!(rig.in_control());
    assert_ne!(outputs(&rig).0, [0]);
}

#[test]
fn from_the_start_the_machine_is_out_of_control_until_the_period_after_the_first_whole_exchange() {
    let mut rig = Rig::new(clamp());
    rig.sim.set_failing(true);
    rig.steps(3);
    assert_eq!(rejected(&mut rig, "Lamp", ON), Reason::DevicesNotReached(NotReached::NoExchangeYet));
    assert_eq!(cause(&rig), Some(NotReached::NoExchangeYet.to_string()));
    rig.sim.set_failing(false);
    rig.step();
    assert!(!rig.in_control());
    rig.step();
    assert!(rig.in_control());
    assert_eq!(rig.changes(CONTROL_LOSS), [Value::Integer(0)]);
}

#[test]
fn on_a_ring_that_is_not_the_machines_the_machine_is_never_in_control() {
    let mut ring = clamp_ring();
    ring[usize::from(EL2008)] = Box::new(SimTerminal::new("EL1008"));
    let mut rig = Rig::start(clamp(), ring, &RealtimeConfig::default()).unwrap();
    rig.steps(3);
    assert!(!rig.in_control());
    assert_eq!(rejected(&mut rig, "Lamp", ON), Reason::DevicesNotReached(NotReached::RingMismatch));
    assert_eq!(cause(&rig), Some(NotReached::RingMismatch.to_string()));
}

// -- a function block that asks for the start state --

/// The outcome of a command while the function block of this name asks for the start state.
fn asked_for(rig: &Rig, name: &str) -> Outcome {
    Outcome::Rejected(Reason::DevicesNotReached(NotReached::AskedFor(rig.function(name))))
}

/// A block that asks for the start state while its signal is on.
fn asks_while(config: &mut Config, name: &str) {
    let signal = config.virtual_signal(&format!("{name}.asks"), false).client_writable();
    config.on_cycle(name, move |io| {
        if io.read(signal) {
            io.ask_for_start_state();
        }
    });
}

#[test]
fn while_a_function_asks_for_it_the_machine_is_in_its_start_state_and_a_refusal_names_the_function() {
    let mut config = clamp();
    asks_while(&mut config, "Guard");
    let mut rig = started(config);
    applied(&mut rig, "Lamp", ON);
    let waits = rig.send("Close", ON);
    rig.send("Guard.asks", ON);
    rig.step();
    assert!(rig.in_control(), "it asked in this period");
    for _ in 0..3 * LIMIT_PERIODS {
        rig.step();
        assert!(!rig.in_control());
        assert_eq!(outputs(&rig).0, [0]);
    }
    assert_eq!(rig.outcome(waits), Some(asked_for(&rig, "Guard")));
    let refused = rig.send("Lamp", ON);
    rig.step();
    assert_eq!(rig.outcome(refused), Some(asked_for(&rig, "Guard")));

    // The block no longer asks in the period that takes this, and the next is in control.
    rig.send("Guard.asks", OFF);
    rig.step();
    assert!(!rig.in_control());
    rig.steps(2);
    assert!(rig.in_control());
    assert_eq!(outputs(&rig).0, [0]);
    applied(&mut rig, "Lamp", ON);
}

#[test]
fn of_two_functions_that_ask_a_refusal_names_the_one_added_first() {
    let mut config = clamp();
    asks_while(&mut config, "First");
    asks_while(&mut config, "Second");
    let mut rig = started(config);
    rig.send("Second.asks", ON);
    rig.send("First.asks", ON);
    rig.step();
    let refused = rig.send("Lamp", ON);
    rig.step();
    assert_eq!(rig.outcome(refused), Some(asked_for(&rig, "First")));
}

#[test]
fn a_loss_of_control_while_a_function_asks_puts_the_outputs_at_their_start_values_again() {
    let mut config = clamp();
    asks_while(&mut config, "Guard");
    let (set_once, lamp) = (config.virtual_signal("SetOnce", false).client_writable(), config.output("Lamp"));
    config.on_cycle("SetsOnce", move |io| {
        if io.read(set_once) {
            io.set(lamp, true);
            io.set(set_once, false);
        }
    });
    let mut rig = started(config);
    rig.send("Guard.asks", ON);
    rig.steps(2);
    applied(&mut rig, "SetOnce", ON);
    assert_ne!(outputs(&rig).0, [0]);
    silent_for(&mut rig, LIMIT_PERIODS);
    rig.steps(2);
    assert_eq!(outputs(&rig).0, [0]);
}

// -- what is told of a loss --

/// The cause this value of the target names; `None` for control.
fn cause_told(rig: &Rig, value: Value) -> Option<String> {
    let machine = &rig.port.description;
    let target = &machine.targets[usize::from(machine.target(CONTROL_LOSS).unwrap())];
    target.meaning_of(u32::try_from(value.integer().unwrap()).unwrap()).map(str::to_owned)
}

/// The cause the last period tells.
fn cause(rig: &Rig) -> Option<String> {
    cause_told(rig, rig.reading(CONTROL_LOSS).value)
}

#[test]
fn a_loss_of_control_is_told_with_its_cause_for_as_long_as_it_lasts_and_then_no_more() {
    let mut rig = started(clamp());
    type Loses = fn(&mut Rig);
    let causes: [(Loses, NotReached); 3] = [
        (|rig| silent_for(rig, 2 * LIMIT_PERIODS), NotReached::NoFrame),
        (
            |rig| {
                rig.sim.set_silent(EL4002, true);
                rig.steps(2 * LIMIT_PERIODS);
                rig.sim.set_silent(EL4002, false);
            },
            NotReached::DevicesMissing,
        ),
        (|rig| rig.stall(LIMIT), NotReached::ServerLate),
    ];
    for (loses, cause) in causes {
        let told_before = rig.changes(CONTROL_LOSS).len();
        loses(&mut rig);
        rig.step();
        assert!(!rig.in_control(), "{cause:?}: until the period after a whole exchange");
        rig.step();
        assert!(rig.in_control(), "{cause:?}");
        let told = rig.changes(CONTROL_LOSS).split_off(told_before);
        let told: Vec<_> = told.into_iter().map(|value| cause_told(&rig, value)).collect();
        assert_eq!(told, [Some(cause.to_string()), None]);
    }
}

#[test]
fn the_cause_of_a_loss_names_the_function_block_that_asked_for_the_start_state() {
    let mut config = clamp();
    asks_while(&mut config, "First");
    asks_while(&mut config, "Second");
    let mut rig = started(config);
    for (block, other) in [("First", "Second"), ("Second", "First")] {
        rig.send(&format!("{block}.asks"), ON);
        rig.steps(2);
        let told = cause(&rig).unwrap();
        assert!(told.contains(block) && !told.contains(other), "{told}");
        assert!(told.contains(&NotReached::AskedFor(rig.function(block)).to_string()), "{told}");
        rig.send(&format!("{block}.asks"), OFF);
        rig.steps(2);
        assert!(rig.in_control());
    }
}

#[test]
fn a_cause_that_changes_while_control_is_lost_is_told() {
    let mut config = clamp();
    asks_while(&mut config, "Guard");
    let mut rig = started(config);
    rig.send("Guard.asks", ON);
    rig.steps(2);
    let asked_for = rig.reading(CONTROL_LOSS).value;
    silent_for(&mut rig, LIMIT_PERIODS);
    rig.step();
    let silent = rig.reading(CONTROL_LOSS).value;
    assert_eq!(cause(&rig), Some(NotReached::NoFrame.to_string()));
    rig.steps(2);
    rig.send("Guard.asks", OFF);
    rig.steps(2);
    let control = Value::Integer(0);
    assert_eq!(rig.changes(CONTROL_LOSS), [control, asked_for, silent, asked_for, control]);
}

// -- the limit --

fn accepted(period: Duration, limit: Option<Duration>) -> bool {
    let mut config = Config::new("empty", period);
    if let Some(limit) = limit {
        config.control_lost_after(limit);
    }
    match check(config) {
        Ok(()) => true,
        Err(StartError::Config(_)) => false,
        Err(other) => panic!("{other}"),
    }
}

const MS: Duration = Duration::from_millis(1);

#[test]
fn a_limit_after_which_output_terminals_let_go_by_themselves_stops_the_start() {
    assert!(accepted(MS, Some(OUTPUTS_LET_GO_AFTER - MS)));
    assert!(!accepted(MS, Some(OUTPUTS_LET_GO_AFTER)));
}

#[test]
fn a_limit_that_a_single_failed_exchange_takes_stops_the_start() {
    // From one whole exchange to the check after a failed one two periods pass.
    let period = 40 * MS;
    assert!(!accepted(period, Some(2 * period)));
    assert!(accepted(period, Some(2 * period + MS)));
    // However short the period, a failed exchange waits for its frame.
    assert!(!accepted(MS, Some(3 * MS)));
}

#[test]
fn without_a_stated_limit_a_machine_starts_at_its_usual_periods_and_not_at_one_too_long_for_any_limit() {
    for usual in [MS, 10 * MS] {
        assert!(accepted(usual, None), "{usual:?}");
    }
    let long = OUTPUTS_LET_GO_AFTER / 2;
    assert!(!accepted(long, None) && !accepted(long, Some(OUTPUTS_LET_GO_AFTER - MS)));
}

// -- whatever happens --

#[derive(Debug, Clone)]
enum Happens {
    /// A client's command to the lamp.
    Command(bool),
    /// So many periods without a frame.
    Silent(usize),
    /// So many periods without one of the devices.
    Missing(usize),
    /// The server is late by so many periods.
    Late(u32),
    /// The device at `position` is without its supply for `away` periods, and so many pass once
    /// it is back.
    LostSupply {
        position: u16,
        away: usize,
        back: usize,
    },
    Nothing(usize),
}

/// More periods than a ring whose devices are all there takes to be in control again.
const SET_UP_WITHIN: usize = 3_000;

fn happens() -> impl Strategy<Value = Happens> {
    let periods = 0..2 * LIMIT_PERIODS;
    prop_oneof![
        3 => any::<bool>().prop_map(Happens::Command),
        3 => periods.clone().prop_map(Happens::Silent),
        3 => periods.clone().prop_map(Happens::Missing),
        3 => periods.clone().prop_map(|periods| Happens::Late(periods as u32)),
        // Rare, for the many periods it takes.
        1 => (0..=EL4002, periods, 0..SET_UP_WITHIN)
            .prop_map(|(position, away, back)| Happens::LostSupply { position, away, back }),
        3 => (0..5usize).prop_map(Happens::Nothing),
    ]
}

/// The lamp as the outcomes of its commands leave it, and off since the last loss of control.
struct Lamp {
    commands: Vec<(CommandId, bool)>,
    lit: bool,
}

impl Lamp {
    /// One period: the lamp on the ring is what it should be after each whole exchange.
    fn step(&mut self, rig: &mut Rig) -> Result<(), TestCaseError> {
        rig.step();
        if !rig.in_control() {
            self.lit = false;
        }
        let period = rig.state.as_ref().unwrap().period;
        for (id, level) in &self.commands {
            if rig.outcomes.get(id) == Some(&(Outcome::Applied, period)) {
                self.lit = *level;
            }
        }
        if rig.reading(EXCHANGE_FAILED).value == OFF {
            prop_assert_eq!(outputs(rig).0 != [0], self.lit, "in period {}", period);
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn no_output_leaves_its_start_value_after_a_loss_of_control_without_a_command(
        history in prop::collection::vec(happens(), 1..40)
    ) {
        let mut rig = started(clamp());
        let mut lamp = Lamp { commands: Vec::new(), lit: false };
        for happens in history {
            let periods = match happens {
                Happens::Command(level) => {
                    lamp.commands.push((rig.send("Lamp", Value::Boolean(level)), level));
                    1
                }
                Happens::Silent(periods) => {
                    rig.sim.set_failing(true);
                    periods
                }
                Happens::Missing(periods) => {
                    rig.sim.set_silent(EL4002, true);
                    periods
                }
                Happens::Late(periods) => {
                    rig.stall(rig.port.description.period * periods);
                    1
                }
                Happens::LostSupply { position, away, back } => {
                    rig.sim.lose_supply(position);
                    for _ in 0..away {
                        lamp.step(&mut rig)?;
                    }
                    rig.sim.return_supply(position);
                    back
                }
                Happens::Nothing(periods) => periods,
            };
            for _ in 0..periods {
                lamp.step(&mut rig)?;
            }
            rig.sim.set_failing(false);
            rig.sim.set_silent(EL4002, false);
        }
        for _ in 0..3 {
            lamp.step(&mut rig)?;
        }
        // Every command gets its one outcome; the rig refuses a second. One given just before a
        // device was lost waits for it until control is lost, and is in control until then.
        let unanswered = |rig: &Rig, lamp: &Lamp| lamp.commands.iter().any(|(id, _)| rig.outcome(*id).is_none());
        let mut waited = 0;
        while !rig.in_control() || unanswered(&rig, &lamp) {
            lamp.step(&mut rig)?;
            waited += 1;
            prop_assert!(waited < SET_UP_WITHIN, "not in control again, or a command without an outcome");
        }
    }
}
